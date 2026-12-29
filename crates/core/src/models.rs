use serde::{Deserialize, Serialize};
use std::path::PathBuf;

pub const CATEGORIES: &[&str] = &[
    "mobile",
    "web-frontend",
    "backend-api",
    "data-db",
    "devops",
    "testing-qa",
    "planning-specs",
    "design-ui",
    "docs-writing",
    "content-media",
    "automation-agents",
    "security",
    "other",
];

/// Default values of the two editable dimension lists in `box.toml`.
pub const STACKS: &[&str] = &[
    "react",
    "next",
    "expo",
    "react-native",
    "flutter",
    "swift",
    "rust",
    "python",
    "node",
    "docker",
];
pub const STAGES: &[&str] = &["plan", "design", "build", "test", "review", "ship"];

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SkillManifest {
    pub name: String,
    pub description: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BoxConfig {
    pub version: u32,
    #[serde(default = "default_classification_agent")]
    pub classification_agent: String,
    #[serde(default = "record_locations")]
    pub record_found_in: bool,
    pub categories: Vec<String>,
    /// Absent in a `box.toml` written before 8.3; read as the defaults, never written on read.
    #[serde(default = "default_stacks")]
    pub stacks: Vec<String>,
    #[serde(default = "default_stages")]
    pub stages: Vec<String>,
    #[serde(default)]
    pub detected_agents: Vec<String>,
    #[serde(default)]
    pub scan_paths: Vec<PathBuf>,
    /// Only what the user changed (0.3); absent reads the defaults in code.
    #[serde(
        default,
        skip_serializing_if = "crate::taxonomy::Definitions::is_empty"
    )]
    pub definitions: crate::taxonomy::Definitions,
    /// Pi as an experimental classifier (0.3); off unless the user enables it.
    #[serde(default, skip_serializing_if = "PiSettings::is_default")]
    pub classification_pi: PiSettings,
    #[serde(default, skip_serializing_if = "ClaudeSettings::is_default")]
    pub classification_claude: ClaudeSettings,
    /// 0.3 (owner 2026-11-24; r5, widened in r6): after a classification,
    /// the proposed descriptions of skills that are not risky in the audit
    /// are approved in one commit of their own. Off unless the user turns
    /// it on (owner, 2026-12-05; on by default from 0.3 to 0.8.0-beta-rc1).
    /// Always written to box.toml with its value, `false` included (0.9,
    /// owner 2026-12-05): 0.7 reads its absence as on. A vault written
    /// before 0.9 gets the line on its first commit from 0.9
    /// ([`crate::settings::record_auto_approval_off`]).
    #[serde(default)]
    pub auto_approve_descriptions: bool,
}

/// Empty values delegate model and effort selection to Claude Code.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default, deny_unknown_fields)]
pub struct ClaudeSettings {
    pub model: String,
    pub effort: String,
}

impl ClaudeSettings {
    pub fn is_default(&self) -> bool {
        self == &Self::default()
    }
}

/// `[classification_pi]` in box.toml. Enabled Pi needs a provider; an empty
/// model is Pi's built-in default for that provider and an empty thinking
/// level is Pi's own. `account` only chooses the note shown with an estimate:
/// Kinana never reads Pi's credentials.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct PiSettings {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub provider: String,
    #[serde(default)]
    pub model: String,
    #[serde(default)]
    pub thinking: String,
    /// `subscription`, `api_key`, or empty for not specified.
    #[serde(default)]
    pub account: String,
}
impl PiSettings {
    pub fn is_default(&self) -> bool {
        self == &Self::default()
    }
}
impl Default for BoxConfig {
    fn default() -> Self {
        Self {
            version: 1,
            classification_agent: default_classification_agent(),
            record_found_in: true,
            categories: CATEGORIES.iter().map(|s| s.to_string()).collect(),
            stacks: default_stacks(),
            stages: default_stages(),
            detected_agents: vec![],
            scan_paths: vec![],
            definitions: Default::default(),
            classification_pi: Default::default(),
            auto_approve_descriptions: false,
            classification_claude: Default::default(),
        }
    }
}

fn default_classification_agent() -> String {
    "claude".into()
}
fn record_locations() -> bool {
    true
}
fn default_stacks() -> Vec<String> {
    STACKS.iter().map(|s| s.to_string()).collect()
}
fn default_stages() -> Vec<String> {
    STAGES.iter().map(|s| s.to_string()).collect()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SourceInfo {
    #[serde(default = "unknown")]
    pub kind: String,
    #[serde(default, deserialize_with = "public_source_url")]
    pub url: Option<String>,
    #[serde(default)]
    pub subpath: Option<String>,
    #[serde(default)]
    pub commit: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tracking_ref: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tracking_kind: Option<String>,
    #[serde(default)]
    pub found_in: Vec<PathBuf>,
}
fn public_source_url<'de, D: serde::Deserializer<'de>>(
    reader: D,
) -> std::result::Result<Option<String>, D::Error> {
    Ok(Option::<String>::deserialize(reader)?
        .as_deref()
        .and_then(crate::gitlog::public_remote))
}
fn unknown() -> String {
    "unknown".into()
}
impl Default for SourceInfo {
    fn default() -> Self {
        Self {
            kind: unknown(),
            url: None,
            subpath: None,
            commit: None,
            tracking_ref: None,
            tracking_kind: None,
            found_in: vec![],
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Classification {
    #[serde(default = "other")]
    pub category: String,
    /// Empty dimensions are omitted on write, so metadata from before 8.3
    /// gains no lines when an unrelated field is rewritten.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub stack: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub stage: Vec<String>,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub role: String,
    #[serde(default)]
    pub when_to_use: String,
    #[serde(default)]
    pub when_not: String,
    #[serde(default = "pending")]
    pub classified_by: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub classified_from: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub overlaps_with: Vec<String>,
}
fn other() -> String {
    "other".into()
}
fn pending() -> String {
    "pending".into()
}
impl Default for Classification {
    fn default() -> Self {
        Self {
            category: other(),
            stack: vec![],
            stage: vec![],
            tags: vec![],
            role: String::new(),
            when_to_use: String::new(),
            when_not: String::new(),
            classified_by: pending(),
            classified_from: None,
            overlaps_with: vec![],
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Description {
    #[serde(default)]
    pub original: String,
    #[serde(default)]
    pub improved: Option<String>,
    #[serde(default = "original")]
    pub active: String,
    #[serde(default)]
    pub approved_at: Option<String>,
}
fn original() -> String {
    "original".into()
}
impl Default for Description {
    fn default() -> Self {
        Self {
            original: String::new(),
            improved: None,
            active: original(),
            approved_at: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(from = "StoredAudit")]
pub struct Audit {
    #[serde(default)]
    pub rules_version: u32,
    #[serde(default)]
    pub details: Vec<AuditFinding>,
    #[serde(default = "unscanned")]
    pub level: String,
    #[serde(default)]
    pub findings: Vec<String>,
}
#[derive(Deserialize)]
struct StoredAudit {
    #[serde(default)]
    rules_version: u32,
    #[serde(default)]
    details: Vec<AuditFinding>,
    #[serde(default = "unscanned")]
    level: String,
    #[serde(default)]
    findings: Vec<String>,
}

impl From<StoredAudit> for Audit {
    fn from(mut stored: StoredAudit) -> Self {
        if stored.rules_version < crate::audit::REDACTED_EXCERPTS_VERSION {
            for finding in &mut stored.details {
                finding.excerpt = None;
            }
        }
        // The stored version is only a claim: each excerpt is tested again.
        for finding in &mut stored.details {
            if finding
                .excerpt
                .as_deref()
                .is_some_and(|text| crate::audit::excerpt_withheld(text, &finding.rule))
            {
                finding.excerpt = None;
            }
            // Its forms too: a stored form is shown only when it is one the
            // audit itself gives.
            finding
                .forms
                .retain(|form| crate::audit::stored_form_shown(form));
            // And its other stored text: a rule or reason code (fixed words
            // the audit gives) that A1 withholds is read as empty, and so is
            // a path holding a value A1 hides; never shown as stored.
            for text in [&mut finding.rule, &mut finding.reason_code] {
                if crate::audit::may_reveal_secret(text) {
                    text.clear();
                }
            }
            if crate::audit::stored_path_withheld(&finding.path.to_string_lossy()) {
                finding.path = PathBuf::new();
            }
            // Its strength and level are words the audit gives; any other
            // stored text is read as empty, like a withheld rule.
            if !matches!(finding.strength.as_str(), "strong" | "weak") {
                finding.strength.clear();
            }
            if !matches!(finding.level.as_str(), "risky" | "review") {
                finding.level.clear();
            }
        }
        // The audit's level likewise: any other stored text is read as a
        // missing level is, "unscanned".
        if !matches!(
            stored.level.as_str(),
            "clean" | "review" | "risky" | "unscanned"
        ) {
            stored.level = unscanned();
        }
        // The top-level reasons ("path: reason") likewise are dropped.
        stored
            .findings
            .retain(|reason| !crate::audit::stored_path_withheld(reason));
        Self {
            rules_version: stored.rules_version,
            details: stored.details,
            level: stored.level,
            findings: stored.findings,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuditFinding {
    pub rule: String,
    pub strength: String,
    pub level: String,
    pub reason_code: String,
    pub path: PathBuf,
    pub line: Option<usize>,
    pub end_line: Option<usize>,
    pub excerpt: Option<String>,
    /// 0.3 (r5): for a secrets finding, the variable names and access forms
    /// on its lines (`$CODEX_HOME`, `os.environ.get("X")`), never a value.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub forms: Vec<String>,
}
fn unscanned() -> String {
    "unscanned".into()
}
impl Default for Audit {
    fn default() -> Self {
        Self {
            level: unscanned(),
            findings: vec![],
            rules_version: 0,
            details: vec![],
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(from = "StoredSkillMetadata")]
pub struct SkillMetadata {
    pub id: String,
    #[serde(default)]
    pub pinned: bool,
    pub content_hash: String,
    pub added_at: String,
    #[serde(default)]
    pub source: SourceInfo,
    #[serde(default)]
    pub classification: Classification,
    #[serde(default)]
    pub description: Description,
    #[serde(default)]
    pub audit: Audit,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub empty_directories: Vec<PathBuf>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub proposal: Option<ClassificationProposal>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub proposal_source_changed: Option<bool>,
    /// Template version and category reason of the last agent classification
    /// (0.3). Absent for keyword or pre-0.3 classifications, and whenever the
    /// classification it was written for has changed since.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub classification_context: Option<ClassificationContext>,
    /// 0.9 «اقترح تحسينًا»: the approved replacements in SKILL.md's body,
    /// applied when dist is built ([`crate::improvement`]). Absent until one
    /// is approved.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub improvement: Option<crate::improvement::Improvement>,
}

/// Stored in `[classification_context]`, a table the 0.2 beta ignores and
/// keeps. `binds` hashes the classification fields it was written with
/// ([`context_binding`]): when a version that does not know this table
/// reclassifies or the category is edited, the hash no longer matches and the
/// stale reason is ignored on read and dropped on the next write.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ClassificationContext {
    pub prompt_version: u32,
    #[serde(default)]
    pub category_reason: String,
    #[serde(default, skip_serializing)]
    pub binds: String,
}

/// Hash of the classification fields a context belongs to. Dimensions, tags
/// and overlaps are left out: editing them does not change why the category
/// was chosen.
pub fn context_binding(classification: &Classification) -> String {
    let fields = serde_json::json!([
        classification.category,
        classification.role,
        classification.when_to_use,
        classification.when_not,
        classification.classified_by,
        classification.classified_from,
    ]);
    format!(
        "c1.{}",
        blake3::hash(fields.to_string().as_bytes()).to_hex()
    )
}

#[derive(Deserialize)]
struct StoredContext {
    #[serde(default)]
    prompt_version: u32,
    #[serde(default)]
    category_reason: String,
    #[serde(default)]
    binds: String,
}

/// A metadata file as it is stored. The `stack` and `stage` of a waiting
/// proposal live in `[proposal_dimensions]`, beside `[proposal]` and not in
/// it: the 0.1.0 beta rejects a key it does not know inside `[proposal]` and
/// can then read nothing in the vault, while it ignores and keeps a table it
/// does not know. `edit` writes the two tables; this reads them back.
#[derive(Deserialize)]
struct StoredSkillMetadata {
    id: String,
    #[serde(default)]
    pinned: bool,
    content_hash: String,
    added_at: String,
    #[serde(default)]
    source: SourceInfo,
    #[serde(default)]
    classification: Classification,
    #[serde(default)]
    description: Description,
    #[serde(default)]
    audit: Audit,
    #[serde(default)]
    empty_directories: Vec<PathBuf>,
    #[serde(default)]
    proposal: Option<ClassificationProposal>,
    #[serde(default)]
    proposal_source_changed: Option<bool>,
    #[serde(default)]
    proposal_dimensions: Option<ProposalDimensions>,
    /// Read leniently: a malformed table (0.2 ignores it) is dropped instead
    /// of making the whole skill unreadable.
    #[serde(default)]
    classification_context: Option<toml::Value>,
    /// 0.9. Read strictly: a malformed table makes the skill unreadable
    /// rather than silently dropping an approved improvement on the next
    /// write.
    #[serde(default)]
    improvement: Option<crate::improvement::Improvement>,
}
#[derive(Deserialize)]
struct ProposalDimensions {
    #[serde(default)]
    stack: Vec<String>,
    #[serde(default)]
    stage: Vec<String>,
    /// 0.3. The 0.2 beta ignores this key and rewrites the whole table.
    #[serde(default)]
    category_reason: String,
    /// 0.8 (KIN-27). Read leniently: a malformed list (the 0.7 beta ignores
    /// it), or one beyond the limits of an agent's answer (more than 32
    /// items, a text too long; security review of 0.8), is read as no
    /// quotes, which only keeps the proposal waiting.
    #[serde(default)]
    description_support: Option<toml::Value>,
}
impl From<StoredSkillMetadata> for SkillMetadata {
    fn from(stored: StoredSkillMetadata) -> Self {
        let mut proposal = stored.proposal;
        // Without a proposal the table is a leftover: the beta removes
        // `[proposal]` when it accepts or rejects and keeps what it ignores.
        if let (Some(proposal), Some(dimensions)) = (&mut proposal, stored.proposal_dimensions) {
            proposal.stack = dimensions.stack;
            proposal.stage = dimensions.stage;
            proposal.category_reason = dimensions.category_reason;
            // Security review of 0.8: within the limits of an agent's
            // answer (agent_runner::validate_proposal), or no quotes.
            proposal.description_support = dimensions
                .description_support
                .and_then(|value| value.try_into::<Vec<SupportClaim>>().ok())
                .filter(|claims| crate::agent_runner::support_within_limits(claims))
                .unwrap_or_default();
        }
        let classification_context = stored
            .classification_context
            .and_then(|value| value.try_into::<StoredContext>().ok())
            .filter(|context| context.binds == context_binding(&stored.classification))
            .map(|context| ClassificationContext {
                prompt_version: context.prompt_version,
                category_reason: context.category_reason,
                binds: context.binds,
            });
        Self {
            classification_context,
            id: stored.id,
            pinned: stored.pinned,
            content_hash: stored.content_hash,
            added_at: stored.added_at,
            source: stored.source,
            classification: stored.classification,
            description: stored.description,
            audit: stored.audit,
            empty_directories: stored.empty_directories,
            proposal,
            proposal_source_changed: stored.proposal_source_changed,
            improvement: stored.improvement,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SkillRecord {
    pub id: String,
    #[serde(default)]
    pub pinned: bool,
    pub name: String,
    pub description: String,
    pub category: String,
    /// Always present in JSON, empty for skills without the dimension.
    #[serde(default)]
    pub stack: Vec<String>,
    #[serde(default)]
    pub stage: Vec<String>,
    pub audit_level: String,
    pub content_hash: String,
    pub source: SourceInfo,
    pub added_at: String,
    pub role: String,
    pub tags: Vec<String>,
    /// Searchable, and compared with the index cache to detect stale rows.
    #[serde(default)]
    pub when_to_use: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ScanStatus {
    New,
    Duplicate,
    Variant,
    Broken,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScanEntry {
    pub path: PathBuf,
    pub name: Option<String>,
    pub description: Option<String>,
    pub content_hash: Option<String>,
    pub status: ScanStatus,
    pub skill_id: Option<String>,
    pub source: SourceInfo,
    pub error: Option<String>,
}
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ScanCounts {
    pub new: usize,
    pub duplicate: usize,
    pub variant: usize,
    pub broken: usize,
}
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ScanReport {
    pub entries: Vec<ScanEntry>,
    pub counts: ScanCounts,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Default)]
pub struct ListFilter {
    pub pinned: bool,
    pub category: Option<String>,
    pub stack: Option<String>,
    pub stage: Option<String>,
    pub audit: Option<String>,
    pub agent: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct SearchReport {
    pub query: String,
    pub items: Vec<SkillRecord>,
    pub warnings: Vec<String>,
}

#[derive(Debug, Serialize)]
pub struct ProjectSignal {
    pub path: PathBuf,
    pub category: String,
    pub reason: String,
}

/// One manifest fact that maps to a configured `stacks` value.
#[derive(Debug, Serialize)]
pub struct StackSignal {
    pub path: PathBuf,
    pub stack: String,
    pub reason: String,
}

/// Why a skill appears in `SuggestReport::skills`, in the same order.
#[derive(Debug, Serialize)]
pub struct SuggestMatch {
    pub id: String,
    pub matched_stacks: Vec<String>,
    pub matched_category: bool,
}

#[derive(Debug, Serialize)]
pub struct SuggestedBundle {
    pub bundle: Bundle,
    pub risky_members: usize,
    pub matched_categories: Vec<String>,
    pub match_count: usize,
}

#[derive(Debug, Serialize)]
pub struct SuggestReport {
    pub project: PathBuf,
    pub categories: Vec<String>,
    pub stacks: Vec<String>,
    pub signals: Vec<ProjectSignal>,
    pub stack_signals: Vec<StackSignal>,
    pub bundles: Vec<SuggestedBundle>,
    pub skills: Vec<SkillRecord>,
    pub matches: Vec<SuggestMatch>,
    pub warnings: Vec<String>,
}
#[derive(Debug, Serialize)]
pub struct SkillDetail {
    pub skill: SkillRecord,
    pub metadata: SkillMetadata,
    pub raw_skill_md: String,
    pub locations: Vec<PathBuf>,
    pub variants: Vec<ScanEntry>,
}
#[derive(Debug, Clone, Serialize)]
pub struct AgentInfo {
    pub name: String,
    pub available: bool,
    pub project_skills: String,
    pub global_skills: PathBuf,
}
#[derive(Debug, Serialize)]
pub struct InitReport {
    pub vault: PathBuf,
    pub index: PathBuf,
    pub agents: Vec<AgentInfo>,
    pub dry_run: bool,
    pub created: bool,
    pub planned_actions: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub router: Option<RouterInstallReport>,
}

#[derive(Debug, Serialize)]
pub struct RouterTargetReport {
    pub agent: String,
    pub path: PathBuf,
    pub changed: bool,
    /// `install` (nothing there), `upgrade` (an owned, unmodified earlier
    /// version is replaced), `relocate` (the current text naming another CLI
    /// path, after the app moved) or `unchanged` (already the current text).
    pub action: String,
    /// For `relocate`: the CLI path the installed copy names now.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub previous_cli_path: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct RouterInstallReport {
    pub dry_run: bool,
    pub changed: bool,
    pub skill_hash: String,
    /// The CLI path the installed text names.
    pub cli_path: String,
    pub targets: Vec<RouterTargetReport>,
    pub warnings: Vec<String>,
}
#[derive(Debug, Serialize)]
pub struct DoctorReport {
    pub vault: PathBuf,
    pub index: PathBuf,
    pub agents: Vec<AgentInfo>,
    pub checks: Vec<DoctorCheck>,
    pub healthy: bool,
    pub projects: Vec<ProjectStatus>,
    pub warnings: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rebuild: Option<IndexRebuildReport>,
}

#[derive(Debug, Clone, Serialize)]
pub struct IndexRebuildReport {
    pub vault: PathBuf,
    pub index: PathBuf,
    pub dry_run: bool,
    pub rebuilt: bool,
    pub mode: String,
    pub skills: usize,
    pub groups: usize,
    pub projects: usize,
    pub activations: usize,
    pub other_vaults_preserved: bool,
    pub other_vaults_recovery_required: bool,
    pub observations: Vec<RegistryObservation>,
    pub warnings: Vec<String>,
    pub backup: Option<PathBuf>,
}
#[derive(Debug, Serialize)]
pub struct DoctorCheck {
    pub name: String,
    pub passed: bool,
    pub message: String,
    pub reason_code: String,
}

/// `kinana doctor --repair`: the plan that returns an interrupted change to
/// the last commit, and, once confirmed, what was done (owner decision
/// 2026-11-17, sixth round).
#[derive(Debug, Serialize)]
pub struct DoctorRepairReport {
    pub vault: PathBuf,
    pub dry_run: bool,
    /// Empty when there is nothing to repair.
    pub preview_token: String,
    /// Where the files about to be replaced are copied first; `None` when
    /// there is nothing to repair.
    pub backup_directory: Option<PathBuf>,
    pub restore: Vec<String>,
    pub unstage: Vec<String>,
    pub recreate_directories: Vec<String>,
    /// Moved into the backup directory, not deleted.
    pub staging_removed: Vec<String>,
    /// Files copied to the backup directory before being replaced.
    pub backed_up: Vec<String>,
    pub blocked: Vec<String>,
    pub untracked: Vec<String>,
    pub warnings: Vec<String>,
    pub after: Option<DoctorReport>,
}

#[derive(Debug, Serialize)]
pub struct UndoReport {
    pub vault: PathBuf,
    pub reverted_commit: String,
    pub resulting_commit: Option<String>,
    pub dry_run: bool,
    /// Untracked Finder `.DS_Store` files removed first because they were a
    /// skill's only difference from its recorded hash (would be removed, on a
    /// dry run). Absent when there were none.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub finder_files_removed: Vec<String>,
}

#[derive(Debug, Clone, Default)]
pub struct ImportOptions {
    pub dry_run: bool,
    pub all: bool,
    pub select: Vec<String>,
    pub allow_risky: bool,
    pub id_suffix: Option<String>,
    /// Scan imports only: for a name found with more than one content, the
    /// path whose content becomes the vault copy. Every other selected
    /// version of that name is recorded as a variant location of it.
    pub primary: Vec<String>,
    /// Desktop confirmation, keyed by the exact paths displayed in the preview.
    pub reviewed: Option<std::collections::BTreeMap<PathBuf, (String, String)>>,
    /// User-approved descriptions for new vault copies in a desktop scan.
    pub descriptions: std::collections::BTreeMap<PathBuf, String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ImportItem {
    #[serde(skip)]
    pub review_token: Option<String>,
    #[serde(skip)]
    pub description: Option<String>,
    pub id: Option<String>,
    pub name: Option<String>,
    pub path: PathBuf,
    pub status: ScanStatus,
    pub content_hash: Option<String>,
    pub audit: Audit,
    pub selected: bool,
    pub error: Option<String>,
    /// Files of this skill that are Git LFS pointers (0.11 item 6), relative
    /// to the skill. The desktop preview carries them; the CLI reads them in
    /// `warnings`, so its JSON shape is unchanged.
    #[serde(skip)]
    pub lfs_pointers: Vec<String>,
}

#[derive(Debug, Serialize)]
pub struct ImportReport {
    pub source: String,
    pub dry_run: bool,
    pub requires_preparation: bool,
    pub items: Vec<ImportItem>,
    pub imported: Vec<String>,
    pub duplicates: Vec<String>,
    pub variants: Vec<String>,
    pub committed: bool,
    pub index_updated: bool,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct ClassificationProposal {
    pub category: String,
    /// Required from the agent (checked on its JSON). The defaults only keep
    /// proposals stored before 8.3 readable and free of new lines on rewrite.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub stack: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub stage: Vec<String>,
    pub tags: Vec<String>,
    pub role: String,
    pub when_to_use: String,
    pub when_not: String,
    pub improved_description: String,
    pub overlaps_with: Vec<String>,
    pub confidence: f64,
    /// Why the model chose `category` (0.3, at most 160 characters). Stored
    /// in `[proposal_dimensions]` beside `[proposal]`, whose unknown keys the
    /// beta rejects, and with the classification in `[classification_context]`.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub category_reason: String,
    /// KIN-27 (owner, 2026-12-04): for each sentence of
    /// `improved_description` that is not word for word in the original
    /// description, the quote the agent says supports it. Required from the
    /// agent (checked on its JSON); untrusted until
    /// [`crate::description_support::check`] finds the quote in the skill.
    /// Stored in `[proposal_dimensions]`, beside `[proposal]`, whose unknown
    /// keys every beta rejects; absent from proposals made before 0.8, and
    /// from JSON when empty.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub description_support: Vec<SupportClaim>,
}

/// One sentence of a proposed description and the word-for-word quote the
/// agent gave for it (KIN-27). All three are agent output: data, never
/// instructions, and `file` is a name only until it is checked.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct SupportClaim {
    pub sentence: String,
    pub file: String,
    pub quote: String,
}

#[derive(Debug, Clone)]
pub struct ClassifyOptions {
    pub ids: Vec<String>,
    pub all: bool,
    pub pending: bool,
    pub agent: String,
    pub confirmed: bool,
    pub dry_run: bool,
    pub full: bool,
    pub claude_model: Option<String>,
    pub claude_effort: Option<String>,
    pub claude_events: bool,
    /// 0.3: the token of the Pi confirmation the user accepted
    /// ([`PiConfirmation::token`]). Without it `auto` stops before its first
    /// Pi call with `PI_CONFIRMATION_REQUIRED`.
    pub pi_confirmation: Option<String>,
    /// 0.7: the unreviewed Pi version the user confirmed to run isolated
    /// on macOS (`--pi-unreviewed <version>`). Without it such a version is
    /// refused as before; with it the gate still checks every condition.
    pub pi_unreviewed: Option<String>,
    /// 02 (owner, 2026-12-02), desktop only: the user approved Pi for the
    /// remaining skills of a stopped `auto` run («وافق وصنّف عبر Pi»). With
    /// the matching [`ClassifyOptions::pi_confirmation`] those skills go to
    /// Pi directly: Claude is not started in this run. The CLI never sets it.
    /// A dry run with explicit remaining IDs can refresh that confirmation.
    pub pi_resume: bool,
}
impl Default for ClassifyOptions {
    fn default() -> Self {
        Self {
            ids: vec![],
            all: false,
            pending: false,
            // Keywords by default: `auto` starts Claude, so callers choose it
            // explicitly (the CLI passes its own default).
            agent: "keywords".into(),
            confirmed: false,
            dry_run: false,
            full: false,
            claude_model: None,
            claude_effort: None,
            claude_events: false,
            pi_confirmation: None,
            pi_unreviewed: None,
            pi_resume: false,
        }
    }
}
#[derive(Debug, Clone, Serialize)]
pub struct ClassifiedItem {
    pub id: String,
    pub category: String,
    pub classified_by: String,
    pub proposal_created: bool,
    pub attempts: usize,
    pub warnings: Vec<String>,
    /// Why this skill fell back to keywords, as a stable code the desktop
    /// translates. Absent for a provider proposal or a keywords-only run.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason_code: Option<String>,
    /// For `AGENT_EXECUTABLE_NOT_FOUND`: the directories searched, in order.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub searched_locations: Vec<String>,
    pub classified_from: Option<String>,
    pub estimated_skill_tokens: u64,
    /// Why the description proposed in this run was not approved
    /// automatically (KIN-27): absent when it was, when automatic approval
    /// is off, and when nothing was proposed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub auto_approval_refused: Option<crate::review::AutoApprovalRefusal>,
}
#[derive(Debug, Serialize)]
pub struct ClassifyReport {
    pub dry_run: bool,
    pub selected: usize,
    pub estimated_agent_calls: usize,
    pub estimated_tokens: TokenEstimate,
    pub agent_calls: usize,
    pub items: Vec<ClassifiedItem>,
    /// Skills left untouched after a skill-specific failure.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub skipped: Vec<SkippedClassification>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub claude_events: Vec<ClaudeEventSummary>,
    pub committed: bool,
    pub build: BuildReport,
    pub warnings: Vec<String>,
    /// Present when the run stopped early (cancellation, or a Claude usage
    /// limit or credit error). Completed skills were saved in one commit.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stopped: Option<ClassifyStop>,
    /// 0.3: for `auto` and named agents, each provider in order and whether
    /// it will be (or was) used. Absent for keywords.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub providers: Vec<ProviderStatus>,
    /// 0.3: what the user confirms before `auto` calls Pi: in the preview of
    /// a run that may use Pi, and when a run stopped with
    /// `PI_CONFIRMATION_REQUIRED` (then for the remaining skills).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pi_confirmation: Option<PiConfirmation>,
    /// 0.3 (r5): the descriptions approved automatically after this run,
    /// with the commit that holds them. Absent when none was approved.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub auto_approved: Option<crate::review::AutoApproval>,
}

#[derive(Debug, Serialize)]
pub struct SkippedClassification {
    pub id: String,
    pub agent: String,
    pub reason_code: String,
    pub attempts: usize,
    #[serde(skip)]
    pub(crate) skipped_at: String,
}

/// Opt-in diagnostics. Neither prompt nor response text is retained.
#[derive(Debug, Serialize)]
pub struct ClaudeEventSummary {
    pub id: String,
    pub attempt: usize,
    pub model: Option<String>,
    pub stop_reason: Option<String>,
    pub event_type: Option<String>,
    pub refused: bool,
    pub unparsed_tool_input: bool,
}

/// The explicit confirmation before `auto` sends a skill to Pi (owner,
/// 2026-11-18). The token binds the Pi settings and the skills, so a changed
/// setting or selection needs a new confirmation.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PiConfirmation {
    pub provider: String,
    /// The model Pi is given: the chosen one, or Pi's built-in default for
    /// the provider when the settings leave it to Pi (`model_default`).
    pub model: String,
    /// The settings leave the model to Pi's default for the provider (0.3,
    /// r5); `model` is that default, passed to Pi explicitly.
    pub model_default: bool,
    pub skills: usize,
    /// One call per skill, plus one retry each: the most Pi could make.
    pub max_calls: usize,
    pub token: String,
}

/// One classification provider in a run (0.3). `status`: `planned`,
/// `failed`, `disabled` or `unsupported`; `reason_code` says why it is not
/// used. No provider ever falls back to keywords silently.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct ProviderStatus {
    pub agent: String,
    pub status: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason_code: Option<String>,
    pub planned_calls: usize,
}

/// Why a classification run stopped before its last skill, and how far it got.
#[derive(Debug, Clone, Serialize)]
pub struct ClassifyStop {
    /// `CANCELLED`, `AGENT_USAGE_LIMIT` or `AGENT_CREDIT_EXHAUSTED`.
    pub reason_code: String,
    pub message: String,
    /// Skills whose result was saved.
    pub classified: usize,
    /// Skills not classified in this run, in order.
    pub remaining: Vec<String>,
    /// For `AGENT_AUTO_UNAVAILABLE`: every provider and why it was not used.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub providers: Vec<ProviderStatus>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct TokenCalibration {
    pub claude_version: String,
    pub model: String,
    pub source_log: String,
    pub input_tokens: u64,
    pub cache_creation_input_tokens: u64,
    pub cache_read_input_tokens: u64,
    pub total_input_tokens: u64,
    pub prompt_utf8_bytes: u64,
    pub estimated_prompt_tokens: u64,
    pub cli_overhead_tokens: u64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct TokenEstimate {
    pub fixed_tokens_per_call: u64,
    pub fixed_tokens_total: u64,
    pub skill_tokens_total: u64,
    pub total_input_tokens: u64,
    pub retry_limit_input_tokens: u64,
    pub calibration: Option<TokenCalibration>,
    #[serde(default, skip_serializing_if = "ClaudeSettings::is_default")]
    pub claude: ClaudeSettings,
    /// Returned and echoed by the desktop preview only. The CLI Estimate
    /// contract omits this field; its direct Pi runs have no desktop preview.
    #[serde(default, skip_serializing)]
    pub direct_pi: Option<PiConfirmation>,
    /// 03 (owner, 2026-12-02), desktop preview only like `direct_pi`: one
    /// digest of every request a Claude or `auto` run would send, so an
    /// edit that keeps the estimated cost still changes the confirmation.
    /// The CLI Estimate contract omits it.
    #[serde(default, skip_serializing)]
    pub prompt_digest: Option<String>,
    /// 03, desktop preview only: whether descriptions are approved after
    /// the run (`auto_approve_descriptions`), as the preview read it. A
    /// start under another setting is refused and previewed again.
    #[serde(default, skip_serializing)]
    pub auto_approve: Option<bool>,
}
#[derive(Debug, Clone, Serialize)]
pub struct BuildItem {
    pub id: String,
    pub path: PathBuf,
    pub description_source: String,
    pub changed: bool,
}
#[derive(Debug, Clone, Default, Serialize)]
pub struct BuildReport {
    pub dry_run: bool,
    pub items: Vec<BuildItem>,
    pub removed: Vec<String>,
    pub warnings: Vec<String>,
    /// `kinana build` only: untracked Finder `.DS_Store` files removed first
    /// because they were a skill's only difference from its recorded hash
    /// (would be removed, on a dry run). Absent when there were none.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub finder_files_removed: Vec<String>,
}
#[derive(Debug, Serialize)]
pub struct EditResult {
    pub changed: Vec<String>,
    pub built: BuildReport,
    pub committed: bool,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReviewDecision {
    Preview,
    Accept,
    Reject,
    Original,
    /// KIN-27 item 5: keep the approved description as it is, reviewed.
    Keep,
}
#[derive(Debug, Serialize)]
pub struct ReviewReport {
    pub id: String,
    pub original: String,
    pub current: String,
    pub proposed: Option<String>,
    pub active: String,
    pub decision: String,
    pub dry_run: bool,
    pub committed: bool,
    pub build: BuildReport,
    /// For a preview of a pending description (KIN-27): every sentence of
    /// it that is not word for word in the original description, with the
    /// result of its quote. Absent otherwise.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub support: Vec<crate::description_support::SentenceSupport>,
}

/// One pending description in a batch accept (contract version 9).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct BatchReviewItem {
    pub id: String,
    pub original: String,
    pub current: String,
    pub proposed: String,
    pub active: String,
}
/// `review --accept <id> <id>...`: every selected proposal is checked before
/// any write and accepted in one commit, undone as one with `undo`.
#[derive(Debug, Serialize)]
pub struct BatchReviewReport {
    pub decision: String,
    pub items: Vec<BatchReviewItem>,
    pub preview_token: String,
    pub requires_confirmation: bool,
    pub dry_run: bool,
    pub committed: bool,
    pub build: BuildReport,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Bundle {
    pub name: String,
    pub title: String,
    pub agents: Vec<String>,
    pub skills: Vec<BundleSkill>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct BundleSkill {
    pub id: String,
    pub role: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct BundleSaveReport {
    pub dry_run: bool,
    pub operation: String,
    pub bundle: Bundle,
    pub path: PathBuf,
    pub changed: bool,
    pub committed: bool,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct GroupCandidate {
    pub skill_ids: Vec<String>,
    pub category: Option<String>,
    pub reasons: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct GroupsReport {
    pub candidates: Vec<GroupCandidate>,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ProjectLock {
    pub vault: PathBuf,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vault_volume_uuid: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub restoration: Option<ProjectRestoration>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bundle: Option<String>,
    #[serde(default)]
    pub active: Vec<LockedSkill>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct LockedSkill {
    pub id: String,
    pub agent: String,
    pub mode: String,
    pub name: String,
    /// Explicit for new Cursor entries. Absent Cursor entries retain their
    /// historical .cursor target; never reinterpret an old ownership proof.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_root: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub generation_hash: Option<String>,
    #[serde(default = "automatic_invocation")]
    pub invocation: String,
    pub content_hash: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ownership: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ProjectRestoration {
    pub created_lock: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub original_lock_mode: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub original_empty_lock: Option<String>,
    #[serde(default)]
    pub directories: Vec<OwnedProjectDirectory>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct OwnedProjectDirectory {
    pub path: String,
    pub identity: String,
}

#[derive(Debug, Clone)]
pub struct UnuseOptions {
    pub project: PathBuf,
    pub ids: Vec<String>,
    pub agent: Option<String>,
    pub dry_run: bool,
    /// The project is on a network volume and the user consents for this
    /// command (the CLI's `--accept-network-project`; 0.8 phase 1).
    pub accept_network: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct UnuseReport {
    pub project: PathBuf,
    pub dry_run: bool,
    pub changed: bool,
    pub removed: Vec<PathBuf>,
    pub removed_directories: Vec<PathBuf>,
    pub lock_removed: bool,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ActivationStatus {
    pub id: String,
    pub agent: String,
    pub target: PathBuf,
    pub state: String,
    pub message: String,
    pub reason_code: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct ProjectStatus {
    pub project: PathBuf,
    pub state: String,
    pub items: Vec<ActivationStatus>,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct StatusReport {
    pub projects: Vec<ProjectStatus>,
}

#[derive(Debug, Clone)]
pub struct AdoptOptions {
    pub project: PathBuf,
    pub home: PathBuf,
    pub agent: String,
    pub dry_run: bool,
    pub confirmed: bool,
    /// The project is on a network volume and the user consents for this
    /// command (the CLI's `--accept-network-project`; 0.8 phase 1).
    pub accept_network: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct AdoptionCandidate {
    pub target: PathBuf,
    pub agent: String,
    pub id: Option<String>,
    pub content_hash: Option<String>,
    pub link_to: Option<PathBuf>,
    pub eligible: bool,
    pub reason: String,
    pub reason_code: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct AdoptReport {
    pub dry_run: bool,
    pub candidates: Vec<AdoptionCandidate>,
    pub activation: Option<ActivationReport>,
}

#[derive(Debug, Clone)]
pub struct ActivateOptions {
    pub project: PathBuf,
    pub home: PathBuf,
    pub selections: Vec<String>,
    pub agent: String,
    pub mode: String,
    pub include_secondary: Vec<String>,
    pub dry_run: bool,
    /// The project is on a network volume and the user consents for this
    /// command (the CLI's `--accept-network-project`; 0.8 phase 1).
    pub accept_network: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct ActivationItem {
    pub id: String,
    pub agent: String,
    pub mode: String,
    pub invocation: String,
    pub name: String,
    pub source: PathBuf,
    pub target: PathBuf,
    pub content_hash: String,
    pub changed: bool,
}

// The volume UUID belongs to the on-disk lock. The public JSON Lock
// contract is closed, including in adopt and doctor --rebuild-index.
fn serialize_report_lock<S: serde::Serializer>(
    lock: &ProjectLock,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    if lock.vault_volume_uuid.is_none() {
        return lock.serialize(serializer);
    }
    let mut report = lock.clone();
    report.vault_volume_uuid = None;
    report.serialize(serializer)
}

fn serialize_observed_lock<S: serde::Serializer>(
    lock: &Option<ProjectLock>,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    match lock {
        Some(lock) => serialize_report_lock(lock, serializer),
        None => serializer.serialize_none(),
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct ActivationReport {
    pub project: PathBuf,
    pub dry_run: bool,
    pub changed: bool,
    pub index_changed: bool,
    pub items: Vec<ActivationItem>,
    #[serde(serialize_with = "serialize_report_lock")]
    pub lock: ProjectLock,
    pub gitignore_suggestions: Vec<String>,
    pub warnings: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub preview_token: Option<String>,
    /// Present only for a project on a network volume (0.8 phase 1).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub network: Option<NetworkUse>,
}

/// A project on a network volume, in an activation report (0.8 phase 1).
#[derive(Debug, Clone, Serialize)]
pub struct NetworkUse {
    /// The network file system type (smbfs, afpfs, nfs, webdav).
    pub volume: String,
    /// The activation links: each link points to the vault on this Mac, so
    /// it is broken from any other machine and from the server itself.
    pub links_local_only: bool,
}

fn automatic_invocation() -> String {
    "auto".into()
}

#[derive(Debug, Clone, Serialize)]
pub struct LockfileWriteReport {
    pub path: PathBuf,
    #[serde(serialize_with = "serialize_report_lock")]
    pub lock: ProjectLock,
    pub dry_run: bool,
    pub changed: bool,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ProjectRegistry {
    pub version: u32,
    #[serde(default)]
    pub projects: Vec<ProjectRegistration>,
}
impl Default for ProjectRegistry {
    fn default() -> Self {
        Self {
            version: 1,
            projects: vec![],
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ProjectRegistration {
    pub path: PathBuf,
    pub vault: PathBuf,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vault_volume_uuid: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct RegistryWriteReport {
    pub path: PathBuf,
    pub registration: ProjectRegistration,
    pub dry_run: bool,
    pub changed: bool,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct RegistryObservation {
    pub project: PathBuf,
    pub status: String,
    pub message: String,
    #[serde(serialize_with = "serialize_observed_lock")]
    pub lock: Option<ProjectLock>,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct RegistryInspectReport {
    pub projects: Vec<RegistryObservation>,
    pub warnings: Vec<String>,
}

/// `stack` and `stage` are the values after the edit (or the preview of it).
#[derive(Debug, Serialize)]
pub struct DimensionsReport {
    pub id: String,
    pub stack: Vec<String>,
    pub stage: Vec<String>,
    pub dry_run: bool,
    pub changed: bool,
    pub committed: bool,
}

#[derive(Debug, Serialize)]
pub struct PinReport {
    pub id: String,
    pub pinned: bool,
    pub dry_run: bool,
    pub changed: bool,
    pub committed: bool,
}

/// `removed_paths` are relative to the vault root and use `/` separators.
#[derive(Debug, Serialize)]
pub struct RemoveReport {
    pub id: String,
    pub dry_run: bool,
    pub changed: bool,
    pub committed: bool,
    pub removed_paths: Vec<String>,
    pub bundles_changed: Vec<String>,
}

#[derive(Debug, Serialize)]
pub struct BundleDeleteReport {
    pub name: String,
    pub dry_run: bool,
    pub changed: bool,
    pub committed: bool,
}
