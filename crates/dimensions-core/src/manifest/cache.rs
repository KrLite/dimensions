use std::{
    fs::{self, File},
    io::{self, ErrorKind, Read, Write},
    path::{Path, PathBuf, is_separator},
};
use tempfile::NamedTempFile;

fn metadata(path: &Path) -> io::Result<fs::Metadata> {
    let meta = path.symlink_metadata()?;
    #[cfg(windows)]
    let linked = std::os::windows::fs::MetadataExt::file_attributes(&meta) & 0x400 != 0;
    #[cfg(not(windows))]
    let linked = meta.is_symlink();
    #[cfg(unix)]
    let linked = linked || (meta.is_file() && std::os::unix::fs::MetadataExt::nlink(&meta) != 1);
    if linked {
        return Err(io::Error::other(format!(
            "Unexpected link: {}",
            path.display()
        )));
    }
    Ok(meta)
}

pub(crate) fn directory(path: &Path, create: bool) -> io::Result<&Path> {
    let meta = match metadata(path) {
        Err(e) if create && e.kind() == ErrorKind::NotFound => {
            fs::create_dir_all(path)?;
            metadata(path)?
        }
        result => result?,
    };
    if !meta.is_dir() {
        return Err(io::Error::other("Not a resource directory"));
    }
    Ok(path)
}

pub(crate) fn checked_path(base: &Path, relative: &Path, create: bool) -> io::Result<PathBuf> {
    let shared = relative.starts_with("libraries")
        || relative.starts_with("versions")
        || relative.starts_with("assets/indexes")
        || relative.starts_with("assets/objects");
    if !shared
        || !relative.to_str().is_some_and(|name| {
            name.split(is_separator).all(|part| {
                !part.is_empty()
                    && !part.ends_with('.')
                    && part
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b".-_+".contains(&b))
            })
        })
    {
        return Err(io::Error::other("Invalid resource path"));
    }
    let mut path = PathBuf::with_capacity(base.as_os_str().len() + 1 + relative.as_os_str().len());
    path.push(base.components().as_path());
    for part in relative {
        directory(&path, create)?;
        path.push(part);
    }
    Ok(path)
}

pub(crate) fn open(base: &Path, relative: &Path, size: Option<u64>) -> io::Result<Option<File>> {
    let lookup = || {
        let path = checked_path(base, relative, false)?;
        let meta = metadata(&path)?;
        if !meta.is_file() {
            return Err(io::Error::other("Not a regular resource file"));
        }
        if size.is_some_and(|size| size != meta.len()) {
            return Ok(None);
        }
        File::open(path).map(Some)
    };
    match lookup() {
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        result => result,
    }
}

pub(crate) fn read(base: &Path, path: &Path, limit: u64) -> io::Result<Option<Vec<u8>>> {
    let Some(file) = open(base, path, None)? else {
        return Ok(None);
    };
    let mut bytes = Vec::new();
    if file.take(limit + 1).read_to_end(&mut bytes)? as u64 > limit {
        return Err(io::Error::new(
            ErrorKind::InvalidData,
            "Minecraft metadata too large",
        ));
    }
    Ok(Some(bytes))
}

pub(crate) fn write(base: &Path, path: &Path, bytes: &[u8]) -> io::Result<()> {
    let target = checked_path(base, path, true)?;
    let mut temp = NamedTempFile::new_in(target.parent().unwrap())?;
    temp.write_all(bytes)?;
    temp.persist(target).map_err(|e| e.error)?;
    Ok(())
}
