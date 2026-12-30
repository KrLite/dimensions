use super::{PlayedTarget, edit_lock, load, replace, scan};
use serde::{Deserialize, Serialize};
use std::{cmp::Ordering, io::ErrorKind, path::Path};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Key {
    pub completed_at: u64,
    pub attempt: String,
}

impl Ord for Key {
    fn cmp(&self, other: &Self) -> Ordering {
        (self.completed_at, &self.attempt).cmp(&(other.completed_at, &other.attempt))
    }
}

impl PartialOrd for Key {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Applied {
    Yes,
    No,
}

pub(crate) fn record(
    root: &Path,
    id: &str,
    key: Key,
    target: Option<PlayedTarget>,
) -> Result<Applied, String> {
    let _lock = edit_lock(root).map_err(|e| e.to_string())?;
    let mut record = load(root, id)?;
    super::regular(root, &record.instance)?;
    let newer = match record.settled_attempt.as_ref() {
        Some(previous) => key > *previous,
        None => key.completed_at > record.instance.last_played,
    };
    if !newer {
        return Ok(Applied::No);
    }
    record.instance.last_target = target;
    record.instance.last_played = key.completed_at;
    record.settled_attempt = Some(key);
    replace(root, &root.join(format!("{id}.json")), &record).map_err(|e| e.to_string())?;
    Ok(Applied::Yes)
}

pub(crate) struct ContinueSnapshot {
    pub rows: Vec<super::Instance>,
    pub keys: Vec<Key>,
}

/// Reads effective pin state and settlement ordering in one shared snapshot.
pub(crate) fn continue_snapshot(root: &Path) -> Result<ContinueSnapshot, String> {
    match super::check_root(root) {
        Ok(()) => (),
        Err(error) if error.kind() == ErrorKind::NotFound => {
            return Ok(ContinueSnapshot {
                rows: Vec::new(),
                keys: Vec::new(),
            });
        }
        Err(error) => return Err(error.to_string()),
    }
    super::shared(root, || {
        let mut rows = Vec::new();
        let mut keys = Vec::new();
        let mut latest = (
            super::pin::floor(root).map_err(|error| error.to_string())?,
            None,
        );
        scan(root, |record| {
            if super::regular(root, &record.instance).is_err() {
                return;
            }
            let pinned = record.instance.pinned.then_some(rows.len());
            latest = latest.max((record.pin_order, pinned));
            keys.push(record.settled_attempt.unwrap_or_else(|| Key {
                completed_at: record.instance.last_played,
                attempt: String::new(),
            }));
            rows.push(record.instance);
        })?;
        for row in &mut rows {
            row.pinned = false;
        }
        if let Some(index) = latest.1 {
            rows[index].pinned = true;
        }
        Ok(ContinueSnapshot { rows, keys })
    })
}

pub(crate) fn target_is_latest(
    root: &Path,
    target: &PlayedTarget,
    key: &Key,
) -> Result<bool, String> {
    let mut latest: Option<Key> = None;
    scan(root, |record| {
        if record.instance.last_target.as_ref() != Some(target)
            || super::regular(root, &record.instance).is_err()
        {
            return;
        }
        let candidate = record.settled_attempt.unwrap_or_else(|| Key {
            completed_at: record.instance.last_played,
            attempt: String::new(),
        });
        if latest.as_ref().is_none_or(|current| candidate > *current) {
            latest = Some(candidate);
        }
    })?;
    Ok(latest.as_ref() == Some(key))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::{self, Loader};
    use std::fs;

    fn target(name: &str) -> Option<PlayedTarget> {
        Some(PlayedTarget::Server {
            id: name.into(),
            address: format!("{name}.example"),
        })
    }

    #[test]
    fn delayed_and_duplicate_settlement_never_overwrite_newer_history() {
        let root = tempfile::tempdir().unwrap();
        let row =
            library::create(root.path(), "Game".into(), "26.3".into(), Loader::Vanilla).unwrap();
        let newer = Key {
            completed_at: 20,
            attempt: "b".into(),
        };
        let older = Key {
            completed_at: 10,
            attempt: "a".into(),
        };
        assert_eq!(
            record(root.path(), &row.id, newer.clone(), target("new")).unwrap(),
            Applied::Yes
        );
        assert_eq!(
            record(root.path(), &row.id, older, target("old")).unwrap(),
            Applied::No
        );
        assert_eq!(
            record(root.path(), &row.id, newer, target("duplicate")).unwrap(),
            Applied::No
        );
        let saved = library::lookup(root.path(), &row.id).unwrap();
        assert_eq!(saved.last_played, 20);
        assert_eq!(saved.last_target, target("new"));
    }

    #[test]
    fn same_millisecond_uses_attempt_tie_break_and_legacy_history_wins_ties() {
        let root = tempfile::tempdir().unwrap();
        let row =
            library::create(root.path(), "Game".into(), "26.3".into(), Loader::Vanilla).unwrap();
        let first = Key {
            completed_at: 20,
            attempt: "a".into(),
        };
        let second = Key {
            completed_at: 20,
            attempt: "b".into(),
        };
        assert_eq!(
            record(root.path(), &row.id, first, target("first")).unwrap(),
            Applied::Yes
        );
        assert_eq!(
            record(root.path(), &row.id, second, target("second")).unwrap(),
            Applied::Yes
        );
        assert_eq!(
            library::lookup(root.path(), &row.id).unwrap().last_target,
            target("second")
        );

        let legacy =
            library::create(root.path(), "Old".into(), "26.3".into(), Loader::Vanilla).unwrap();
        let path = root.path().join(format!("{}.json", legacy.id));
        let mut value: serde_json::Value =
            serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        value["last_played"] = 20.into();
        fs::write(&path, serde_json::to_vec(&value).unwrap()).unwrap();
        assert_eq!(
            record(
                root.path(),
                &legacy.id,
                Key {
                    completed_at: 20,
                    attempt: "z".into()
                },
                target("late")
            )
            .unwrap(),
            Applied::No
        );
        assert_eq!(
            library::lookup(root.path(), &legacy.id)
                .unwrap()
                .last_target,
            None
        );
    }
}
