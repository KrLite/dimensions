use super::{Accounts, LOCAL, exclusive, is_local, list, local_id};
use crate::{download, network, preferences::checked_metadata};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File},
    io::{self, Cursor, Read, Write},
    path::{Path, PathBuf},
    time::Duration,
};
use tempfile::NamedTempFile;
use ureq::{Agent, Body, http::Response};

#[cfg(test)]
mod tests;

const NAMES: [&str; 9] = [
    "alex", "ari", "efe", "kai", "makena", "noor", "steve", "sunny", "zuri",
];

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum Appearance {
    Default { name: String, slim: bool },
    Custom { slim: bool, alternate: bool },
}

#[derive(Debug, PartialEq, Eq)]
pub struct OfflineSkin {
    pub name: String,
    pub slim: bool,
    pub path: Option<PathBuf>,
}

pub(super) fn random_default() -> Appearance {
    use rand::Rng;
    let mut rng = rand::thread_rng();
    Appearance::Default {
        name: NAMES[rng.gen_range(0..NAMES.len())].into(),
        slim: rng.r#gen(),
    }
}

fn legacy(path: &Path, id: &str) -> Result<Appearance, String> {
    match regular_file(path) {
        Ok(_) => Ok(Appearance::Custom {
            slim: false,
            alternate: false,
        }),
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            // Pre-selection accounts must not change appearance between reads,
            // including during sign-in when the account index cannot be written.
            let seed = uuid::Uuid::parse_str(&id[LOCAL.len()..])
                .map_err(|_| "Invalid offline identity")?
                .as_u128();
            Ok(Appearance::Default {
                name: NAMES[((seed >> 1) % NAMES.len() as u128) as usize].into(),
                slim: seed & 1 == 1,
            })
        }
        Err(e) => Err(e.to_string()),
    }
}

fn slot(path: &Path, alternate: bool) -> PathBuf {
    if alternate {
        path.with_extension("next.png")
    } else {
        path.to_owned()
    }
}

impl Appearance {
    fn view(&self, base: &Path) -> Result<OfflineSkin, String> {
        match self {
            Self::Default { name, slim } if NAMES.contains(&name.as_str()) => Ok(OfflineSkin {
                name: name.clone(),
                slim: *slim,
                path: None,
            }),
            Self::Default { .. } => Err("Unknown default skin".into()),
            Self::Custom { slim, alternate } => {
                let path = slot(base, *alternate);
                read_skin(&path).map_err(|e| e.to_string())?;
                Ok(OfflineSkin {
                    name: String::new(),
                    slim: *slim,
                    path: Some(path),
                })
            }
        }
    }
}

pub fn offline_skin(root: &Path, id: &str) -> Result<OfflineSkin, String> {
    if !is_local(id) {
        return Err("Select an offline account".into());
    }
    let (accounts, path) = indexed(root, id)?;
    match accounts.skins.get(id) {
        Some(value) => value.view(&path),
        None => legacy(&path, id)?.view(&path),
    }
}

pub fn set_offline_skin(
    root: &Path,
    id: &str,
    name: &str,
    slim: bool,
    source: Option<&Path>,
) -> Result<OfflineSkin, String> {
    if !is_local(id) {
        return Err("Select an offline account".into());
    }
    exclusive(|| {
        let (mut accounts, path) = indexed(root, id)?;
        let stored = accounts.skins.remove(id);
        let migrating = stored.is_none();
        let previous = match stored {
            Some(value) => value,
            None => legacy(&path, id)?,
        };
        let next = if !name.is_empty() {
            if source.is_some() || !NAMES.contains(&name) {
                return Err("Select a valid default skin without a file".into());
            }
            Appearance::Default {
                name: name.into(),
                slim,
            }
        } else if let Some(file) = source {
            let source = std::path::absolute(file).map_err(|e| e.to_string())?;
            let bytes = read_skin(&source).map_err(|e| e.to_string())?;
            // A model change commits through the index. Stage on a second path
            // so a failed index write cannot replace the active image.
            let alternate = match previous {
                Appearance::Custom {
                    slim: active,
                    alternate,
                } => {
                    if active == slim {
                        alternate
                    } else {
                        !alternate
                    }
                }
                _ => migrating,
            };
            let dest = slot(&path, alternate);
            publish(&dest, &bytes).map_err(|e| e.to_string())?;
            let next = Appearance::Custom { slim, alternate };
            if next != previous {
                accounts.skins.insert(id.to_owned(), next);
                accounts.save(root)?;
            }
            return Ok(OfflineSkin {
                name: String::new(),
                slim,
                path: Some(dest),
            });
        } else if let Appearance::Custom { alternate, .. } = previous {
            Appearance::Custom { slim, alternate }
        } else {
            return Err("Import a custom skin before changing its model".into());
        };
        let view = next.view(&path)?;
        accounts.skins.insert(id.to_owned(), next);
        accounts.save(root)?;
        Ok(view)
    })
}

const MAX_SKIN: u64 = 1024 * 1024;
const INVALID: &str = "Choose a 64×32 or 64×64 PNG skin up to 1 MB";

// The account picker can preview any indexed profile, not just the launch selection.
fn indexed(root: &Path, id: &str) -> Result<(Accounts, PathBuf), String> {
    let root = std::path::absolute(root).map_err(|e| e.to_string())?;
    regular_file(&root.join("accounts.json")).map_err(|e| e.to_string())?;
    let accounts = list(&root)?;
    let profile = &accounts.profiles[accounts.require(id)?];
    let filename = if let Some(uuid) = id.strip_prefix(LOCAL) {
        if local_id(&profile.name)? != id {
            return Err("Invalid offline identity".into());
        }
        format!("local-{uuid}.png")
    } else {
        if id.len() != 32 || !id.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err("Invalid Minecraft profile ID".into());
        }
        format!("microsoft-{id}.png")
    };
    Ok((accounts, root.join("skins").join(filename)))
}

fn regular_file(path: &Path) -> io::Result<fs::Metadata> {
    let meta = checked_metadata(path)?;
    if !meta.is_file() {
        return Err(io::Error::other("Expected a regular file"));
    }
    #[cfg(unix)]
    if std::os::unix::fs::MetadataExt::nlink(&meta) != 1 {
        return Err(io::Error::other("Unexpected hard link"));
    }
    Ok(meta)
}

fn validate(bytes: &[u8]) -> Result<(), &'static str> {
    if bytes.len() as u64 > MAX_SKIN {
        return Err(INVALID);
    }
    let mut input = Cursor::new(bytes);
    let mut decoder = png::Decoder::new_with_limits(&mut input, png::Limits { bytes: 1024 * 1024 });
    decoder.set_ignore_text_chunk(true);
    decoder.set_ignore_iccp_chunk(true);
    decoder.ignore_checksums(false);
    let mut reader = decoder.read_info().map_err(|_| INVALID)?;
    let info = reader.info();
    if info.width != 64 || !matches!(info.height, 32 | 64) || info.animation_control.is_some() {
        return Err(INVALID);
    }
    let mut pixels = vec![0; reader.output_buffer_size().ok_or(INVALID)?];
    reader.next_frame(&mut pixels).map_err(|_| INVALID)?;
    reader.finish().map_err(|_| INVALID)?;
    if input.position() != bytes.len() as u64 {
        return Err(INVALID);
    }
    Ok(())
}

fn read_skin(path: &Path) -> io::Result<Vec<u8>> {
    let meta = regular_file(path)?;
    if meta.len() > MAX_SKIN {
        return Err(io::Error::new(io::ErrorKind::InvalidData, INVALID));
    }
    let mut bytes = Vec::with_capacity(meta.len() as usize);
    File::open(path)?
        .take(MAX_SKIN + 1)
        .read_to_end(&mut bytes)?;
    validate(&bytes).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    Ok(bytes)
}

fn cached(path: PathBuf) -> Result<Option<PathBuf>, String> {
    match read_skin(&path) {
        Ok(_) => Ok(Some(path)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.to_string()),
    }
}

fn publish(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let dir = path.parent().unwrap();
    match regular_file(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => fs::create_dir_all(dir)?,
        result => {
            result?;
        }
    }
    let mut file = NamedTempFile::new_in(dir)?;
    file.write_all(bytes)?;
    file.as_file().sync_all()?;
    file.persist(path).map_err(|e| e.error)?;
    Ok(())
}

pub fn import_skin(root: &Path, id: &str, source: &Path) -> Result<PathBuf, String> {
    set_offline_skin(root, id, "", false, Some(source))?
        .path
        .ok_or_else(|| "Missing imported skin".into())
}

pub fn skin(root: &Path, id: &str) -> Result<Option<PathBuf>, String> {
    if is_local(id) {
        return Ok(offline_skin(root, id)?.path);
    }
    let (_, path) = indexed(root, id)?;
    if download::offline() {
        return cached(path);
    }
    let agent = Agent::new_with_config(
        network::builder()
            .timeout_global(Some(Duration::from_secs(5)))
            .build(),
    );
    online(path, id, &|url| agent.get(url).call())
}

type Request<'a> = dyn Fn(&str) -> Result<Response<Body>, ureq::Error> + 'a;

fn online(path: PathBuf, id: &str, request: &Request<'_>) -> Result<Option<PathBuf>, String> {
    match current(id, request) {
        Err(()) => cached(path),
        Ok(Some(bytes)) => {
            publish(&path, &bytes).map_err(|e| e.to_string())?;
            Ok(Some(path))
        }
        // A verified profile without SKIN has switched back to the default.
        Ok(None) => {
            match regular_file(&path) {
                Ok(_) => fs::remove_file(path).map_err(|e| e.to_string())?,
                Err(e) if e.kind() == io::ErrorKind::NotFound => (),
                Err(e) => return Err(e.to_string()),
            }
            Ok(None)
        }
    }
}

fn get(request: &Request<'_>, url: &str, limit: u64) -> Result<Vec<u8>, ()> {
    let mut response = request(url).map_err(|_| ())?;
    if response.status() != 200 {
        return Err(());
    }
    response
        .body_mut()
        .with_config()
        .limit(limit)
        .read_to_vec()
        .map_err(|_| ())
}

#[derive(Deserialize)]
struct SessionProfile {
    id: String,
    properties: Vec<Property>,
}

#[derive(Deserialize)]
struct Property {
    name: String,
    value: String,
}

#[derive(Deserialize)]
struct Material {
    #[serde(rename = "profileId")]
    profile_id: String,
    textures: Textures,
}

#[derive(Deserialize)]
struct Textures {
    #[serde(rename = "SKIN")]
    skin: Option<Texture>,
}

#[derive(Deserialize)]
struct Texture {
    url: String,
}

fn current(id: &str, request: &Request<'_>) -> Result<Option<Vec<u8>>, ()> {
    let url = format!("https://sessionserver.mojang.com/session/minecraft/profile/{id}");
    let profile: SessionProfile =
        serde_json::from_slice(&get(request, &url, 64 * 1024)?).map_err(|_| ())?;
    if !profile.id.eq_ignore_ascii_case(id) {
        return Err(());
    }
    let mut properties = profile.properties.iter().filter(|p| p.name == "textures");
    let property = properties.next().ok_or(())?;
    if properties.next().is_some() {
        return Err(());
    }
    let decoded = STANDARD.decode(&property.value).map_err(|_| ())?;
    let material: Material = serde_json::from_slice(&decoded).map_err(|_| ())?;
    if !material.profile_id.eq_ignore_ascii_case(id) {
        return Err(());
    }
    let Some(skin) = material.textures.skin else {
        return Ok(None);
    };
    // Mojang also emits HTTP URLs. Extract only the texture key and always use HTTPS.
    let key = skin
        .url
        .strip_prefix("http://textures.minecraft.net/texture/")
        .or_else(|| {
            skin.url
                .strip_prefix("https://textures.minecraft.net/texture/")
        })
        .ok_or(())?;
    if !(60..=64).contains(&key.len()) || !key.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(());
    }
    let url = format!("https://textures.minecraft.net/texture/{key}");
    let bytes = get(request, &url, MAX_SKIN)?;
    validate(&bytes).map_err(|_| ())?;
    Ok(Some(bytes))
}
