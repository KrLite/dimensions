//! Home's continue-card selection and click-time stale-reference checks.
//!
//! A world destination is only a stable physical ID. Revalidation deliberately
//! does not grant direct-play authority; callers must pass it through the world
//! resolution and confirmation flow before launching.

use crate::{accounts, library, migration, server_book, world_index};
use std::path::Path;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ContinueTarget {
    pub instance_id: String,
    pub account_id: Option<String>,
    pub name: Option<String>,
    pub destination: Destination,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Destination {
    Instance,
    World {
        world_id: String,
    },
    Server {
        server_id: String,
        address: String,
        configured_instance_id: Option<String>,
        configured_account_id: Option<String>,
    },
}

fn ordinary(root: &Path, row: &library::Instance) -> bool {
    !row.archived && matches!(migration::legacy_player(root, row), Ok(false))
}

fn selected_account(accounts: &accounts::Accounts) -> Option<String> {
    accounts.selected.clone().filter(|selected| {
        accounts
            .profiles
            .iter()
            .any(|profile| &profile.id == selected)
    })
}

/// Selects the home continue card without changing launch history.
///
/// The effective pinned ordinary instance wins. Otherwise this chooses the
/// newest successfully settled ordinary instance. Missing or unverifiable
/// world/server evidence is intentionally reduced to an instance destination.
/// A damaged server book is local to server evidence and never fails this read.
pub fn select(root: &Path) -> Result<Option<ContinueTarget>, String> {
    let instance_root = root.join("instances");
    let snapshot = library::settlement::continue_snapshot(&instance_root)?;
    let rows = snapshot.rows;
    if rows.is_empty() {
        return Ok(None);
    }
    let accounts = accounts::list(root)?;
    let account_id = selected_account(&accounts);
    if let Some(row) = rows.iter().find(|row| row.pinned && ordinary(root, row)) {
        return Ok(Some(ContinueTarget {
            instance_id: row.id.clone(),
            account_id,
            name: None,
            destination: Destination::Instance,
        }));
    }

    let Some((row, _)) = rows
        .iter()
        .zip(&snapshot.keys)
        .filter(|(row, _)| row.last_played > 0 && ordinary(root, row))
        .max_by(|(a, a_key), (b, b_key)| a_key.cmp(b_key).then_with(|| a.id.cmp(&b.id)))
    else {
        return Ok(None);
    };

    let mut target = ContinueTarget {
        instance_id: row.id.clone(),
        account_id,
        name: None,
        destination: Destination::Instance,
    };
    match &row.last_target {
        Some(library::PlayedTarget::World(world_id))
            if let Ok(folder) = world_index::locate(root, row, world_id) =>
        {
            let game = crate::preferences::games_path_read_only(root)
                .map_err(|e| e.to_string())?
                .join(&row.id);
            target.name = Some(
                crate::worlds::level_name(&game.join("saves").join(&folder).join("level.dat"))
                    .unwrap_or(folder),
            );
            target.destination = Destination::World {
                world_id: world_id.clone(),
            };
        }
        Some(library::PlayedTarget::Server { id, address }) => {
            if let Some(server) = server_destination(
                root,
                &rows,
                row,
                &accounts,
                target.account_id.as_deref(),
                id,
                address,
            ) {
                return Ok(Some(server));
            }
        }
        _ => (),
    }
    Ok(Some(target))
}

fn server_destination(
    root: &Path,
    rows: &[library::Instance],
    recent: &library::Instance,
    accounts: &accounts::Accounts,
    selected_account: Option<&str>,
    id: &str,
    address: &str,
) -> Option<ContinueTarget> {
    if server_book::canonical_address(address).as_deref() != Some(address) {
        return None;
    }
    let resolved = server_book::resolve_snapshot(
        root,
        id,
        rows,
        accounts,
        None,
        None,
        Some((&recent.id, selected_account)),
    )
    .ok()?;
    if resolved.target.address != address {
        return None;
    }
    Some(ContinueTarget {
        instance_id: resolved.target.instance_id,
        account_id: Some(resolved.target.account_id),
        name: Some(resolved.name),
        destination: Destination::Server {
            server_id: id.into(),
            address: resolved.target.address,
            configured_instance_id: resolved.configured_instance_id,
            configured_account_id: resolved.configured_account_id,
        },
    })
}

/// Recompute the effective target from a single fresh snapshot. An address,
/// binding, effective pin or account change invalidates the displayed action.
pub fn revalidate(root: &Path, target: &ContinueTarget) -> Result<ContinueTarget, String> {
    select(root)?
        .filter(|current| current.account_id.is_some() && current == target)
        .ok_or_else(|| "Continue target changed. Refresh the library.".into())
}

#[cfg(test)]
mod tests;
