use super::{metadata, scan, stage};
use std::{fs, io, path::Path};

const ORDER: &str = ".pin-order";

// Older libraries keep the entire ordering in the instance records.
pub(super) fn floor(root: &Path) -> io::Result<u64> {
    let path = root.join(ORDER);
    match metadata(&path) {
        Ok(meta) if meta.is_file() => Ok(serde_json::from_slice(&fs::read(path)?)?),
        Ok(_) => Err(io::Error::other("Invalid pin order file")),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(0),
        Err(e) => Err(e),
    }
}

fn highest(root: &Path) -> Result<u64, String> {
    let mut newest = 0;
    scan(root, |record| newest = newest.max(record.pin_order))?;
    Ok(newest)
}

pub(super) fn next(root: &Path) -> Result<u64, String> {
    let saved = floor(root).map_err(|e| e.to_string())?;
    saved
        .max(highest(root)?)
        .checked_add(1)
        .ok_or_else(|| "Pin order exhausted".into())
}

// Under the exclusive library lock, remember only an already committed order.
// If the move fails, the same records still win, including an explicit unpin.
pub(super) fn checkpoint(root: &Path) -> io::Result<()> {
    let newest = highest(root).map_err(io::Error::other)?;
    if newest > floor(root)? {
        stage(root, &newest)?.persist(root.join(ORDER))?;
    }
    Ok(())
}
