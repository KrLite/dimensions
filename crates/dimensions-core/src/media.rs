use std::{
    fs,
    io::{self, BufReader, ErrorKind, Read, Seek, SeekFrom, Write},
    path::{Component, Path, PathBuf},
    sync::Mutex,
};

use sha2::{Digest, Sha256};
use tempfile::NamedTempFile;
use ureq::{Body, http::Response};
use url::Url;

use crate::{network, operation, preferences::checked_metadata, worlds::open_file};

#[cfg(test)]
mod tests;

const MAX_REDIRECTS: usize = 5;
const MAX_CACHE: u64 = 512 * 1024 * 1024;
const MAX_FILES: usize = 4096;
const INVALID: &str = "Invalid remote media";
const OFFLINE: &str = "Media is unavailable offline";
static PUBLISH: Mutex<()> = Mutex::new(());

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Icon,
    Image,
    Video,
}

impl Kind {
    fn parse(value: &str) -> Result<Self, String> {
        match value {
            "icon" => Ok(Self::Icon),
            "image" => Ok(Self::Image),
            "video" => Ok(Self::Video),
            _ => Err("Media kind must be icon, image or video".into()),
        }
    }

    const fn name(self) -> &'static str {
        match self {
            Self::Icon => "icon",
            Self::Image => "image",
            Self::Video => "video",
        }
    }

    const fn limit(self) -> u64 {
        match self {
            Self::Icon => 4 * 1024 * 1024,
            Self::Image => 16 * 1024 * 1024,
            Self::Video => 128 * 1024 * 1024,
        }
    }

    const fn pixel_limit(self) -> u64 {
        match self {
            Self::Icon => 16 * 1024 * 1024,
            Self::Image => 64 * 1024 * 1024,
            Self::Video => 0,
        }
    }
}

/// Fetch a presentation-only remote resource into the selected data root's cache.
/// The caller receives a local path only after the complete object is validated.
pub fn fetch(root: &Path, url: &str, kind: &str) -> Result<PathBuf, String> {
    let kind = Kind::parse(kind)?;
    if network::data_root().as_deref() == Some(root) {
        fetch_current(root, url, kind)
    } else {
        network::with_settings(root, || fetch_current(root, url, kind))
    }
}

fn fetch_current(root: &Path, url: &str, kind: Kind) -> Result<PathBuf, String> {
    fetch_with(root, url, kind, crate::download::offline(), &mut |url| {
        network::refresh()?;
        if crate::download::offline() {
            return Err(OFFLINE.into());
        }
        let agent = network::pooled(network::Client::Media);
        network::content_get(&agent, url).map_err(|_| "Media request failed".into())
    })
}

fn fetch_with(
    root: &Path,
    url: &str,
    kind: Kind,
    offline: bool,
    request: &mut dyn FnMut(&str) -> Result<Response<Body>, String>,
) -> Result<PathBuf, String> {
    operation::checkpoint()?;
    let original = validated_url(url)?;
    let target = cache_path(root, original.as_str(), kind)?;
    match validate_file(&target, kind, None) {
        Ok(()) => return Ok(target),
        Err(e) if e.kind() == ErrorKind::NotFound => {}
        Err(e) if e.kind() == ErrorKind::InvalidData => {
            if offline {
                return Err(OFFLINE.into());
            }
            // Keep the old entry until a replacement has been fully validated.
        }
        Err(e) => return Err(e.to_string()),
    }
    if offline {
        return Err(OFFLINE.into());
    }

    let mut current = original;
    for redirects in 0..=MAX_REDIRECTS {
        operation::checkpoint()?;
        let mut response = request(current.as_str())?;
        let status = response.status().as_u16();
        if matches!(status, 301 | 302 | 303 | 307 | 308) {
            if redirects == MAX_REDIRECTS {
                return Err("Too many media redirects".into());
            }
            let location = response
                .headers()
                .get("location")
                .and_then(|value| value.to_str().ok())
                .ok_or("Invalid media redirect")?;
            if location.contains('\\') {
                return Err("Invalid media address".into());
            }
            current = validated_url(
                current
                    .join(location)
                    .map_err(|_| "Invalid media redirect")?
                    .as_str(),
            )?;
            continue;
        }
        if status != 200 {
            return Err("Media request was denied".into());
        }
        let content_type = response
            .headers()
            .get("content-type")
            .and_then(|value| value.to_str().ok())
            .and_then(normalize_content_type)
            .ok_or("Invalid media content type")?
            .to_owned();
        if response
            .headers()
            .get("content-length")
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.parse::<u64>().ok())
            .is_some_and(|length| length == 0 || length > kind.limit())
        {
            return Err("Remote media is too large".into());
        }
        return publish(&target, kind, &content_type, response.body_mut());
    }
    unreachable!()
}

fn publish(
    target: &Path,
    kind: Kind,
    content_type: &str,
    body: &mut Body,
) -> Result<PathBuf, String> {
    let dir = target.parent().ok_or("Invalid media cache path")?;
    create_cache_dir(dir)?;
    let media = dir.parent().ok_or("Invalid media cache path")?;
    let staging = media.join("staging");
    create_cache_dir(&staging)?;
    let mut staged = NamedTempFile::new_in(&staging).map_err(|e| e.to_string())?;
    let mut reader = body
        .with_config()
        .limit(kind.limit().saturating_add(1))
        .reader();
    let mut buffer = [0; 64 * 1024];
    let mut size = 0u64;
    loop {
        operation::checkpoint()?;
        let read = reader.read(&mut buffer).map_err(|e| e.to_string())?;
        if read == 0 {
            break;
        }
        size = size
            .checked_add(read as u64)
            .ok_or("Remote media is too large")?;
        if size > kind.limit() {
            return Err("Remote media is too large".into());
        }
        staged
            .write_all(&buffer[..read])
            .map_err(|e| e.to_string())?;
    }
    if size == 0 {
        return Err(INVALID.into());
    }
    staged.as_file_mut().flush().map_err(|e| e.to_string())?;
    staged
        .as_file_mut()
        .seek(SeekFrom::Start(0))
        .map_err(|e| e.to_string())?;
    validate_reader(staged.as_file_mut(), size, kind, Some(content_type))
        .map_err(|e| e.to_string())?;
    operation::checkpoint()?;
    staged.as_file().sync_all().map_err(|e| e.to_string())?;
    let _publish = PUBLISH.lock().unwrap();
    let (used, _) = media_usage(media, Some(staged.path()))?;
    let previous = match checked_metadata(target) {
        Ok(metadata) if metadata.is_file() => metadata.len(),
        Ok(_) => return Err("Invalid media cache entry".into()),
        Err(e) if e.kind() == ErrorKind::NotFound => 0,
        Err(e) => return Err(e.to_string()),
    };
    if used
        .checked_sub(previous)
        .and_then(|used| used.checked_add(size))
        .is_none_or(|used| used > MAX_CACHE)
    {
        return Err("Media cache is full".into());
    }
    staged.persist(target).map_err(|e| e.error.to_string())?;
    Ok(target.to_owned())
}

fn media_usage(media: &Path, exclude: Option<&Path>) -> Result<(u64, usize), String> {
    match checked_metadata(media) {
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok((0, 0)),
        Ok(metadata) if metadata.is_dir() => {}
        Ok(_) => return Err("Invalid media cache directory".into()),
        Err(e) => return Err(e.to_string()),
    }
    let mut bytes = 0u64;
    let mut files = 0usize;
    for kind in ["icon", "image", "video"] {
        let dir = media.join(kind);
        match checked_metadata(&dir) {
            Err(e) if e.kind() == ErrorKind::NotFound => continue,
            Ok(metadata) if metadata.is_dir() => {}
            Ok(_) => return Err("Invalid media cache directory".into()),
            Err(e) => return Err(e.to_string()),
        }
        for entry in fs::read_dir(&dir).map_err(|e| e.to_string())? {
            let entry = entry.map_err(|e| e.to_string())?;
            let name = entry.file_name();
            let name = name.to_str().ok_or("Invalid media cache entry")?;
            let digest = name
                .strip_suffix(".media")
                .ok_or("Invalid media cache entry")?;
            if digest.len() != 64
                || !digest
                    .bytes()
                    .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
            {
                return Err("Invalid media cache entry".into());
            }
            let metadata = checked_metadata(&entry.path()).map_err(|e| e.to_string())?;
            if !metadata.is_file() {
                return Err("Invalid media cache entry".into());
            }
            files = files.checked_add(1).ok_or("Media cache is full")?;
            bytes = bytes
                .checked_add(metadata.len())
                .ok_or("Media cache is full")?;
            if files > MAX_FILES {
                return Err("Media cache is full".into());
            }
        }
    }
    let staging = media.join("staging");
    match checked_metadata(&staging) {
        Err(e) if e.kind() == ErrorKind::NotFound => {}
        Ok(metadata) if metadata.is_dir() => {
            for entry in fs::read_dir(&staging).map_err(|e| e.to_string())? {
                let entry = entry.map_err(|e| e.to_string())?;
                if exclude.is_some_and(|path| path == entry.path()) {
                    continue;
                }
                let name = entry.file_name();
                if !name.to_string_lossy().starts_with(".tmp") {
                    return Err("Invalid media staging entry".into());
                }
                let metadata = checked_metadata(&entry.path()).map_err(|e| e.to_string())?;
                if !metadata.is_file() {
                    return Err("Invalid media staging entry".into());
                }
                files = files.checked_add(1).ok_or("Media cache is full")?;
                bytes = bytes
                    .checked_add(metadata.len())
                    .ok_or("Media cache is full")?;
            }
        }
        Ok(_) => return Err("Invalid media staging directory".into()),
        Err(e) => return Err(e.to_string()),
    }
    if files > MAX_FILES {
        return Err("Media cache is full".into());
    }
    Ok((bytes, files))
}

fn create_cache_dir(dir: &Path) -> Result<(), String> {
    fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let metadata = checked_metadata(dir).map_err(|e| e.to_string())?;
    if !metadata.is_dir() {
        return Err("Invalid media cache directory".into());
    }
    Ok(())
}

fn cache_path(root: &Path, url: &str, kind: Kind) -> Result<PathBuf, String> {
    if !root.is_absolute()
        || root
            .components()
            .any(|part| matches!(part, Component::ParentDir))
    {
        return Err("Media cache root must be an absolute path without '..'".into());
    }
    let digest = format!("{:x}", Sha256::digest(url.as_bytes()));
    Ok(root
        .join("runtime")
        .join("media")
        .join(kind.name())
        .join(format!("{digest}.media")))
}

fn validate_file(path: &Path, kind: Kind, content_type: Option<&str>) -> io::Result<()> {
    let metadata = checked_metadata(path)?;
    if !metadata.is_file() || metadata.len() == 0 || metadata.len() > kind.limit() {
        return Err(io::Error::new(ErrorKind::InvalidData, INVALID));
    }
    let mut file = open_file(path, false)?;
    let actual = file.metadata()?;
    if !actual.is_file() || actual.len() != metadata.len() {
        return Err(io::Error::new(ErrorKind::InvalidData, INVALID));
    }
    validate_reader(&mut file, actual.len(), kind, content_type)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Format {
    Png,
    Jpeg,
    Gif,
    Webp,
    Svg,
    Mp4,
    Webm,
    Ogg,
}

fn validate_reader(
    reader: &mut (impl Read + Seek),
    size: u64,
    kind: Kind,
    content_type: Option<&str>,
) -> io::Result<()> {
    reader.seek(SeekFrom::Start(0))?;
    let mut prefix = [0; 512];
    let count = reader.read(&mut prefix)?;
    let bytes = &prefix[..count];
    let format = detect(bytes).ok_or_else(|| io::Error::new(ErrorKind::InvalidData, INVALID))?;
    let compatible = match kind {
        Kind::Icon => matches!(
            format,
            Format::Png | Format::Jpeg | Format::Gif | Format::Webp
        ),
        Kind::Image => matches!(
            format,
            Format::Png | Format::Jpeg | Format::Gif | Format::Webp | Format::Svg
        ),
        Kind::Video => matches!(format, Format::Mp4 | Format::Webm | Format::Ogg),
    };
    if !compatible || content_type.is_some_and(|mime| !mime_matches(mime, format)) {
        return Err(io::Error::new(ErrorKind::InvalidData, INVALID));
    }
    match format {
        Format::Png => validate_png(reader, kind),
        Format::Jpeg => validate_jpeg(reader, size, kind),
        Format::Gif => validate_gif(reader, size, kind),
        Format::Webp => validate_webp(reader, size, kind),
        Format::Svg => validate_svg(reader, size),
        Format::Mp4 => validate_mp4(reader, size),
        Format::Webm => validate_webm(reader, size),
        Format::Ogg => validate_ogg_video(reader, size),
    }
}

fn detect(bytes: &[u8]) -> Option<Format> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some(Format::Png)
    } else if bytes.starts_with(b"\xff\xd8\xff") {
        Some(Format::Jpeg)
    } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        Some(Format::Gif)
    } else if bytes.len() >= 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        Some(Format::Webp)
    } else if looks_like_svg(bytes) {
        Some(Format::Svg)
    } else if bytes.len() >= 12 && &bytes[4..8] == b"ftyp" {
        Some(Format::Mp4)
    } else if bytes.starts_with(b"\x1a\x45\xdf\xa3") {
        Some(Format::Webm)
    } else if bytes.starts_with(b"OggS") {
        Some(Format::Ogg)
    } else {
        None
    }
}

fn looks_like_svg(bytes: &[u8]) -> bool {
    let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
    let Ok(text) = std::str::from_utf8(bytes) else {
        return false;
    };
    let lower = text.trim_start().to_ascii_lowercase();
    lower.starts_with("<svg")
        || lower
            .strip_prefix("<?xml")
            .and_then(|rest| rest.find("?>").map(|end| &rest[end + 2..]))
            .is_some_and(|rest| rest.trim_start().starts_with("<svg"))
}

fn validate_png(reader: &mut (impl Read + Seek), kind: Kind) -> io::Result<()> {
    reader.seek(SeekFrom::Start(0))?;
    let buffered = BufReader::new(reader);
    let mut decoder = png::Decoder::new_with_limits(
        buffered,
        png::Limits {
            bytes: usize::try_from(kind.limit()).unwrap(),
        },
    );
    decoder.set_ignore_text_chunk(true);
    decoder.set_ignore_iccp_chunk(true);
    decoder.ignore_checksums(false);
    let mut png = decoder
        .read_info()
        .map_err(|_| io::Error::new(ErrorKind::InvalidData, INVALID))?;
    let info = png.info();
    let pixels = u64::from(info.width)
        .checked_mul(u64::from(info.height))
        .ok_or_else(|| io::Error::new(ErrorKind::InvalidData, INVALID))?;
    if pixels == 0 || pixels > kind.pixel_limit() {
        return Err(io::Error::new(ErrorKind::InvalidData, INVALID));
    }
    png.finish()
        .map_err(|_| io::Error::new(ErrorKind::InvalidData, INVALID))
}

fn validate_dimensions(width: u64, height: u64, kind: Kind) -> io::Result<()> {
    let pixels = width
        .checked_mul(height)
        .ok_or_else(|| io::Error::new(ErrorKind::InvalidData, INVALID))?;
    if width == 0 || height == 0 || pixels > kind.pixel_limit() {
        return Err(io::Error::new(ErrorKind::InvalidData, INVALID));
    }
    Ok(())
}

fn validate_jpeg(reader: &mut (impl Read + Seek), size: u64, kind: Kind) -> io::Result<()> {
    reader.seek(SeekFrom::Start(0))?;
    let mut bytes = Vec::new();
    reader.take(size.min(1024 * 1024)).read_to_end(&mut bytes)?;
    if size < 4 || bytes.len() < 4 {
        return Err(io::Error::new(ErrorKind::InvalidData, INVALID));
    }
    reader.seek(SeekFrom::End(-2))?;
    let mut end = [0; 2];
    reader.read_exact(&mut end)?;
    if end != [0xff, 0xd9] {
        return Err(io::Error::new(ErrorKind::InvalidData, INVALID));
    }
    let mut offset = 2usize;
    while offset + 4 <= bytes.len() {
        if bytes[offset] != 0xff {
            offset += 1;
            continue;
        }
        let marker = bytes[offset + 1];
        offset += 2;
        if marker == 0xd8 || marker == 0xd9 || marker == 0x01 || (0xd0..=0xd7).contains(&marker) {
            continue;
        }
        let Some(length) = bytes
            .get(offset..offset + 2)
            .map(|value| usize::from(u16::from_be_bytes([value[0], value[1]])))
        else {
            break;
        };
        if length < 2 || offset + length > bytes.len() {
            break;
        }
        if matches!(marker, 0xc0..=0xc3 | 0xc5..=0xc7 | 0xc9..=0xcb | 0xcd..=0xcf) && length >= 7 {
            let height = u64::from(u16::from_be_bytes([bytes[offset + 3], bytes[offset + 4]]));
            let width = u64::from(u16::from_be_bytes([bytes[offset + 5], bytes[offset + 6]]));
            return validate_dimensions(width, height, kind);
        }
        offset += length;
    }
    Err(io::Error::new(ErrorKind::InvalidData, INVALID))
}

fn validate_gif(reader: &mut (impl Read + Seek), size: u64, kind: Kind) -> io::Result<()> {
    if size < 14 {
        return Err(io::Error::new(ErrorKind::InvalidData, INVALID));
    }
    reader.seek(SeekFrom::Start(6))?;
    let mut dimensions = [0; 4];
    reader.read_exact(&mut dimensions)?;
    validate_dimensions(
        u64::from(u16::from_le_bytes([dimensions[0], dimensions[1]])),
        u64::from(u16::from_le_bytes([dimensions[2], dimensions[3]])),
        kind,
    )?;
    reader.seek(SeekFrom::End(-1))?;
    let mut trailer = [0];
    reader.read_exact(&mut trailer)?;
    if trailer != [0x3b] {
        return Err(io::Error::new(ErrorKind::InvalidData, INVALID));
    }
    Ok(())
}

fn validate_webp(reader: &mut (impl Read + Seek), size: u64, kind: Kind) -> io::Result<()> {
    if size < 30 {
        return Err(io::Error::new(ErrorKind::InvalidData, INVALID));
    }
    reader.seek(SeekFrom::Start(0))?;
    let mut header = [0; 30];
    reader.read_exact(&mut header)?;
    if u64::from(u32::from_le_bytes(header[4..8].try_into().unwrap())) + 8 != size {
        return Err(io::Error::new(ErrorKind::InvalidData, INVALID));
    }
    let (width, height) = match &header[12..16] {
        b"VP8X" => (
            1 + u64::from(header[24])
                + (u64::from(header[25]) << 8)
                + (u64::from(header[26]) << 16),
            1 + u64::from(header[27])
                + (u64::from(header[28]) << 8)
                + (u64::from(header[29]) << 16),
        ),
        b"VP8 " if &header[23..26] == b"\x9d\x01\x2a" => (
            u64::from(u16::from_le_bytes([header[26], header[27]]) & 0x3fff),
            u64::from(u16::from_le_bytes([header[28], header[29]]) & 0x3fff),
        ),
        b"VP8L" if header[20] == 0x2f => {
            let bits = u32::from_le_bytes(header[21..25].try_into().unwrap());
            (
                1 + u64::from(bits & 0x3fff),
                1 + u64::from((bits >> 14) & 0x3fff),
            )
        }
        _ => return Err(io::Error::new(ErrorKind::InvalidData, INVALID)),
    };
    validate_dimensions(width, height, kind)
}

fn validate_mp4(reader: &mut (impl Read + Seek), size: u64) -> io::Result<()> {
    reader.seek(SeekFrom::Start(0))?;
    let mut offset = 0u64;
    let mut ftyp = false;
    let mut metadata = false;
    let mut media = false;
    while offset < size {
        if size - offset < 8 {
            return Err(io::Error::new(ErrorKind::InvalidData, INVALID));
        }
        let mut header = [0; 16];
        reader.read_exact(&mut header[..8])?;
        let short = u64::from(u32::from_be_bytes(header[..4].try_into().unwrap()));
        let (length, header_size) = if short == 1 {
            reader.read_exact(&mut header[8..16])?;
            (u64::from_be_bytes(header[8..16].try_into().unwrap()), 16)
        } else if short == 0 {
            (size - offset, 8)
        } else {
            (short, 8)
        };
        if length < header_size || offset.checked_add(length).is_none_or(|end| end > size) {
            return Err(io::Error::new(ErrorKind::InvalidData, INVALID));
        }
        match &header[4..8] {
            b"ftyp" if offset == 0 && length >= 12 => ftyp = true,
            b"moov" | b"moof" => metadata = true,
            b"mdat" => media = true,
            _ => {}
        }
        offset += length;
        reader.seek(SeekFrom::Start(offset))?;
    }
    if !ftyp || !metadata || !media {
        return Err(io::Error::new(ErrorKind::InvalidData, INVALID));
    }
    Ok(())
}

fn validate_webm(reader: &mut (impl Read + Seek), size: u64) -> io::Result<()> {
    reader.seek(SeekFrom::Start(0))?;
    let mut bytes = Vec::new();
    reader.take(size.min(64 * 1024)).read_to_end(&mut bytes)?;
    if !bytes.starts_with(b"\x1a\x45\xdf\xa3")
        || !bytes.windows(4).any(|window| window == b"\x18\x53\x80\x67")
        || !(bytes
            .windows(4)
            .any(|window| window.eq_ignore_ascii_case(b"webm"))
            || bytes
                .windows(8)
                .any(|window| window.eq_ignore_ascii_case(b"matroska")))
    {
        return Err(io::Error::new(ErrorKind::InvalidData, INVALID));
    }
    Ok(())
}

fn validate_ogg_video(reader: &mut (impl Read + Seek), size: u64) -> io::Result<()> {
    reader.seek(SeekFrom::Start(0))?;
    let mut bytes = Vec::new();
    reader.take(size.min(64 * 1024)).read_to_end(&mut bytes)?;
    if bytes.len() < 27
        || bytes[4] != 0
        || !bytes
            .windows(6)
            .any(|window| window.eq_ignore_ascii_case(b"theora"))
    {
        return Err(io::Error::new(ErrorKind::InvalidData, INVALID));
    }
    Ok(())
}

fn validate_svg(reader: &mut (impl Read + Seek), size: u64) -> io::Result<()> {
    reader.seek(SeekFrom::Start(0))?;
    let capacity =
        usize::try_from(size).map_err(|_| io::Error::new(ErrorKind::InvalidData, INVALID))?;
    let mut bytes = Vec::with_capacity(capacity);
    reader
        .take(size.saturating_add(1))
        .read_to_end(&mut bytes)?;
    if bytes.len() != capacity || !looks_like_svg(&bytes) {
        return Err(io::Error::new(ErrorKind::InvalidData, INVALID));
    }
    let lower = String::from_utf8(bytes)
        .map_err(|_| io::Error::new(ErrorKind::InvalidData, INVALID))?
        .to_ascii_lowercase();
    let compact: String = lower
        .chars()
        .filter(|character| !character.is_ascii_whitespace())
        .collect();
    for forbidden in [
        "<script",
        "<foreignobject",
        "<!doctype",
        "<!entity",
        "onload=",
        "onerror=",
        "href=\"http:",
        "href='http:",
        "href=\"https:",
        "href='https:",
        "href=\"//",
        "href='//",
        "url(http:",
        "url(https:",
        "url(//",
        "@import",
    ] {
        if compact.contains(forbidden) {
            return Err(io::Error::new(ErrorKind::InvalidData, INVALID));
        }
    }
    Ok(())
}

fn normalize_content_type(value: &str) -> Option<&str> {
    let mime = value.split(';').next()?.trim();
    (!mime.is_empty() && mime.is_ascii()).then_some(mime)
}

fn mime_matches(mime: &str, format: Format) -> bool {
    let mime = mime.to_ascii_lowercase();
    match format {
        Format::Png => matches!(mime.as_str(), "image/png" | "application/octet-stream"),
        Format::Jpeg => matches!(
            mime.as_str(),
            "image/jpeg" | "image/jpg" | "application/octet-stream"
        ),
        Format::Gif => matches!(mime.as_str(), "image/gif" | "application/octet-stream"),
        Format::Webp => matches!(mime.as_str(), "image/webp" | "application/octet-stream"),
        Format::Svg => mime == "image/svg+xml",
        Format::Mp4 => matches!(mime.as_str(), "video/mp4" | "application/octet-stream"),
        Format::Webm => matches!(mime.as_str(), "video/webm" | "application/octet-stream"),
        Format::Ogg => matches!(mime.as_str(), "video/ogg" | "application/ogg"),
    }
}

fn validated_url(value: &str) -> Result<Url, String> {
    if value.len() > 2048
        || value.contains('\\')
        || value
            .chars()
            .any(|character| character.is_control() || character.is_whitespace())
    {
        return Err("Invalid media address".into());
    }
    let authority = value
        .strip_prefix("https://")
        .or_else(|| value.strip_prefix("HTTPS://"))
        .and_then(|rest| rest.split(['/', '?', '#']).next())
        .ok_or("Invalid media address")?;
    if authority.contains('@') {
        return Err("Invalid media address".into());
    }
    let url = Url::parse(value).map_err(|_| "Invalid media address")?;
    let host = url.domain().ok_or("Invalid media address")?;
    let host = host.to_ascii_lowercase();
    let local = [
        "localhost",
        ".localhost",
        ".local",
        ".lan",
        ".internal",
        ".home",
        ".home.arpa",
    ];
    if url.scheme() != "https"
        || !url.username().is_empty()
        || url.password().is_some()
        || url.port_or_known_default() != Some(443)
        || url.fragment().is_some()
        || !host.contains('.')
        || host.ends_with('.')
        || local.iter().any(|suffix| host.ends_with(suffix))
    {
        return Err("Invalid media address".into());
    }
    Ok(url)
}
