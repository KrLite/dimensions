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

const SIGN_IN_AGAIN: &str = "Please sign in with Microsoft again";

#[derive(Serialize, Deserialize)]
struct SavedGrant {
    refresh: String,
    verified: Option<Profile>,
}

impl SavedGrant {
    fn load(credential: &keyring::Entry, id: &str) -> Result<Self, String> {
        let secret = credential.get_password().map_err(|_| SIGN_IN_AGAIN)?;
        // Legacy entries contain only a refresh grant, not proof of ownership.
        let saved: Self = if secret.trim_start().starts_with('{') {
            serde_json::from_str(&secret).map_err(|_| SIGN_IN_AGAIN)?
        } else {
            Self {
                refresh: secret,
                verified: None,
            }
        };
        if saved.refresh.trim().is_empty()
            || saved.verified.as_ref().is_some_and(|p| {
                p.id != id
                    || p.id.len() != 32
                    || !p.id.bytes().all(|b| b.is_ascii_hexdigit())
                    || p.name.trim().is_empty()
            })
        {
            return Err(SIGN_IN_AGAIN.into());
        }
        Ok(saved)
    }

    fn save(&self, credential: &keyring::Entry) -> Result<(), String> {
        let error = "Cannot save sign-in to the system credential store";
        let secret = serde_json::to_string(self).map_err(|_| error)?;
        credential.set_password(&secret).map_err(|_| error.into())
    }
}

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

    fn require(&self, id: &str) -> Result<usize, String> {
        self.profiles
            .iter()
            .position(|p| p.id == id)
            .ok_or_else(|| "Sign in with Microsoft first".into())
    }

    fn selected_index(&self, id: &str) -> Result<usize, String> {
        let index = self.require(id)?;
        if self.selected.as_deref() != Some(id) {
            return Err("Account changed. Start again.".into());
        }
        Ok(index)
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
        let previous = accounts.profiles.len();
        accounts.profiles.retain(|p| p.id != id);
        let new_user = accounts.profiles.len() == previous;
        accounts.selected = Some(id.clone());
        let saved = SavedGrant {
            refresh: grant.refresh,
            verified: Some(Profile { id, name }),
        };
        saved.save(&credential)?;
        accounts.profiles.extend(saved.verified);
        if let Err(error) = accounts.save(root) {
            if new_user {
                let _ = credential.delete_credential();
            }
            return Err(error);
        }
        Ok(accounts)
    })
}

fn offline_profile(selected: &Profile, credential: &keyring::Entry) -> Result<Profile, String> {
    SavedGrant::load(credential, &selected.id)?
        .verified
        .filter(|p| p.name == selected.name)
        .ok_or_else(|| "Launch online with this account first".into())
}

pub(crate) fn offline(root: &Path, id: &str) -> Result<Profile, String> {
    exclusive(|| {
        let accounts = list(root)?;
        let index = accounts.selected_index(id)?;
        offline_profile(&accounts.profiles[index], &entry(root, id)?)
    })
}

fn authorize_with(
    credential: &keyring::Entry,
    id: &str,
    refresh: impl FnOnce(&str) -> Result<microsoft::Tokens, String>,
    verify: impl FnOnce(&str) -> Result<Identity, String>,
) -> Result<Identity, String> {
    let mut saved = SavedGrant::load(credential, id)?;
    let grant = refresh(&saved.refresh)?;
    // Rotation must survive a downstream outage without promoting an unverified grant.
    if grant.refresh != saved.refresh {
        saved.refresh = grant.refresh;
        saved.save(credential)?;
    }
    let identity = match verify(&grant.access) {
        Ok(identity) if identity.id == id => identity,
        Err(e) if e != microsoft::NO_ENTITLEMENT => return Err(e),
        other => {
            if saved.verified.take().is_some() {
                saved.save(credential)?;
            }
            return Err(other
                .err()
                .unwrap_or_else(|| "Minecraft profile changed. Sign in again.".into()));
        }
    };
    if saved
        .verified
        .as_ref()
        .is_none_or(|p| p.name != identity.name)
    {
        saved.verified = Some(Profile {
            id: identity.id.clone(),
            name: identity.name.clone(),
        });
        saved.save(credential)?;
    }
    Ok(identity)
}

pub(crate) fn authorize(root: &Path, id: &str) -> Result<Identity, String> {
    exclusive(|| {
        let mut accounts = list(root)?;
        let index = accounts.selected_index(id)?;
        let credential = entry(root, id)?;
        let identity = authorize_with(&credential, id, microsoft::refresh, microsoft::verify)?;
        let profile = &mut accounts.profiles[index];
        if profile.name != identity.name {
            profile.name.clone_from(&identity.name);
            accounts.save(root)?;
        }
        Ok(identity)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: &str = "0123456789abcdef0123456789abcdef";
    const OTHER: &str = "fedcba9876543210fedcba9876543210";

    fn credential() -> keyring::Entry {
        keyring::Entry::new_with_credential(Box::new(keyring::mock::MockCredential::default()))
    }

    fn player() -> Profile {
        Profile {
            id: ID.into(),
            name: "Player".into(),
        }
    }

    fn tokens(refresh: &str) -> microsoft::Tokens {
        microsoft::Tokens {
            access: "access-secret".into(),
            refresh: refresh.into(),
        }
    }

    fn identity(id: &str, name: &str) -> Identity {
        Identity {
            id: id.into(),
            name: name.into(),
            token: "game-secret".into(),
        }
    }

    #[test]
    fn offline_requires_the_selected_indexed_profile() {
        let mut accounts = Accounts {
            profiles: vec![player()],
            selected: None,
        };
        assert!(accounts.selected_index(ID).is_err());
        accounts.selected = Some(OTHER.into());
        assert!(accounts.selected_index(ID).is_err());
        accounts.selected = Some(ID.into());
        let index = accounts.selected_index(ID).unwrap();
        assert_eq!(accounts.profiles[index].name, "Player");
        accounts.profiles.clear();
        assert!(accounts.selected_index(ID).is_err());
    }

    #[test]
    fn offline_rejects_missing_or_unverified_grants_without_leaking_them() {
        let entry = credential();
        let selected = player();
        assert!(offline_profile(&selected, &entry).is_err());
        for secret in [
            "refresh-secret",
            r#"{"refresh":"refresh-secret","verified":null}"#,
            r#"{"refresh":"refresh-secret","verified":"refresh-secret"}"#,
            r#"{"refresh":"refresh-secret","verified":{}"#,
        ] {
            entry.set_password(secret).unwrap();
            let error = offline_profile(&selected, &entry).err().unwrap();
            assert!(!error.contains("refresh-secret"));
        }
    }

    #[test]
    fn offline_rejects_a_different_id_or_an_unverified_rename() {
        let entry = credential();
        let mut saved = SavedGrant {
            refresh: String::new(),
            verified: Some(player()),
        };
        saved.save(&entry).unwrap();
        assert!(offline_profile(&player(), &entry).is_err());
        saved.refresh = "refresh-secret".into();
        saved.save(&entry).unwrap();
        let mut selected = player();
        selected.id = OTHER.into();
        assert!(offline_profile(&selected, &entry).is_err());
        selected.id = ID.into();
        selected.name = "Renamed".into();
        assert!(offline_profile(&selected, &entry).is_err());
        authorize_with(
            &entry,
            ID,
            |old| Ok(tokens(old)),
            |_| Ok(identity(ID, "Renamed")),
        )
        .unwrap();
        assert_eq!(offline_profile(&selected, &entry).unwrap().name, "Renamed");
        assert!(offline_profile(&player(), &entry).is_err());
    }

    #[test]
    fn legacy_rotation_survives_failure_but_only_verification_enables_offline() {
        let entry = credential();
        entry.set_password("legacy").unwrap();
        let result = authorize_with(
            &entry,
            ID,
            |old| {
                assert_eq!(old, "legacy");
                Ok(tokens("rotated"))
            },
            |_| Err("Unavailable".into()),
        );
        assert!(result.is_err());
        assert!(offline_profile(&player(), &entry).is_err());
        authorize_with(
            &entry,
            ID,
            |old| {
                assert_eq!(old, "rotated");
                Ok(tokens(old))
            },
            |_| Ok(identity(ID, "Player")),
        )
        .unwrap();
        let profile = offline_profile(&player(), &entry).unwrap();
        assert_eq!(
            serde_json::to_value(profile).unwrap(),
            serde_json::json!({"id": ID, "name": "Player"})
        );
        let secret = entry.get_password().unwrap();
        assert!(!secret.contains("access-secret"));
        assert!(!secret.contains("game-secret"));
        entry.delete_credential().unwrap();
        assert!(offline_profile(&player(), &entry).is_err());
    }

    #[test]
    fn explicit_entitlement_loss_disables_offline_access() {
        let entry = credential();
        SavedGrant {
            refresh: "initial".into(),
            verified: Some(player()),
        }
        .save(&entry)
        .unwrap();
        assert!(
            authorize_with(
                &entry,
                ID,
                |old| Ok(tokens(old)),
                |_| Err(microsoft::NO_ENTITLEMENT.into())
            )
            .is_err()
        );
        assert!(offline_profile(&player(), &entry).is_err());
    }

    #[test]
    fn rotation_preserves_verified_profile_until_an_identity_mismatch() {
        let entry = credential();
        SavedGrant {
            refresh: "initial".into(),
            verified: Some(player()),
        }
        .save(&entry)
        .unwrap();
        let result = authorize_with(
            &entry,
            ID,
            |_| Ok(tokens("rotated")),
            |_| Err("Unavailable".into()),
        );
        assert!(result.is_err());
        assert_eq!(offline_profile(&player(), &entry).unwrap().name, "Player");
        let result = authorize_with(
            &entry,
            ID,
            |old| {
                assert_eq!(old, "rotated");
                Ok(tokens("latest"))
            },
            |_| Ok(identity(OTHER, "Player")),
        );
        assert!(result.is_err());
        assert_eq!(SavedGrant::load(&entry, ID).unwrap().refresh, "latest");
        assert!(offline_profile(&player(), &entry).is_err());
    }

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
