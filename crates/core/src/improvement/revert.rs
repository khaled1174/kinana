//! 0.9 «تراجع عن التحسين» (SPEC «0.9 — اقترح تحسينًا», «التراجع»; س3 (أ),
//! with the owner's addition: when the skill changed after the approval, the
//! revert is refused and says what changed).
//!
//! A revert puts `meta/<id>.toml` back as it was before the latest approval
//! still in effect (`Apply improvement for <id>`) and rebuilds dist, in a
//! new commit `Revert improvement for <id>` that `undo` reverts. It is
//! allowed only while `meta/<id>.toml` and `skills/<id>/` have the bytes of
//! that approval and dist is what a build makes of them.

use super::{APPLY_SUBJECT_PREFIX, REVERT_SUBJECT_PREFIX};
use crate::{
    BuildReport, Error, Result, SkillMetadata, build, edit,
    gitlog::{self, LogEntry},
    vault::Vault,
};
use serde::Serialize;
use std::collections::BTreeMap;

/// The refusal when the skill changed after the approval.
pub const CHANGED_SINCE: &str = "IMPROVEMENT_CHANGED_SINCE";
/// No approval of «اقترح تحسينًا» is in effect for the skill.
/// Recommendation of the implementer, waiting for the owner.
pub const NOT_FOUND: &str = "IMPROVEMENT_NOT_FOUND";

/// A file of the skill that changed after the approval, with the commits
/// that changed it since, newest first. `dist/<id>/` is not in Git: it has
/// no commits, and is named when it is not what a build makes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ChangedFile {
    pub path: String,
    pub commits: Vec<LogEntry>,
}

/// What a revert would do, or why it is refused.
#[derive(Debug, Clone, Serialize)]
pub struct RevertPreview {
    pub id: String,
    /// The approval this revert undoes.
    pub apply_commit: LogEntry,
    /// `IMPROVEMENT_CHANGED_SINCE` when the skill changed after the
    /// approval; then `changed` names every file and there is no token.
    pub reason_code: Option<String>,
    pub changed: Vec<ChangedFile>,
    pub preview_token: Option<String>,
    /// `meta/<id>.toml` now, and as the revert writes it.
    pub meta_now: String,
    pub meta_after: String,
    /// SKILL.md as built now, and as a build makes it after the revert.
    pub built_now: String,
    pub built_after: String,
    /// With `RISKY_STAGE_EXPOSED` (owner, 2026-12-08, decision أ): the
    /// revert makes the skill risky while these projects link it; there is
    /// no token, and they are switched to a copy or turned off first.
    pub linked_projects: Vec<std::path::PathBuf>,
}

/// What [`revert`] did.
#[derive(Debug, Clone, Serialize)]
pub struct RevertReport {
    pub id: String,
    pub reverted_commit: String,
    /// The commit `Revert improvement for <id>`.
    pub commit: String,
    pub committed: bool,
    pub built: BuildReport,
    /// Committed, but the manual copy was not refreshed; `kinana build`
    /// finishes it.
    pub warnings: Vec<String>,
}

struct Plan {
    preview: RevertPreview,
    meta_now: Vec<u8>,
    meta_after: Vec<u8>,
}

fn built_text(vault: &Vault, meta: &SkillMetadata) -> Result<String> {
    let (payload, _) =
        build::built_source_payload(&vault.root.join("skills").join(&meta.id), meta)?;
    let bytes = payload
        .entries
        .iter()
        .find(|entry| entry.relative == std::path::Path::new("SKILL.md"))
        .and_then(|entry| entry.bytes.clone())
        .ok_or_else(|| Error::new("INVALID_FRONTMATTER", "Missing regular SKILL.md"))?;
    String::from_utf8(bytes).map_err(|error| Error::new("INVALID_FRONTMATTER", error.to_string()))
}

fn text(bytes: &[u8]) -> Result<String> {
    String::from_utf8(bytes.to_vec())
        .map_err(|error| Error::new("INVALID_METADATA", error.to_string()))
}

fn not_found(id: &str) -> Error {
    Error::decision(
        NOT_FOUND,
        format!("No approved improvement of '{id}' is in effect; nothing to revert"),
    )
}

fn plan(vault: &Vault, id: &str) -> Result<Plan> {
    crate::vault::validate_id(id)?;
    vault.config()?;
    gitlog::ensure_clean(&vault.root)?;
    let (current, meta_now) = edit::read_snapshot(vault, id)?;
    let rounds = |meta: &SkillMetadata| {
        meta.improvement
            .as_ref()
            .map(|improvement| improvement.rounds.clone())
            .unwrap_or_default()
    };
    let current_rounds = rounds(&current);
    if current_rounds.is_empty() {
        return Err(not_found(id));
    }
    let meta_path = format!("meta/{id}.toml");
    let subject = format!("{APPLY_SUBJECT_PREFIX}{id}");
    // The approval in effect: the latest one whose rounds are the rounds
    // stored now. An approval reverted (or undone) since left other rounds.
    // When none has them, the rounds were changed by hand: the latest
    // approval is named, with what changed since.
    let applies = gitlog::commits_touching(&vault.root, None, &meta_path)?
        .into_iter()
        .filter(|entry| entry.subject == subject)
        .collect::<Vec<_>>();
    let mut found = None;
    for entry in &applies {
        let Some(after) = gitlog::file_at(&vault.root, &entry.commit, &meta_path)? else {
            continue;
        };
        let stored = std::str::from_utf8(&after)
            .ok()
            .and_then(|text| toml::from_str::<SkillMetadata>(text).ok());
        if stored.is_some_and(|stored| rounds(&stored) == current_rounds) {
            found = Some(entry.clone());
            break;
        }
    }
    let Some(apply_commit) = found.or_else(|| applies.first().cloned()) else {
        return Err(not_found(id));
    };
    let meta_after = gitlog::file_at(
        &vault.root,
        &format!("{}^", apply_commit.commit),
        &meta_path,
    )?
    .ok_or_else(|| {
        Error::new(
            "INVALID_METADATA",
            format!(
                "The approval {} has no metadata before it",
                apply_commit.commit
            ),
        )
    })?;
    let mut changed = Vec::new();
    for path in gitlog::changed_since(
        &vault.root,
        &apply_commit.commit,
        &[meta_path.clone(), format!("skills/{id}")],
    )? {
        let commits = gitlog::commits_touching(&vault.root, Some(&apply_commit.commit), &path)?;
        changed.push(ChangedFile { path, commits });
    }
    // dist is not in Git: it must be what a build makes now.
    let dist_differs = match build::preview(vault, &[id.to_owned()], &BTreeMap::new()) {
        Ok(report) => report.items.iter().any(|item| item.changed),
        Err(error) if error.code == "BUILD_CONFLICT" => true,
        // A changed source or metadata cannot be built; it is named above.
        Err(_) if !changed.is_empty() => false,
        Err(error) => return Err(error),
    };
    if dist_differs {
        changed.push(ChangedFile {
            path: format!("dist/{id}/"),
            commits: Vec::new(),
        });
    }
    let built_now = built_text(vault, &current).unwrap_or_default();
    let restored: SkillMetadata = toml::from_str(&text(&meta_after)?)?;
    let built_after = if changed.is_empty() {
        built_text(vault, &restored)?
    } else {
        built_text(vault, &restored).unwrap_or_default()
    };
    let head = gitlog::head(&vault.root)?;
    // The build check the revert's build runs (owner, 2026-12-08, decision
    // أ): a revert it would refuse is not offered. The rule is unchanged.
    let exposed = changed.is_empty()
        && matches!(
            build::preview(vault, &[id.to_owned()], &BTreeMap::from([(id.to_owned(), restored.clone())])),
            Err(error) if error.code == super::approve::STAGE_EXPOSED
        );
    let linked_projects = if exposed {
        super::approve::linked_paths(&super::approve::projects(vault, id)?)
    } else {
        Vec::new()
    };
    let preview_token = (changed.is_empty() && !exposed).then(|| {
        let mut digest = blake3::Hasher::new();
        digest.update(b"kinana-improvement-revert-v1\0");
        for part in [
            id.as_bytes(),
            apply_commit.commit.as_bytes(),
            head.as_bytes(),
            &meta_now,
            &meta_after,
            built_now.as_bytes(),
            built_after.as_bytes(),
        ] {
            digest.update(&(part.len() as u64).to_le_bytes());
            digest.update(part);
        }
        format!("ir1.{}", digest.finalize().to_hex())
    });
    Ok(Plan {
        preview: RevertPreview {
            id: id.to_owned(),
            apply_commit,
            reason_code: if !changed.is_empty() {
                Some(CHANGED_SINCE.to_owned())
            } else if exposed {
                Some(super::approve::STAGE_EXPOSED.to_owned())
            } else {
                None
            },
            changed,
            preview_token,
            meta_now: text(&meta_now)?,
            meta_after: text(&meta_after)?,
            built_now,
            built_after,
            linked_projects,
        },
        meta_now,
        meta_after,
    })
}

/// What reverting the latest approval of `id` would do, with its token; or,
/// when the skill changed after it, `IMPROVEMENT_CHANGED_SINCE` and every
/// changed file with the commits that changed it. `IMPROVEMENT_NOT_FOUND`
/// when no approval is in effect. Read only.
pub fn revert_preview(vault: &Vault, id: &str) -> Result<RevertPreview> {
    Ok(plan(vault, id)?.preview)
}

/// The refusal for a skill that changed after its approval, naming each
/// changed file and the commits that changed it.
fn changed_error(preview: &RevertPreview) -> Error {
    let files = preview
        .changed
        .iter()
        .map(|file| {
            let path = crate::names::visible(&file.path);
            if file.commits.is_empty() {
                format!("{path} (differs from what a build makes)")
            } else {
                let commits = file
                    .commits
                    .iter()
                    .map(|entry| {
                        format!(
                            "{} \"{}\" {}",
                            entry.commit.get(..12).unwrap_or(&entry.commit),
                            crate::names::visible(&entry.subject),
                            entry.time
                        )
                    })
                    .collect::<Vec<_>>()
                    .join("; ");
                format!("{path} ({commits})")
            }
        })
        .collect::<Vec<_>>()
        .join(", ");
    Error::decision(
        CHANGED_SINCE,
        format!(
            "The skill changed after the improvement was approved in {}; nothing was written. Changed: {files}",
            preview
                .apply_commit
                .commit
                .get(..12)
                .unwrap_or(&preview.apply_commit.commit)
        ),
    )
}

/// Reverts the latest approval of `id` with the token of its preview: puts
/// `meta/<id>.toml` back as it was before that approval and rebuilds dist,
/// in one commit `Revert improvement for <id>`. Refused, with nothing
/// written, when the skill changed since (`IMPROVEMENT_CHANGED_SINCE`) or
/// anything changed since the preview (`IMPROVEMENT_PREVIEW_CHANGED`).
/// Called from the app's bridge only.
pub fn revert(vault: &Vault, id: &str, token: &str) -> Result<RevertReport> {
    let _state_guard = crate::state::write_guard(&vault.index_path, false)?;
    let plan = plan(vault, id)?;
    if !plan.preview.changed.is_empty() {
        return Err(changed_error(&plan.preview));
    }
    if plan.preview.reason_code.as_deref() == Some(super::approve::STAGE_EXPOSED) {
        return Err(super::approve::stage_exposed_at(
            &plan.preview.linked_projects,
        ));
    }
    if plan.preview.preview_token.as_deref() != Some(token) {
        return Err(Error::decision(
            "IMPROVEMENT_PREVIEW_CHANGED",
            "The skill or the vault changed after the preview; review a new preview",
        ));
    }
    let manual = build::manual_cache_ids(vault)?;
    let result = edit::restore_checked(
        vault,
        id,
        &plan.meta_now,
        plan.meta_after,
        &format!(
            "{REVERT_SUBJECT_PREFIX}{id}\n\nReverts the approval in {}.",
            plan.preview.apply_commit.commit
        ),
    )?;
    let mut report = RevertReport {
        id: id.to_owned(),
        reverted_commit: plan.preview.apply_commit.commit,
        commit: gitlog::head(&vault.root)?,
        committed: result.committed,
        built: result.built,
        warnings: Vec::new(),
    };
    if manual.iter().any(|manual| manual == id)
        && let Err(error) = build::refresh_manual_cache(vault, &[id.to_owned()])
    {
        report.warnings.push(format!(
            "Reverted and committed, but the manual copy was not refreshed: {error}. Run kinana build"
        ));
    }
    Ok(report)
}
