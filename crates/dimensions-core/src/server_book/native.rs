use super::{canonical_address, ordinary};
use crate::{
    library::Instance,
    preferences,
    worlds::{byte, java_string, metadata, open_file, skip, string},
};
use flate2::read::GzDecoder;
use std::{
    collections::{BTreeMap, BTreeSet},
    io::{BufRead, BufReader, Read},
    path::Path,
};

pub(super) struct Native {
    pub name: String,
    pub sources: Vec<String>,
}

pub(super) fn scan(root: &Path, rows: &[Instance]) -> Result<BTreeMap<String, Native>, String> {
    let mut servers = BTreeMap::new();
    let ids: BTreeSet<_> = rows
        .iter()
        .filter(|row| ordinary(root, row))
        .map(|row| row.id.as_str())
        .collect();
    if ids.is_empty() {
        return Ok(servers);
    }
    let games = preferences::games_path_read_only(root).map_err(|e| e.to_string())?;
    for id in ids {
        // A missing, linked or damaged file cannot hide other instances or app entries.
        let Some(items) = read(&games.join(id)) else {
            continue;
        };
        for (address, name) in items {
            let server = servers.entry(address).or_insert_with(|| Native {
                name,
                sources: Vec::new(),
            });
            if server.sources.last().map(String::as_str) != Some(id) {
                server.sources.push(id.to_owned());
            }
        }
    }
    Ok(servers)
}

fn read(game: &Path) -> Option<Vec<(String, String)>> {
    const LIMIT: u64 = 16 * 1024 * 1024;
    if !preferences::checked_metadata(game).ok()?.is_dir() {
        return None;
    }
    let path = game.join("servers.dat");
    let meta = metadata(&path).ok()?;
    if !meta.is_file() || meta.len() > LIMIT {
        return None;
    }
    let mut input = BufReader::new(open_file(&path, false).ok()?.take(LIMIT + 1));
    let mut bytes = Vec::new();
    if input.fill_buf().ok()?.starts_with(&[0x1f, 0x8b]) {
        GzDecoder::new(input)
            .take(LIMIT + 1)
            .read_to_end(&mut bytes)
            .ok()?;
    } else {
        input.read_to_end(&mut bytes).ok()?;
    }
    if bytes.len() as u64 > LIMIT {
        return None;
    }
    parse(&bytes)
}

fn parse(mut data: &[u8]) -> Option<Vec<(String, String)>> {
    if byte(&mut data)? != 10 {
        return None;
    }
    string(&mut data)?;
    let mut items = Vec::new();
    loop {
        let tag = byte(&mut data)?;
        if tag == 0 {
            return data.is_empty().then_some(items);
        }
        let key = string(&mut data)?;
        if tag != 9 || key != b"servers" {
            skip(&mut data, tag, 0)?;
            continue;
        }
        let kind = byte(&mut data)?;
        let count = i32::from_be_bytes(data.split_off(..4)?.try_into().ok()?);
        let count = usize::try_from(count).ok()?;
        if count > data.len() || (count != 0 && kind != 10) {
            return None;
        }
        for _ in 0..count {
            let mut name = None;
            let mut ip = None;
            let mut hidden = false;
            loop {
                let tag = byte(&mut data)?;
                if tag == 0 {
                    break;
                }
                match (tag, string(&mut data)?) {
                    (8, b"name") => name = Some(string(&mut data)?),
                    (8, b"ip") => ip = Some(string(&mut data)?),
                    (1, b"hidden") => hidden = byte(&mut data)? != 0,
                    _ => skip(&mut data, tag, 0)?,
                }
            }
            // Direct-connect history is not part of the player's saved list.
            if hidden {
                continue;
            }
            let Some(ip) = ip
                .and_then(|s| std::str::from_utf8(s).ok())
                .and_then(canonical_address)
            else {
                continue;
            };
            let name = name
                .and_then(java_string)
                .filter(|s| !s.trim().is_empty() && !s.contains(char::is_control))
                .unwrap_or_else(|| ip.clone());
            items.push((ip, name));
        }
    }
}
