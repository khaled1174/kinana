//! The follow-up after an approved improvement (SPEC «0.9 — اقترح تحسينًا»,
//! «المتابعة»; `docs/0.9-spec-proposal.md` §4).
//!
//! Read only: the skill's saved reports (skill health, §1.2), its metadata
//! and the projects' lock files. Nothing is written, no process is started,
//! and the text of a report is never read: only its time and its outcome.
//!
//! - The reports are split at `approved_at` of the last round. A report
//!   received at that second counts as after.
//! - The two windows have the same length: the shorter of (now − approval)
//!   and [`WINDOW_DAYS`]. Before is `[approval − length, approval)`, after is
//!   `[approval, approval + length]`.
//! - «ساءت» ([`FollowUp::worse`]) is a fixed count rule: at least
//!   [`WORSE_MIN_REPORTS`] reports after, and a higher share of `failed` plus
//!   `partial` after than before.
//! - Projects that hold the skill as a copy that was not activated again
//!   since dist changed are named ([`FollowUp::stale_copies`]). Their
//!   reports may be about the previous version, but they stay in the counts:
//!   a report does not say which copy the agent loaded.

use super::WORSE_MIN_REPORTS;
use crate::skill_health::{self, HealthReport};
use crate::vault::Vault;
use crate::{Error, Result, index, lockfile};
use serde::Serialize;
use std::path::PathBuf;

/// The longest window, in days (SPEC «المتابعة»).
pub const WINDOW_DAYS: u64 = 30;
const DAY: u64 = 86_400;

/// One window's counts.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Window {
    /// Start, `YYYY-MM-DDTHH:MM:SSZ`, included.
    pub from: String,
    /// End, `YYYY-MM-DDTHH:MM:SSZ`: excluded before the approval, included
    /// after it.
    pub to: String,
    pub total: usize,
    pub failed: usize,
    pub partial: usize,
    pub worked: usize,
}

impl Window {
    /// `failed` plus `partial`.
    pub fn not_worked(&self) -> usize {
        self.failed + self.partial
    }
}

/// A project and agent that holds the skill as a copy older than dist.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub struct StaleCopy {
    pub project: PathBuf,
    pub agent: String,
}

/// The follow-up of the last approved round.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FollowUp {
    /// `approved_at` of the last round, as stored.
    pub approved_at: String,
    /// The length of each window, in seconds.
    pub window_seconds: u64,
    pub before: Window,
    pub after: Window,
    /// The «ساءت» notice.
    pub worse: bool,
    /// Sorted by project, then agent.
    pub stale_copies: Vec<StaleCopy>,
}

/// The follow-up of skill `id` at `now` (seconds since the epoch). `None`
/// when the skill has no approved round.
///
/// Errors: those of reading the metadata and the skill health file, and
/// `INVALID_METADATA` when the last round's `approved_at` is not a
/// `YYYY-MM-DDTHH:MM:SSZ` time.
pub fn follow(vault: &Vault, id: &str, now: u64) -> Result<Option<FollowUp>> {
    let meta = crate::edit::read_metadata(vault, id)?;
    let Some(round) = meta
        .improvement
        .as_ref()
        .and_then(|improvement| improvement.rounds.last())
    else {
        return Ok(None);
    };
    let approved = skill_health::parse_utc(&round.approved_at).ok_or_else(|| {
        Error::new(
            "INVALID_METADATA",
            format!("The approval time of the last improvement round is invalid: {id}"),
        )
    })?;
    let registered = skill_health::registered(vault)?;
    let reports: Vec<HealthReport> = skill_health::reports_at(vault, now)?
        .into_iter()
        .filter(|report| report.skill_id == id && registered.contains(&report.project))
        .collect();
    let length = now.saturating_sub(approved).min(WINDOW_DAYS * DAY);
    let start = approved.saturating_sub(length);
    let end = approved.saturating_add(length);
    let before = window(&reports, start, approved, |at| start <= at && at < approved);
    let after = window(&reports, approved, end, |at| approved <= at && at <= end);
    let worse = worse(&before, &after);
    Ok(Some(FollowUp {
        approved_at: round.approved_at.clone(),
        window_seconds: length,
        before,
        after,
        worse,
        stale_copies: stale_copies(vault, id, &registered),
    }))
}

/// The fixed rule for «ساءت»: at least [`WORSE_MIN_REPORTS`] after, and
/// `not_worked / total` after above before. Without any report before, the
/// share before is 0. Compared without division.
pub fn worse(before: &Window, after: &Window) -> bool {
    if after.total < WORSE_MIN_REPORTS {
        return false;
    }
    if before.total == 0 {
        return after.not_worked() > 0;
    }
    after.not_worked() * before.total > before.not_worked() * after.total
}

fn window(reports: &[HealthReport], from: u64, to: u64, inside: impl Fn(u64) -> bool) -> Window {
    let mut counts = Window {
        from: skill_health::format_utc(from),
        to: skill_health::format_utc(to),
        ..Window::default()
    };
    for report in reports {
        // Every saved time was checked when the file was read.
        let Some(at) = skill_health::parse_utc(&report.received_at) else {
            continue;
        };
        if !inside(at) {
            continue;
        }
        counts.total += 1;
        match report.outcome.as_str() {
            "failed" => counts.failed += 1,
            "partial" => counts.partial += 1,
            _ => counts.worked += 1,
        }
    }
    counts
}

/// Registered projects whose lock holds `id` as a copy that `status` sees as
/// stale: dist changed since that copy was activated. A project whose lock
/// cannot be read is left out here; `kinana status` reports it.
fn stale_copies(vault: &Vault, id: &str, registered: &[PathBuf]) -> Vec<StaleCopy> {
    let Ok(root) = index::validate_path(&vault.root) else {
        return Vec::new();
    };
    let mut normalized = vault.clone();
    normalized.root = root;
    let vault = &normalized;
    let mut stale = Vec::new();
    for project in registered {
        let Ok(project) = index::validate_path(project) else {
            continue;
        };
        let Ok(Some(lock)) = lockfile::read(&project) else {
            continue;
        };
        if lockfile::validate_for_connected_vault(&project, vault, &lock).is_err() {
            continue;
        }
        for skill in lock
            .active
            .iter()
            .filter(|skill| skill.id == id && skill.mode == "copy")
        {
            let observed = crate::status::inspect(vault, &project, skill);
            if observed.is_ok_and(|item| item.state == "stale") {
                stale.push(StaleCopy {
                    project: project.clone(),
                    agent: skill.agent.clone(),
                });
            }
        }
    }
    stale.sort();
    stale.dedup();
    stale
}

#[cfg(test)]
mod tests {
    use super::*;

    fn counts(total: usize, not_worked: usize) -> Window {
        Window {
            total,
            failed: not_worked,
            worked: total - not_worked,
            ..Window::default()
        }
    }

    #[test]
    fn worse_needs_enough_reports_and_a_higher_share() {
        // Fewer than three after: never.
        assert!(!worse(&counts(10, 0), &counts(2, 2)));
        // Same share: not worse (1/2 = 2/4).
        assert!(!worse(&counts(2, 1), &counts(4, 2)));
        // Higher share: worse (1/3 < 2/4).
        assert!(worse(&counts(3, 1), &counts(4, 2)));
        // Lower share: not worse.
        assert!(!worse(&counts(4, 3), &counts(4, 1)));
        // Nothing before: any failed or partial after is worse.
        assert!(worse(&counts(0, 0), &counts(3, 1)));
        assert!(!worse(&counts(0, 0), &counts(3, 0)));
        // `partial` counts like `failed`.
        let after = Window {
            total: 3,
            partial: 1,
            worked: 2,
            ..Window::default()
        };
        assert!(worse(&counts(3, 0), &after));
    }
}
