use super::{Profile, metadata, optional};
use crate::library::check_root;
use std::{
    fs::{self, File, Metadata},
    io::{self, Read},
    path::Path,
};
use tempfile::NamedTempFile;
use uuid::Uuid;
use zip::{CompressionMethod, ZipWriter, write::SimpleFileOptions};

// The next game launch may migrate configuration. Keep a portable copy with the
// exact mod filenames (including disabled mods); undo must never overwrite later edits.
pub(super) struct Backup(NamedTempFile);

impl Backup {
    pub(super) fn publish(self) -> io::Result<()> {
        let directory = self.0.path().parent().unwrap();
        check_root(directory)?;
        let path = directory.join(format!("version-{}.zip", Uuid::now_v7()));
        self.0.persist_noclobber(path).map_err(|e| e.error)?;
        Ok(())
    }
}

pub(super) fn stage(game: &Path, profile: &Profile) -> io::Result<Option<Backup>> {
    let mut zip = None;
    for name in [
        "mods",
        "config",
        "defaultconfigs",
        "scripts",
        "kubejs",
        "options.txt",
        "optionsof.txt",
        "optionsshaders.txt",
    ] {
        if let Some(meta) = optional(&game.join(name))? {
            let expected = if name.ends_with(".txt") {
                meta.is_file()
            } else {
                meta.is_dir()
            };
            if !expected {
                return Err(io::Error::other(format!("Unexpected file type: {name}")));
            }
            add(game, name, meta, 0, &mut zip)?;
        }
    }
    let Some(mut zip) = zip else { return Ok(None) };
    zip.start_file("profile.json", SimpleFileOptions::default())?;
    serde_json::to_writer(&mut zip, profile)?;
    let file = zip.finish()?;
    file.as_file().sync_all()?;
    Ok(Some(Backup(file)))
}

fn add(
    game: &Path,
    name: &str,
    meta: Metadata,
    depth: usize,
    zip: &mut Option<ZipWriter<NamedTempFile>>,
) -> io::Result<()> {
    let path = game.join(name);
    if meta.is_dir() {
        if depth >= 64 {
            return Err(io::Error::other(
                "Instance directory nesting exceeds 64 levels",
            ));
        }
        for entry in fs::read_dir(&path)? {
            let entry = entry?;
            let leaf = entry.file_name();
            let leaf = leaf
                .to_str()
                .filter(|s| !s.contains(['\\', ':']) && !s.chars().any(char::is_control))
                .ok_or_else(|| io::Error::other("Invalid backup filename"))?;
            if leaf.eq_ignore_ascii_case("level.dat") || leaf.eq_ignore_ascii_case("level.dat_old")
            {
                return Err(io::Error::other(super::COPY));
            }
            add(
                game,
                &format!("{name}/{leaf}"),
                metadata(&entry.path())?,
                depth + 1,
                zip,
            )?;
        }
    } else {
        let file = open(&path, &meta)?;
        let writer = match zip {
            Some(writer) => writer,
            None => {
                let backups = game.join(".dimensions-backups");
                if optional(&backups)?.is_none() {
                    fs::create_dir(&backups)?;
                }
                check_root(&backups)?;
                zip.insert(ZipWriter::new(NamedTempFile::new_in(backups)?))
            }
        };
        // JARs are already compressed. ZIP records the length and CRC for each file.
        let options = SimpleFileOptions::default()
            .compression_method(CompressionMethod::Stored)
            .large_file(meta.len() >= u32::MAX as u64);
        writer.start_file(name, options)?;
        if io::copy(&mut file.take(meta.len().saturating_add(1)), writer)? != meta.len() {
            return Err(io::Error::other("File changed during version backup"));
        }
    }
    if !unchanged(&meta, &metadata(&path)?)? {
        return Err(io::Error::other("Files changed during version backup"));
    }
    Ok(())
}

fn unchanged(before: &Metadata, after: &Metadata) -> io::Result<bool> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if before.dev() != after.dev()
            || before.ino() != after.ino()
            || before.ctime() != after.ctime()
            || before.ctime_nsec() != after.ctime_nsec()
        {
            return Ok(false);
        }
    }
    Ok(before.file_type() == after.file_type()
        && before.len() == after.len()
        && before.modified()? == after.modified()?)
}

fn open(path: &Path, meta: &Metadata) -> io::Result<File> {
    if !meta.is_file() {
        return Err(io::Error::other("Unexpected special file in instance"));
    }
    let mut options = File::options();
    #[cfg(unix)]
    {
        use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
        if meta.nlink() != 1 {
            return Err(io::Error::other("Unexpected hard link in instance"));
        }
        options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    #[cfg(windows)]
    std::os::windows::fs::OpenOptionsExt::custom_flags(
        &mut options,
        windows_sys::Win32::Storage::FileSystem::FILE_FLAG_OPEN_REPARSE_POINT,
    );
    let file = options.read(true).open(path)?;
    if !unchanged(meta, &file.metadata()?)? {
        return Err(io::Error::other("File changed during version backup"));
    }
    #[cfg(windows)]
    {
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::Storage::FileSystem::{
            BY_HANDLE_FILE_INFORMATION, FILE_ATTRIBUTE_REPARSE_POINT, GetFileInformationByHandle,
        };
        let mut info = BY_HANDLE_FILE_INFORMATION::default();
        // SAFETY: The handle and output buffer live through this synchronous query.
        if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) } == 0 {
            return Err(io::Error::last_os_error());
        }
        if info.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT != 0 || info.nNumberOfLinks != 1 {
            return Err(io::Error::other("Unexpected link in instance"));
        }
    }
    Ok(file)
}
