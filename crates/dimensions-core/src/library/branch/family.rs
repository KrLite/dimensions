use super::Origin;
use crate::library::Instance;
use std::{collections::HashMap, path::Path};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Source {
    pub id: String,
    pub created_name: String,
    pub current_name: Option<String>,
    pub available: bool,
    pub archived: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Member {
    pub id: String,
    pub name: String,
    pub archived: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Family {
    pub origin: Option<Source>,
    pub siblings: Vec<Member>,
    pub children: Vec<Member>,
}

fn member(row: &Instance) -> Member {
    Member {
        id: row.id.clone(),
        name: row.name.clone(),
        archived: row.archived,
    }
}

/// Marks only relationship edges which participate in a cycle. A branch whose
/// source is missing remains a valid historic relationship; no ancestor is
/// required for direct navigation.
fn cyclic(rows: &[Instance]) -> Vec<bool> {
    let positions = rows
        .iter()
        .enumerate()
        .map(|(index, row)| (row.id.as_str(), index))
        .collect::<HashMap<_, _>>();
    let parents = rows
        .iter()
        .map(|row| {
            row.origin()
                .and_then(|origin| positions.get(origin.source_id.as_str()).copied())
        })
        .collect::<Vec<_>>();
    let mut state = vec![0_u8; rows.len()];
    let mut result = vec![false; rows.len()];

    for start in 0..rows.len() {
        if state[start] != 0 {
            continue;
        }
        let mut path = Vec::new();
        let mut next = Some(start);
        while let Some(index) = next {
            if state[index] != 0 {
                if state[index] == 1 {
                    let first = path
                        .iter()
                        .position(|candidate| *candidate == index)
                        .expect("visiting nodes belong to the current path");
                    for &member in &path[first..] {
                        result[member] = true;
                    }
                }
                break;
            }
            state[index] = 1;
            path.push(index);
            next = parents[index];
        }
        for index in path {
            state[index] = 2;
        }
    }
    result
}

fn relation(row: &Instance, cyclic: bool) -> Option<&Origin> {
    (!cyclic).then(|| row.origin()).flatten()
}

/// Returns direct branch navigation for one instance.
///
/// `root` is the data root (the parent of `instances/`). Relationships are
/// matched exclusively by stable instance IDs. Baselines are deliberately not
/// opened or hashed: they govern diff/recovery, not lineage navigation.
pub fn family(root: &Path, id: &str) -> Result<Family, String> {
    let mut rows = super::super::list(&root.join("instances"))?;
    rows.retain(|row| matches!(crate::migration::legacy_player(root, row), Ok(false)));
    let selected = rows
        .iter()
        .position(|row| row.id == id)
        .ok_or_else(|| "Instance is not available".to_string())?;
    let cyclic = cyclic(&rows);
    let selected_origin = relation(&rows[selected], cyclic[selected]);

    let origin = selected_origin.map(|link| {
        let current = rows.iter().find(|row| row.id == link.source_id);
        let archived = current.is_some_and(|row| row.archived);
        let available = current.is_some() && !archived;
        Source {
            id: link.source_id.clone(),
            created_name: link.source_name.clone(),
            current_name: current.map(|row| row.name.clone()),
            available,
            archived,
        }
    });

    let siblings = selected_origin
        .map(|source| {
            rows.iter()
                .enumerate()
                .filter(|(index, row)| {
                    *index != selected
                        && relation(row, cyclic[*index])
                            .is_some_and(|link| link.source_id == source.source_id)
                })
                .map(|(_, row)| member(row))
                .collect()
        })
        .unwrap_or_default();
    let children = rows
        .iter()
        .enumerate()
        .filter(|(index, row)| {
            relation(row, cyclic[*index]).is_some_and(|link| link.source_id == id)
        })
        .map(|(_, row)| member(row))
        .collect();

    Ok(Family {
        origin,
        siblings,
        children,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::{self, Loader, branch};
    use serde_json::Value;
    use std::fs;

    fn instance(root: &Path, name: &str) -> Instance {
        library::create(
            &root.join("instances"),
            name.into(),
            "26.3".into(),
            Loader::Vanilla,
        )
        .unwrap()
    }

    fn child(root: &Path, source: &Instance, name: &str) -> Instance {
        let review = branch::review(root, &source.id).unwrap();
        branch::create(
            root,
            branch::Request {
                source_id: source.id.clone(),
                operation_id: review.operation_id,
                confirmation: review.confirmation,
                name: name.into(),
                world_ids: Vec::new(),
            },
        )
        .unwrap()
    }

    fn record(root: &Path, id: &str) -> std::path::PathBuf {
        root.join("instances").join(format!("{id}.json"))
    }

    fn rewrite(root: &Path, id: &str, edit: impl FnOnce(&mut Value)) {
        let path = record(root, id);
        let mut value: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        edit(&mut value);
        fs::write(path, serde_json::to_vec(&value).unwrap()).unwrap();
    }

    fn ids(rows: &[Member]) -> Vec<&str> {
        rows.iter().map(|row| row.id.as_str()).collect()
    }

    #[test]
    fn deleting_a_source_does_not_delete_or_rewrite_its_branch() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let source = instance(root, "Source");
        let branch = child(root, &source, "Branch");
        let settings = root.join("games").join(&branch.id).join("options.txt");
        fs::write(&settings, b"independent").unwrap();
        let original = fs::read(record(root, &branch.id)).unwrap();
        library::batch_archive(
            &root.join("instances"),
            std::slice::from_ref(&source.id),
            true,
        )
        .unwrap();
        let plan = crate::removal::preview(root, &source.id, None).unwrap();
        crate::removal::delete(root, &source.id, None, &plan.fingerprint, &[]).unwrap();
        assert!(!record(root, &source.id).exists());
        assert_eq!(fs::read(record(root, &branch.id)).unwrap(), original);
        assert_eq!(fs::read(settings).unwrap(), b"independent");
        let origin = family(root, &branch.id).unwrap().origin.unwrap();
        assert_eq!(origin.id, source.id);
        assert!(!origin.available && origin.current_name.is_none());
    }

    #[test]
    fn direct_family_survives_names_groups_archive_removal_and_restore() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let source = instance(root, "Duplicate");
        let unrelated = instance(root, "Duplicate");
        let first = child(root, &source, "Same");
        let second = child(root, &source, "Same");
        let grandchild = child(root, &first, "Nested");

        library::organize(root, std::slice::from_ref(&second.id), "Elsewhere").unwrap();
        library::update(
            &root.join("instances"),
            &source.id,
            "Renamed".into(),
            source.memory_mb,
            false,
            false,
        )
        .unwrap();
        library::batch_archive(
            &root.join("instances"),
            std::slice::from_ref(&second.id),
            true,
        )
        .unwrap();

        let roots = family(root, &source.id).unwrap();
        assert!(roots.origin.is_none());
        assert_eq!(
            ids(&roots.children),
            vec![second.id.as_str(), first.id.as_str()]
        );
        assert!(!roots.children.iter().any(|row| row.id == unrelated.id));
        assert!(!roots.children.iter().any(|row| row.id == grandchild.id));
        assert!(roots.children[0].archived);

        let nested = family(root, &first.id).unwrap();
        assert_eq!(ids(&nested.siblings), vec![second.id.as_str()]);
        assert_eq!(ids(&nested.children), vec![grandchild.id.as_str()]);
        assert_eq!(
            nested.origin,
            Some(Source {
                id: source.id.clone(),
                created_name: "Duplicate".into(),
                current_name: Some("Renamed".into()),
                available: true,
                archived: false,
            })
        );

        library::batch_archive(
            &root.join("instances"),
            std::slice::from_ref(&source.id),
            true,
        )
        .unwrap();
        let archived = family(root, &first.id).unwrap().origin.unwrap();
        assert_eq!(archived.current_name.as_deref(), Some("Renamed"));
        assert!(!archived.available);
        assert!(archived.archived);
        assert_eq!(
            ids(&family(root, &source.id).unwrap().children),
            vec![second.id.as_str(), first.id.as_str()]
        );

        library::batch_archive(
            &root.join("instances"),
            std::slice::from_ref(&source.id),
            false,
        )
        .unwrap();
        assert!(family(root, &first.id).unwrap().origin.unwrap().available);

        library::batch_archive(
            &root.join("instances"),
            std::slice::from_ref(&source.id),
            true,
        )
        .unwrap();
        let preview = crate::removal::preview(root, &source.id, None).unwrap();
        let removed =
            crate::removal::confirm(root, &source.id, None, &preview.fingerprint, &[]).unwrap();
        let missing = family(root, &first.id).unwrap();
        assert_eq!(ids(&missing.siblings), vec![second.id.as_str()]);
        assert_eq!(ids(&missing.children), vec![grandchild.id.as_str()]);
        assert_eq!(
            missing.origin,
            Some(Source {
                id: source.id.clone(),
                created_name: "Duplicate".into(),
                current_name: None,
                available: false,
                archived: false,
            })
        );

        library::update(
            &root.join("instances"),
            &first.id,
            "Independent".into(),
            first.memory_mb,
            false,
            false,
        )
        .unwrap();
        crate::removal::restore(root, &removed.removal_id).unwrap();
        assert_eq!(family(root, &first.id).unwrap().siblings[0].id, second.id);
        assert_eq!(
            family(root, &first.id)
                .unwrap()
                .origin
                .unwrap()
                .current_name
                .as_deref(),
            Some("Renamed")
        );
        assert_eq!(
            family(root, &first.id).unwrap().children[0].id,
            grandchild.id
        );
        assert!(family(root, &first.id).unwrap().origin.unwrap().archived);
    }

    #[test]
    fn damaged_baseline_does_not_retarget_and_invalid_relationships_are_hidden() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let source = instance(root, "Source");
        let same_name = instance(root, "Source");
        let healthy = child(root, &source, "Healthy");

        let value: Value =
            serde_json::from_slice(&fs::read(record(root, &healthy.id)).unwrap()).unwrap();
        let operation = value["branch"]["operation_id"].as_str().unwrap();
        fs::remove_file(root.join("branches").join(operation).join("baseline.json")).unwrap();
        let related = family(root, &healthy.id).unwrap();
        assert_eq!(related.origin.unwrap().id, source.id);
        assert_ne!(same_name.id, source.id);

        let hidden = child(root, &source, "Hidden");
        fs::create_dir_all(root.join("development")).unwrap();
        fs::write(
            root.join("development").join(format!("{}.json", hidden.id)),
            b"invalid",
        )
        .unwrap();
        assert!(family(root, &hidden.id).is_err());
        assert!(family(root, &healthy.id).unwrap().siblings.is_empty());
        assert_eq!(
            ids(&family(root, &source.id).unwrap().children),
            vec![healthy.id.as_str()]
        );
        let unknown = child(root, &source, "Unknown");
        rewrite(root, &unknown.id, |value| {
            value["branch"]["version"] = 99.into()
        });
        assert!(family(root, &unknown.id).unwrap().origin.is_none());
        assert!(
            !family(root, &source.id)
                .unwrap()
                .children
                .iter()
                .any(|row| row.id == unknown.id)
        );

        let self_link = child(root, &source, "Self");
        rewrite(root, &self_link.id, |value| {
            value["branch"]["source_id"] = self_link.id.clone().into()
        });
        assert!(family(root, &self_link.id).unwrap().origin.is_none());

        let corrupt = child(root, &source, "Corrupt");
        rewrite(root, &corrupt.id, |value| {
            value["branch"] = serde_json::json!({"damaged": true})
        });
        assert!(family(root, &corrupt.id).unwrap().origin.is_none());

        let bad_digest = child(root, &source, "Digest");
        rewrite(root, &bad_digest.id, |value| {
            value["branch"]["baseline"] = "damaged".into()
        });
        assert!(family(root, &bad_digest.id).unwrap().origin.is_none());
    }

    #[test]
    fn cycles_are_not_exposed_as_origins_children_or_peers() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let source = instance(root, "Root");
        let a = child(root, &source, "A");
        let b = child(root, &source, "B");
        let c = child(root, &source, "C");
        rewrite(root, &a.id, |value| {
            value["branch"]["source_id"] = b.id.clone().into()
        });
        rewrite(root, &b.id, |value| {
            value["branch"]["source_id"] = c.id.clone().into()
        });
        rewrite(root, &c.id, |value| {
            value["branch"]["source_id"] = a.id.clone().into()
        });

        for row in [&a, &b, &c] {
            let result = family(root, &row.id).unwrap();
            assert!(branch::source_of(root, &row.id).unwrap().is_none());
            assert!(result.origin.is_none());
            assert!(result.siblings.is_empty());
            assert!(result.children.is_empty());
        }
        assert!(family(root, &source.id).unwrap().children.is_empty());
    }
}
