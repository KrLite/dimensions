use std::{fs, io, path::Path};

use serde::{Deserialize, Serialize};
use tempfile::NamedTempFile;
use uuid::Uuid;

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Instance {
    pub id: String,
    pub name: String,
    pub version: String,
    pub fabric: bool,
}

pub fn list(root: &Path) -> Result<Vec<Instance>, String> {
    let entries = match fs::read_dir(root) {
        Ok(entries) => entries,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e.to_string()),
    };

    let mut instances = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|e| e.to_string())?;
        let filename = entry.file_name();
        let Some(id) = filename.to_str().and_then(|s| s.strip_suffix(".json")) else {
            continue;
        };
        if Uuid::try_parse(id).is_err() || !entry.file_type().map_err(|e| e.to_string())?.is_file()
        {
            continue;
        }
        let bytes = fs::read(entry.path()).map_err(|e| format!("{id}: {e}"))?;
        let instance: Instance =
            serde_json::from_slice(&bytes).map_err(|e| format!("{id}: {e}"))?;
        if instance.id != id {
            return Err(format!("Instance ID does not match {id}.json"));
        }
        instances.push(instance);
    }
    // UUIDv7 sorts by creation time, independent of directory order or file edits.
    instances.sort_unstable_by(|a, b| b.id.cmp(&a.id));
    Ok(instances)
}

pub fn create(
    root: &Path,
    mut name: String,
    version: String,
    fabric: bool,
) -> Result<Instance, String> {
    name.truncate(name.trim_end().len());
    name.drain(..name.len() - name.trim_start().len());
    if name.is_empty() || name.chars().nth(80).is_some() {
        return Err("Instance name must be 1–80 characters".into());
    }
    if !matches!(version.as_str(), "26.4.1" | "26.3" | "1.21.11") {
        return Err(format!("Unsupported version: {version}"));
    }

    let instance = Instance {
        id: Uuid::now_v7().to_string(),
        name,
        version,
        fabric,
    };
    publish(root, &instance).map_err(|e| e.to_string())?;
    Ok(instance)
}

fn publish(root: &Path, instance: &Instance) -> io::Result<()> {
    fs::create_dir_all(root)?;
    let mut file = NamedTempFile::new_in(root)?;
    serde_json::to_writer(&mut file, instance)?;
    file.as_file().sync_all()?;
    file.persist_noclobber(root.join(format!("{}.json", instance.id)))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn duplicate_names_round_trip_newest_first() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("library");
        assert!(list(&root).unwrap().is_empty());
        let first = create(&root, "  Valley\n".into(), "26.3".into(), false).unwrap();
        let second = create(&root, "Valley".into(), "26.4.1".into(), true).unwrap();
        assert_eq!(first.name, "Valley");
        assert_ne!(first.id, second.id);
        assert_eq!(list(&root).unwrap(), [second, first]);
    }

    #[test]
    fn validates_before_writing_and_counts_trimmed_characters() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("library");
        for name in [String::new(), " \t\n".into(), "界".repeat(81)] {
            assert!(create(&root, name, "26.3".into(), false).is_err());
        }
        assert!(create(&root, "Valley".into(), "26.4".into(), false).is_err());
        assert!(!root.exists());
        let name = "界".repeat(80);
        let instance = create(&root, format!(" {name} "), "1.21.11".into(), false).unwrap();
        assert_eq!(instance.name, name);
    }

    #[test]
    fn partial_writes_are_invisible_and_publication_never_overwrites() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let pending = NamedTempFile::new_in(root).unwrap();
        fs::write(pending.path(), b"{").unwrap();
        let original = create(root, "Valley".into(), "26.3".into(), false).unwrap();
        let collision = Instance {
            id: original.id.clone(),
            name: "Other".into(),
            version: "26.4.1".into(),
            fabric: true,
        };
        assert_eq!(
            publish(root, &collision).unwrap_err().kind(),
            io::ErrorKind::AlreadyExists
        );
        assert_eq!(list(root).unwrap(), [original]);
    }
}
