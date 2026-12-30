use dimensions_core::{accounts, runtime::Launch};
use std::{
    ffi::{CStr, c_char},
    io::{self, Write},
    os::{fd::IntoRawFd, unix::ffi::OsStrExt},
    path::Path,
};

fn create(root: &Path) -> Result<io::PipeReader, String> {
    // Never open an existing account index, even if this entry is invoked twice.
    std::fs::create_dir(root).map_err(|e| e.to_string())?;
    let created = accounts::create_local(root, "T1Local".into())?;
    let [player] = created.profiles.as_slice() else {
        return Err("Expected a new offline account".into());
    };
    let Launch::Local(id) = Launch::account(&player.id) else {
        return Err("Expected a local account".into());
    };
    let uuid = id.strip_prefix("local:").ok_or("Invalid local account")?;
    let (reader, mut writer) = io::pipe().map_err(|e| e.to_string())?;
    // Same local-only marker as runtime::run, never an online session grant.
    write!(writer, "{}\n{uuid}\n0", player.name).map_err(|e| e.to_string())?;
    Ok(reader)
}

/// # Safety
/// `directory` must point to the new account directory's NUL-terminated path.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn t1_local_account(directory: *const c_char) -> i32 {
    let path = unsafe { CStr::from_ptr(directory) };
    create(Path::new(std::ffi::OsStr::from_bytes(path.to_bytes())))
        .map(IntoRawFd::into_raw_fd)
        .unwrap_or(-1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;

    #[test]
    fn only_a_fresh_account_is_allowed() {
        let root = std::env::temp_dir().join(format!("dimensions-t1-local-{}", std::process::id()));
        let mut input = String::new();
        create(&root).unwrap().read_to_string(&mut input).unwrap();
        let saved = accounts::list(&root).unwrap();
        let user = &saved.profiles[0];
        assert_eq!(saved.selected.as_ref(), Some(&user.id));
        assert_eq!(input, format!("T1Local\n{}\n0", &user.id[6..]));
        assert!(create(&root).is_err());
        assert_eq!(accounts::list(&root).unwrap().profiles.len(), 1);
        std::fs::remove_dir_all(root).unwrap();
    }
}
