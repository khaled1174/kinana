//! 0.9 «اقترح تحسينًا»: the approved rounds in dist, and the approval of a
//! new round (SPEC «0.9 — اقترح تحسينًا», «الحفظ في طبقة المستخدم» and
//! «الاعتماد»; `docs/0.9-spec-proposal.md` §3.7 and §3.9).
//!
//! An approval writes one round to `[improvement]` in `meta/<id>.toml`,
//! and the description, when it changes, through the existing approval of
//! a description; `skills/<id>/` is never written. The rounds are applied
//! when dist is built ([`crate::build`]), all or none.

use super::{
    APPLY_SUBJECT_PREFIX, Edit, EditFailure, Improvement, MAX_CHANGED_LINES, MAX_EDITS,
    MAX_NEW_CHARS, Round, apply_edits, hidden_in_body, split,
};
use crate::{
    BuildReport, Error, Result, SkillMetadata, build, edit, frontmatter, gitlog, vault::Vault,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// The warning, in a build report and in a source update preview, of
/// rounds that no longer apply (SPEC; proposal §3.9).
pub const NO_LONGER_APPLIES: &str = "IMPROVEMENT_NO_LONGER_APPLIES";

/// The replacement `index` of round `round` (both 0-based, as stored) no
/// longer applies, for `reason`; so no round is applied.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct NoLongerApplies {
    pub round: usize,
    pub index: usize,
    pub reason: EditFailure,
    /// With [`EditFailure::ProtectedLine`] only (0.10 item 5): the allow
    /// list's reason word (`forbidden_character`, `code_line`, …), as a
    /// check problem of `IMPROVEMENT_PROTECTED_LINE` names it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub protected_reason: Option<&'static str>,
}

/// Whether the approved rounds of a skill apply to its source now.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum ImprovementStatus {
    /// No round is stored.
    None,
    /// Every round applies; dist carries them.
    Applies,
    /// One replacement no longer applies; dist is built from the source
    /// and the active description (0-based `round` and `index`).
    NoLongerApplies {
        round: usize,
        index: usize,
        reason: EditFailure,
        #[serde(skip_serializing_if = "Option::is_none")]
        protected_reason: Option<&'static str>,
    },
}

impl From<NoLongerApplies> for ImprovementStatus {
    fn from(failure: NoLongerApplies) -> Self {
        Self::NoLongerApplies {
            round: failure.round,
            index: failure.index,
            reason: failure.reason,
            protected_reason: failure.protected_reason,
        }
    }
}

/// Why a replacement failed, as JSON names it (the snake_case of
/// [`EditFailure`]).
pub fn reason_code(reason: EditFailure) -> &'static str {
    match reason {
        EditFailure::Empty => "empty",
        EditFailure::NotFound => "not_found",
        EditFailure::NotUnique => "not_unique",
        EditFailure::Unchanged => "unchanged",
        EditFailure::Overlaps => "overlaps",
        EditFailure::ProtectedLine => "protected_line",
    }
}

/// Why a replacement failed, in words.
pub fn reason_text(reason: EditFailure) -> &'static str {
    match reason {
        EditFailure::Empty => "its text to replace is empty",
        EditFailure::NotFound => "its text is no longer in SKILL.md",
        EditFailure::NotUnique => "its text occurs more than once in SKILL.md",
        EditFailure::Unchanged => "it replaces a text with the same text",
        EditFailure::Overlaps => "it overlaps another replacement",
        EditFailure::ProtectedLine => {
            "applied again to SKILL.md as it is now, it no longer passes the allow list of «اقترح تحسينًا»"
        }
    }
}

/// Why `failure` happened, in words, with the allow list's reason word
/// when it is the allow list (0.10 item 5).
pub fn failure_text(failure: &NoLongerApplies) -> String {
    match failure.protected_reason {
        Some(word) => format!("{} ({word})", reason_text(failure.reason)),
        None => reason_text(failure.reason).to_owned(),
    }
}

/// The line a build report carries for `id` (round and replacement counted
/// from 1 for the reader).
pub fn no_longer_applies_warning(id: &str, failure: &NoLongerApplies) -> String {
    format!(
        "{NO_LONGER_APPLIES}: {id}: round {}, replacement {}: {}. dist was built from the source and the active description; the rounds stay saved",
        failure.round + 1,
        failure.index + 1,
        failure_text(failure)
    )
}

/// The first replacement of `edits` (0-based) that breaks the allow list,
/// and the rule it breaks: `text` is SKILL.md before the round, `body` its
/// body, `after` the body after the round. The one place where a round
/// applied again meets the allow list (0.10 item 5), so a change to the
/// rules or to their inputs is made here once. `files` are the skill's
/// files as the build read them: a path to one of them is allowed, as at
/// the check and the approval (0.10 item 2).
fn allow_list_refusal(
    text: &str,
    body: &str,
    edits: &[Edit],
    after: &str,
    files: &super::protected::Files,
) -> Option<(usize, super::protected::Kind)> {
    super::protected::changes_in(text, body, edits, after, files)
        .first()
        .copied()
}

/// The source the rounds are applied to: its SKILL.md as it is, before the
/// active description, and its `content_hash` (0.11 item 8).
pub(crate) struct Source<'a> {
    pub text: &'a str,
    pub content_hash: &'a str,
}

/// `text` (SKILL.md with the active description already in its
/// frontmatter) with the rounds applied to its body: `Ok(None)` when there
/// is no round, and the failure, with nothing applied, when one replacement
/// of one round fails. `source` is the source `text` was built from.
///
/// 0.10 item 5 (owner, 2026-12-08): each round, applied again, passes the
/// allow list again, on the text it is applied to (SKILL.md with the rounds
/// before it), as at the check and the approval; when a replacement breaks
/// it, that is [`EditFailure::ProtectedLine`] and no round is applied. This
/// runs every time the rounds are applied (build, `status`, `health`, the
/// source update preview), not only after a source update: on an unchanged
/// source it gives the approval's answer, unless the rules changed since
/// (implementer's recommendation, awaiting the owner).
///
/// 0.11 item 8 (H3, owner 2026-12-09: «إعادة فحص الجولات تقرأ SKILL.md
/// المبني من المصدر الجديد بس، بدون الوصف المعتمد»): a round approved on
/// another source than `source` (its `source_hash` differs) passes the
/// allow list on SKILL.md as `source` has it, with the rounds before it,
/// without the active description; so a word the new source dropped is not
/// allowed because the approved description still has it. A round approved
/// on this very source is checked on the text its approval read (with the
/// active description), so it keeps the approval's answer (implementer's
/// reading, awaiting the owner).
pub(crate) fn improved_text(
    text: &str,
    source: &Source<'_>,
    improvement: Option<&Improvement>,
    files: &super::protected::Files,
) -> std::result::Result<Option<String>, NoLongerApplies> {
    let Some(rounds) = improvement
        .map(|improvement| improvement.rounds.as_slice())
        .filter(|rounds| !rounds.is_empty())
    else {
        return Ok(None);
    };
    let (Some((front, body)), Some((source_front, _))) = (split(text), split(source.text)) else {
        return Err(NoLongerApplies {
            round: 0,
            index: 0,
            reason: EditFailure::NotFound,
            protected_reason: None,
        });
    };
    let mut body = body.to_owned();
    for (number, round) in rounds.iter().enumerate() {
        let after = apply_edits(&body, &round.edits).map_err(|error| NoLongerApplies {
            round: number,
            index: error.index,
            reason: error.reason,
            protected_reason: None,
        })?;
        let known_front = if round.source_hash == source.content_hash {
            front
        } else {
            source_front
        };
        if let Some((index, kind)) = allow_list_refusal(
            &format!("{known_front}{body}"),
            &body,
            &round.edits,
            &after,
            files,
        ) {
            return Err(NoLongerApplies {
                round: number,
                index,
                reason: EditFailure::ProtectedLine,
                protected_reason: Some(kind.reason()),
            });
        }
        body = after;
    }
    Ok(Some(format!("{front}{body}")))
}

/// Whether the rounds stored for `id` apply to its source now. Read only.
pub fn status(vault: &Vault, id: &str) -> Result<ImprovementStatus> {
    let meta = edit::read_metadata(vault, id)?;
    status_of(vault, &meta)
}

fn status_of(vault: &Vault, meta: &SkillMetadata) -> Result<ImprovementStatus> {
    if meta
        .improvement
        .as_ref()
        .is_none_or(|improvement| improvement.rounds.is_empty())
    {
        return Ok(ImprovementStatus::None);
    }
    let (_, failure) =
        build::built_source_payload(&vault.root.join("skills").join(&meta.id), meta)?;
    Ok(failure.map_or(ImprovementStatus::Applies, Into::into))
}

/// The largest built SKILL.md an approval writes (proposal §3.1, 1 MiB).
pub const MAX_SKILL_BYTES: usize = 1024 * 1024;

/// What the user approves: the replacements in SKILL.md's body (each `old`
/// exactly once in the body built now), the description, when it changes,
/// and the verified evidence, as `report:<id>` or `rule:<RULE-ID>`.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct RoundInput {
    #[serde(default)]
    pub edits: Vec<Edit>,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub evidence: Vec<String>,
}

/// The state a preview was made from; [`commit_round`] writes only while
/// the skill is still in it (`IMPROVEMENT_PREVIEW_CHANGED` otherwise).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Expected {
    /// blake3 of the bytes of `meta/<id>.toml`, `blake3:<hex>`.
    pub meta: String,
    /// `content_hash` of `skills/<id>/`, as meta records it.
    pub content_hash: String,
    /// blake3 of SKILL.md as a build makes it now, `blake3:<hex>`.
    pub built: String,
}

/// What [`commit_round`] did.
#[derive(Debug, Clone, Serialize)]
pub struct ApplyReport {
    pub id: String,
    /// The request changes nothing (no replacement, and the description, if
    /// any, is the active one): nothing was written.
    pub changed: bool,
    pub committed: bool,
    /// The commit `Apply improvement for <id>`, when one was made.
    pub commit: Option<String>,
    /// The round written to `[improvement]`.
    pub round: Option<Round>,
    pub description_changed: bool,
    pub built: BuildReport,
    /// Written and committed, but a derived file was not refreshed (the
    /// manual copy or the index); `kinana build` finishes it.
    pub warnings: Vec<String>,
}

fn digest(bytes: &[u8]) -> String {
    format!("blake3:{}", blake3::hash(bytes).to_hex())
}

fn skill_md(payload: &build::ActivationPayload) -> Result<&[u8]> {
    payload
        .entries
        .iter()
        .find(|entry| entry.relative == std::path::Path::new("SKILL.md"))
        .and_then(|entry| entry.bytes.as_deref())
        .ok_or_else(|| Error::new("INVALID_FRONTMATTER", "Missing regular SKILL.md"))
}

/// SKILL.md as a build makes it from `meta`, and why the rounds were left
/// out when one no longer applies.
fn built(vault: &Vault, meta: &SkillMetadata) -> Result<(String, Option<NoLongerApplies>)> {
    let (text, failure, _) = built_with_files(vault, meta)?;
    Ok((text, failure))
}

/// [`built`], and the files of the skill as the build read them (0.10 item
/// 2: the approval asks the folder again).
fn built_with_files(
    vault: &Vault,
    meta: &SkillMetadata,
) -> Result<(String, Option<NoLongerApplies>, super::protected::Files)> {
    let (payload, failure) =
        build::built_source_payload(&vault.root.join("skills").join(&meta.id), meta)?;
    let text = std::str::from_utf8(skill_md(&payload)?)
        .map_err(|error| Error::new("INVALID_FRONTMATTER", error.to_string()))?
        .to_owned();
    Ok((text, failure, super::protected::files_of(&payload.entries)))
}

/// SKILL.md of `id` as a build makes it now: what a preview shows as the
/// text before. Read only.
pub fn built_skill(vault: &Vault, id: &str) -> Result<String> {
    let meta = edit::read_metadata(vault, id)?;
    Ok(built(vault, &meta)?.0)
}

/// The state of `id` now, for a preview to bind. Read only.
pub fn expected(vault: &Vault, id: &str) -> Result<Expected> {
    let (meta, bytes) = edit::read_snapshot(vault, id)?;
    expected_of(vault, &meta, &bytes)
}

fn expected_of(vault: &Vault, meta: &SkillMetadata, bytes: &[u8]) -> Result<Expected> {
    Ok(Expected {
        meta: digest(bytes),
        content_hash: meta.content_hash.clone(),
        built: digest(built(vault, meta)?.0.as_bytes()),
    })
}

fn edit_invalid(index: usize, reason: &str) -> Error {
    Error::decision(
        "IMPROVEMENT_EDIT_INVALID",
        format!("Replacement {}: {reason}; nothing was written", index + 1),
    )
}

fn invalid_text(what: &str) -> Error {
    Error::decision(
        "DESCRIPTION_INVALID_TEXT",
        format!("{what} has a control, hidden or reordering character; nothing was written"),
    )
}

fn protected(which: &str, kind: super::protected::Kind) -> Error {
    let what = match kind {
        super::protected::Kind::Character => {
            "holds, or touches a line that holds, one of ` $ | < > \\ &"
        }
        super::protected::Kind::CodeLine => {
            "touches a code line (a fenced block, a line indented four spaces or a tab, or a command Claude Code runs)"
        }
        super::protected::Kind::Nfkc => {
            "has a word that Unicode NFKC changes (a full-width letter, a ligature, … or a no-break space)"
        }
        super::protected::Kind::NewWord => {
            "makes a word with / @ or =, or with . or : between two letters or digits, that SKILL.md does not already have and that is not the path of a file in the skill's folder"
        }
        super::protected::Kind::MixedScript => {
            "makes a word that SKILL.md does not have and that mixes two writing systems (UTS #39)"
        }
        super::protected::Kind::NewSymbol => {
            "holds punctuation or a symbol outside ASCII that SKILL.md does not already hold"
        }
    };
    Error::decision(
        super::protected::PROTECTED_LINE,
        format!("{which} {what}; «اقترح تحسينًا» never approves it; nothing was written"),
    )
}

fn valid_evidence(item: &str) -> bool {
    let valid = |rest: &str| {
        !rest.is_empty()
            && rest.len() <= 200
            && rest
                .chars()
                .all(|character| character.is_ascii_alphanumeric() || "-_.:".contains(character))
    };
    item.strip_prefix("report:").is_some_and(valid) || item.strip_prefix("rule:").is_some_and(valid)
}

/// The limits and the replacement rule again, whatever the caller checked:
/// the body after `edits`, applied to `body`, the body of `text`, in a
/// skill whose folder holds `files`.
fn checked_body(
    text: &str,
    body: &str,
    edits: &[Edit],
    files: &super::protected::Files,
) -> Result<String> {
    if edits.len() > MAX_EDITS {
        return Err(Error::decision(
            "IMPROVEMENT_EDIT_INVALID",
            format!(
                "{} replacements; at most {MAX_EDITS} are approved at once; nothing was written",
                edits.len()
            ),
        ));
    }
    for (index, edit) in edits.iter().enumerate() {
        if edit.new.chars().count() > MAX_NEW_CHARS {
            return Err(edit_invalid(
                index,
                &format!("the new text has more than {MAX_NEW_CHARS} characters"),
            ));
        }
        if hidden_in_body(&edit.new) {
            return Err(invalid_text(&format!("Replacement {}", index + 1)));
        }
    }
    let after = apply_edits(body, edits)
        .map_err(|error| edit_invalid(error.index, reason_text(error.reason)))?;
    if let Some(index) = super::lone_carriage_return_at_seam(body, edits) {
        return Err(invalid_text(&format!("Replacement {}", index + 1)));
    }
    // Refused outright, whatever was ticked (owner, 2026-12-06, second S3
    // decision: the allow list).
    if let Some((index, kind)) =
        super::protected::changes_in(text, body, edits, &after, files).first()
    {
        return Err(protected(&format!("Replacement {}", index + 1), *kind));
    }
    // Counted as the check counts them (proposal §3.1): a line diff of the
    // body, so what a preview shows as approvable is what is written.
    match super::diff::changed_lines(body, &after) {
        Some(lines) if lines <= MAX_CHANGED_LINES => Ok(after),
        lines => Err(Error::decision(
            "IMPROVEMENT_EDIT_INVALID",
            format!(
                "{} lines added and removed; at most {MAX_CHANGED_LINES}; nothing was written",
                lines.map_or_else(|| "More than 1024".to_owned(), |lines| lines.to_string())
            ),
        )),
    }
}

/// The prepared approval of `input` on `meta`: the updated metadata and the
/// built SKILL.md before and after, or `None` when it changes nothing.
struct Prepared {
    updated: SkillMetadata,
    round: Round,
    description_changed: bool,
    after: String,
}

fn prepare(
    vault: &Vault,
    meta: &SkillMetadata,
    input: &RoundInput,
    approved_at: impl FnOnce() -> Result<String>,
) -> Result<Option<Prepared>> {
    let (before, failure, files) = built_with_files(vault, meta)?;
    if let Some(failure) = failure {
        return Err(Error::decision(
            NO_LONGER_APPLIES,
            format!(
                "The improvement approved earlier no longer applies (round {}, replacement {}: {}); revert it before approving another",
                failure.round + 1,
                failure.index + 1,
                failure_text(&failure)
            ),
        ));
    }
    let (front, body) = split(&before)
        .ok_or_else(|| Error::new("INVALID_FRONTMATTER", "SKILL.md has no closed frontmatter"))?;
    let improved_body = checked_body(&before, body, &input.edits, &files)?;
    let source =
        frontmatter::read_skill(&vault.root.join("skills").join(&meta.id).join("SKILL.md"))?;
    let active = match meta.description.active.as_str() {
        "improved" => meta.description.improved.clone().unwrap_or_default(),
        _ => source.description.clone(),
    };
    let description = input
        .description
        .as_ref()
        .filter(|description| **description != active);
    if let Some(description) = description {
        if description.trim().is_empty() || description.chars().count() > 1024 {
            return Err(Error::decision(
                "UNAPPROVED_DESCRIPTION",
                "The description must have 1–1024 characters; nothing was written",
            ));
        }
        if description.chars().any(char::is_control)
            || crate::description_support::has_direction_control(description)
        {
            return Err(invalid_text("The description"));
        }
        if !build::description_fits(&before, description) {
            return Err(Error::decision(
                "DESCRIPTION_DOES_NOT_FIT",
                "The description does not read back unchanged from SKILL.md's frontmatter; nothing was written",
            ));
        }
        if let Some(kind) =
            super::protected::description_change_in(&before, &active, description, &files)
        {
            return Err(protected("The description", kind));
        }
    }
    if input.edits.is_empty() && description.is_none() {
        return Ok(None);
    }
    if input.evidence.is_empty() {
        return Err(Error::decision(
            "EVIDENCE_MISSING",
            "An approved improvement needs its verified evidence; nothing was written",
        ));
    }
    if let Some(item) = input.evidence.iter().find(|item| !valid_evidence(item)) {
        return Err(Error::decision(
            "EVIDENCE_MISSING",
            format!(
                "Evidence must be report:<id> or rule:<ID>, not {}; nothing was written",
                crate::names::visible(item)
            ),
        ));
    }
    let approved_at = approved_at()?;
    let mut updated = meta.clone();
    updated.description.original = source.description.clone();
    if let Some(description) = description {
        // The existing approval of a description (review.rs): the improved
        // text, active, with its approval time. Never the automatic one.
        updated.description.improved = Some(description.clone());
        updated.description.active = "improved".into();
        updated.description.approved_at = Some(approved_at.clone());
    }
    let mut round = Round {
        approved_at,
        source_hash: meta.content_hash.clone(),
        before: digest(before.as_bytes()),
        after: String::new(),
        evidence: input.evidence.clone(),
        edits: input.edits.clone(),
    };
    let mut improvement = updated.improvement.clone().unwrap_or_default();
    improvement.rounds.push(round.clone());
    updated.improvement = Some(improvement);
    // The text a build writes, which must be the replacements shown.
    let (after, failure) = built(vault, &updated)?;
    let expected_after = format!(
        "{}{improved_body}",
        split(&after).map_or(front, |(front, _)| front)
    );
    if failure.is_some() || after != expected_after {
        return Err(Error::new(
            "IMPROVEMENT_EDIT_INVALID",
            "The built SKILL.md differs from the replacements shown; nothing was written",
        ));
    }
    if after.len() > MAX_SKILL_BYTES {
        return Err(Error::decision(
            "IMPROVEMENT_EDIT_INVALID",
            "SKILL.md would be larger than 1 MiB; nothing was written",
        ));
    }
    if frontmatter::parse_skill(&after)?.name != source.name {
        return Err(Error::decision(
            "IMPROVEMENT_EDIT_INVALID",
            "The skill name would change; nothing was written",
        ));
    }
    round.after = digest(after.as_bytes());
    if let Some(improvement) = updated.improvement.as_mut()
        && let Some(last) = improvement.rounds.last_mut()
    {
        *last = round.clone();
    }
    Ok(Some(Prepared {
        updated,
        round,
        description_changed: description.is_some(),
        after,
    }))
}

/// SKILL.md as a build would make it once `input` is approved, for the
/// preview: [`commit_round`] writes exactly this, or refuses. Read only.
pub fn after_text(vault: &Vault, id: &str, input: &RoundInput) -> Result<String> {
    let meta = edit::read_metadata(vault, id)?;
    match prepare(vault, &meta, input, crate::import::timestamp)? {
        Some(prepared) => Ok(prepared.after),
        None => Ok(built(vault, &meta)?.0),
    }
}

/// The build's own check of the round, for the preview (owner, 2026-12-08,
/// decision أ): what [`commit_round`] stages, planned with the same
/// `build::preview` the approval's build runs before staging (the risky
/// stage outside agent folders and activation links, `RISKY_STAGE_EXPOSED`).
/// Read only; the approval checks it again.
pub(crate) fn build_check(vault: &Vault, id: &str, input: &RoundInput) -> Result<()> {
    let meta = edit::read_metadata(vault, id)?;
    let Some(prepared) = prepare(vault, &meta, input, crate::import::timestamp)? else {
        return Ok(());
    };
    build::preview(
        vault,
        &[id.to_owned()],
        &BTreeMap::from([(id.to_owned(), prepared.updated)]),
    )
    .map(|_| ())
}

/// Approves one round of «اقترح تحسينًا» (SPEC «الاعتماد»; proposal §3.7).
///
/// Writes only while `id` is in the state `expected` names
/// (`IMPROVEMENT_PREVIEW_CHANGED` otherwise), and only replacements that
/// apply and stay inside the owner's limits, whatever the caller checked.
/// Writes one round to `[improvement]`, the description, when it changes,
/// as an approved one (`auto_approve_descriptions` plays no part), and
/// rebuilds dist (and the manual copy), in one commit `Apply improvement
/// for <id>` that `undo` reverts. A request that changes nothing writes
/// nothing. Called from the app's bridge only; no CLI command writes it.
pub fn commit_round(
    vault: &Vault,
    id: &str,
    input: &RoundInput,
    expected: &Expected,
) -> Result<ApplyReport> {
    commit_round_expecting(vault, id, input, expected, None)
}

/// [`commit_round`], and when `after` is given (blake3 of SKILL.md as the
/// preview showed it after the proposal, `blake3:<hex>`), it writes only
/// those bytes (`i4`): `IMPROVEMENT_PREVIEW_CHANGED` otherwise.
pub fn commit_round_expecting(
    vault: &Vault,
    id: &str,
    input: &RoundInput,
    expected: &Expected,
    after: Option<&str>,
) -> Result<ApplyReport> {
    crate::vault::validate_id(id)?;
    let _state_guard = crate::state::write_guard(&vault.index_path, false)?;
    let (meta, bytes) = edit::read_snapshot(vault, id)?;
    let changed = || {
        Error::decision(
            "IMPROVEMENT_PREVIEW_CHANGED",
            "The skill, its metadata or its built SKILL.md changed after the preview; review a new preview",
        )
    };
    // The source on disk first: a changed SKILL.md is a changed preview,
    // not a hash error.
    if digest(&bytes) != expected.meta
        || meta.content_hash != expected.content_hash
        || crate::hash::hash_directory(&vault.root.join("skills").join(id))?
            != expected.content_hash
        || expected_of(vault, &meta, &bytes)? != *expected
    {
        return Err(changed());
    }
    let previous = meta.description.approved_at.clone();
    let mut report = ApplyReport {
        id: id.into(),
        changed: false,
        committed: false,
        commit: None,
        round: None,
        description_changed: false,
        built: BuildReport::default(),
        warnings: Vec::new(),
    };
    let Some(prepared) = prepare(vault, &meta, input, || {
        crate::review::fresh_timestamp(previous.as_deref())
    })?
    else {
        return Ok(report);
    };
    if after.is_some_and(|after| digest(prepared.after.as_bytes()) != after) {
        return Err(changed());
    }
    let manual = build::manual_cache_ids(vault)?;
    let result = edit::apply_checked(
        vault,
        &BTreeMap::from([(id.to_owned(), prepared.updated)]),
        &BTreeMap::from([(id.to_owned(), bytes)]),
        &format!("{APPLY_SUBJECT_PREFIX}{id}"),
        false,
    )?;
    report.changed = true;
    report.committed = result.committed;
    report.commit = Some(gitlog::head(&vault.root)?);
    report.round = Some(prepared.round);
    report.description_changed = prepared.description_changed;
    report.built = result.built;
    if manual.iter().any(|manual| manual == id)
        && let Err(error) = build::refresh_manual_cache(vault, &[id.to_owned()])
    {
        report.warnings.push(format!(
            "Approved and committed, but the manual copy was not refreshed: {error}. Run kinana build"
        ));
    }
    Ok(report)
}
