use crate::{preferences::checked_metadata, worlds::open_file};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{self, Cursor, ErrorKind, Read, Write},
    path::Path,
};
use tempfile::NamedTempFile;

const MAX_BYTES: u64 = 1024 * 1024;
const INVALID: &str = "Choose a static PNG up to 256×256 pixels and 1 MiB";
const DIR: &str = "instance-icons";

fn validate(png: &[u8]) -> Result<(), &'static str> {
    if png.len() as u64 > MAX_BYTES {
        return Err(INVALID);
    }
    let mut input = Cursor::new(png);
    let mut decoder = png::Decoder::new_with_limits(
        &mut input,
        png::Limits {
            bytes: 2 * 1024 * 1024,
        },
    );
    decoder.set_ignore_text_chunk(true);
    decoder.set_ignore_iccp_chunk(true);
    decoder.ignore_checksums(false);
    let mut reader = decoder.read_info().map_err(|_| INVALID)?;
    let info = reader.info();
    if info.width.max(info.height) > 256 || info.animation_control.is_some() {
        return Err(INVALID);
    }
    let mut pixels = vec![0; reader.output_buffer_size().ok_or(INVALID)?];
    reader.next_frame(&mut pixels).map_err(|_| INVALID)?;
    reader.finish().map_err(|_| INVALID)?;
    if input.position() != png.len() as u64 {
        return Err(INVALID);
    }
    Ok(())
}

fn digest(icon: &str) -> Result<&str, &'static str> {
    icon.strip_prefix("custom:")
        .filter(|s| {
            s.len() == 64
                && s.bytes()
                    .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
        })
        .ok_or("Invalid custom instance icon")
}

fn read(path: &Path) -> io::Result<Vec<u8>> {
    let meta = checked_metadata(path)?;
    if !meta.is_file() || meta.len() > MAX_BYTES {
        return Err(io::Error::other(INVALID));
    }
    let mut bytes = Vec::with_capacity(meta.len() as usize);
    open_file(path, false)?
        .take(MAX_BYTES + 1)
        .read_to_end(&mut bytes)?;
    Ok(bytes)
}

pub fn instance_icon_bytes(root: &Path, icon: &str) -> Result<Vec<u8>, String> {
    let id = digest(icon)?;
    let bytes = read(&root.join(DIR).join(format!("{id}.png"))).map_err(|e| e.to_string())?;
    if format!("{:x}", Sha256::digest(&bytes)) != id {
        return Err("Instance icon content changed".into());
    }
    validate(&bytes)?;
    Ok(bytes)
}

pub fn store_instance_icon(root: &Path, png: &[u8]) -> Result<String, String> {
    validate(png)?;
    let hash = format!("{:x}", Sha256::digest(png));
    let dir = root.join(DIR);
    let path = dir.join(format!("{hash}.png"));
    let write = || -> io::Result<()> {
        let existing = || match read(&path) {
            Ok(bytes) if bytes == png => Ok(()),
            Ok(_) => Err(io::Error::other("Instance icon content changed")),
            Err(e) => Err(e),
        };
        match existing() {
            Err(e) if e.kind() == ErrorKind::NotFound => (),
            result => return result,
        }
        fs::create_dir_all(&dir)?;
        if !checked_metadata(&dir)?.is_dir() {
            return Err(io::Error::other("Invalid instance icon directory"));
        }
        let mut stage = NamedTempFile::new_in(&dir)?;
        stage.write_all(png)?;
        stage.as_file().sync_all()?;
        match stage.persist_noclobber(&path) {
            Ok(_) => Ok(()),
            Err(e) if e.error.kind() == ErrorKind::AlreadyExists => existing(),
            Err(e) => Err(e.error),
        }
    };
    write().map_err(|e| e.to_string())?;
    Ok(format!("custom:{hash}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{library, migration};

    fn image(width: u32, height: u32) -> Vec<u8> {
        let mut bytes = Vec::new();
        let mut encoder = png::Encoder::new(&mut bytes, width, height);
        encoder.set_color(png::ColorType::Rgba);
        let mut writer = encoder.write_header().unwrap();
        writer
            .write_image_data(&vec![128; (4 * width * height) as usize])
            .unwrap();
        writer.finish().unwrap();
        bytes
    }

    #[test]
    fn owned_by_data_root_and_deduplicated_even_when_stored_concurrently() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("regular");
        let preview = tmp.path().join("preview");
        let png = image(256, 128);
        let key = format!("custom:{:x}", Sha256::digest(&png));
        std::thread::scope(|scope| {
            for _ in 0..6 {
                scope.spawn(|| assert_eq!(store_instance_icon(&root, &png).unwrap(), key));
            }
        });
        assert_eq!(fs::read_dir(root.join(DIR)).unwrap().count(), 1);
        assert_eq!(instance_icon_bytes(&root, &key).unwrap(), png);
        assert!(instance_icon_bytes(&preview, &key).is_err());
        assert!(!preview.exists());
        let instances = root.join("instances");
        let source = library::create_with_layout(
            &instances,
            "Original".into(),
            "26.3".into(),
            library::Loader::Vanilla,
            2048,
            Some(key.clone()),
            Some("  My Group  ".into()),
        )
        .unwrap();
        assert_eq!(source.group, "My Group");
        let copy = migration::duplicate(&root, &source.id, "Full".into()).unwrap();
        library::batch_archive(&instances, std::slice::from_ref(&source.id), true).unwrap();
        let settings = library::duplicate(&instances, &source.id, "Settings".into()).unwrap();
        for row in [
            copy,
            settings,
            library::lookup(&instances, &source.id).unwrap(),
        ] {
            assert_eq!(row.icon.as_ref(), Some(&key));
        }
        let file = root
            .join(DIR)
            .join(format!("{}.png", digest(&key).unwrap()));
        fs::write(file, image(1, 1)).unwrap();
        assert!(instance_icon_bytes(&root, &key).is_err());
        assert!(store_instance_icon(&root, &png).is_err());
    }

    #[test]
    fn invalid_images_and_references_are_rejected_before_publication() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let mut trailing = image(32, 32);
        trailing.push(1);
        let mut truncated = image(16, 16);
        truncated.truncate(truncated.len() - 4);
        for bytes in [
            image(257, 1),
            image(1, 257),
            vec![0; MAX_BYTES as usize + 1],
            b"not png".to_vec(),
            trailing,
            truncated,
        ] {
            assert!(store_instance_icon(root, &bytes).is_err());
        }
        for key in [
            "custom:../file",
            "custom:",
            &format!("custom:{}", "a".repeat(64)),
        ] {
            assert!(instance_icon_bytes(root, key).is_err());
            assert!(
                library::create_with_layout(
                    &root.join("instances"),
                    "Demo".into(),
                    "26.3".into(),
                    library::Loader::Vanilla,
                    2048,
                    Some(key.into()),
                    None
                )
                .is_err()
            );
        }
        assert_eq!(fs::read_dir(root).unwrap().count(), 0);
    }
}
