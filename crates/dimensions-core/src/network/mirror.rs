use super::settings_file;
use std::{
    fs,
    io::{self, ErrorKind, Write},
    path::Path,
};
use tempfile::NamedTempFile;

const SOURCE: &str = "download-source";
const MIRROR: &[u8] = b"bmclapi";
const OFFICIAL: &[u8] = b"mojang";

pub fn mirror(root: &Path) -> Result<bool, String> {
    let _guard = CHOICE
        .lock()
        .map_err(|_| "Download source is unavailable")?;
    read_choice(root)
}

static CHOICE: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn read_choice(root: &Path) -> Result<bool, String> {
    let choice = root.join(SOURCE);
    if let Some(meta) = settings_file(&choice)? {
        if meta.len() <= 16 {
            match fs::read(choice).map_err(|e| e.to_string())?.as_slice() {
                MIRROR => return Ok(true),
                OFFICIAL => return Ok(false),
                _ => (),
            }
        }
        return Err("Invalid game download source".into());
    }
    // Older versions only wrote a marker for opt-in. An unmarked library
    // belongs to an official-source user; an empty data root is a fresh install.
    if settings_file(&root.join("bmclapi"))?.is_some() {
        return Ok(true);
    }
    match fs::read_dir(root) {
        Ok(mut entries) => {
            if entries
                .next()
                .transpose()
                .map_err(|e| e.to_string())?
                .is_some()
            {
                return Ok(false);
            }
        }
        Err(e) if e.kind() == ErrorKind::NotFound => (),
        Err(e) => return Err(e.to_string()),
    }
    match persist(root, true, true) {
        Ok(()) => Ok(true),
        Err(e) if e.kind() == ErrorKind::AlreadyExists => read_choice(root),
        Err(e) => Err(e.to_string()),
    }
}

pub fn set_mirror(root: &Path, enabled: bool) -> Result<(), String> {
    let _guard = CHOICE
        .lock()
        .map_err(|_| "Download source is unavailable")?;
    settings_file(&root.join(SOURCE))?;
    persist(root, enabled, false).map_err(|e| e.to_string())
}

fn persist(root: &Path, enabled: bool, initialize: bool) -> io::Result<()> {
    fs::create_dir_all(root)?;
    let mut staged = NamedTempFile::new_in(root)?;
    staged.write_all(if enabled { MIRROR } else { OFFICIAL })?;
    staged.as_file().sync_all()?;
    let path = root.join(SOURCE);
    if initialize {
        staged.persist_noclobber(path)
    } else {
        staged.persist(path)
    }
    .map(|_| ())
    .map_err(|e| e.error)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_empty_or_absent_libraries_default_to_the_mirror() {
        let tmp = tempfile::tempdir().unwrap();
        for (name, file, enabled) in [
            ("Fresh", None, true),
            ("Empty", None, true),
            ("Legacy", Some("accounts.json"), false),
            ("OptIn", Some("bmclapi"), true),
        ] {
            let root = tmp.path().join(name);
            if name != "Fresh" {
                fs::create_dir(&root).unwrap();
            }
            if let Some(marker) = file {
                fs::write(root.join(marker), b"").unwrap();
            }
            assert_eq!(mirror(&root).unwrap(), enabled);
            fs::create_dir(root.join("instances")).unwrap();
            assert_eq!(mirror(&root).unwrap(), enabled);
            for on in [false, true, false] {
                set_mirror(&root, on).unwrap();
                assert_eq!(mirror(&root).unwrap(), on);
            }
        }
    }

    #[test]
    fn initial_readers_agree_before_the_first_download() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("Dimensions");
        std::thread::scope(|scope| {
            for _ in 0..8 {
                scope.spawn(|| assert!(mirror(&root).unwrap()));
            }
        });
    }

    #[test]
    fn preview_and_release_have_independent_explicit_choices() {
        let tmp = tempfile::tempdir().unwrap();
        let regular = tmp.path().join("Dimensions");
        let preview = tmp.path().join("Dimensions Preview");
        set_mirror(&regular, false).unwrap();
        assert!(mirror(&preview).unwrap());
        assert!(!mirror(&regular).unwrap());
        set_mirror(&preview, false).unwrap();
        set_mirror(&regular, true).unwrap();
        assert!(!mirror(&preview).unwrap());
        assert!(mirror(&regular).unwrap());
    }
}
