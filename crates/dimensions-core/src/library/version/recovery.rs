use super::{Profile, metadata, optional};
use crate::library::check_root;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::HashSet,
    fs::{self, File, Metadata},
    io::{self, Read, Seek},
    path::Path,
};
use tempfile::{NamedTempFile, TempDir};
use uuid::Uuid;
use zip::{CompressionMethod, ZipArchive, ZipWriter, write::SimpleFileOptions};

const SCHEMA: u32 = 1;
const MANIFEST: &str = "dimensions-backup.json";
const LEGACY_PROFILE: &str = "profile.json";
const MAX_BYTES: u64 = 32 * 1024 * 1024 * 1024;
const CONTENT: [&str; 9] = [
    "mods",
    "config",
    "defaultconfigs",
    "scripts",
    "kubejs",
    "options.txt",
    "optionsof.txt",
    "optionsshaders.txt",
    "servers.dat",
];

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    schema: u32,
    source_id: String,
    profile: Profile,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecoveryPreview {
    pub source_id: String,
    pub backup_id: String,
    pub version: String,
    pub loader: crate::library::Loader,
    pub file_count: u64,
    pub total_bytes: u64,
    pub confirmation: String,
}

// The next game launch may migrate configuration. Keep a portable copy with the
// exact mod filenames (including disabled mods); undo must never overwrite later edits.
pub(super) struct Backup(NamedTempFile);

impl Backup {
    pub(super) fn publish(self) -> io::Result<()> {
        let directory = self.0.path().parent().expect("temporary file has a parent");
        check_root(directory)?;
        let path = directory.join(format!("version-{}.zip", Uuid::now_v7()));
        self.0.persist_noclobber(path).map_err(|e| e.error)?;
        Ok(())
    }
}

pub(super) fn stage(game: &Path, source_id: &str, profile: &Profile) -> io::Result<Option<Backup>> {
    let mut zip = None;
    for name in CONTENT {
        if let Some(meta) = optional(&game.join(name))? {
            let expected = if name.contains('.') {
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
    zip.start_file(MANIFEST, SimpleFileOptions::default())?;
    serde_json::to_writer(
        &mut zip,
        &Manifest {
            schema: SCHEMA,
            source_id: source_id.into(),
            profile: Profile {
                version: profile.version.clone(),
                loader: profile.loader.clone(),
            },
        },
    )?;
    // Keep the original entry for readers of backups created before recovery was exposed.
    zip.start_file(LEGACY_PROFILE, SimpleFileOptions::default())?;
    serde_json::to_writer(&mut zip, profile)?;
    let file = zip.finish()?;
    file.as_file().sync_all()?;
    Ok(Some(Backup(file)))
}

pub(super) fn previews(game: &Path, source_id: &str) -> Result<Vec<RecoveryPreview>, String> {
    let directory = game.join(".dimensions-backups");
    match optional(&directory).map_err(|e| e.to_string())? {
        None => return Ok(Vec::new()),
        Some(meta) if meta.is_dir() => check_root(&directory).map_err(|e| e.to_string())?,
        Some(_) => return Err("Invalid version backup directory".into()),
    }
    let mut rows = Vec::new();
    for entry in fs::read_dir(&directory).map_err(|e| e.to_string())? {
        let entry = entry.map_err(|e| e.to_string())?;
        let name = entry.file_name();
        // Mod replacement receipts share this store.
        let Some(name) = name.to_str().filter(|name| valid_backup_id(name)) else {
            continue;
        };
        let (preview, _) = inspect(&entry.path(), name, source_id, false)?;
        rows.push(preview);
    }
    rows.sort_unstable_by(|a, b| b.backup_id.cmp(&a.backup_id));
    Ok(rows)
}

pub(super) fn restore(
    root: &Path,
    preview: &RecoveryPreview,
    name: String,
    confirmation: &str,
) -> Result<crate::library::Instance, String> {
    if confirmation != preview.confirmation
        || !super::valid_id(&preview.source_id)
        || !valid_backup_id(&preview.backup_id)
    {
        return Err("Confirm the reviewed version backup before restoring it".into());
    }
    let game = super::game_path(root, &preview.source_id)?;
    let _source = crate::runtime::instance_lock(root, &preview.source_id)?;
    let directory = game.join(".dimensions-backups");
    check_root(&directory).map_err(|e| e.to_string())?;
    let source = crate::runtime::instance(root, &preview.source_id)?;
    if source.archived || crate::migration::legacy_player(root, &source)? {
        return Err(super::INACTIVE.into());
    }
    let path = directory.join(&preview.backup_id);
    let (current, archive) = inspect(&path, &preview.backup_id, &preview.source_id, true)?;
    if &current != preview {
        return Err("The version backup changed. Review it again.".into());
    }
    let creation = crate::library::Creation::new(name, None, None)?;
    crate::prepare_instance(&root.join("runtime"), &preview.version, &preview.loader)?;
    let games = crate::runtime::games_root(root)?;
    let instances = root.join("instances");
    check_root(&instances).map_err(|e| e.to_string())?;
    check_root(&games).map_err(|e| e.to_string())?;
    let records = tempfile::tempdir_in(&instances).map_err(|e| e.to_string())?;
    let created = creation.create(
        records.path(),
        preview.version.clone(),
        preview.loader.clone(),
        source.memory_mb,
    )?;
    // Reserve the final UUID exclusively. The library cannot expose it before extraction succeeds.
    let game = tempfile::Builder::new()
        .prefix(&created.id)
        .rand_bytes(0)
        .tempdir_in(&games)
        .map_err(|e| e.to_string())?;
    extract(archive, &game).map_err(|e| format!("Cannot restore version backup: {e}"))?;
    if crate::runtime::games_root(root)? != games {
        return Err("Game directory changed during recovery".into());
    }
    crate::migration::publish_record(records.path(), &instances, &created)?;
    let _ = game.keep();
    Ok(created)
}

fn valid_backup_id(name: &str) -> bool {
    name.strip_prefix("version-")
        .and_then(|name| name.strip_suffix(".zip"))
        .is_some_and(|id| Uuid::try_parse(id).is_ok())
}

fn inspect(
    path: &Path,
    backup_id: &str,
    source_id: &str,
    snapshot: bool,
) -> Result<(RecoveryPreview, ZipArchive<File>), String> {
    let meta = metadata(path).map_err(|e| e.to_string())?;
    if meta.len() > MAX_BYTES {
        return Err("Version backup is too large".into());
    }
    let mut file = open(path, &meta).map_err(|e| e.to_string())?;
    if snapshot {
        let mut copy = tempfile::tempfile().map_err(|e| e.to_string())?;
        if io::copy(&mut file.take(meta.len() + 1), &mut copy).map_err(|e| e.to_string())?
            != meta.len()
        {
            return Err("Version backup changed".into());
        }
        copy.rewind().map_err(|e| e.to_string())?;
        file = copy;
    }
    let mut hash = Sha256::new();
    hash.update(source_id.as_bytes());
    hash.update(backup_id.as_bytes());
    if io::copy(&mut (&mut file).take(meta.len() + 1), &mut hash).map_err(|e| e.to_string())?
        != meta.len()
    {
        return Err("Version backup changed".into());
    }
    let confirmation = format!("{:x}", hash.finalize());
    file.rewind().map_err(|e| e.to_string())?;
    let mut archive = ZipArchive::new(file).map_err(|e| format!("Invalid version backup: {e}"))?;
    if archive.len() > 100_000 {
        return Err("Too many files in version backup".into());
    }
    let mut manifest = None;
    let mut legacy = None;
    let mut names = HashSet::new();
    let mut file_count = 0_u64;
    let mut total_bytes = 0_u64;
    for index in 0..archive.len() {
        let mut entry = archive.by_index(index).map_err(|e| e.to_string())?;
        let name = valid_entry(entry.name())?.to_owned();
        if !names.insert(name.clone()) {
            return Err("Duplicate file in version backup".into());
        }
        if entry
            .unix_mode()
            .is_some_and(|mode| !matches!(mode & 0o170000, 0 | 0o100000))
            || entry.is_dir()
        {
            return Err("Invalid version backup file type".into());
        }
        let size = entry.size();
        if name == MANIFEST || name == LEGACY_PROFILE {
            if size > 65536 {
                return Err("Invalid version backup manifest".into());
            }
            let mut reader = entry.take(65537);
            if name == MANIFEST {
                manifest = Some(
                    serde_json::from_reader::<_, Manifest>(&mut reader)
                        .map_err(|e| e.to_string())?,
                );
            } else {
                legacy = Some(
                    serde_json::from_reader::<_, Profile>(&mut reader)
                        .map_err(|e| e.to_string())?,
                );
            }
        } else {
            total_bytes = total_bytes
                .checked_add(size)
                .filter(|n| *n <= MAX_BYTES)
                .ok_or("Version backup is too large")?;
            if io::copy(&mut entry.by_ref().take(size + 1), &mut io::sink())
                .map_err(|e| e.to_string())?
                != size
            {
                return Err("Invalid version backup entry size".into());
            }
            file_count += 1;
        }
    }
    let profile = match (manifest, legacy) {
        (Some(m), Some(profile))
            if m.schema == SCHEMA && m.source_id == source_id && profile == m.profile =>
        {
            profile
        }
        (None, Some(profile)) => profile,
        _ => return Err("Version backup manifest does not match this instance".into()),
    };
    if !unchanged(&meta, &metadata(path).map_err(|e| e.to_string())?).map_err(|e| e.to_string())? {
        return Err("Version backup changed".into());
    }
    Ok((
        RecoveryPreview {
            source_id: source_id.to_owned(),
            backup_id: backup_id.into(),
            version: profile.version,
            loader: profile.loader,
            file_count,
            total_bytes,
            confirmation,
        },
        archive,
    ))
}

fn valid_entry(name: &str) -> Result<&str, String> {
    if name
        .split('/')
        .any(|s| !crate::worlds::valid_folder(s) || crate::migration::world_marker(s.as_ref()))
    {
        return Err("Invalid path in version backup".into());
    }
    if name == MANIFEST
        || name == LEGACY_PROFILE
        || CONTENT.iter().any(|root| {
            if root.contains('.') {
                name == *root
            } else {
                name.strip_prefix(root)
                    .is_some_and(|suffix| suffix.starts_with('/'))
            }
        })
    {
        Ok(name)
    } else {
        Err("Unexpected file in version backup".into())
    }
}

fn extract(mut archive: ZipArchive<File>, destination: &TempDir) -> io::Result<()> {
    for index in 0..archive.len() {
        let mut entry = archive.by_index(index)?;
        let name = valid_entry(entry.name()).map_err(io::Error::other)?;
        if name == MANIFEST || name == LEGACY_PROFILE {
            continue;
        }
        let target = destination.path().join(name);
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)?;
        }
        let mut output = File::options().write(true).create_new(true).open(target)?;
        io::copy(&mut entry, &mut output)?;
        output.sync_all()?;
    }
    Ok(())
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
            if crate::migration::world_marker(&leaf) {
                return Err(io::Error::other(super::COPY));
            }
            let leaf = leaf
                .to_str()
                .filter(|s| !s.contains(['\\', ':']) && !s.chars().any(char::is_control))
                .ok_or_else(|| io::Error::other("Invalid backup filename"))?;
            add(
                game,
                &format!("{name}/{leaf}"),
                metadata(&entry.path())?,
                depth + 1,
                zip,
            )?;
        }
    } else {
        let mut file = open(&path, &meta)?;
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
        let options = SimpleFileOptions::default()
            .compression_method(CompressionMethod::Stored)
            .large_file(meta.len() >= u32::MAX as u64);
        writer.start_file(name, options)?;
        if io::copy(
            &mut file.by_ref().take(meta.len().saturating_add(1)),
            writer,
        )? != meta.len()
        {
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
