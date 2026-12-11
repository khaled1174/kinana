//! The optional `improvement` field of `kinana health <id> --json` (SPEC
//! «0.9 — اقترح تحسينًا»; `docs/0.9-spec-proposal.md` §7). Read only.
//!
//! Present only when the skill has at least one approved round. It says how
//! many rounds there are, the last round's approval time and evidence,
//! whether the rounds still apply to the skill's text, and the follow-up
//! ([`super::follow`]), and the state of the waiting proposal
//! ([`super::pending`]).

use super::follow::{self, FollowUp};
use super::{EditFailure, split};
use crate::vault::Vault;
use crate::{Error, Result};
use serde::Serialize;

/// The warning code when the rounds no longer apply (SPEC: shown in the
/// build output, the source update preview and `kinana health --json`).
pub const NO_LONGER_APPLIES: &str = "IMPROVEMENT_NO_LONGER_APPLIES";

/// The last approved round.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct LastRound {
    pub approved_at: String,
    /// As stored: `report:<id>` or `rule:<RULE-ID>`.
    pub evidence: Vec<String>,
}

/// The first replacement that no longer applies. `round` and `edit` count
/// from 0, as stored.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct NoLongerApplies {
    pub code: &'static str,
    pub round: usize,
    pub edit: usize,
    pub reason: EditFailure,
    /// With `reason` `protected_line` only (0.10 item 5): the allow list's
    /// reason word, as in [`super::apply::NoLongerApplies`].
    #[serde(skip_serializing_if = "Option::is_none")]
    pub protected_reason: Option<&'static str>,
}

/// The waiting proposal, as `health` shows it (proposal §7).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PendingState {
    /// No proposal is waiting.
    None,
    /// One is waiting, made on the skill as it is now.
    Pending,
    /// One is waiting, made on an earlier SKILL.md or description
    /// (`IMPROVEMENT_SOURCE_CHANGED`): it cannot be approved.
    Stale,
    /// The local state file of waiting proposals cannot be read
    /// (`IMPROVEMENT_STATE_UNREADABLE`); `health` still answers.
    Unreadable,
}

/// `improvement` in `kinana health --json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct HealthImprovement {
    /// The waiting proposal.
    pub pending: PendingState,
    /// The number of approved rounds; the fields below are present only
    /// when it is not 0.
    pub rounds: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_round: Option<LastRound>,
    /// Whether every round still applies, in order, to the body of the
    /// skill's SKILL.md (the source with the active description), each
    /// replacement passing the allow list again (0.10 item 5), as a build
    /// applies them.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub applies: Option<bool>,
    /// Present when `applies` is false.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub no_longer_applies: Option<NoLongerApplies>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub follow_up: Option<FollowUp>,
}

fn pending_state(vault: &Vault, id: &str) -> PendingState {
    match super::pending::get(vault, id) {
        Ok(None) => PendingState::None,
        Ok(Some(shown)) if shown.stale => PendingState::Stale,
        Ok(Some(_)) => PendingState::Pending,
        Err(_) => PendingState::Unreadable,
    }
}

/// The `improvement` field for skill `id` at `now`, or `None` when no round
/// was approved and no proposal is waiting. Starts no process: the commit
/// of the last approval is not read here (it is in git), the app shows it
/// with the revert preview.
pub fn for_health(vault: &Vault, id: &str, now: u64) -> Result<Option<HealthImprovement>> {
    let detail = vault.read_detail(id)?;
    let pending = pending_state(vault, id);
    let rounds = detail
        .metadata
        .improvement
        .as_ref()
        .map(|improvement| improvement.rounds.as_slice())
        .unwrap_or_default();
    let Some(last) = rounds.last() else {
        return Ok(
            (pending != PendingState::None).then_some(HealthImprovement {
                pending,
                rounds: 0,
                last_round: None,
                applies: None,
                no_longer_applies: None,
                follow_up: None,
            }),
        );
    };
    split(&detail.raw_skill_md).ok_or_else(|| {
        Error::new(
            "INVALID_FRONTMATTER",
            format!("SKILL.md has no closed frontmatter: {id}"),
        )
    })?;
    // The rounds are applied as a build applies them (0.10 item 5): to the
    // source with the active description, each passing the allow list
    // again (0.11 item 8: a round of another source on the source's
    // SKILL.md, without the active description). A description a build
    // would refuse leaves the source's.
    let described = crate::build::described_text(&detail.raw_skill_md, &detail.metadata, id)
        .unwrap_or_else(|_| detail.raw_skill_md.clone());
    // The skill's files as a build reads them (0.10 items 2 and 5); a skill
    // a build cannot read gives none, so a path to a file is not allowed.
    let files =
        crate::build::built_source_payload(&vault.root.join("skills").join(id), &detail.metadata)
            .map(|(payload, _)| super::protected::files_of(&payload.entries))
            .unwrap_or_default();
    let no_longer_applies = super::apply::improved_text(
        &described,
        &super::apply::Source {
            text: &detail.raw_skill_md,
            content_hash: &detail.metadata.content_hash,
        },
        detail.metadata.improvement.as_ref(),
        &files,
    )
    .err()
    .map(|failure| NoLongerApplies {
        code: NO_LONGER_APPLIES,
        round: failure.round,
        edit: failure.index,
        reason: failure.reason,
        protected_reason: failure.protected_reason,
    });
    let follow_up = follow::follow(vault, id, now)?.ok_or_else(|| {
        Error::new(
            "INVALID_METADATA",
            format!("The improvement has rounds but no follow-up: {id}"),
        )
    })?;
    Ok(Some(HealthImprovement {
        pending,
        rounds: rounds.len(),
        last_round: Some(LastRound {
            approved_at: last.approved_at.clone(),
            evidence: last.evidence.clone(),
        }),
        applies: Some(no_longer_applies.is_none()),
        no_longer_applies,
        follow_up: Some(follow_up),
    }))
}
