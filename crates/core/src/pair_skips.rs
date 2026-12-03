//! "Skip" decisions on overlap pairs (0.6 V2, open question 8 answer A).
//!
//! Stored in the private local state next to the index ([`crate::local_state`]),
//! outside the vault and Git, and never synced. A pair is identified by its two
//! skill IDs in sorted order, so the order the IDs are given in does not
//! matter. The record keeps the content hash of each skill when it was
//! skipped: once either skill's content changes the skip no longer applies and
//! the suggestion returns, because the new content may overlap differently.
use crate::activation_transaction::Snapshot;
use crate::vault::{self, Vault};
use crate::{Error, Result, local_state};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;

const FILE_PREFIX: &str = "pair-skipped";

/// A skipped pair that still applies: both skills exist with the content
/// they had when the pair was skipped.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct SkippedPair {
    /// The two IDs in sorted order.
    pub skill_ids: [String; 2],
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct Record {
    /// Content hashes in the order of the sorted IDs.
    content_hashes: [String; 2],
}

/// The order-independent identity of a pair: its two IDs, sorted.
pub fn pair_key(left: &str, right: &str) -> Result<[String; 2]> {
    vault::validate_id(left)?;
    vault::validate_id(right)?;
    if left == right {
        return Err(Error::new(
            "PAIR_SKIP_INVALID",
            "A pair needs two different skills",
        ));
    }
    Ok(if left < right {
        [left.into(), right.into()]
    } else {
        [right.into(), left.into()]
    })
}

/// The skipped pairs that still apply, in ID order. Records whose skills
/// changed or no longer exist are ignored, never shown.
pub fn skipped(vault: &Vault) -> Result<Vec<SkippedPair>> {
    let path = location(vault)?;
    let Some(snapshot) = local_state::read(&path)? else {
        return Ok(vec![]);
    };
    let records = decode(&snapshot)?;
    if records.is_empty() {
        return Ok(vec![]);
    }
    let hashes = content_hashes(vault)?;
    Ok(records
        .into_iter()
        .filter_map(|(key, record)| {
            let ids = split(&key)?;
            current(&hashes, &ids, &record).then_some(SkippedPair { skill_ids: ids })
        })
        .collect())
}

/// Record that the user judged the two skills different. Both must exist in
/// the vault; their current content hashes are read from the vault itself.
/// Records that no longer apply are dropped in the same write.
pub fn skip(vault: &Vault, left: &str, right: &str) -> Result<()> {
    let ids = pair_key(left, right)?;
    let hashes = content_hashes(vault)?;
    let record = Record {
        content_hashes: [hash_of(&hashes, &ids[0])?, hash_of(&hashes, &ids[1])?],
    };
    update(vault, |records| {
        records.retain(|key, kept| split(key).is_some_and(|k| current(&hashes, &k, kept)));
        records.insert(join(&ids), record);
    })
}

/// Show a skipped pair again. Removing a pair that is not skipped is not an
/// error and writes nothing.
pub fn restore(vault: &Vault, left: &str, right: &str) -> Result<()> {
    let ids = pair_key(left, right)?;
    let path = location(vault)?;
    let Some(snapshot) = local_state::read(&path)? else {
        return Ok(());
    };
    if !decode(&snapshot)?.contains_key(&join(&ids)) {
        return Ok(());
    }
    update(vault, |records| {
        records.remove(&join(&ids));
    })
}

fn update(vault: &Vault, change: impl FnOnce(&mut BTreeMap<String, Record>)) -> Result<()> {
    let path = location(vault)?;
    let _writing = local_state::writing(vault, FILE_PREFIX)?;
    let prior = local_state::read(&path)?;
    let mut records = match &prior {
        Some(snapshot) => decode(snapshot)?,
        None => BTreeMap::new(),
    };
    change(&mut records);
    let data = serde_json::to_vec(&records)
        .map_err(|_| invalid("The local record of skipped pairs could not be encoded"))?;
    local_state::write_private(path, prior, data)
}

fn location(vault: &Vault) -> Result<PathBuf> {
    local_state::vault_scoped_path(vault, FILE_PREFIX)
}

fn decode(snapshot: &Snapshot) -> Result<BTreeMap<String, Record>> {
    let bytes = snapshot
        .bytes()
        .ok_or_else(|| invalid("The local record of skipped pairs is not a file"))?;
    serde_json::from_slice(bytes)
        .map_err(|_| invalid("The local record of skipped pairs is invalid"))
}

fn invalid(message: &str) -> Error {
    Error::new("PAIR_SKIPS_INVALID", message)
}

fn content_hashes(vault: &Vault) -> Result<BTreeMap<String, String>> {
    Ok(vault
        .records()?
        .into_iter()
        .map(|record| (record.id, record.content_hash))
        .collect())
}

fn hash_of(hashes: &BTreeMap<String, String>, id: &str) -> Result<String> {
    hashes.get(id).cloned().ok_or_else(|| {
        Error::new(
            "SKILL_NOT_FOUND",
            format!("No skill with ID '{id}' exists in the vault"),
        )
    })
}

fn current(hashes: &BTreeMap<String, String>, ids: &[String; 2], record: &Record) -> bool {
    ids.iter()
        .zip(&record.content_hashes)
        .all(|(id, hash)| hashes.get(id) == Some(hash))
}

// Skill IDs never contain '+', so the joined key is unambiguous.
fn join(ids: &[String; 2]) -> String {
    format!("{}+{}", ids[0], ids[1])
}

fn split(key: &str) -> Option<[String; 2]> {
    let (left, right) = key.split_once('+')?;
    pair_key(left, right)
        .ok()
        .filter(|ids| ids[0] == left && ids[1] == right)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_key_is_the_sorted_ids_and_rejects_unsafe_or_equal_ids() {
        assert_eq!(
            pair_key("ui-review", "api-review").unwrap(),
            pair_key("api-review", "ui-review").unwrap()
        );
        assert_eq!(join(&pair_key("b", "a").unwrap()), "a+b");
        assert_eq!(split("a+b"), Some(["a".into(), "b".into()]));
        assert_eq!(split("b+a"), None, "a stored key is always sorted");
        assert_eq!(split("a+b+c"), None);
        assert_eq!(pair_key("a", "a").unwrap_err().code, "PAIR_SKIP_INVALID");
        assert_eq!(pair_key("../x", "a").unwrap_err().code, "INVALID_SKILL_ID");
        assert_eq!(pair_key("a+b", "c").unwrap_err().code, "INVALID_SKILL_ID");
    }
}
