use crate::{
    BuildReport, Error, Result, ReviewDecision, ReviewReport, edit, frontmatter, vault::Vault,
};
use std::collections::BTreeMap;

pub fn review(
    vault: &Vault,
    id: &str,
    decision: ReviewDecision,
    dry_run: bool,
) -> Result<ReviewReport> {
    review_shown(vault, id, decision, dry_run, None)
}

/// Like [`review`]; with `shown`, an accept takes the pending description
/// only while it is still exactly the text the user was shown, and refuses
/// a replaced one with `REVIEW_PREVIEW_CHANGED`.
pub fn review_shown(
    vault: &Vault,
    id: &str,
    decision: ReviewDecision,
    dry_run: bool,
    shown: Option<&str>,
) -> Result<ReviewReport> {
    let (mut metadata, bytes) = edit::read_snapshot(vault, id)?;
    let manifest = frontmatter::read_skill(&vault.root.join("skills").join(id).join("SKILL.md"))?;
    let current =
        match metadata.description.active.as_str() {
            "original" => manifest.description.clone(),
            "improved"
                if metadata
                    .description
                    .approved_at
                    .as_ref()
                    .is_some_and(|v| !v.trim().is_empty()) =>
            {
                metadata.description.improved.clone().ok_or_else(|| {
                    Error::new("INVALID_METADATA", "Approved description is missing")
                })?
            }
            _ => {
                return Err(Error::new(
                    "INVALID_METADATA",
                    "Invalid active description or approval",
                ));
            }
        };
    let proposed = metadata
        .proposal
        .as_ref()
        .map(|p| p.improved_description.clone());
    let mut report = ReviewReport {
        id: id.into(),
        original: manifest.description.clone(),
        current,
        proposed,
        active: metadata.description.active.clone(),
        decision: match decision {
            ReviewDecision::Preview => "preview",
            ReviewDecision::Accept => "accept",
            ReviewDecision::Reject => "reject",
            ReviewDecision::Original => "original",
            ReviewDecision::Keep => "keep",
        }
        .into(),
        dry_run,
        committed: false,
        build: BuildReport {
            dry_run,
            ..BuildReport::default()
        },
        support: Vec::new(),
    };
    if decision == ReviewDecision::Preview {
        if let Some(proposal) = &metadata.proposal {
            report.support = support(
                vault,
                id,
                &manifest.description,
                &metadata.description,
                proposal,
            );
        }
        return Ok(report);
    }
    // Old phase-three proposals may predate the persistent overlap field.
    // Description decisions do not discard their independent grouping evidence.
    if let Some(proposal) = &metadata.proposal {
        metadata
            .classification
            .overlaps_with
            .extend(proposal.overlaps_with.iter().cloned());
        metadata.classification.overlaps_with.sort();
        metadata.classification.overlaps_with.dedup();
    }
    match decision {
        ReviewDecision::Accept => {
            let proposal = metadata.proposal.clone().ok_or_else(|| {
                Error::decision(
                    "NO_DESCRIPTION_PROPOSAL",
                    "No pending description to accept",
                )
            })?;
            // Read in the same snapshot the commit checks against.
            if shown.is_some_and(|text| text != proposal.improved_description) {
                return Err(Error::decision(
                    "REVIEW_PREVIEW_CHANGED",
                    "The pending descriptions changed after the preview; review the new preview and confirm it",
                ));
            }
            crate::agent_runner::validate_proposal(&proposal, &(&vault.config()?).into())?;
            metadata.description.improved = Some(proposal.improved_description);
            metadata.description.active = "improved".into();
            metadata.description.approved_at = Some(fresh_timestamp(
                metadata.description.approved_at.as_deref(),
            )?);
            metadata.proposal = None;
            metadata.proposal_source_changed = None;
        }
        ReviewDecision::Reject => {
            if metadata.proposal.is_none() {
                return Err(Error::decision(
                    "NO_DESCRIPTION_PROPOSAL",
                    "No pending description to reject",
                ));
            }
            metadata.proposal = None;
            metadata.proposal_source_changed = None;
        }
        ReviewDecision::Original => {
            metadata.description.active = "original".into();
        }
        // KIN-27 item 5: the user read the approved description and keeps
        // it; a new approval time takes it out of «اعتُمد تلقائيًا ولم يُراجع».
        ReviewDecision::Keep => {
            let approved = metadata
                .description
                .approved_at
                .as_ref()
                .is_some_and(|at| !at.trim().is_empty());
            if metadata.description.active != "improved"
                || !approved
                || metadata.description.improved.is_none()
            {
                return Err(Error::decision(
                    "NO_APPROVED_DESCRIPTION",
                    "There is no approved improved description to keep",
                ));
            }
            metadata.description.approved_at = Some(fresh_timestamp(
                metadata.description.approved_at.as_deref(),
            )?);
        }
        ReviewDecision::Preview => {}
    }
    metadata.description.original = manifest.description;
    let active = metadata.description.active.clone();
    let result = edit::apply_checked(
        vault,
        &BTreeMap::from([(id.to_string(), metadata)]),
        &BTreeMap::from([(id.to_string(), bytes)]),
        &format!("Review description for {id}: {}", report.decision),
        dry_run,
    )
    .map_err(|error| {
        // The build refuses a risky description while projects link the
        // skill: say which projects and what to do (decision أ).
        if error.code != crate::improvement::approve::STAGE_EXPOSED {
            return error;
        }
        use crate::improvement::approve;
        match approve::projects(vault, id) {
            Ok(projects) => approve::stage_exposed_at(&approve::linked_paths(&projects)),
            Err(_) => error,
        }
    })?;
    report.active = active;
    report.committed = result.committed;
    report.build = result.built;
    Ok(report)
}

/// Whether accepting the waiting description would be refused by the
/// build because the description makes the skill risky while projects link
/// it (owner, 2026-12-08, decision أ): the linked projects' paths, so the
/// window can name them before the user accepts; `None` when there is no
/// waiting description or the build would take it. A preview only: nothing
/// is written.
pub fn accept_exposed(vault: &Vault, id: &str) -> Result<Option<Vec<std::path::PathBuf>>> {
    use crate::improvement::approve;
    let mut metadata = edit::read_metadata(vault, id)?;
    let Some(proposal) = metadata.proposal.take() else {
        return Ok(None);
    };
    metadata.description.improved = Some(proposal.improved_description);
    metadata.description.active = "improved".into();
    metadata.description.approved_at = Some(crate::import::timestamp()?);
    metadata.proposal_source_changed = None;
    match crate::build::preview(
        vault,
        &[id.to_owned()],
        &BTreeMap::from([(id.to_owned(), metadata)]),
    ) {
        Err(error) if error.code == approve::STAGE_EXPOSED => {
            Ok(Some(approve::linked_paths(&approve::projects(vault, id)?)))
        }
        _ => Ok(None),
    }
}

/// The current time as an approval time, never equal to `previous`: the
/// time has one-second steps, and an approval in the same second as the
/// automatic one would otherwise look like it (KIN-27 item 5). Waits for
/// the next second at most once.
pub(crate) fn fresh_timestamp(previous: Option<&str>) -> Result<String> {
    let mut now = crate::import::timestamp()?;
    let deadline = std::time::Instant::now() + std::time::Duration::from_millis(1500);
    while previous == Some(now.as_str()) && std::time::Instant::now() < deadline {
        std::thread::sleep(std::time::Duration::from_millis(50));
        now = crate::import::timestamp()?;
    }
    Ok(now)
}

/// KIN-27 item 5 (owner, 2026-12-04): whether the active description of a
/// skill is one an automatic approval wrote and the user has not decided on
/// since. `times` are the approval times automatic approvals wrote for it
/// ([`crate::gitlog::automatic_approval_times`]). A keep, a manual approval
/// of another description and a return to the original each end it; a
/// rejected later proposal does not, as it leaves the active text unread.
pub fn is_auto_unreviewed(
    description: &crate::Description,
    times: Option<&std::collections::BTreeSet<String>>,
) -> bool {
    could_be_auto_unreviewed(description)
        && description
            .approved_at
            .as_ref()
            .is_some_and(|at| times.is_some_and(|times| times.contains(at)))
}

/// The part of [`is_auto_unreviewed`] the metadata alone decides: when this
/// is false, no approval history makes that true, so callers skip reading it.
pub(crate) fn could_be_auto_unreviewed(description: &crate::Description) -> bool {
    description.active == "improved"
        && description.improved.is_some()
        && description.approved_at.is_some()
}

/// [`is_auto_unreviewed`] for one skill. Read only. Starts Git only when the
/// history can change the answer; only then can a Git failure be returned.
pub fn auto_approved_unreviewed(vault: &Vault, id: &str) -> Result<bool> {
    let metadata = edit::read_metadata(vault, id)?;
    if !could_be_auto_unreviewed(&metadata.description) {
        return Ok(false);
    }
    let times = crate::gitlog::automatic_approval_times_of(&vault.root, id)?;
    Ok(is_auto_unreviewed(&metadata.description, Some(&times)))
}

/// The most proposals one batch accept takes; a larger selection is split.
pub const BATCH_REVIEW_LIMIT: usize = 200;

fn batch_token(entries: &[(String, Vec<u8>, String)]) -> String {
    let mut sorted = entries.iter().collect::<Vec<_>>();
    sorted.sort_by(|a, b| a.0.cmp(&b.0));
    let mut hasher = blake3::Hasher::new();
    hasher.update(b"kinana-review-batch-v1\0");
    for (id, bytes, original) in sorted {
        for part in [id.as_bytes(), bytes.as_slice(), original.as_bytes()] {
            hasher.update(&(part.len() as u64).to_le_bytes());
            hasher.update(part);
        }
    }
    format!("r1.{}", hasher.finalize().to_hex())
}

/// Accepts the pending descriptions of `ids` together. Without `confirm` (or
/// with `dry_run`) this is a preview that writes nothing and returns the token
/// binding the exact proposals shown. With the matching token every proposal
/// is checked again and all of them are accepted in one commit; one failing
/// skill stops the whole batch before any write.
pub fn accept_many(
    vault: &Vault,
    ids: &[String],
    confirm: Option<&str>,
    dry_run: bool,
) -> Result<crate::BatchReviewReport> {
    if ids.is_empty() {
        return Err(Error::new(
            "INVALID_ARGUMENTS",
            "Choose at least one skill whose description to accept",
        ));
    }
    if ids.len() > BATCH_REVIEW_LIMIT {
        return Err(Error::new(
            "INVALID_ARGUMENTS",
            format!("Accept at most {BATCH_REVIEW_LIMIT} descriptions at a time"),
        ));
    }
    let mut seen = std::collections::BTreeSet::new();
    for id in ids {
        if !seen.insert(id.as_str()) {
            return Err(Error::new(
                "INVALID_ARGUMENTS",
                format!("Skill '{id}' is listed more than once"),
            ));
        }
    }
    let config = vault.config()?;
    let settings = (&config).into();
    let mut items = Vec::with_capacity(ids.len());
    let mut entries = Vec::with_capacity(ids.len());
    let mut updates = BTreeMap::new();
    let mut expected = BTreeMap::new();
    for id in ids {
        let (mut metadata, bytes) = edit::read_snapshot(vault, id)?;
        let manifest =
            frontmatter::read_skill(&vault.root.join("skills").join(id).join("SKILL.md"))?;
        let Some(proposal) = metadata.proposal.clone() else {
            return Err(Error::decision(
                "NO_DESCRIPTION_PROPOSAL",
                format!("Skill '{id}' has no pending description to accept"),
            ));
        };
        // A proposal written for the previous source may describe content
        // that is gone; it is reviewed on its own, never inside a batch.
        if metadata.proposal_source_changed == Some(true) {
            return Err(Error::decision(
                "PROPOSAL_SOURCE_CHANGED",
                format!(
                    "The pending description of '{id}' was proposed for the previous source; review it on its own"
                ),
            ));
        }
        crate::agent_runner::validate_proposal(&proposal, &settings).map_err(|error| Error {
            message: format!("{id}: {}", error.message),
            ..error
        })?;
        let current = match metadata.description.active.as_str() {
            "original" => manifest.description.clone(),
            "improved"
                if metadata
                    .description
                    .approved_at
                    .as_ref()
                    .is_some_and(|v| !v.trim().is_empty()) =>
            {
                metadata.description.improved.clone().ok_or_else(|| {
                    Error::new("INVALID_METADATA", "Approved description is missing")
                })?
            }
            _ => {
                return Err(Error::new(
                    "INVALID_METADATA",
                    "Invalid active description or approval",
                ));
            }
        };
        items.push(crate::BatchReviewItem {
            id: id.clone(),
            original: manifest.description.clone(),
            current,
            proposed: proposal.improved_description.clone(),
            active: metadata.description.active.clone(),
        });
        entries.push((id.clone(), bytes.clone(), manifest.description.clone()));
        metadata
            .classification
            .overlaps_with
            .extend(proposal.overlaps_with.iter().cloned());
        metadata.classification.overlaps_with.sort();
        metadata.classification.overlaps_with.dedup();
        metadata.description.improved = Some(proposal.improved_description);
        metadata.description.active = "improved".into();
        metadata.description.approved_at = Some(crate::import::timestamp()?);
        metadata.description.original = manifest.description;
        metadata.proposal = None;
        metadata.proposal_source_changed = None;
        updates.insert(id.clone(), metadata);
        expected.insert(id.clone(), bytes);
    }
    let token = batch_token(&entries);
    let mut report = crate::BatchReviewReport {
        decision: "accept".into(),
        items,
        preview_token: token.clone(),
        requires_confirmation: true,
        dry_run,
        committed: false,
        build: BuildReport {
            dry_run: true,
            ..BuildReport::default()
        },
    };
    let Some(confirm) = confirm else {
        return Ok(report);
    };
    if confirm != token {
        return Err(Error::decision(
            "REVIEW_PREVIEW_CHANGED",
            "The pending descriptions changed after the preview; review the new preview and confirm it",
        ));
    }
    report.requires_confirmation = false;
    if dry_run {
        return Ok(report);
    }
    let mut named = ids.iter().take(10).cloned().collect::<Vec<_>>().join(", ");
    if ids.len() > 10 {
        named.push_str(&format!(" and {} more", ids.len() - 10));
    }
    let message = format!(
        "Accept descriptions for {} skill{}: {named}",
        ids.len(),
        if ids.len() == 1 { "" } else { "s" },
    );
    let result = edit::apply_checked(vault, &updates, &expected, &message, false)?;
    for item in &mut report.items {
        item.active = "improved".into();
    }
    report.committed = result.committed;
    report.build = result.built;
    Ok(report)
}

/// One pending description for the desktop review list.
#[derive(Debug, Clone, serde::Serialize)]
pub struct PendingDescription {
    pub id: String,
    pub name: String,
    pub current: String,
    pub proposed: String,
    /// The proposal was made for the previous source; it is reviewed alone
    /// and a batch that includes it is refused (`PROPOSAL_SOURCE_CHANGED`).
    pub source_changed: bool,
    /// KIN-27: every new sentence of `proposed` with the result of its quote.
    pub support: Vec<crate::description_support::SentenceSupport>,
}

/// KIN-27 (owner, 2026-12-04): the sentences of a proposed description that
/// are not word for word in `original` (the description in SKILL.md), each
/// with the result of the agent's quote, checked against the skill's own
/// files in the vault; then (security review of 0.8, I2; re-review, round
/// 2, N1 and N3) every sentence of the active description (`description`,
/// see [`chosen_description`], or `original`) that it leaves out.
pub fn support(
    vault: &Vault,
    id: &str,
    original: &str,
    description: &crate::Description,
    proposal: &crate::ClassificationProposal,
) -> Vec<crate::description_support::SentenceSupport> {
    let mut sentences =
        crate::description_support::check(&vault.root.join("skills").join(id), original, proposal);
    sentences.extend(dropped(
        original,
        description,
        &proposal.improved_description,
    ));
    sentences
}

/// The sentences of the active description that `proposed` leaves out:
/// the description the user chose (see [`chosen_description`]), or
/// SKILL.md's `original` when they chose none (security re-review of 0.8,
/// round 2, N1 and N3: every sentence, not only a restrictive one).
fn dropped(
    original: &str,
    description: &crate::Description,
    proposed: &str,
) -> Vec<crate::description_support::SentenceSupport> {
    let active = chosen_description(description, original).unwrap_or_else(|| original.to_owned());
    crate::description_support::dropped(&active, proposed)
}

/// [`support`] for the pending description of `id`; empty when there is
/// none. Read only.
pub fn pending_support(
    vault: &Vault,
    id: &str,
) -> Result<Vec<crate::description_support::SentenceSupport>> {
    let (metadata, _) = edit::read_snapshot(vault, id)?;
    let Some(proposal) = &metadata.proposal else {
        return Ok(Vec::new());
    };
    let manifest = frontmatter::read_skill(&vault.root.join("skills").join(id).join("SKILL.md"))?;
    Ok(support(
        vault,
        id,
        &manifest.description,
        &metadata.description,
        proposal,
    ))
}

/// Every skill with a pending description, read only. Writes nothing.
pub fn pending(vault: &Vault) -> Result<Vec<PendingDescription>> {
    let report = crate::catalog::list(
        vault,
        &crate::catalog::CatalogFilter {
            state: Some("proposal".into()),
            ..Default::default()
        },
    )?;
    let mut items = Vec::with_capacity(report.items.len());
    for item in report.items {
        let id = item.skill.id.clone();
        let (metadata, _) = edit::read_snapshot(vault, &id)?;
        let Some(proposal) = metadata.proposal else {
            continue;
        };
        let manifest =
            frontmatter::read_skill(&vault.root.join("skills").join(&id).join("SKILL.md"))?;
        let support = support(
            vault,
            &id,
            &manifest.description,
            &metadata.description,
            &proposal,
        );
        items.push(PendingDescription {
            id,
            name: item.skill.name.clone(),
            current: item.skill.description.clone(),
            support,
            proposed: proposal.improved_description,
            source_changed: metadata.proposal_source_changed == Some(true),
        });
    }
    Ok(items)
}

/// The descriptions a classification approved automatically (0.3, r5) and
/// the commit that holds only them, which `undo` reverts.
#[derive(Debug, Clone, serde::Serialize, PartialEq, Eq)]
pub struct AutoApproval {
    pub ids: Vec<String>,
    pub commit: String,
}

/// The audit levels whose proposed descriptions are approved automatically
/// (owner, 2026-11-24, r6): every level but `risky`.
const AUTO_APPROVED_LEVELS: [&str; 2] = ["clean", "review"];

/// A description text with every run of whitespace made one space and the
/// ends trimmed (owner, 2026-11-24, r6): two descriptions that differ only in
/// spacing or line breaks are the same description.
pub(crate) fn same_description(a: &str, b: &str) -> bool {
    a.split_whitespace().eq(b.split_whitespace())
}

/// The description the user chose for a skill, when they chose one: the
/// approved improved description, or the original they returned to after
/// an improvement. `None` for a skill whose description was never reviewed.
/// `original` is the description in SKILL.md.
pub(crate) fn chosen_description(
    description: &crate::Description,
    original: &str,
) -> Option<String> {
    let approved = description
        .approved_at
        .as_ref()
        .is_some_and(|at| !at.trim().is_empty());
    match description.active.as_str() {
        "improved" if approved => description.improved.clone(),
        "original" if approved || description.improved.is_some() => Some(original.to_owned()),
        _ => None,
    }
}

/// Why a description proposed in this run was not approved automatically:
/// it stays pending (KIN-27, owner 2026-12-04: a clear reason in JSON).
#[derive(Debug, Clone, serde::Serialize, PartialEq, Eq)]
pub struct AutoApprovalRefusal {
    /// `PROPOSAL_SOURCE_CHANGED`, `ORIGINAL_DESCRIPTION_CHOSEN`,
    /// `AUDIT_RISKY`, `INVALID_AGENT_PROPOSAL`, `DESCRIPTION_INVALID_TEXT`,
    /// `DESCRIPTION_DOES_NOT_FIT`, `DESCRIPTION_UNSUPPORTED`,
    /// `DESCRIPTION_DROPS_ORIGINAL` or `SKILL_MD_UNREADABLE`.
    pub reason_code: String,
    /// For `DESCRIPTION_UNSUPPORTED` and `DESCRIPTION_DROPS_ORIGINAL`: every
    /// new sentence of the proposed description and the result of its
    /// quote, then every sentence of the active description that it leaves
    /// out; absent otherwise.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub sentences: Vec<crate::description_support::SentenceSupport>,
}

/// A new sentence of the proposed description has no quote found word for
/// word in the skill (KIN-27).
pub const DESCRIPTION_UNSUPPORTED: &str = "DESCRIPTION_UNSUPPORTED";
/// The proposed description leaves out a sentence of the active
/// description (security review of 0.8, I2; any sentence since the
/// re-review, round 2, N1 and N3).
pub const DESCRIPTION_DROPS_ORIGINAL: &str = "DESCRIPTION_DROPS_ORIGINAL";
/// The skill's SKILL.md in the vault cannot be read through the pinned
/// reader: a link, a file with more than one hard link, missing, over
/// [`crate::description_support::QUOTE_FILE_LIMIT`] or not UTF-8 (security
/// review of 0.8; recommendation of the implementer, waiting for the owner).
pub const SKILL_MD_UNREADABLE: &str = "SKILL_MD_UNREADABLE";

/// What the checks of an automatic approval found: the original
/// description, read from SKILL.md, when the proposal may be approved, or
/// why it waits.
type Checked = std::result::Result<String, AutoApprovalRefusal>;

fn refused(code: &str) -> Checked {
    Err(AutoApprovalRefusal {
        reason_code: code.into(),
        sentences: Vec::new(),
    })
}

/// Whether `proposal`, proposed in this run for `id`, may be approved
/// automatically (with the original description it was checked against),
/// or why it stays pending.
fn auto_refusal(
    vault: &Vault,
    id: &str,
    metadata: &crate::SkillMetadata,
    proposal: &crate::ClassificationProposal,
    settings: &crate::agent_runner::AllowedValues<'_>,
) -> Result<Checked> {
    if metadata.proposal_source_changed == Some(true) {
        return Ok(refused("PROPOSAL_SOURCE_CHANGED"));
    }
    // An approved description is replaced by a different proposal under the
    // same rule as a first one (owner, 2026-11-24, r6). A return to the
    // original after an improvement is the user's explicit choice, which the
    // owner's r6 rule does not name: that proposal waits, as in r5.
    if metadata.description.active == "original" && metadata.description.improved.is_some() {
        return Ok(refused("ORIGINAL_DESCRIPTION_CHOSEN"));
    }
    // Not risky in the stored audit, nor in a fresh one with the current rules.
    if !AUTO_APPROVED_LEVELS.contains(&metadata.audit.level.as_str()) {
        return Ok(refused("AUDIT_RISKY"));
    }
    let skill = vault.root.join("skills").join(id);
    if !AUTO_APPROVED_LEVELS.contains(&crate::audit::audit_skill(&skill)?.level.as_str()) {
        return Ok(refused("AUDIT_RISKY"));
    }
    // The checks of a manual approval, done here so one unusable description
    // leaves only its own skill pending.
    if crate::agent_runner::validate_proposal(proposal, settings).is_err() {
        return Ok(refused("INVALID_AGENT_PROPOSAL"));
    }
    let description = &proposal.improved_description;
    if description.trim().is_empty() || description.chars().any(char::is_control) {
        return Ok(refused("DESCRIPTION_INVALID_TEXT"));
    }
    // Security review of 0.8: a direction control (U+202A to U+202E, U+2066
    // to U+2069, U+200E, U+200F), or (automated review of its fixes) any
    // hidden character such as U+200B, in the description or in a quote
    // hides or reorders what the review shows; the user reviews it instead.
    let direction = |text: &str| crate::description_support::has_direction_control(text);
    if direction(description)
        || proposal
            .description_support
            .iter()
            .any(|claim| direction(&claim.sentence) || direction(&claim.quote))
    {
        return Ok(refused("DESCRIPTION_INVALID_TEXT"));
    }
    // Security review of 0.8: SKILL.md is read once, through the pinned
    // reader the quotes use (no link, one hard link, at most 1 MiB, UTF-8).
    let mut files = crate::description_support::SkillFiles::open(&skill);
    let Some(text) = files.text("SKILL.md").map(str::to_owned) else {
        return Ok(refused(SKILL_MD_UNREADABLE));
    };
    if !crate::build::description_fits(&text, description) {
        return Ok(refused("DESCRIPTION_DOES_NOT_FIT"));
    }
    // KIN-27 (owner, 2026-12-04; rule of 2026-12-05): approved
    // automatically only when every sentence that is not word for word in
    // the original description is copied word for word as a whole sentence
    // of SKILL.md's body or a file under references/ (its quote).
    let original = frontmatter::parse_skill(&text)?.description;
    let mut sentences = crate::description_support::check_files(&mut files, &original, proposal);
    let supported = crate::description_support::all_supported(&sentences);
    // Security review of 0.8, I2, and re-review, round 2, N1 and N3: nor
    // when it leaves out any sentence of the active description, the one
    // the user chose or SKILL.md's (recommendation of the coordinator,
    // waiting for the owner). A new sentence without a quote is named
    // first.
    let dropped = dropped(&original, &metadata.description, description);
    let reason_code = if !supported {
        DESCRIPTION_UNSUPPORTED
    } else if !dropped.is_empty() {
        DESCRIPTION_DROPS_ORIGINAL
    } else {
        return Ok(Ok(original));
    };
    sentences.extend(dropped);
    Ok(Err(AutoApprovalRefusal {
        reason_code: reason_code.into(),
        sentences,
    }))
}

/// What [`approve_not_risky`] did: the approval, when there was one, and
/// why each other proposed description waits.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AutoApprovalOutcome {
    pub approved: Option<AutoApproval>,
    pub refused: BTreeMap<String, AutoApprovalRefusal>,
}

/// After a classification commit (0.3; r5, scope widened in r6 by the owner
/// on 2026-11-24): approves the proposed descriptions of `ids` whose skill is
/// not risky in the audit, in one commit of their own. Risky skills, a
/// proposal for the previous source, a return to the original, a
/// description that fails the checks, and (KIN-27) one with a new sentence
/// without a quote from the skill stay pending, each with its reason.
pub fn approve_not_risky(vault: &Vault, ids: &[String]) -> Result<AutoApprovalOutcome> {
    let config = vault.config()?;
    let settings = (&config).into();
    let mut updates = BTreeMap::new();
    let mut expected = BTreeMap::new();
    let mut outcome = AutoApprovalOutcome::default();
    for id in ids {
        let (mut metadata, bytes) = edit::read_snapshot(vault, id)?;
        let Some(proposal) = &metadata.proposal else {
            continue;
        };
        let original = match auto_refusal(vault, id, &metadata, proposal, &settings)? {
            Ok(original) => original,
            Err(refusal) => {
                outcome.refused.insert(id.clone(), refusal);
                continue;
            }
        };
        let proposal = metadata.proposal.take().expect("checked above");
        metadata
            .classification
            .overlaps_with
            .extend(proposal.overlaps_with.iter().cloned());
        metadata.classification.overlaps_with.sort();
        metadata.classification.overlaps_with.dedup();
        metadata.description.improved = Some(proposal.improved_description);
        metadata.description.active = "improved".into();
        metadata.description.approved_at = Some(crate::import::timestamp()?);
        metadata.description.original = original;
        metadata.proposal_source_changed = None;
        updates.insert(id.clone(), metadata);
        expected.insert(id.clone(), bytes);
    }
    if updates.is_empty() {
        return Ok(outcome);
    }
    let approved = updates.keys().cloned().collect::<Vec<_>>();
    let mut named = approved
        .iter()
        .take(10)
        .cloned()
        .collect::<Vec<_>>()
        .join(", ");
    if approved.len() > 10 {
        named.push_str(&format!(" and {} more", approved.len() - 10));
    }
    let message = format!(
        "{}{} skill{} that {} not risky: {named}",
        crate::gitlog::AUTOMATIC_APPROVAL_SUBJECT,
        approved.len(),
        if approved.len() == 1 { "" } else { "s" },
        if approved.len() == 1 { "is" } else { "are" },
    );
    let result = edit::apply_checked(vault, &updates, &expected, &message, false)?;
    if result.committed {
        outcome.approved = Some(AutoApproval {
            ids: approved,
            commit: crate::gitlog::head(&vault.root)?,
        });
    }
    Ok(outcome)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn descriptions_that_differ_only_in_whitespace_are_the_same() {
        assert!(same_description(
            "Review  React\ncomponents ",
            " Review React components"
        ));
        assert!(same_description("a\tb", "a b"));
        assert!(!same_description(
            "Review React components",
            "Review react components"
        ));
        assert!(!same_description(
            "Review React components",
            "Review React component"
        ));
        assert!(!same_description("ab", "a b"));
    }

    #[test]
    fn the_chosen_description_is_the_approved_one_or_a_return_to_the_original() {
        let mut description = crate::Description::default();
        assert_eq!(chosen_description(&description, "Original"), None);
        description.improved = Some("Improved".into());
        description.active = "improved".into();
        // Improved but never approved: not a choice.
        assert_eq!(chosen_description(&description, "Original"), None);
        description.approved_at = Some("2026-11-24T00:00:00Z".into());
        assert_eq!(
            chosen_description(&description, "Original").as_deref(),
            Some("Improved")
        );
        description.active = "original".into();
        assert_eq!(
            chosen_description(&description, "Original").as_deref(),
            Some("Original")
        );
    }
}
