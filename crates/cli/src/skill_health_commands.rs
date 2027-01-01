//! The bodies of `kinana report`, `kinana health` and `kinana show` (0.6:
//! skill health and C18). They live in their own file so that the static
//! check in `crates/core/tests/no_process_or_network.rs` reads all of it
//! (independent review, verification of 8cbb1e8): nothing here starts a
//! program or opens a network connection.
use crate::output;
use kinana_core::improvement::health::PendingState;
use kinana_core::vault::Vault;
use kinana_core::{Error, Result};

fn json_value<T: serde::Serialize>(value: &T) -> Result<serde_json::Value> {
    serde_json::to_value(value).map_err(|e| Error::new("JSON_ERROR", e.to_string()))
}

/// `kinana report`: the project comes from the working folder only.
pub(crate) fn report(
    vault: &Vault,
    input: &kinana_core::skill_health::ReportInput,
    dry_run: bool,
    json: bool,
) -> Result<()> {
    let cwd = std::env::current_dir()?;
    let answer = kinana_core::skill_health::submit(vault, &cwd, input, dry_run)?;
    let report = &answer.report;
    let mut text = format!(
        "{} report {} for {} ({}, {})\nProject: {}",
        if answer.recorded {
            "Recorded"
        } else {
            "Would record"
        },
        report.id,
        report.skill_id,
        report.agent,
        report.outcome,
        kinana_core::names::visible(&report.project.to_string_lossy())
    );
    if !report.withheld.is_empty() {
        text.push_str(&format!(
            "\nWithheld (may hold a secret): {}",
            report.withheld.join(", ")
        ));
    }
    output::emit(&answer, json, &text)
}

/// `kinana health`.
pub(crate) fn health(vault: &Vault, id: &str, with_text: bool, json: bool) -> Result<()> {
    let health = kinana_core::skill_health::health(vault, id, with_text)?;
    let reports = &health.reports;
    let mut text = format!(
        "Skill health for {}\nReports in the last {} days: {} (failed {}, partial {}, worked {})",
        health.skill_id,
        reports.retention_days,
        reports.total,
        reports.by_outcome.failed,
        reports.by_outcome.partial,
        reports.by_outcome.worked
    );
    for level in &health.levels {
        text.push_str(&format!(
            "\nLevel {} for {} in {}",
            level.level,
            level.agent,
            kinana_core::names::visible(&level.project.to_string_lossy())
        ));
    }
    for row in &health.agent_load {
        let rules = row
            .findings
            .iter()
            .map(|finding| finding.rule.id())
            .collect::<Vec<_>>()
            .join(", ");
        text.push_str(&format!(
            "\nAgent load {}: {} ({rules})",
            json_value(&row.agent)?.as_str().unwrap_or_default(),
            json_value(&row.status)?.as_str().unwrap_or_default()
        ));
    }
    text.push_str(&format!(
        "\nevals.json: {}",
        json_value(&health.evals)?["status"]
            .as_str()
            .unwrap_or_default()
    ));
    text.push_str(&format!(
        "\nevals/EVAL.md: {}",
        json_value(&health.eval_guide)?["status"]
            .as_str()
            .unwrap_or_default()
    ));
    if let Some(improvement) = &health.improvement {
        match improvement.pending {
            PendingState::None => {}
            PendingState::Pending => {
                text.push_str("\nImprovement: a proposal is waiting for review in the app")
            }
            PendingState::Stale => text.push_str(
                "\nImprovement: the waiting proposal was made for an earlier version of the skill",
            ),
            PendingState::Unreadable => {
                text.push_str("\nImprovement: the waiting proposals cannot be read")
            }
        }
        if let Some(last) = &improvement.last_round {
            text.push_str(&format!(
                "\nImprovement: {} round(s), last approved {}",
                improvement.rounds, last.approved_at
            ));
        }
        if let Some(gone) = &improvement.no_longer_applies {
            text.push_str(&format!(
                "\n{}: round {}, replacement {} ({})",
                gone.code,
                gone.round + 1,
                gone.edit + 1,
                json_value(&gone.reason)?.as_str().unwrap_or_default()
            ));
        }
        if let Some(follow) = &improvement.follow_up {
            for (label, window) in [("before", &follow.before), ("after", &follow.after)] {
                text.push_str(&format!(
                    "\nReports {label} approval: {} (failed {}, partial {}, worked {})",
                    window.total, window.failed, window.partial, window.worked
                ));
            }
            if follow.worse {
                text.push_str("\nMore failed or partial reports after approval than before");
            }
            for copy in &follow.stale_copies {
                text.push_str(&format!(
                    "\nCopy not activated again since: {} in {}",
                    copy.agent,
                    kinana_core::names::visible(&copy.project.to_string_lossy())
                ));
            }
        }
    }
    output::emit(&health, json, &text)
}

/// `kinana show`, with C18's `agent_load`, an optional field of the contract.
pub(crate) fn show(vault: &Vault, id: &str, json: bool) -> Result<()> {
    let detail = vault.show(id)?;
    let text = format!(
        "{} ({})\nCategory: {}\nHash: {}\n\n{}",
        kinana_core::names::visible(&detail.skill.name),
        detail.skill.id,
        detail.skill.category,
        detail.skill.content_hash,
        // A byte order mark is not part of the text and shows as nothing.
        detail
            .raw_skill_md
            .strip_prefix('\u{feff}')
            .unwrap_or(&detail.raw_skill_md)
    );
    let dir = kinana_core::skill_health::health_skill_dir(vault, id)?;
    let mut value = json_value(&detail)?;
    value["agent_load"] = json_value(&kinana_core::agent_load::check(&dir)?)?;
    output::emit(&value, json, &text)
}
