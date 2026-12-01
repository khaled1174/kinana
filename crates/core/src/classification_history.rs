//! The latest skipped classification, stored locally and outside the vault.
use crate::activation_transaction::Snapshot;
use crate::vault::Vault;
use crate::{ClassifyReport, Error, Result, local_state};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, path::PathBuf};

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Skipped {
    pub agent: String,
    pub reason_code: String,
    pub skipped_at: String,
}

fn location(vault: &Vault) -> Result<PathBuf> {
    local_state::vault_scoped_path(vault, "classification-skipped")
}

fn decode(bytes: &[u8]) -> Result<BTreeMap<String, Skipped>> {
    serde_json::from_slice(bytes).map_err(|_| {
        Error::new(
            "CLASSIFICATION_HISTORY_INVALID",
            "Local classification history is invalid",
        )
    })
}

fn bytes(snapshot: &Snapshot) -> Result<&[u8]> {
    snapshot.bytes().ok_or_else(|| {
        Error::new(
            "CLASSIFICATION_HISTORY_INVALID",
            "Local classification history is not a file",
        )
    })
}

pub fn skipped(vault: &Vault, id: &str) -> Result<Option<Skipped>> {
    crate::vault::validate_id(id)?;
    local_state::read(&location(vault)?)?
        .map(|snapshot| decode(bytes(&snapshot)?).map(|mut records| records.remove(id)))
        .transpose()
        .map(Option::flatten)
}

pub(crate) fn save(vault: &Vault, report: &ClassifyReport) -> Result<()> {
    if report.skipped.is_empty() && report.items.is_empty() {
        return Ok(());
    }
    let path = location(vault)?;
    // From reading the record to replacing it (review §3).
    let _lock = local_state::lock(&path)?;
    let prior = local_state::read(&path)?;
    let mut records = match &prior {
        Some(snapshot) => decode(bytes(snapshot)?)?,
        None => BTreeMap::new(),
    };
    let mut changed = false;
    for item in &report.items {
        changed |= records.remove(&item.id).is_some();
    }
    for item in &report.skipped {
        records.insert(
            item.id.clone(),
            Skipped {
                agent: item.agent.clone(),
                reason_code: item.reason_code.clone(),
                skipped_at: item.skipped_at.clone(),
            },
        );
        changed = true;
    }
    if !changed {
        return Ok(());
    }
    let data = serde_json::to_vec(&records).map_err(|_| {
        Error::new(
            "CLASSIFICATION_HISTORY_INVALID",
            "Local classification history could not be encoded",
        )
    })?;
    local_state::write_private(path, prior, data)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{BuildReport, SkippedClassification, TokenEstimate};
    use std::fs;
    #[cfg(unix)]
    use std::os::unix::fs::PermissionsExt;

    fn report(skipped: Vec<SkippedClassification>) -> ClassifyReport {
        ClassifyReport {
            dry_run: false,
            selected: skipped.len(),
            estimated_agent_calls: 0,
            estimated_tokens: TokenEstimate::default(),
            agent_calls: 0,
            items: vec![],
            skipped,
            claude_events: vec![],
            committed: false,
            build: BuildReport::default(),
            warnings: vec![],
            stopped: None,
            providers: vec![],
            pi_confirmation: None,
            auto_approved: None,
        }
    }

    fn skipped(id: &str, reason: &str, at: &str) -> SkippedClassification {
        SkippedClassification {
            id: id.into(),
            agent: "claude".into(),
            reason_code: reason.into(),
            attempts: 1,
            skipped_at: at.into(),
        }
    }

    /// 0.6 (س9): the path and the atomic 0600 write moved to a shared helper.
    /// F5's file name, mode and bytes stay exactly as before.
    #[test]
    fn the_skipped_record_keeps_its_name_mode_and_bytes() {
        let root = std::env::temp_dir()
            .canonicalize()
            .unwrap()
            .join(format!("kinana-f5-{}", std::process::id()));
        fs::create_dir_all(root.join("state")).unwrap();
        fs::create_dir_all(root.join("vault")).unwrap();
        let vault = Vault::new(root.join("vault"), root.join("state/index-v2.db"));
        save(
            &vault,
            &report(vec![
                skipped("ui", "AGENT_REFUSED", "2026-11-28T00:00:00Z"),
                skipped("api", "AGENT_TIMEOUT", "2026-11-28T00:00:01Z"),
            ]),
        )
        .unwrap();
        let scope = blake3::hash(root.join("vault").as_os_str().as_encoded_bytes());
        let file = root.join(format!("state/classification-skipped-{scope}.json"));
        assert_eq!(
            fs::read_to_string(&file).unwrap(),
            concat!(
                r#"{"api":{"agent":"claude","reason_code":"AGENT_TIMEOUT","skipped_at":"2026-11-28T00:00:01Z"},"#,
                r#""ui":{"agent":"claude","reason_code":"AGENT_REFUSED","skipped_at":"2026-11-28T00:00:00Z"}}"#
            )
        );
        #[cfg(unix)]
        assert_eq!(
            fs::metadata(&file).unwrap().permissions().mode() & 0o777,
            0o600
        );
        assert_eq!(
            fs::read_dir(root.join("state")).unwrap().count(),
            1,
            "no staging file is left"
        );
        assert_eq!(skipped_record(&vault, "ui").agent, "claude");
        // A report with nothing skipped and nothing classified writes nothing.
        let before = fs::read(&file).unwrap();
        save(&vault, &report(vec![])).unwrap();
        assert_eq!(fs::read(&file).unwrap(), before);
        let _ = fs::remove_dir_all(&root);
    }

    /// Review §3: F5 shares the skill health file's fix. Two classifications
    /// saving their skipped skills at the same moment both keep them.
    #[test]
    fn two_concurrent_saves_keep_both_records() {
        let root = std::env::temp_dir()
            .canonicalize()
            .unwrap()
            .join(format!("kinana-f5-concurrent-{}", std::process::id()));
        fs::create_dir_all(root.join("state")).unwrap();
        fs::create_dir_all(root.join("vault")).unwrap();
        let vault = Vault::new(root.join("vault"), root.join("state/index-v2.db"));
        std::thread::scope(|scope| {
            for writer in ["a", "b"] {
                let vault = &vault;
                scope.spawn(move || {
                    for round in 0..25 {
                        let id = format!("{writer}{round}");
                        save(
                            vault,
                            &report(vec![skipped(&id, "AGENT_TIMEOUT", "2026-11-28T00:00:00Z")]),
                        )
                        .unwrap_or_else(|error| panic!("{id}: {}", error.code));
                    }
                });
            }
        });
        for writer in ["a", "b"] {
            for round in 0..25 {
                assert!(
                    super::skipped(&vault, &format!("{writer}{round}"))
                        .unwrap()
                        .is_some(),
                    "{writer}{round} was lost"
                );
            }
        }
        assert_eq!(fs::read_dir(root.join("state")).unwrap().count(), 1);
        let _ = fs::remove_dir_all(&root);
    }

    fn skipped_record(vault: &Vault, id: &str) -> Skipped {
        super::skipped(vault, id).unwrap().unwrap()
    }
}
