use crate::worlds::{metadata, open_file};
use std::{
    fs::{self, File, Metadata},
    io::{self, BufReader, ErrorKind, Read, Seek, SeekFrom},
    path::{Path, PathBuf},
};
use tempfile::NamedTempFile;
use zip::ZipArchive;

#[derive(Debug, PartialEq, Eq)]
pub struct Pack {
    pub name: String,
    pub enabled: bool,
    pub bytes: u64,
    pub valid: bool,
    pub folder: bool,
}

const DISABLED: &str = ".disabled";
const MIB: u64 = 1024 * 1024;
const MAX_ZIP: u64 = 1024 * MIB;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    Resource,
    Shader,
    Data,
}

impl Kind {
    fn global(shaders: bool) -> Self {
        if shaders {
            Self::Shader
        } else {
            Self::Resource
        }
    }
}

fn directory(game: &Path, shaders: bool, create: bool) -> io::Result<PathBuf> {
    let dir = game.join(if shaders {
        "shaderpacks"
    } else {
        "resourcepacks"
    });
    for path in [game, dir.as_path()] {
        if create {
            fs::create_dir_all(path)?;
        }
        if !metadata(path)?.is_dir() {
            return Err(io::Error::other(format!(
                "Not a folder: {}",
                path.display()
            )));
        }
    }
    Ok(dir)
}

fn safe_component(part: &str) -> bool {
    let stem = part.split('.').next().unwrap().trim_end();
    !part.is_empty()
        && part.len() <= 255
        && !part.ends_with(['.', ' '])
        && !part.contains(['/', '\\', ':', '<', '>', '"', '|', '?', '*'])
        && !part.chars().any(char::is_control)
        && !["con", "prn", "aux", "nul", "conin$", "conout$"]
            .iter()
            .any(|s| stem.eq_ignore_ascii_case(s))
        && !(stem
            .get(..3)
            .is_some_and(|s| s.eq_ignore_ascii_case("com") || s.eq_ignore_ascii_case("lpt"))
            && matches!(
                &stem[3..],
                "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
            ))
}

fn zip_name(name: &str) -> Option<&str> {
    let zip = name.strip_suffix(DISABLED).unwrap_or(name);
    (zip.get(zip.len().saturating_sub(4)..)
        .is_some_and(|ext| ext.eq_ignore_ascii_case(".zip"))
        && !zip.starts_with('.')
        && zip.len() + DISABLED.len() <= 255
        && safe_component(zip))
    .then_some(zip)
}

// Bound the index before zip allocates it, and retain the on-disk count: zip
// collapses duplicate names. Only single-disk, non-ZIP64 packs are supported.
fn directory_info(mut file: &File, len: u64) -> io::Result<(usize, u64)> {
    let start = len.saturating_sub(22 + u16::MAX as u64);
    file.seek(SeekFrom::Start(start))?;
    let mut tail = vec![0; (len - start) as usize];
    file.read_exact(&mut tail)?;
    for (offset, end) in tail.windows(22).enumerate().rev() {
        if !end.starts_with(b"PK\x05\x06") {
            continue;
        }
        let word = |i: usize| u16::from_le_bytes([end[i], end[i + 1]]) as usize;
        let dword = |i: usize| u32::from_le_bytes(end[i..i + 4].try_into().unwrap()) as u64;
        if offset + 22 + word(20) != tail.len() {
            continue;
        }
        let count = word(10);
        if dword(4) == 0
            && word(8) == count
            && (1..=50_000).contains(&count)
            && dword(12) <= 16 * MIB
            && dword(16) + dword(12) == start + offset as u64
        {
            return Ok((count, dword(16)));
        }
        break;
    }
    Err(io::Error::other("Invalid or oversized ZIP directory"))
}

// Streaming readers use the local filename, not the central directory's name.
fn check_local(file: &File, offset: u64, name: &[u8]) -> io::Result<()> {
    let mut header = [0; 4 + 1024];
    let bytes = &mut header[..4 + name.len()];
    #[cfg(unix)]
    std::os::unix::fs::FileExt::read_exact_at(file, bytes, offset + 26)?;
    #[cfg(not(unix))]
    {
        let mut reader = file;
        let position = reader.stream_position()?;
        reader.seek(SeekFrom::Start(offset + 26))?;
        reader.read_exact(bytes)?;
        reader.seek(SeekFrom::Start(position))?;
    }
    if u16::from_le_bytes([bytes[0], bytes[1]]) as usize != name.len() || &bytes[4..] != name {
        return Err(io::Error::other("Mismatched ZIP entry names"));
    }
    Ok(())
}

fn namespace(name: &str) -> bool {
    name.bytes()
        .all(|b| matches!(b, b'a'..=b'z' | b'0'..=b'9' | b'_' | b'-' | b'.'))
}

fn zip_size(file: &File) -> io::Result<u64> {
    let meta = file.metadata()?;
    #[cfg(unix)]
    if std::os::unix::fs::MetadataExt::nlink(&meta) != 1 {
        return Err(io::Error::other("Unexpected hard link"));
    }
    if !meta.is_file() || meta.len() > MAX_ZIP {
        return Err(io::Error::other("Select a regular ZIP file up to 1 GiB"));
    }
    Ok(meta.len())
}

fn data_manifest(input: impl Read) -> io::Result<()> {
    const LIMIT: u64 = 1024 * 1024;
    let mut bytes = Vec::new();
    input.take(LIMIT + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > LIMIT {
        return Err(io::Error::other("Oversized pack.mcmeta"));
    }
    let metadata: serde_json::Value = serde_json::from_slice(&bytes)?;
    let pack = &metadata["pack"];
    let format = |value: &serde_json::Value| {
        value.is_u64()
            || value.as_array().is_some_and(|v| {
                (1..=2).contains(&v.len()) && v.iter().all(serde_json::Value::is_u64)
            })
    };
    if pack["description"].is_null()
        || !(pack["pack_format"].is_u64()
            || (format(&pack["min_format"]) && format(&pack["max_format"])))
    {
        return Err(io::Error::other("Invalid data pack metadata"));
    }
    Ok(())
}

pub(crate) fn inspect(file: &File, kind: Kind) -> io::Result<()> {
    let len = zip_size(file)?;
    let (count, directory) = directory_info(file, len)?;
    let mut archive = ZipArchive::new(BufReader::new(file))?;
    if archive.len() != count {
        return Err(io::Error::other("Duplicate ZIP entries"));
    }
    let mut manifest = false;
    let mut content = false;
    let mut other_kind = false;
    let mut remaining = 4096 * MIB;
    for i in 0..count {
        let entry = archive.by_index(i)?;
        let name = entry.name();
        let path = name.strip_suffix('/').unwrap_or(name);
        if name.len() > 1024
            || name.as_bytes() != entry.name_raw()
            || path
                .split('/')
                .enumerate()
                .any(|(i, part)| i >= 32 || !safe_component(part))
        {
            return Err(io::Error::other("Unsafe ZIP entry path"));
        }
        let mode = entry.unix_mode().unwrap_or(0) & 0o170000;
        let expected = if entry.is_dir() { 0o040000 } else { 0o100000 };
        if (mode != 0 && mode != expected)
            || (entry.is_dir() && entry.size() != 0)
            || entry.size() > remaining
            || entry.data_start().saturating_add(entry.compressed_size()) > directory
        {
            return Err(io::Error::other("Invalid or oversized ZIP entry"));
        }
        remaining -= entry.size();
        check_local(file, entry.header_start(), name.as_bytes())?;
        if !entry.is_dir() {
            if name == "pack.mcmeta" {
                manifest = true;
                if kind == Kind::Data {
                    data_manifest(entry)?;
                }
                continue;
            }
            content |= match kind {
                Kind::Resource => {
                    other_kind |= name.starts_with("data/") || name.starts_with("shaders/");
                    name.starts_with("assets/")
                }
                Kind::Shader => name.starts_with("shaders/"),
                Kind::Data => name
                    .strip_prefix("data/")
                    .and_then(|path| path.split_once('/'))
                    .is_some_and(|(ns, _)| namespace(ns)),
            };
        }
    }
    match kind {
        Kind::Shader if !content => {
            Err(io::Error::other("Missing shaders/ at the root of the ZIP"))
        }
        Kind::Resource | Kind::Data if !manifest => Err(io::Error::other(
            "Missing pack.mcmeta at the root of the ZIP",
        )),
        Kind::Data if !content => Err(io::Error::other("Missing files under data/<namespace>/")),
        Kind::Resource if other_kind && !content => {
            Err(io::Error::other("Expected a resource pack"))
        }
        _ => Ok(()),
    }
}

pub fn folder(game: &Path, shaders: bool) -> Result<PathBuf, String> {
    directory(game, shaders, true).map_err(|e| e.to_string())
}

pub fn list(game: &Path, shaders: bool) -> Result<Vec<Pack>, String> {
    scan(game, shaders).map_err(|e| e.to_string())
}

fn scan(game: &Path, shaders: bool) -> io::Result<Vec<Pack>> {
    let dir = match directory(game, shaders, false) {
        Ok(dir) => dir,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e),
    };
    scan_dir(&dir, Kind::global(shaders))
}

fn folder_data(dir: &Path, depth: usize) -> io::Result<bool> {
    if depth >= 32 {
        return Ok(false);
    }
    let mut found = false;
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        let meta = metadata(&path)?;
        let name = entry.file_name();
        let Some(name) = name.to_str().filter(|name| safe_component(name)) else {
            continue;
        };
        if meta.is_dir() {
            if depth != 1 || namespace(name) {
                found |= folder_data(&path, depth + 1)?;
            }
        } else if depth > 1 {
            found = true;
        }
    }
    Ok(found)
}

pub(super) fn scan_dir(dir: &Path, kind: Kind) -> io::Result<Vec<Pack>> {
    let mut packs = Vec::new();
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let Ok(name) = entry.file_name().into_string() else {
            continue;
        };
        if name.starts_with('.') {
            continue;
        }
        let path = entry.path();
        let meta = metadata(&path)?;
        if meta.is_dir() {
            let shader = kind == Kind::Shader;
            let marker = path.join(if shader { "shaders" } else { "pack.mcmeta" });
            let mut valid = match metadata(&marker) {
                Ok(meta) => meta.is_dir() == shader,
                Err(e) if e.kind() == ErrorKind::NotFound => continue,
                Err(e) => return Err(e),
            };
            if valid && kind == Kind::Data {
                let data = path.join("data");
                valid = data_manifest(open_file(&marker, false)?).is_ok()
                    && match metadata(&data) {
                        Ok(meta) => meta.is_dir() && folder_data(&data, 1)?,
                        Err(e) if e.kind() == ErrorKind::NotFound => false,
                        Err(e) => return Err(e),
                    };
            }
            packs.push(Pack {
                name,
                enabled: true,
                bytes: 0,
                valid,
                folder: true,
            });
        } else if let Some(zip) = zip_name(&name) {
            packs.push(Pack {
                enabled: name == zip,
                name,
                bytes: meta.len(),
                valid: inspect(&open_file(&path, false)?, kind).is_ok(),
                folder: false,
            });
        }
    }
    packs.sort_unstable_by(|a, b| a.name.cmp(&b.name));
    Ok(packs)
}

pub fn import(game: &Path, shaders: bool, source: &Path) -> Result<(), String> {
    install(game, shaders, source).map_err(|e| e.to_string())
}

pub(super) fn open_zip(source: &Path) -> io::Result<(&str, File)> {
    let name = source
        .file_name()
        .and_then(|s| s.to_str())
        .filter(|s| zip_name(s) == Some(*s))
        .ok_or_else(|| io::Error::other("Select a .zip file"))?;
    let meta = metadata(source)?;
    if !meta.is_file() || meta.len() > MAX_ZIP {
        return Err(io::Error::other("Select a regular ZIP file up to 1 GiB"));
    }
    Ok((name, open_file(source, false)?))
}

fn vacant(path: &Path) -> io::Result<()> {
    match path.symlink_metadata() {
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e),
        Ok(_) => Err(io::Error::other(format!(
            "Pack already installed: {}",
            path.display()
        ))),
    }
}

pub(super) fn install_target(dir: &Path, name: &str) -> io::Result<PathBuf> {
    let target = dir.join(name);
    vacant(&target)?;
    vacant(&dir.join(format!("{name}{DISABLED}")))?;
    Ok(target)
}

pub(super) fn copy_zip(source: &File, mut output: &File, kind: Kind) -> io::Result<()> {
    let size = zip_size(source)?;
    if io::copy(&mut source.take(size + 1), &mut output)? != size {
        return Err(io::Error::other("Pack changed while importing"));
    }
    inspect(output, kind)?;
    output.sync_all()
}

fn install(game: &Path, shaders: bool, source: &Path) -> io::Result<()> {
    let (name, source) = open_zip(source)?;
    let dir = directory(game, shaders, true)?;
    let target = install_target(&dir, name)?;
    let staged = NamedTempFile::new_in(dir)?;
    copy_zip(&source, staged.as_file(), Kind::global(shaders))?;
    staged.persist_noclobber(target)?;
    Ok(())
}

pub fn toggle(game: &Path, shaders: bool, name: &str) -> Result<(), String> {
    switch(game, shaders, name).map_err(|e| e.to_string())
}

pub(super) fn toggle_paths(
    dir: &Path,
    name: &str,
    kind: Kind,
) -> io::Result<(PathBuf, PathBuf, Metadata)> {
    let zip = zip_name(name).ok_or_else(|| io::Error::other("Invalid pack filename"))?;
    let source = dir.join(name);
    let meta = metadata(&source)?;
    if !meta.is_file() {
        return Err(io::Error::other("Folder packs are read-only"));
    }
    let target = if name == zip {
        dir.join(format!("{zip}{DISABLED}"))
    } else {
        inspect(&open_file(&source, false)?, kind)?;
        dir.join(zip)
    };
    vacant(&target)?;
    Ok((source, target, meta))
}

fn switch(game: &Path, shaders: bool, name: &str) -> io::Result<()> {
    let dir = directory(game, shaders, false)?;
    let (source, target, _) = toggle_paths(&dir, name, Kind::global(shaders))?;
    // Unlike rename, this cannot replace an intervening file or dangling link.
    fs::hard_link(&source, &target)?;
    if let Err(e) = fs::remove_file(source) {
        fs::remove_file(target)?;
        return Err(e);
    }
    Ok(())
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use std::io::Write;
    use zip::{ZipWriter, write::SimpleFileOptions};

    pub(crate) fn archive(path: &Path, entries: &[&str]) {
        let mut writer = ZipWriter::new(File::create(path).unwrap());
        for &name in entries {
            writer
                .start_file(name, SimpleFileOptions::default())
                .unwrap();
            if name == "pack.mcmeta" {
                writer
                    .write_all(br#"{"pack":{"pack_format":15,"description":"Sample"}}"#)
                    .unwrap();
            } else {
                writer.write_all(b"{}").unwrap();
            }
        }
        writer.finish().unwrap();
    }

    #[test]
    fn datapacks_need_a_manifest_and_a_namespaced_file_not_a_directory_or_link() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("data.zip");
        for link in [false, true] {
            let mut writer = ZipWriter::new(File::create(&path).unwrap());
            let options = SimpleFileOptions::default();
            writer.start_file("pack.mcmeta", options).unwrap();
            writer
                .write_all(br#"{"pack":{"pack_format":15,"description":"Sample"}}"#)
                .unwrap();
            writer
                .add_directory("data/example/function/", options)
                .unwrap();
            if link {
                writer
                    .add_symlink(
                        "data/example/function/load.mcfunction",
                        "../../escape",
                        options,
                    )
                    .unwrap();
            }
            writer.finish().unwrap();
            assert!(inspect(&File::open(&path).unwrap(), Kind::Data).is_err());
        }
    }

    #[test]
    fn corrupt_datapack_metadata_rejects_otherwise_valid_zip() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("pack.zip");
        for bytes in [
            b"".as_slice(),
            b"{",
            b"{}",
            br#"{"pack":{"description":"missing format"}}"#,
        ] {
            let mut zip = ZipWriter::new(File::create(&path).unwrap());
            zip.start_file("pack.mcmeta", SimpleFileOptions::default())
                .unwrap();
            zip.write_all(bytes).unwrap();
            zip.start_file(
                "data/demo/function/start.mcfunction",
                SimpleFileOptions::default(),
            )
            .unwrap();
            zip.finish().unwrap();
            assert!(inspect(&File::open(&path).unwrap(), Kind::Data).is_err());
        }
    }

    #[test]
    fn manages_each_kind_without_changing_game_selection() {
        let tmp = tempfile::tempdir().unwrap();
        let game = tmp.path().join("game");
        assert!(list(&game, false).unwrap().is_empty());
        assert!(!game.exists());
        fs::create_dir(&game).unwrap();
        fs::write(game.join("options.txt"), b"resourcePacks:[]").unwrap();
        let source = tmp.path().join("sky.zip");
        for (shaders, dir, marker) in [
            (false, "resourcepacks", "pack.mcmeta"),
            (true, "shaderpacks", "shaders/world0/sky.fsh"),
        ] {
            archive(&source, &[marker]);
            assert!(import(&game, !shaders, &source).is_err());
            import(&game, shaders, &source).unwrap();
            let installed = game.join(dir).join("sky.zip");
            let bytes = fs::read(&source).unwrap();
            toggle(&game, shaders, "sky.zip").unwrap();
            assert!(!installed.exists());
            assert_eq!(
                list(&game, shaders).unwrap(),
                [Pack {
                    name: "sky.zip.disabled".into(),
                    enabled: false,
                    valid: true,
                    bytes: bytes.len() as u64,
                    folder: false,
                }]
            );
            toggle(&game, shaders, "sky.zip.disabled").unwrap();
            assert_eq!(fs::read(installed).unwrap(), bytes);
            assert!(list(&game, shaders).unwrap()[0].enabled);
        }
        assert_eq!(
            fs::read(game.join("options.txt")).unwrap(),
            b"resourcePacks:[]"
        );
    }

    #[test]
    fn never_overwrites_either_state() {
        let tmp = tempfile::tempdir().unwrap();
        let game = tmp.path();
        let source = game.join("sky.zip");
        archive(&source, &["pack.mcmeta"]);
        import(game, false, &source).unwrap();
        let active = game.join("resourcepacks/sky.zip");
        let disabled = game.join("resourcepacks/sky.zip.disabled");
        let original = fs::read(&active).unwrap();
        archive(&source, &["pack.mcmeta", "pack.png"]);
        assert!(import(game, false, &source).is_err());
        toggle(game, false, "sky.zip").unwrap();
        assert!(import(game, false, &source).is_err());
        assert!(!active.exists());
        fs::write(&active, b"existing").unwrap();
        assert!(toggle(game, false, "sky.zip").is_err());
        assert!(toggle(game, false, "sky.zip.disabled").is_err());
        assert_eq!(fs::read(active).unwrap(), b"existing");
        assert_eq!(fs::read(disabled).unwrap(), original);
    }

    #[test]
    fn rejects_unsafe_members_even_after_the_marker_without_publishing() {
        let tmp = tempfile::tempdir().unwrap();
        let game = tmp.path();
        let source = game.join("bad.zip");
        for name in [
            "../escape",
            "/absolute",
            "C:/drive",
            "a\\..\\escape",
            "a//b",
            "a/./b",
            "a/../b",
            "a:stream",
            "aux.txt",
            &"x".repeat(256),
            &"a/".repeat(33),
            &"abcdefghij".repeat(104),
        ] {
            archive(&source, &["pack.mcmeta", name]);
            assert!(import(game, false, &source).is_err(), "{name}");
        }
        archive(&source, &["pack.mcmeta"]);
        let mut bytes = fs::read(&source).unwrap();
        bytes[30..33].copy_from_slice(b"../");
        fs::write(&source, bytes).unwrap();
        assert!(import(game, false, &source).is_err());
        archive(&source, &["wrapped/pack.mcmeta", "wrapped/shaders/sky.fsh"]);
        for shaders in [false, true] {
            assert!(import(game, shaders, &source).is_err());
            assert!(
                fs::read_dir(directory(game, shaders, false).unwrap())
                    .unwrap()
                    .next()
                    .is_none()
            );
        }
    }

    #[test]
    fn invalid_archives_can_only_be_disabled() {
        let tmp = tempfile::tempdir().unwrap();
        let game = tmp.path();
        let dir = directory(game, true, true).unwrap();
        fs::write(dir.join("broken.zip"), b"broken").unwrap();
        let packs = list(game, true).unwrap();
        assert!(packs[0].enabled && !packs[0].valid);
        toggle(game, true, "broken.zip").unwrap();
        assert!(toggle(game, true, "broken.zip.disabled").is_err());
        assert_eq!(
            fs::read(dir.join("broken.zip.disabled")).unwrap(),
            b"broken"
        );
    }

    #[test]
    fn folder_packs_are_read_only_and_toggles_cannot_escape() {
        let tmp = tempfile::tempdir().unwrap();
        let game = tmp.path();
        let outside = game.join("outside.zip");
        archive(&outside, &["pack.mcmeta"]);
        for shaders in [false, true] {
            let dir = directory(game, shaders, true).unwrap();
            let folder = dir.join("folder.zip");
            fs::create_dir(&folder).unwrap();
            if shaders {
                fs::create_dir(folder.join("shaders")).unwrap();
            } else {
                fs::write(folder.join("pack.mcmeta"), b"{}").unwrap();
            }
            fs::write(dir.join("notes.txt"), b"notes").unwrap();
            let rows = list(game, shaders).unwrap();
            assert_eq!(rows.len(), 1);
            assert!(rows[0].folder && rows[0].valid && rows[0].enabled);
            for name in [
                "folder.zip",
                "notes.txt",
                "../outside.zip",
                "..\\outside.zip",
                outside.to_str().unwrap(),
            ] {
                assert!(toggle(game, shaders, name).is_err());
            }
            assert!(folder.is_dir() && outside.is_file());
        }
    }

    #[cfg(unix)]
    #[test]
    fn refuses_links_in_pack_paths_and_dangling_destinations() {
        use std::os::unix::fs::symlink;
        let tmp = tempfile::tempdir().unwrap();
        let game = tmp.path();
        let source = game.join("sky.zip");
        archive(&source, &["pack.mcmeta"]);
        let dir = game.join("resourcepacks");
        symlink(game, &dir).unwrap();
        assert!(list(game, false).is_err());
        assert!(toggle(game, false, "sky.zip").is_err());
        fs::remove_file(&dir).unwrap();
        import(game, false, &source).unwrap();
        let link = dir.join("link.zip");
        symlink(&source, &link).unwrap();
        assert!(import(game, true, &link).is_err());
        assert!(toggle(game, false, "link.zip").is_err());
        let target = dir.join("sky.zip.disabled");
        symlink(game.join("missing"), &target).unwrap();
        assert!(toggle(game, false, "sky.zip").is_err());
        assert!(target.is_symlink());
        assert_eq!(
            fs::read(dir.join("sky.zip")).unwrap(),
            fs::read(source).unwrap()
        );
    }
}
