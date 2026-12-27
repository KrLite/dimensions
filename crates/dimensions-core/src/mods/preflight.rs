use super::{Fabric, Mod, ModIssue, read_entry, read_fabric};
use crate::{
    library, manifest,
    requirements::{fabric_matches, valid_id},
};
use serde_json::{Map, Value};
use std::{
    collections::HashMap,
    fs::File,
    io::{BufReader, Cursor, Read, Seek},
};
use zip::ZipArchive;

#[derive(Default)]
pub(super) struct Preflight {
    enabled: Inventory,
    disabled: Inventory,
    dependencies: Vec<(usize, Map<String, Value>)>,
    roots: HashMap<usize, String>,
}

// A nested mod or alias has its own version but belongs to the outer file's row.
#[derive(Default)]
struct Inventory {
    ids: HashMap<String, Vec<usize>>,
    providers: Vec<(usize, String)>,
    nested: usize,
    bytes: u64,
    incomplete: bool,
}

impl Inventory {
    fn add<R: Read + Seek>(
        &mut self,
        archive: &mut ZipArchive<R>,
        item: Fabric<Value>,
        row: usize,
        depth: usize,
    ) -> Option<()> {
        let index = self.providers.len();
        self.providers.push((row, item.version));
        self.ids.entry(item.id).or_default().push(index);
        if !item.provides.is_null() {
            let Value::Array(aliases) = item.provides else {
                return None;
            };
            if aliases.len() > 256 {
                return None;
            }
            for alias in aliases {
                let Value::String(id) = alias else {
                    return None;
                };
                if valid_id(&id) {
                    let indices = self.ids.entry(id).or_default();
                    if indices.last() != Some(&index) {
                        indices.push(index);
                    }
                }
            }
        }
        if item.jars.is_null() {
            return Some(());
        }
        // Never extract paths. Bound both recursive expansion and the total work
        // per inventory, so disabled files cannot consume the enabled budget.
        for jar in item.jars.as_array()? {
            if depth >= 4 || self.nested >= 512 {
                return None;
            }
            self.nested += 1;
            let name = jar.get("file")?.as_str()?;
            let limit = (128 * 1024 * 1024 - self.bytes).min(16 * 1024 * 1024);
            let bytes = read_entry(archive, name, limit).ok()?;
            self.bytes += bytes.len() as u64;
            let mut nested = ZipArchive::new(Cursor::new(bytes)).ok()?;
            if nested.file_names().any(|name| name == "fabric.mod.json") {
                let child = read_fabric(&mut nested).ok()?;
                if client(&child)? {
                    self.add(&mut nested, child, row, depth + 1)?;
                }
            }
        }
        Some(())
    }

    fn installed(&self, id: &str) -> Option<Option<&str>> {
        // An unreadable subtree could contain the missing or compatible provider.
        if self.incomplete {
            return None;
        }
        let Some(indices) = self.ids.get(id) else {
            return Some(None);
        };
        let version = &self.providers[indices[0]].1;
        indices
            .iter()
            .all(|&i| self.providers[i].1 == *version)
            .then_some(Some(version))
    }

    fn compatible(&self, id: &str, spec: &Value) -> Option<usize> {
        if self.incomplete {
            return None;
        }
        let mut candidate = None;
        for &index in self.ids.get(id)? {
            let (row, version) = &self.providers[index];
            if fabric_matches(spec, Some(version))? {
                if candidate.is_some_and(|other| other != *row) {
                    return None;
                }
                candidate = Some(*row);
            }
        }
        candidate
    }
}

fn client(item: &Fabric<Value>) -> Option<bool> {
    let environment = if item.environment.is_null() {
        &item.side
    } else {
        &item.environment
    };
    match environment {
        Value::Null => Some(true),
        Value::String(s) => match s.as_str() {
            "*" | "client" | "universal" => Some(true),
            "server" => Some(false),
            _ => None,
        },
        _ => None,
    }
}

impl Preflight {
    pub(super) fn inspect(&mut self, file: &File, row: usize, enabled: bool) -> (String, String) {
        let inventory = if enabled {
            &mut self.enabled
        } else {
            &mut self.disabled
        };
        let Ok(mut archive) = ZipArchive::new(BufReader::new(file)) else {
            return Default::default();
        };
        let Ok(mut item) = read_fabric::<_, Value>(&mut archive) else {
            inventory.incomplete |= archive.file_names().any(|name| name == "fabric.mod.json");
            return Default::default();
        };
        let name = item
            .name
            .take()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| item.id.clone());
        self.roots.insert(row, item.id.clone());
        match client(&item) {
            Some(true) => (),
            Some(false) => return (name, item.version),
            None => {
                inventory.incomplete = true;
                return (name, item.version);
            }
        }
        // Only top-level mods are guaranteed to load. Fabric may omit optional
        // nested candidates, so index their IDs without attributing their own
        // dependencies to the enclosing mod.
        if enabled
            && let Value::Object(depends) = item.depends.take()
            && (1..=256).contains(&depends.len())
        {
            self.dependencies.push((row, depends));
        }
        if inventory.incomplete {
            return (name, item.version);
        }
        let version = item.version.clone();
        if inventory.add(&mut archive, item, row, 0).is_none() {
            inventory.incomplete = true;
        }
        (name, version)
    }

    // Match the filename and primary-ID checks made by toggle. A provided ID
    // can be missing even when the enclosing mod itself is already installed.
    fn enable_candidate(&self, mods: &[Mod], id: &str, spec: &Value) -> Option<String> {
        let row = self.disabled.compatible(id, spec)?;
        let filename = &mods[row].filename;
        let target = filename.strip_suffix(".disabled")?;
        let root = self.roots.get(&row)?;
        for (i, item) in mods.iter().enumerate() {
            if item.enabled
                && (item.filename.eq_ignore_ascii_case(target) || self.roots.get(&i)? == root)
            {
                return None;
            }
        }
        Some(filename.clone())
    }

    pub(super) fn check(mut self, mods: &mut [Mod], minecraft: &str) {
        if self.dependencies.is_empty() {
            return;
        }
        let java = manifest::release(minecraft)
            .ok()
            .map(|release| release.major.to_string());
        let mut candidates = HashMap::new();
        for (row, depends) in std::mem::take(&mut self.dependencies) {
            for (id, spec) in depends {
                if !valid_id(&id) {
                    continue;
                }
                let installed = match id.as_str() {
                    "minecraft" => Some(minecraft),
                    "fabricloader" | "fabric-loader" => Some(library::FABRIC_VERSION),
                    "java" => match java.as_deref() {
                        Some(major) => Some(major),
                        None => continue,
                    },
                    _ => match self.enabled.installed(&id) {
                        Some(found) => found,
                        None => continue,
                    },
                };
                if fabric_matches(&spec, installed) != Some(false) {
                    continue;
                }
                let disabled = if installed.is_none() {
                    self.enable_candidate(mods, &id, &spec)
                } else {
                    None
                };
                // A repair must satisfy all active consumers, not just the row being viewed.
                if installed.is_none() {
                    candidates
                        .entry(id.clone())
                        .and_modify(|prior| {
                            if *prior != disabled {
                                *prior = None;
                            }
                        })
                        .or_insert_with(|| disabled.clone());
                }
                let constraint = match spec {
                    Value::String(text) => text,
                    Value::Array(items) => items
                        .iter()
                        .filter_map(Value::as_str)
                        .collect::<Vec<_>>()
                        .join(" || "),
                    _ => continue,
                };
                mods[row].issues.push(ModIssue {
                    id,
                    constraint,
                    installed: installed.map(str::to_owned),
                    disabled,
                });
            }
            mods[row].issues.sort_unstable_by(|a, b| a.id.cmp(&b.id));
        }
        for issue in mods.iter_mut().flat_map(|m| &mut m.issues) {
            if issue.disabled.is_some() && candidates[&issue.id].is_none() {
                issue.disabled = None;
            }
        }
    }
}
