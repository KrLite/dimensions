use crate::{accounts, library, migration, preferences, runtime, worlds};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeSet,
    fs::{self, File},
    io::{self, BufReader},
    net::Ipv6Addr,
    path::Path,
};
use tempfile::NamedTempFile;
use uuid::Uuid;

mod native;

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Entry {
    pub id: String,
    pub name: String,
    pub address: String,
    pub instance_id: Option<String>,
    pub account_id: Option<String>,
    /// Instance IDs that currently list this address, not implicit defaults.
    #[serde(skip)]
    pub sources: Vec<String>,
    /// Discovery and launch preparation provide no connectivity evidence.
    #[serde(skip)]
    pub online: Option<bool>,
}

impl Entry {
    fn native(address: String, server: native::Native) -> Self {
        Self {
            id: format!("{NATIVE}{address}"),
            name: server.name,
            address,
            instance_id: None,
            account_id: None,
            sources: server.sources,
            online: None,
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct Target {
    pub instance_id: String,
    pub account_id: String,
    pub address: String,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct ResolvedSnapshot {
    pub name: String,
    pub target: Target,
    pub configured_instance_id: Option<String>,
    pub configured_account_id: Option<String>,
}

fn ordinary(root: &Path, row: &library::Instance) -> bool {
    !row.archived && matches!(migration::legacy_player(root, row), Ok(false))
}

pub(crate) fn canonical_address(raw: &str) -> Option<String> {
    let raw = raw.trim();
    if !runtime::valid_server_address(raw) {
        return None;
    }
    let (host, port) = raw
        .rsplit_once(':')
        .filter(|(_, port)| !port.contains(']'))
        .unwrap_or((raw, "25565"));
    let mut result = if let Some(literal) = host.strip_prefix('[') {
        format!("[{}]", literal.strip_suffix(']')?.parse::<Ipv6Addr>().ok()?)
    } else {
        host.to_ascii_lowercase()
    };
    let port = port.parse::<u16>().ok()?;
    if port != 25565 {
        use std::fmt::Write;
        write!(result, ":{port}").unwrap();
    }
    Some(result)
}

const FILE: &str = "server-book.json";
const NATIVE: &str = "native:";
const MISSING: &str = "Server no longer exists";

#[derive(Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Book {
    entries: Vec<Entry>,
    // Editing an address or removing a server must not resurrect the native row.
    hidden: BTreeSet<String>,
}

impl Book {
    fn read(root: &Path) -> io::Result<Self> {
        let path = root.join(FILE);
        match preferences::checked_metadata(&path) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Self::default()),
            Ok(meta) if meta.is_file() => (),
            Ok(_) => return Err(io::Error::other("Invalid server book file")),
            Err(e) => return Err(e),
        }
        let book: Self = serde_json::from_reader(BufReader::new(worlds::open_file(&path, false)?))?;
        let mut ids = BTreeSet::new();
        let mut addresses = BTreeSet::new();
        for entry in &book.entries {
            if entry.id.is_empty()
                || !ids.insert(&entry.id)
                || !addresses.insert(&entry.address)
                || canonical_address(&entry.address).as_ref() != Some(&entry.address)
            {
                return Err(io::Error::other("Invalid server book entry"));
            }
        }
        Ok(book)
    }

    fn write(&self, root: &Path) -> io::Result<()> {
        let mut staged = NamedTempFile::new_in(root)?;
        serde_json::to_writer(&mut staged, self)?;
        staged.as_file().sync_all()?;
        staged.persist(root.join(FILE))?;
        Ok(())
    }

    // A saved target remains usable even if its source games are no longer mounted.
    fn take(
        &mut self,
        id: &str,
        find_native: impl FnOnce(&str) -> Result<Option<native::Native>, String>,
    ) -> Result<Entry, String> {
        if let Some(index) = self.entries.iter().position(|e| e.id == id) {
            return Ok(self.entries.swap_remove(index));
        }
        let address = id.strip_prefix(NATIVE).ok_or(MISSING)?;
        if self.hidden.contains(address) || self.entries.iter().any(|e| e.address == address) {
            return Err(MISSING.into());
        }
        let server = find_native(address)?.ok_or(MISSING)?;
        Ok(Entry::native(address.to_owned(), server))
    }
}

pub fn list(root: &Path, rows: &[library::Instance]) -> Result<Vec<Entry>, String> {
    let Book {
        mut entries,
        hidden,
    } = Book::read(root).map_err(|e| e.to_string())?;
    let mut native = native::scan(root, rows)?;
    for entry in &mut entries {
        if let Some(server) = native.remove(&entry.address) {
            entry.sources = server.sources;
        }
    }
    for (address, server) in native {
        if !hidden.contains(&address) {
            entries.push(Entry::native(address, server));
        }
    }
    entries.sort_unstable_by(|a, b| a.address.cmp(&b.address));
    Ok(entries)
}

fn lock(root: &Path) -> io::Result<File> {
    let path = root.join(".server-book.lock");
    match preferences::checked_metadata(&path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => fs::create_dir_all(root)?,
        Err(e) => return Err(e),
        Ok(_) if worlds::metadata(&path)?.is_file() => (),
        Ok(_) => return Err(io::Error::other("Invalid server book lock")),
    }
    let file = match File::create_new(&path) {
        Ok(file) => file,
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => worlds::open_file(&path, true)?,
        Err(e) => return Err(e),
    };
    file.lock()?;
    Ok(file)
}

fn validate(
    root: &Path,
    rows: &[library::Instance],
    instance_id: Option<&str>,
    account_id: Option<&str>,
) -> Result<(), String> {
    if let Some(id) = instance_id
        && !rows.iter().any(|row| row.id == id && ordinary(root, row))
    {
        return Err("Select an active instance".into());
    }
    if let Some(id) = account_id
        && (id.trim().is_empty() || !accounts::list(root)?.profiles.iter().any(|p| p.id == id))
    {
        return Err("Server account unavailable. Choose an account explicitly.".into());
    }
    Ok(())
}

pub fn save(
    root: &Path,
    id: Option<&str>,
    name: String,
    address: String,
    instance_id: Option<String>,
    account_id: Option<String>,
) -> Result<Entry, String> {
    let mut name = name;
    name.truncate(name.trim_end().len());
    name.drain(..name.len() - name.trim_start().len());
    if name.is_empty() || name.contains(char::is_control) || name.chars().nth(80).is_some() {
        return Err("Server name must be 1–80 characters on one line".into());
    }
    let address = canonical_address(&address).ok_or("Invalid server address")?;
    let _guard = lock(root).map_err(|e| e.to_string())?;
    let rows = library::list(&root.join("instances"))?;
    validate(root, &rows, instance_id.as_deref(), account_id.as_deref())?;
    let mut book = Book::read(root).map_err(|e| e.to_string())?;
    let mut native = native::scan(root, &rows)?;
    let previous = id
        .map(|id| book.take(id, |key| Ok(native.remove(key))))
        .transpose()?;
    let same = previous.as_ref().is_some_and(|old| old.address == address);
    if !same
        && (book.entries.iter().any(|e| e.address == address)
            || (native.contains_key(&address) && !book.hidden.contains(&address)))
    {
        return Err("Server address already exists".into());
    }
    let mut sources = native
        .remove(&address)
        .map(|s| s.sources)
        .unwrap_or_default();
    let id = if let Some(old) = previous {
        if !same {
            if !old.sources.is_empty() || native.contains_key(&old.address) {
                book.hidden.insert(old.address);
            }
        } else if !old.sources.is_empty() {
            sources = old.sources;
        }
        old.id
    } else {
        Uuid::now_v7().to_string()
    };
    book.hidden.remove(&address);
    book.entries.push(Entry {
        id,
        name,
        address,
        instance_id,
        account_id,
        sources,
        online: None,
    });
    book.write(root).map_err(|e| e.to_string())?;
    Ok(book.entries.pop().unwrap())
}

pub fn remove(root: &Path, id: &str) -> Result<(), String> {
    let _guard = lock(root).map_err(|e| e.to_string())?;
    let mut book = Book::read(root).map_err(|e| e.to_string())?;
    let rows = library::list(&root.join("instances"))?;
    let mut native = native::scan(root, &rows)?;
    let entry = book.take(id, |key| Ok(native.remove(key)))?;
    // Only hide a native row that would otherwise immediately reappear.
    // Removing an app-only bookmark must not suppress future discoveries.
    if !entry.sources.is_empty() || native.contains_key(&entry.address) {
        book.hidden.insert(entry.address);
    }
    book.write(root).map_err(|e| e.to_string())
}

/// Resolves one server against caller-owned instance/account snapshots, reading
/// the server book (and native source, when needed) exactly once.
pub(crate) fn resolve_snapshot(
    root: &Path,
    id: &str,
    rows: &[library::Instance],
    accounts: &accounts::Accounts,
    instance_id: Option<&str>,
    account_id: Option<&str>,
    fallback: Option<(&str, Option<&str>)>,
) -> Result<ResolvedSnapshot, String> {
    let entry = Book::read(root)
        .map_err(|e| e.to_string())?
        .take(id, |key| Ok(native::scan(root, rows)?.remove(key)))?;
    let configured_instance_id = entry.instance_id.clone();
    let configured_account_id = entry.account_id.clone();
    let instance_id = instance_id
        .map(str::to_owned)
        .or(entry.instance_id)
        .or_else(|| fallback.map(|(instance, _)| instance.to_owned()))
        .ok_or("Choose a server instance")?;
    let account_id = account_id
        .map(str::to_owned)
        .or(entry.account_id)
        .or_else(|| fallback.and_then(|(_, account)| account.map(str::to_owned)))
        .ok_or("Choose a server account")?;
    if !rows
        .iter()
        .any(|row| row.id == instance_id && ordinary(root, row))
    {
        return Err("Select an active instance".into());
    }
    if account_id.trim().is_empty()
        || !accounts
            .profiles
            .iter()
            .any(|profile| profile.id == account_id)
    {
        return Err("Server account unavailable. Choose an account explicitly.".into());
    }
    Ok(ResolvedSnapshot {
        name: entry.name,
        target: Target {
            instance_id,
            account_id,
            address: entry.address,
        },
        configured_instance_id,
        configured_account_id,
    })
}

/// Overrides are for this attempt only. Pass the previous Target's IDs on retry.
pub fn resolve(
    root: &Path,
    id: &str,
    instance_id: Option<&str>,
    account_id: Option<&str>,
) -> Result<Target, String> {
    let rows = library::list(&root.join("instances"))?;
    let accounts = accounts::list(root)?;
    resolve_snapshot(root, id, &rows, &accounts, instance_id, account_id, None)
        .map(|resolved| resolved.target)
}

#[cfg(test)]
mod tests;
