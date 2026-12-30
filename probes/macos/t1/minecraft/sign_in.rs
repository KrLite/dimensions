use std::{
    ffi::{CString, c_char},
    io::{self, Write},
    os::fd::IntoRawFd,
    sync::atomic::AtomicBool,
};

// The isolated build links the launcher's actual browser, PKCE and ownership checks.
pub mod microsoft;

fn handoff(identity: microsoft::Identity) -> io::Result<io::PipeReader> {
    if identity.name.is_empty()
        || identity.name.len() > 16
        || !identity
            .name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_')
        || identity.token.is_empty()
        || identity.token.len() > 16 * 1024
    {
        return Err(std::io::ErrorKind::InvalidData.into());
    }
    let (reader, mut writer) = io::pipe()?;
    // The maximum grant is larger than a Darwin pipe buffer. The reader is
    // inherited by Java only after this function returns to the launch thread.
    std::thread::Builder::new().spawn(move || -> io::Result<()> {
        writeln!(
            writer,
            "{}\n{}\n{}",
            identity.name,
            identity.id,
            microsoft::CLIENT_ID
        )?;
        writer.write_all(identity.token.as_bytes())
    })?;
    Ok(reader)
}

#[unsafe(no_mangle)]
pub extern "C" fn t1_sign_in(failed: extern "C" fn(*const c_char)) -> i32 {
    let login = microsoft::login(&AtomicBool::new(false))
        .and_then(|grant| microsoft::verify(&grant.access))
        .and_then(|identity| {
            handoff(identity).map_err(|_| "Could not prepare the game session.".into())
        });
    match login {
        Ok(reader) => reader.into_raw_fd(),
        Err(message) => {
            if let Ok(message) = CString::new(message) {
                failed(message.as_ptr());
            }
            -1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;

    #[test]
    fn game_receives_only_its_profile_and_bounded_game_grant_then_eof() {
        let profile = |name: &str, size: usize| microsoft::Identity {
            name: name.into(),
            id: "0123456789abcdef0123456789abcdef".into(),
            token: "x".repeat(size),
        };
        let mut bytes = String::new();
        handoff(profile("Player", 16384))
            .unwrap()
            .read_to_string(&mut bytes)
            .unwrap();
        assert_eq!(bytes.lines().count(), 4);
        assert_eq!(bytes.lines().next(), Some("Player"));
        assert_eq!(bytes.lines().last().unwrap().len(), 16384);
        assert!(handoff(profile("invalid\nname", 5)).is_err());
        assert!(handoff(profile("Player", 16385)).is_err());
        assert!(handoff(profile("Player", 0)).is_err());
    }
}
