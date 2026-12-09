//! The preview, the approval and the discarding of the waiting proposal of
//! «اقترح تحسينًا» (proposal §3.6–§3.8; SPEC «الاعتماد»). App only: no CLI
//! command calls this module (`a1`).
//!
//! The preview checks the saved reply again, from the start, on the skill
//! as it is now ([`check::check`]), and returns a `preview_token` that binds
//! what it showed: the bytes the approval writes, the state it was made on,
//! the result of every piece of evidence, the audit before and after, the
//! projects that see the change at once (linked) or stay on the old copy,
//! and whether the «أسوأ» box was shown. The approval does all of it again
//! and writes only when the token is the same.

use super::apply::{self, ApplyReport, Expected, RoundInput};
use super::check::{self, Checked, Target};
use super::pending;
use crate::lockfile;
use crate::vault::Vault;
use crate::{Error, Result, index, skill_health};
use serde::Serialize;
use std::path::PathBuf;

/// The audit is worse and the box «أفهم أن الفحص صار أسوأ» was not ticked.
pub const AUDIT_WORSE_UNCONFIRMED: &str = "IMPROVEMENT_AUDIT_WORSE_UNCONFIRMED";
/// No proposal is waiting for this skill (recommendation of the
/// implementer, waiting for the owner; the code the revert uses when
/// there is no approval).
pub const NOT_FOUND: &str = "IMPROVEMENT_NOT_FOUND";
/// What a preview token starts with.
pub const TOKEN_PREFIX: &str = "iv1.";
/// The build would refuse to stage the round: the skill becomes risky
/// while an activation link reaches dist (activation_risk.rs). Its reason
/// word is [`LINKED_PROJECTS`].
pub const STAGE_EXPOSED: &str = "RISKY_STAGE_EXPOSED";
/// The reason word of [`STAGE_EXPOSED`]: the preview names the linked
/// projects, and the user turns them into copies or turns the skill off.
pub const LINKED_PROJECTS: &str = "linked_projects";

/// One project that has the skill enabled, by one agent.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub struct ProjectUse {
    pub project: PathBuf,
    pub agent: String,
}

/// Where the change shows after approval (proposal §3.6, from V3).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Projects {
    /// Linked: they see the change as soon as it is approved.
    pub linked: Vec<ProjectUse>,
    /// Copied: they keep the old copy and show stale until enabled again.
    pub copied: Vec<ProjectUse>,
}

/// What the app shows before approval.
#[derive(Debug, Clone, Serialize)]
pub struct Preview {
    pub id: String,
    /// `claude` or `pi`, and the model, as the proposal was made.
    pub provider: String,
    pub model: Option<String>,
    pub created_at: String,
    /// The reply checked again now.
    pub checked: Checked,
    pub projects: Projects,
    /// The audit got worse: the box must be shown, not ticked.
    pub worse: bool,
    /// `None` when the proposal cannot be approved ([`Checked::approvable`]).
    pub preview_token: Option<String>,
    /// Each replacement's `new` in pieces, its words that SKILL.md does not
    /// have marked (owner, 2026-12-07: the preview colours them). For the
    /// eye only: the token does not bind it and no rule reads it.
    pub new_words: Vec<Vec<super::protected::Piece>>,
    /// Hints next to a replacement or the description (owner, 2026-12-09:
    /// a hint only, until the owner decides): [`super::protected::Hint`].
    /// For the eye only, as `new_words`.
    pub hints: Vec<super::protected::Hint>,
}

/// The projects registered with the vault whose lock enables `id`, split by
/// mode. A project whose lock cannot be read or belongs to another vault is
/// left out, as in the follow-up.
pub fn projects(vault: &Vault, id: &str) -> Result<Projects> {
    let root = index::validate_path(&vault.root)?;
    let mut projects = Projects::default();
    for project in skill_health::registered(vault)? {
        let Ok(project) = index::validate_path(&project) else {
            continue;
        };
        let Ok(Some(lock)) = lockfile::read(&project) else {
            continue;
        };
        if lockfile::validate_for_vault(&project, &root, &lock).is_err() {
            continue;
        }
        for skill in lock.active.iter().filter(|skill| skill.id == id) {
            let item = ProjectUse {
                project: project.clone(),
                agent: skill.agent.clone(),
            };
            match skill.mode.as_str() {
                "link" => projects.linked.push(item),
                "copy" => projects.copied.push(item),
                _ => {}
            }
        }
    }
    for list in [&mut projects.linked, &mut projects.copied] {
        list.sort();
        list.dedup();
    }
    Ok(projects)
}

fn waiting(vault: &Vault, id: &str) -> Result<pending::Pending> {
    let shown = pending::get(vault, id)?.ok_or_else(|| {
        Error::new(
            NOT_FOUND,
            format!("No proposal is waiting for {}", crate::names::visible(id)),
        )
    })?;
    if shown.stale {
        return Err(Error::decision(
            pending::SOURCE_CHANGED,
            "The skill changed after this proposal was made; ask for a new one",
        ));
    }
    Ok(shown.pending)
}

fn token(checked: &Checked, projects: &Projects, worse: bool) -> Result<String> {
    let mut digest = blake3::Hasher::new();
    digest.update(b"kinana-improvement-preview-v1\0");
    // Everything shown, except the time it was checked at.
    let bound = serde_json::json!({
        "id": checked.id,
        "reply": checked.reply,
        "approvable": checked.approvable,
        "problems": checked.problems,
        "evidence": checked.evidence,
        "ignored_evidence": checked.ignored_evidence,
        "diff": checked.diff,
        "after": checked.after,
        "proposed": checked.proposed,
        "audit": checked.audit,
        "agent_load_before": checked.agent_load_before,
        "agent_load_after": checked.agent_load_after,
        "description": checked.description,
        "state": checked.state,
        "linked": projects.linked,
        "worse": worse,
    });
    let bound =
        serde_json::to_vec(&bound).map_err(|error| Error::new("JSON_ERROR", error.to_string()))?;
    digest.update(&bound);
    Ok(format!("{TOKEN_PREFIX}{}", digest.finalize().to_hex()))
}

fn preview_of(vault: &Vault, id: &str, pending: pending::Pending) -> Result<Preview> {
    let mut checked = check::check(vault, id, &pending.checked.reply)?;
    let projects = projects(vault, id)?;
    // The build check the approval's build runs (owner, 2026-12-08, decision
    // أ): a round it would refuse is not approvable here, with its reason,
    // instead of an approve that fails later. The rule itself is unchanged.
    if checked.approvable
        && let Err(error) = apply::build_check(vault, id, &round_input(&checked))
    {
        if error.code != STAGE_EXPOSED {
            return Err(error);
        }
        checked.approvable = false;
        checked.problems.push(check::Problem {
            target: Target::Reply,
            code: STAGE_EXPOSED.to_owned(),
            reason: LINKED_PROJECTS.to_owned(),
        });
    }
    let worse = checked.audit.as_ref().is_some_and(|audit| audit.worse);
    let preview_token = if checked.approvable {
        Some(token(&checked, &projects, worse)?)
    } else {
        None
    };
    let text = check::current(vault, id)?.text;
    let new_words = checked
        .reply
        .edits
        .iter()
        .map(|edit| super::protected::new_words(&text, &edit.new))
        .collect();
    let hint = |target: super::check::Target, new: &str| {
        super::protected::dot_names(&text, new)
            .into_iter()
            .map(move |word| super::protected::Hint {
                target,
                code: super::protected::DOT_NAME,
                word,
            })
    };
    let mut hints: Vec<super::protected::Hint> = Vec::new();
    for (index, edit) in checked.reply.edits.iter().enumerate() {
        hints.extend(hint(super::check::Target::Edit { index }, &edit.new));
    }
    if let Some(description) = &checked.reply.description {
        hints.extend(hint(super::check::Target::Description, &description.new));
    }
    Ok(Preview {
        id: id.to_owned(),
        provider: pending.provider,
        model: pending.model,
        created_at: pending.created_at,
        checked,
        projects,
        worse,
        preview_token,
        new_words,
        hints,
    })
}

/// The waiting proposal of `id`, checked again now. Writes nothing.
///
/// Errors: [`NOT_FOUND`] when none is waiting, `IMPROVEMENT_SOURCE_CHANGED`
/// when the skill changed after it was made, and those of the check.
pub fn preview(vault: &Vault, id: &str) -> Result<Preview> {
    crate::vault::validate_id(id)?;
    let pending = waiting(vault, id)?;
    preview_of(vault, id, pending)
}

/// The first reason a checked proposal cannot be approved, as an error.
fn not_approvable(checked: &Checked, projects: &Projects) -> Error {
    if let Some(problem) = checked.problems.first() {
        if problem.code == STAGE_EXPOSED {
            return stage_exposed(projects);
        }
        return Error::decision(
            &problem.code,
            format!(
                "{}: {}; nothing was written",
                target_text(problem.target),
                problem.reason
            ),
        );
    }
    if let Some(failed) = checked.evidence.iter().find(|item| !item.verified) {
        let code = failed
            .reason_code
            .clone()
            .unwrap_or_else(|| check::EVIDENCE_MISSING.to_owned());
        return Error::decision(
            &code,
            format!(
                "{}: a piece of evidence does not hold; nothing was written",
                target_text(failed.target)
            ),
        );
    }
    Error::decision(
        check::EDIT_INVALID,
        "The proposal changes nothing; nothing was written",
    )
}

/// The linked projects' paths, once each, in order.
pub(crate) fn linked_paths(projects: &Projects) -> Vec<PathBuf> {
    let mut paths = projects
        .linked
        .iter()
        .map(|item| item.project.clone())
        .collect::<Vec<_>>();
    paths.dedup();
    paths
}

fn stage_exposed(projects: &Projects) -> Error {
    stage_exposed_at(&linked_paths(projects))
}

/// [`STAGE_EXPOSED`] with what to do: the projects that link the skill
/// (their folder names), to switch to a copy or turn the skill off there.
pub(crate) fn stage_exposed_at(paths: &[PathBuf]) -> Error {
    stage_exposed_before(paths, "approving")
}

/// [`stage_exposed_at`] before `doing` (`approving`, `updating`).
pub(crate) fn stage_exposed_before(paths: &[PathBuf], doing: &str) -> Error {
    let mut names = paths
        .iter()
        .map(|path| {
            path.file_name().map_or_else(
                || path.display().to_string(),
                |name| name.to_string_lossy().into_owned(),
            )
        })
        .collect::<Vec<_>>();
    names.dedup();
    let where_ = if names.is_empty() {
        "an agent's skills folder links it".to_owned()
    } else {
        format!(
            "it is enabled by link in the project{} {}",
            if names.len() == 1 { "" } else { "s" },
            names
                .iter()
                .map(|name| crate::names::visible(name))
                .collect::<Vec<_>>()
                .join(", ")
        )
    };
    Error::decision(
        STAGE_EXPOSED,
        format!(
            "The skill would become risky while {where_}; switch it to a copy there or turn it off before {doing}; nothing was written"
        ),
    )
}

fn target_text(target: Target) -> String {
    match target {
        Target::Edit { index } => format!("Replacement {}", index + 1),
        Target::Description => "The description".to_owned(),
        Target::Reply => "The proposal".to_owned(),
    }
}

/// The round the checked reply approves: its replacements, its description
/// and the verified evidence, each once, in order.
fn round_input(checked: &Checked) -> RoundInput {
    let mut evidence: Vec<String> = Vec::new();
    for item in checked.evidence.iter().filter(|item| item.verified) {
        if let Some(key) = item.evidence.as_ref().map(check::Evidence::key)
            && !evidence.contains(&key)
        {
            evidence.push(key);
        }
    }
    RoundInput {
        edits: checked.reply.edits(),
        description: checked
            .reply
            .description
            .as_ref()
            .map(|description| description.new.clone()),
        evidence,
    }
}

/// Approves the waiting proposal of `id` (proposal §3.7): everything the
/// preview showed is checked again and must give `token`
/// (`IMPROVEMENT_PREVIEW_CHANGED` otherwise); a piece of evidence that no
/// longer holds stops it with its `EVIDENCE_*` code; a worse audit needs
/// `confirm_worse` ([`AUDIT_WORSE_UNCONFIRMED`]). Then one commit
/// `Apply improvement for <id>` writes exactly the bytes the preview showed
/// (`i4`), and the proposal stops waiting. Nothing is written on any error.
pub fn approve(vault: &Vault, id: &str, token: &str, confirm_worse: bool) -> Result<ApplyReport> {
    approve_then(vault, id, token, confirm_worse, || {})
}

/// [`approve`], with `written` run once the round is committed and before
/// the approved proposal stops waiting (a no-op outside tests).
fn approve_then(
    vault: &Vault,
    id: &str,
    token: &str,
    confirm_worse: bool,
    written: impl FnOnce(),
) -> Result<ApplyReport> {
    crate::vault::validate_id(id)?;
    let pending = waiting(vault, id)?;
    let approved = (pending.created_at.clone(), pending.checked.reply.clone());
    let preview = preview_of(vault, id, pending)?;
    if !preview.checked.approvable {
        return Err(not_approvable(&preview.checked, &preview.projects));
    }
    if preview.preview_token.as_deref() != Some(token) {
        return Err(Error::decision(
            super::propose::PREVIEW_CHANGED,
            "The proposal, the skill or what the preview showed changed; review a new preview",
        ));
    }
    if preview.worse && !confirm_worse {
        return Err(Error::decision(
            AUDIT_WORSE_UNCONFIRMED,
            "The security check is worse after this change; tick the box that says you understand, or discard it",
        ));
    }
    let checked = &preview.checked;
    let expected = Expected {
        meta: checked.state.meta.clone(),
        content_hash: checked.state.content_hash.clone(),
        built: checked.state.skill_md.clone(),
    };
    let report = apply::commit_round_expecting(
        vault,
        id,
        &round_input(checked),
        &expected,
        checked.after.as_deref(),
    )?;
    written();
    // Written: the proposal no longer waits. A failure here leaves a
    // proposal that the next preview shows as made for an earlier source.
    // Only the proposal approved (its time and its reply) is removed: one
    // saved in the meantime stays (L1, cross review of 0.9).
    let _ = pending::discard_if_same(vault, id, &approved.0, &approved.1);
    Ok(report)
}

/// Removes the waiting proposal of `id` from the local state; writes
/// nothing in the vault. `false` when none was waiting.
pub fn discard(vault: &Vault, id: &str) -> Result<bool> {
    crate::vault::validate_id(id)?;
    pending::discard(vault, id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::improvement::check::{Evidence, ProposedEdit, Reply};

    struct Temp(PathBuf);
    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn reply(old: &str, new: &str) -> Reply {
        Reply {
            edits: vec![ProposedEdit {
                old: old.into(),
                new: new.into(),
                evidence: vec![Evidence::Rule {
                    rule: "ST-1".into(),
                }],
            }],
            description: None,
            summary: "Say what the list holds.".into(),
        }
    }

    fn save(vault: &Vault, created_at: &str, reply: &Reply) {
        let checked = check::check(vault, "api-review", reply).unwrap();
        pending::save(
            vault,
            pending::Pending {
                provider: "claude".into(),
                model: None,
                created_at: created_at.into(),
                checked,
            },
        )
        .unwrap();
    }

    /// L1 (cross review of 0.9): the approval removes the waiting proposal
    /// only when it is still the one approved (its time and its reply). A
    /// newer proposal saved while the approval was writing stays.
    #[test]
    fn l1_approval_leaves_a_newer_proposal_waiting() {
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let root = std::env::temp_dir().canonicalize().unwrap().join(format!(
            "kinana-l1-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&root);
        let _temp = Temp(root.clone());
        let vault = Vault::new(root.join("vault"), root.join(".kinana/index-v2.db"));
        vault.init(false).unwrap();
        let source = root.join("source").join("api-review");
        std::fs::create_dir_all(&source).unwrap();
        std::fs::write(
            source.join("SKILL.md"),
            "---\nname: api-review\ndescription: Review contracts\n---\n# API review\n\nWrite the mismatches as a list.\n",
        )
        .unwrap();
        crate::import::add(
            &vault,
            &source.to_string_lossy(),
            &root.join("scratch"),
            &crate::ImportOptions::default(),
        )
        .unwrap();
        crate::build::build(&vault, &[], false).unwrap();

        let token_of = |vault: &Vault| preview(vault, "api-review").unwrap().preview_token.unwrap();
        save(
            &vault,
            "2026-12-06T10:00:00Z",
            &reply("as a list", "as a numbered list"),
        );
        let token = token_of(&vault);
        // A newer proposal arrives after the round is written.
        let newer = reply("Write the mismatches", "Write every mismatch");
        approve_then(&vault, "api-review", &token, false, || {
            save(&vault, "2026-12-06T10:05:00Z", &newer);
        })
        .unwrap();
        let waiting = pending::get(&vault, "api-review").unwrap().unwrap();
        assert_eq!(waiting.pending.created_at, "2026-12-06T10:05:00Z");
        assert_eq!(waiting.pending.checked.reply, newer);

        // The same reply saved again at another time is another proposal.
        let token = token_of(&vault);
        approve_then(&vault, "api-review", &token, false, || {
            save(&vault, "2026-12-06T10:09:00Z", &newer);
        })
        .unwrap();
        let waiting = pending::get(&vault, "api-review").unwrap().unwrap();
        assert_eq!(waiting.pending.created_at, "2026-12-06T10:09:00Z");

        // Another reply saved within the same second (the time has second
        // precision) is another proposal too: its reply differs (cross
        // review of 0.9, round 2).
        save(
            &vault,
            "2026-12-06T10:12:00Z",
            &reply("# API review", "# API contract review"),
        );
        let same_second = reply("as a numbered list", "as a bulleted list");
        approve_then(&vault, "api-review", &token_of(&vault), false, || {
            save(&vault, "2026-12-06T10:12:00Z", &same_second);
        })
        .unwrap();
        let waiting = pending::get(&vault, "api-review").unwrap().unwrap();
        assert_eq!(waiting.pending.created_at, "2026-12-06T10:12:00Z");
        assert_eq!(waiting.pending.checked.reply, same_second);

        // With nothing saved in between, the approved one stops waiting.
        approve(&vault, "api-review", &token_of(&vault), false).unwrap();
        assert!(pending::get(&vault, "api-review").unwrap().is_none());
    }
}
