use crate::microsoft::{self, Identity};
use serde::{Deserialize, Serialize};
use std::{
    fs, io,
    path::Path,
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
    },
};

// Never serialize an OAuth grant or a Minecraft access token into the profile index.
#[derive(Serialize, Deserialize, Clone)]
pub struct Profile {
    pub id: String,
    pub name: String,
}

#[derive(Default, Serialize, Deserialize)]
pub struct Accounts {
    pub profiles: Vec<Profile>,
    pub selected: Option<String>,
}

static OPERATION: Mutex<()> = Mutex::new(());
static CANCEL: AtomicBool = AtomicBool::new(false);

fn exclusive<T>(f: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
    let _guard = OPERATION
        .try_lock()
        .map_err(|_| "An account operation is in progress")?;
    f()
}

fn entry(root: &Path, id: &str) -> Result<keyring::Entry, String> {
    let service = if root.ends_with("Dimensions Preview") {
        "dev.krlite.dimensions.preview.microsoft"
    } else {
        "dev.krlite.dimensions.desktop.microsoft"
    };
    keyring::Entry::new(service, id).map_err(|_| "Cannot access the system credential store".into())
}

pub fn list(root: &Path) -> Result<Accounts, String> {
    match fs::read(root.join("accounts.json")) {
        Ok(bytes) => {
            serde_json::from_slice(&bytes).map_err(|_| "Cannot read the account index".into())
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Accounts::default()),
        Err(e) => Err(e.to_string()),
    }
}

impl Accounts {
    fn save(&self, root: &Path) -> Result<(), String> {
        fs::create_dir_all(root).map_err(|e| e.to_string())?;
        let mut file = tempfile::NamedTempFile::new_in(root).map_err(|e| e.to_string())?;
        serde_json::to_writer(&mut file, self).map_err(|e| e.to_string())?;
        file.persist(root.join("accounts.json"))
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    fn require(&self, id: &str) -> Result<(), String> {
        self.profiles
            .iter()
            .any(|p| p.id == id)
            .then_some(())
            .ok_or_else(|| "Sign in with Microsoft first".into())
    }
}

pub fn select(root: &Path, id: &str, remove: bool) -> Result<Accounts, String> {
    exclusive(|| {
        let mut accounts = list(root)?;
        accounts.require(id)?;
        if remove {
            match entry(root, id)?.delete_credential() {
                Ok(()) | Err(keyring::Error::NoEntry) => (),
                Err(_) => return Err("Could not remove the saved sign-in".into()),
            }
            accounts.profiles.retain(|p| p.id != id);
            if accounts.selected.as_deref() == Some(id) {
                accounts.selected = None;
            }
        } else {
            accounts.selected = Some(id.into());
        }
        accounts.save(root)?;
        Ok(accounts)
    })
}

pub fn cancel() {
    CANCEL.store(true, Ordering::Release);
}

pub fn sign_in(root: &Path) -> Result<Accounts, String> {
    exclusive(|| {
        CANCEL.store(false, Ordering::Release);
        let mut accounts = list(root)?;
        let grant = microsoft::login(&CANCEL)?;
        let identity = microsoft::verify(&grant.access)?;
        if CANCEL.load(Ordering::Acquire) {
            return Err("Sign-in cancelled".into());
        }
        let Identity { id, name, .. } = identity;
        let credential = entry(root, &id)?;
        credential
            .set_password(&grant.refresh)
            .map_err(|_| "Cannot save sign-in to the system credential store")?;
        let new_user = !accounts.profiles.iter().any(|p| p.id == id);
        accounts.profiles.retain(|p| p.id != id);
        accounts.selected = Some(id.clone());
        accounts.profiles.push(Profile { id, name });
        if let Err(error) = accounts.save(root) {
            if new_user {
                let _ = credential.delete_credential();
            }
            return Err(error);
        }
        Ok(accounts)
    })
}

pub(crate) fn authorize(root: &Path, id: &str) -> Result<Identity, String> {
    exclusive(|| {
        let mut accounts = list(root)?;
        accounts.require(id)?;
        if accounts.selected.as_deref() != Some(id) {
            return Err("Account changed. Start again.".into());
        }
        let credential = entry(root, id)?;
        let refresh = credential
            .get_password()
            .map_err(|_| "Please sign in with Microsoft again")?;
        let grant = microsoft::refresh(&refresh)?;
        // Save a rotated grant even if downstream Xbox or Minecraft services are unavailable.
        credential
            .set_password(&grant.refresh)
            .map_err(|_| "Could not refresh the saved sign-in")?;
        let identity = microsoft::verify(&grant.access)?;
        if identity.id != id {
            return Err("Minecraft profile changed. Sign in again.".into());
        }
        if let Some(profile) = accounts
            .profiles
            .iter_mut()
            .find(|p| p.id == id && p.name != identity.name)
        {
            profile.name.clone_from(&identity.name);
            accounts.save(root)?;
        }
        Ok(identity)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn account_selection_is_explicit_and_persistent() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let mut accounts = list(root).unwrap();
        accounts.profiles.push(Profile {
            id: "first".into(),
            name: "Player".into(),
        });
        accounts.save(root).unwrap();
        assert!(select(root, "unknown", false).is_err());
        assert!(list(root).unwrap().selected.is_none());
        select(root, "first", false).unwrap();
        assert_eq!(list(root).unwrap().selected.as_deref(), Some("first"));
        let raw = fs::read_to_string(root.join("accounts.json")).unwrap();
        assert!(!raw.contains("token"));
    }
}
