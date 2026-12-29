//! Skill health, phase 1 (0.6): the level of each registered project and
//! agent, and the short reports an agent sends with `kinana report`.
//!
//! Everything lives in one private file next to the local index,
//! `skill-health-<blake3(vault root)>.json` (mode 0600, replaced atomically
//! through [`crate::local_state`]). Nothing is written to a project, the vault
//! or Git; nothing is read from agent logs; no process is started and nothing
//! leaves the machine. The level file is not a security boundary: it only
//! decides whether Kinana accepts reports, within the limits below.
//!
//! Every refusal happens before the write, so a refused report leaves the
//! file byte for byte as it was.
use crate::activation_transaction::Snapshot;
use crate::vault::{self, Vault};
use crate::{Error, Result, audit, index, local_state, project_registry, state};
use serde::{Deserialize, Deserializer, Serialize};
use std::path::{Path, PathBuf};

/// The agents a level and a report can name.
pub const AGENTS: [&str; 3] = ["claude", "codex", "cursor"];
/// Report outcomes; `failed` when none is given.
pub const OUTCOMES: [&str; 3] = ["failed", "partial", "worked"];
/// Characters (Unicode scalar values) in one text field.
pub const FIELD_CHARS: usize = 600;
/// UTF-8 bytes of the text fields of one report together.
pub const REPORT_BYTES: usize = 3 * 1024;
/// Reports for one skill from one agent in any 24 hours.
pub const PER_SKILL_AGENT_DAY: usize = 10;
/// Reports kept for one skill; the oldest goes when a new one arrives.
pub const PER_SKILL: usize = 50;
/// Reports kept for one vault.
pub const PER_VAULT: usize = 2000;
/// Size of the state file.
pub const STATE_BYTES: usize = 4 * 1024 * 1024;
/// Days a report is kept: hidden when older, removed at the next write.
pub const RETENTION_DAYS: u64 = 90;

const DAY: u64 = 86_400;
const FILE_PREFIX: &str = "skill-health";
const STATE_VERSION: u32 = 1;

/// The limits a report answer states (`limits` in `kinana report --json`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Limits {
    pub field_chars: usize,
    pub report_bytes: usize,
    pub per_skill_agent_day: usize,
    pub retention_days: u64,
}
pub const LIMITS: Limits = Limits {
    field_chars: FIELD_CHARS,
    report_bytes: REPORT_BYTES,
    per_skill_agent_day: PER_SKILL_AGENT_DAY,
    retention_days: RETENTION_DAYS,
};

/// A project and agent at a level above 0. Level 0 is the absence of an entry.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LevelEntry {
    /// The project path as recorded in `projects.toml`.
    pub project: PathBuf,
    pub agent: String,
    pub level: u8,
}

/// A report as saved, after withholding.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HealthReport {
    /// `hr1.` and the blake3 digest of the saved fields and the receipt time.
    pub id: String,
    pub skill_id: String,
    /// The skill's content hash when the report arrived, not its text.
    pub skill_digest: String,
    pub agent: String,
    /// The project path as recorded in `projects.toml`.
    pub project: PathBuf,
    pub received_at: String,
    pub outcome: String,
    /// `None` (JSON `null`) when withheld; the name is then in `withheld`.
    pub tried: Option<String>,
    pub expected: Option<String>,
    pub happened: Option<String>,
    /// Absent when not sent; `Some(None)` (JSON `null`) when withheld.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "present"
    )]
    pub fix: Option<Option<String>>,
    pub withheld: Vec<String>,
}

fn present<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> std::result::Result<Option<Option<String>>, D::Error> {
    Option::<String>::deserialize(deserializer).map(Some)
}

/// What `kinana report` sends. Only these fields: no path, no file, no stdin.
#[derive(Clone, Debug, Default)]
pub struct ReportInput {
    pub skill_id: String,
    pub agent: String,
    pub outcome: Option<String>,
    pub tried: String,
    pub expected: String,
    pub happened: String,
    pub fix: Option<String>,
}

/// The answer to a report: recorded (`false` for a preview) and the report
/// exactly as saved.
#[derive(Clone, Debug, Serialize)]
pub struct ReportOutcome {
    pub recorded: bool,
    pub report: HealthReport,
    pub limits: Limits,
}

/// A level change, or the lowering to 0 with its removed reports.
#[derive(Clone, Debug, Serialize)]
pub struct LevelReport {
    pub project: PathBuf,
    pub agent: String,
    pub level: u8,
    pub changed: bool,
    pub removed_reports: usize,
}

/// What lowering a project and agent to level 0 would remove, and the token
/// that confirms exactly this state.
#[derive(Clone, Debug, Serialize)]
pub struct HealthOffPreview {
    pub project: PathBuf,
    pub agent: String,
    pub level: u8,
    pub reports: usize,
    pub confirmation: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct HealthState {
    version: u32,
    #[serde(default)]
    levels: Vec<LevelEntry>,
    /// Oldest first.
    #[serde(default)]
    reports: Vec<HealthReport>,
}

struct Loaded {
    path: PathBuf,
    prior: Option<Snapshot>,
    state: HealthState,
}

/// Seconds since the Unix epoch, now.
pub fn now() -> Result<u64> {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs())
        .map_err(|error| Error::new("CLOCK_ERROR", error.to_string()))
}

/// The level of `project` (as registered) for `agent`. A project no longer in
/// `projects.toml` is at level 0.
pub fn level(vault: &Vault, project: &Path, agent: &str) -> Result<u8> {
    let agent = known_agent(agent)?;
    let loaded = load(vault)?;
    Ok(level_in(&loaded.state, &registered(vault)?, project, agent))
}

/// Every registered project and agent above level 0.
pub fn levels(vault: &Vault) -> Result<Vec<LevelEntry>> {
    let loaded = load(vault)?;
    let registered = registered(vault)?;
    Ok(loaded
        .state
        .levels
        .into_iter()
        .filter(|entry| registered.contains(&entry.project))
        .collect())
}

/// The saved reports, oldest first, without those older than the retention.
pub fn reports(vault: &Vault) -> Result<Vec<HealthReport>> {
    reports_at(vault, now()?)
}

/// [`reports`] at a given time (seconds since the epoch).
pub fn reports_at(vault: &Vault, now: u64) -> Result<Vec<HealthReport>> {
    Ok(load(vault)?
        .state
        .reports
        .into_iter()
        .filter(|report| !expired(report, now))
        .collect())
}

/// `report` with its saved text tested by A1 again, as [`health`] shows it:
/// the local file may have been edited, or written under older rules. A
/// field that may reveal a secret becomes withheld (`None`, `fix` as
/// `Some(None)`) and its name is added to `withheld`. Nothing is rewritten.
/// «اقترح تحسينًا» sends and verifies a quote against [`for_model`], which
/// starts with this (S4, security review of 0.9).
pub(crate) fn tested_again(mut report: HealthReport) -> HealthReport {
    let mut withhold = |name: &str, value: &mut Option<String>| {
        if value.as_deref().is_some_and(audit::may_reveal_secret) {
            *value = None;
            if !report.withheld.iter().any(|field| field == name) {
                report.withheld.push(name.to_owned());
            }
        }
    };
    withhold("tried", &mut report.tried);
    withhold("expected", &mut report.expected);
    withhold("happened", &mut report.happened);
    if let Some(fix) = report.fix.as_mut() {
        withhold("fix", fix);
    }
    report
}

/// A report as «اقترح تحسينًا» sends it to the model and verifies a quote
/// against it: [`tested_again`], then every absolute path in its text
/// written as `~/…` under the home folder, or `<path>` elsewhere (L5, owner
/// decision 2026-12-06). Nothing is rewritten in the saved reports.
pub(crate) fn for_model(report: HealthReport) -> HealthReport {
    let home = std::env::var_os("HOME").and_then(|home| home.into_string().ok());
    for_model_with(report, home.as_deref())
}

/// [`for_model`] with the home folder given.
pub(crate) fn for_model_with(report: HealthReport, home: Option<&str>) -> HealthReport {
    let mut report = tested_again(report);
    let redact = |value: &mut Option<String>| {
        if let Some(text) = value.as_mut() {
            *text = paths_redacted(text, home);
        }
    };
    redact(&mut report.tried);
    redact(&mut report.expected);
    redact(&mut report.happened);
    if let Some(fix) = report.fix.as_mut() {
        redact(fix);
    }
    report
}

/// First folders of an absolute path read as a path even alone (`/tmp`).
const PATH_ROOTS: &[&str] = &[
    "Applications",
    "Library",
    "System",
    "Users",
    "Volumes",
    "bin",
    "cores",
    "dev",
    "etc",
    "home",
    "mnt",
    "nix",
    "opt",
    "private",
    "proc",
    "root",
    "sbin",
    "srv",
    "tmp",
    "usr",
    "var",
];

/// `text` with the home folder written `~` and every other absolute path
/// `<path>`. An absolute path starts with `/` where a word cannot go on:
/// at the start, after anything but a letter, a digit or one of
/// `./~\_-$%+@`, or right after a one-letter option (`-I/usr/include`).
/// It has two folders or more, or one of [`PATH_ROOTS`]. A Windows path
/// starts with a drive letter and `:\` (or `:/`), a network path with
/// `\\` (`\\?\` and `\\.\` too). A slash, a root folder of
/// [`PATH_ROOTS`] and another slash start a path after anything
/// (`file://localhost/Users/a`, `--out/Users/a`, `مسار/Users/a`). In
/// `file:///x` the path starts at the third slash. A path ends at
/// whitespace, a quote, a closing bracket, `,`, `;`, `|` or `*`, and it
/// takes in the next words after single spaces that go on with its
/// separator (`/Users/a/My Projects/b`), so no folder name is left
/// behind. A URL (`https://…`), a slash inside a word (`and/or`) and
/// `~/x` are left as they are.
pub(crate) fn paths_redacted(text: &str, home: Option<&str>) -> String {
    let stops = |c: char| c.is_whitespace() || "\"'`)]}>,;|*«»“”‘’".contains(c);
    let in_word = |c: char| c.is_alphanumeric() || "./~\\_-$%+@".contains(c);
    let home = home
        .map(|home| home.trim_end_matches('/'))
        .filter(|home| home.len() > 1 && home.starts_with('/'));
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    let mut previous: Option<char> = None;
    while let Some(c) = rest.chars().next() {
        let boundary = previous.is_none_or(|p| !in_word(p)) || after_short_option(&out);
        if boundary && rest.starts_with("///") {
            out.push_str("//");
            rest = &rest[2..];
            continue;
        }
        let drive = boundary
            && c.is_ascii_alphabetic()
            && (rest[1..].starts_with(":\\") || rest[1..].starts_with(":/"));
        let network = boundary
            && rest.starts_with("\\\\")
            && (rest[2..].starts_with(|c: char| c.is_alphanumeric())
                || rest[2..].starts_with("?\\")
                || rest[2..].starts_with(".\\"));
        let windows = drive || network;
        // `/Users/…` after anything (`file://localhost/Users/a`,
        // `--out/Users/a`): a root folder followed by another.
        let rooted = c == '/'
            && previous != Some('~')
            && PATH_ROOTS.iter().any(|root| {
                // Folder names on macOS do not depend on case.
                rest.get(1..=root.len())
                    .is_some_and(|name| name.eq_ignore_ascii_case(root))
                    && rest[1 + root.len()..].starts_with('/')
            });
        if ((boundary && (c == '/' || windows)) || rooted) && !rest.starts_with("//") {
            let separator = if windows { '\\' } else { '/' };
            let mut end = rest.find(stops).unwrap_or(rest.len());
            // Folder names with spaces: the next words that go on with the
            // separator belong to the path.
            while let Some(next) = rest[end..].strip_prefix(' ') {
                let length = next.find(stops).unwrap_or(next.len());
                let word = &next[..length];
                if word.is_empty()
                    || !word.contains(separator)
                    || word.starts_with(['/', '\\', '~'])
                    || word.contains("://")
                {
                    break;
                }
                end += 1 + length;
            }
            let run = rest[..end].trim_end_matches(['.', ':', '!', '?']);
            if !run.is_empty() {
                let replaced = if windows {
                    Some("<path>".to_owned())
                } else if let Some(home) = home
                    && let Some(after) = run.strip_prefix(home)
                    && (after.is_empty() || after.starts_with('/'))
                {
                    Some(format!("~{after}"))
                } else {
                    let folders: Vec<&str> = run[1..]
                        .split('/')
                        .filter(|part| !part.is_empty())
                        .collect();
                    (folders.len() >= 2
                        || folders.first().is_some_and(|first| {
                            PATH_ROOTS
                                .iter()
                                .any(|root| root.eq_ignore_ascii_case(first))
                        }))
                    .then(|| "<path>".to_owned())
                };
                if let Some(replaced) = replaced {
                    out.push_str(&replaced);
                    rest = &rest[run.len()..];
                    previous = run.chars().next_back();
                    continue;
                }
            }
        }
        out.push(c);
        previous = Some(c);
        rest = &rest[c.len_utf8()..];
    }
    out
}

/// `out` ends with a one-letter option (`-I`) that starts a word.
fn after_short_option(out: &str) -> bool {
    let mut back = out.chars().rev();
    match (back.next(), back.next(), back.next()) {
        (Some(letter), Some('-'), before) => {
            letter.is_ascii_alphabetic() && before.is_none_or(char::is_whitespace)
        }
        _ => false,
    }
}

/// Validate and save one report from the project that contains `cwd`.
/// With `dry_run`, everything is checked and nothing is written.
pub fn submit(
    vault: &Vault,
    cwd: &Path,
    input: &ReportInput,
    dry_run: bool,
) -> Result<ReportOutcome> {
    submit_at(vault, cwd, input, dry_run, now()?)
}

/// [`submit`] at a given time (seconds since the epoch).
pub fn submit_at(
    vault: &Vault,
    cwd: &Path,
    input: &ReportInput,
    dry_run: bool,
    now: u64,
) -> Result<ReportOutcome> {
    // Read and check without the writer lease first, so a refusal never
    // waits on, or competes with, another writer.
    let planned = plan(vault, cwd, input, now)?;
    if dry_run {
        return Ok(outcome(false, planned.report));
    }
    let _writing = writing(vault)?;
    let planned = plan(vault, cwd, input, now)?;
    if let Some(data) = planned.data {
        local_state::write_private(planned.loaded.path, planned.loaded.prior, data)?;
    }
    Ok(outcome(true, planned.report))
}

/// Raise a registered project and agent to level 1 (`acknowledged` is the
/// consent dialog), or keep it there. Lowering goes through
/// [`preview_health_off`] and [`confirm_health_off`].
pub fn set_level(
    vault: &Vault,
    project: &Path,
    agent: &str,
    level: u8,
    acknowledged: bool,
) -> Result<LevelReport> {
    let agent = known_agent(agent)?;
    match level {
        1 => {}
        0 => {
            return Err(Error::new(
                "HEALTH_CONFIRMATION_REQUIRED",
                "Lowering skill health to level 0 removes its reports: preview it, then confirm the token",
            ));
        }
        _ => {
            return Err(Error::new(
                "HEALTH_LEVEL_INVALID",
                "Skill health levels in this version are 0 and 1",
            ));
        }
    }
    let _writing = writing(vault)?;
    let registered = registered(vault)?;
    let project = registered_project(&registered, project)?;
    let loaded = load(vault)?;
    let mut report = LevelReport {
        project: project.clone(),
        agent: agent.into(),
        level: 1,
        changed: false,
        removed_reports: 0,
    };
    if level_in(&loaded.state, &registered, &project, agent) == 1 {
        return Ok(report);
    }
    if !acknowledged {
        return Err(Error::new(
            "HEALTH_ACKNOWLEDGEMENT_REQUIRED",
            "Raising skill health to level 1 needs the consent dialog's acknowledgement",
        ));
    }
    let mut next = loaded.state.clone();
    prune(&mut next, &registered, now()?);
    next.levels.push(LevelEntry {
        project,
        agent: agent.into(),
        level: 1,
    });
    let data = encode(&next)?;
    if data.len() > STATE_BYTES {
        return Err(limit("The skill health state file is at its size limit"));
    }
    local_state::write_private(loaded.path, loaded.prior, data)?;
    report.changed = true;
    Ok(report)
}

/// How many reports lowering `project` and `agent` to level 0 removes, and
/// the token that confirms it.
pub fn preview_health_off(vault: &Vault, project: &Path, agent: &str) -> Result<HealthOffPreview> {
    preview_health_off_at(vault, project, agent, now()?)
}

/// [`preview_health_off`] at a given time (seconds since the epoch).
pub fn preview_health_off_at(
    vault: &Vault,
    project: &Path,
    agent: &str,
    now: u64,
) -> Result<HealthOffPreview> {
    let agent = known_agent(agent)?;
    let registered = registered(vault)?;
    let project = registered_project(&registered, project)?;
    let loaded = load(vault)?;
    Ok(HealthOffPreview {
        level: level_in(&loaded.state, &registered, &project, agent),
        reports: loaded
            .state
            .reports
            .iter()
            .filter(|r| r.project == project && r.agent == agent && !expired(r, now))
            .count(),
        confirmation: off_token(&loaded, &project, agent),
        project,
        agent: agent.into(),
    })
}

/// Lower `project` and `agent` to level 0 and remove their reports, in one
/// atomic write, if the state still matches the preview's token.
pub fn confirm_health_off(
    vault: &Vault,
    project: &Path,
    agent: &str,
    confirmation: &str,
) -> Result<LevelReport> {
    confirm_health_off_at(vault, project, agent, confirmation, now()?)
}

/// [`confirm_health_off`] at a given time (seconds since the epoch).
pub fn confirm_health_off_at(
    vault: &Vault,
    project: &Path,
    agent: &str,
    confirmation: &str,
    now: u64,
) -> Result<LevelReport> {
    let agent = known_agent(agent)?;
    let _writing = writing(vault)?;
    let registered = registered(vault)?;
    let project = registered_project(&registered, project)?;
    let loaded = load(vault)?;
    if off_token(&loaded, &project, agent) != confirmation {
        return Err(Error::new(
            "HEALTH_PREVIEW_CHANGED",
            "Skill health changed after the preview; preview lowering the level again",
        ));
    }
    let mut next = loaded.state.clone();
    let before = next.reports.len();
    // Counted as the preview counted them: reports past the retention were
    // not shown, and the next write removes them anyway.
    let shown = next
        .reports
        .iter()
        .filter(|r| r.project == project && r.agent == agent && !expired(r, now))
        .count();
    next.reports
        .retain(|r| !(r.project == project && r.agent == agent));
    let removed = before - next.reports.len();
    let had_level = next.levels.len();
    next.levels
        .retain(|l| !(l.project == project && l.agent == agent));
    let changed = removed > 0 || had_level != next.levels.len();
    if changed {
        prune(&mut next, &registered, now);
        local_state::write_private(loaded.path, loaded.prior, encode(&next)?)?;
    }
    Ok(LevelReport {
        project,
        agent: agent.into(),
        level: 0,
        changed,
        removed_reports: shown,
    })
}

struct Planned {
    loaded: Loaded,
    report: HealthReport,
    /// The new file, or `None` when this exact report is already saved.
    data: Option<Vec<u8>>,
}

fn plan(vault: &Vault, cwd: &Path, input: &ReportInput, now: u64) -> Result<Planned> {
    let agent = known(&input.agent, &AGENTS, "--agent")?;
    let outcome = match &input.outcome {
        Some(outcome) => known(outcome, &OUTCOMES, "--outcome")?,
        None => "failed",
    };
    let project = project_registry::containing(vault, cwd)?
        .ok_or_else(off)?
        .path;
    let loaded = load(vault)?;
    let registered = registered(vault)?;
    if level_in(&loaded.state, &registered, &project, agent) == 0 {
        return Err(off());
    }
    let fields = [
        ("tried", Some(input.tried.as_str())),
        ("expected", Some(input.expected.as_str())),
        ("happened", Some(input.happened.as_str())),
        ("fix", input.fix.as_deref()),
    ];
    let mut bytes = 0;
    for (name, value) in fields {
        if let Some(value) = value {
            check_field(name, value)?;
            bytes += value.len();
        }
    }
    if bytes > REPORT_BYTES {
        return Err(Error::new(
            "REPORT_TOO_LARGE",
            format!("A report's text fields together are limited to {REPORT_BYTES} UTF-8 bytes"),
        ));
    }
    let skill_digest = digest(vault, &input.skill_id)?;

    let mut withheld = Vec::new();
    let mut keep = |name: &str, value: &str| {
        if audit::may_reveal_secret(value) {
            withheld.push(name.to_owned());
            None
        } else {
            Some(value.to_owned())
        }
    };
    let tried = keep("tried", &input.tried);
    let expected = keep("expected", &input.expected);
    let happened = keep("happened", &input.happened);
    let fix = input.fix.as_deref().map(|value| keep("fix", value));
    let mut report = HealthReport {
        id: String::new(),
        skill_id: input.skill_id.clone(),
        skill_digest,
        agent: agent.into(),
        project,
        received_at: format_utc(now),
        outcome: outcome.into(),
        tried,
        expected,
        happened,
        fix,
        withheld,
    };
    report.id = report_id(&report);

    let mut next = loaded.state.clone();
    prune(&mut next, &registered, now);
    if next.reports.iter().any(|saved| saved.id == report.id) {
        // The same facts from the same project at the same second: one report.
        return Ok(Planned {
            loaded,
            report,
            data: None,
        });
    }
    let today = next
        .reports
        .iter()
        .filter(|r| {
            r.skill_id == report.skill_id && r.agent == report.agent && received(r) + DAY > now
        })
        .count();
    if today >= PER_SKILL_AGENT_DAY {
        return Err(limit(format!(
            "At most {PER_SKILL_AGENT_DAY} reports for one skill from one agent in 24 hours"
        )));
    }
    next.reports.push(report.clone());
    while next
        .reports
        .iter()
        .filter(|r| r.skill_id == report.skill_id)
        .count()
        > PER_SKILL
    {
        let oldest = next
            .reports
            .iter()
            .position(|r| r.skill_id == report.skill_id)
            .expect("a report of this skill");
        next.reports.remove(oldest);
    }
    if next.reports.len() > PER_VAULT {
        return Err(limit(format!(
            "At most {PER_VAULT} skill health reports are kept for one vault"
        )));
    }
    let data = encode(&next)?;
    if data.len() > STATE_BYTES {
        return Err(limit("The skill health state file is at its size limit"));
    }
    Ok(Planned {
        loaded,
        report,
        data: Some(data),
    })
}

fn outcome(recorded: bool, report: HealthReport) -> ReportOutcome {
    ReportOutcome {
        recorded,
        report,
        limits: LIMITS,
    }
}

fn check_field(name: &str, value: &str) -> Result<()> {
    if value.trim().is_empty() || value.chars().any(|c| c.is_control() && c != '\n') {
        return Err(Error::new(
            "REPORT_FIELD_INVALID",
            format!(
                "--{name} must be non-empty text with no control characters other than a line break"
            ),
        ));
    }
    if value.chars().count() > FIELD_CHARS {
        return Err(Error::new(
            "REPORT_TOO_LARGE",
            format!("--{name} is limited to {FIELD_CHARS} characters"),
        ));
    }
    Ok(())
}

fn known<'a>(value: &str, allowed: &[&'a str], option: &str) -> Result<&'a str> {
    allowed
        .iter()
        .find(|candidate| **candidate == value)
        .copied()
        .ok_or_else(|| {
            Error::new(
                "REPORT_FIELD_INVALID",
                format!("{option} must be one of: {}", allowed.join(", ")),
            )
        })
}

fn known_agent(agent: &str) -> Result<&'static str> {
    AGENTS
        .iter()
        .find(|candidate| **candidate == agent)
        .copied()
        .ok_or_else(|| Error::new("INVALID_AGENT", format!("Unsupported agent: {agent}")))
}

fn off() -> Error {
    Error::new(
        "SKILL_HEALTH_OFF",
        "Skill health is off for this agent in this folder; stop reporting",
    )
}

fn limit(message: impl Into<String>) -> Error {
    Error::new("REPORT_LIMIT_REACHED", message)
}

fn unreadable() -> Error {
    Error::new(
        "REPORT_STATE_UNREADABLE",
        "The skill health state file is unreadable and was left unchanged; run kinana doctor",
    )
}

/// The skill's recorded content hash; the existing code when it is absent.
fn digest(vault: &Vault, id: &str) -> Result<String> {
    vault::validate_id(id)?;
    vault.config()?;
    let source = index::validate_path(&vault.root.join("skills").join(id))?;
    if !state::exists(&source)? {
        return Err(Error::new(
            "SKILL_NOT_FOUND",
            format!("No skill with ID '{id}' exists in the vault"),
        ));
    }
    // The record in the vault, not `show`: that also reads the index's
    // locations, which before the index is built hashes each source folder.
    Ok(vault.read_detail(id)?.skill.content_hash)
}

/// The projects registered for this vault, as recorded.
pub(crate) fn registered(vault: &Vault) -> Result<Vec<PathBuf>> {
    let root = index::validate_path(&vault.root)?;
    Ok(project_registry::read(vault)?
        .projects
        .into_iter()
        .filter(|registration| project_registry::belongs_to(vault, &root, registration))
        .map(|registration| registration.path)
        .collect())
}

pub(crate) fn registered_project(registered: &[PathBuf], project: &Path) -> Result<PathBuf> {
    registered
        .iter()
        .find(|candidate| candidate.as_path() == project)
        .cloned()
        .ok_or_else(|| {
            Error::new(
                "PROJECT_NOT_REGISTERED",
                "Skill health is set for projects registered in projects.toml",
            )
        })
}

fn level_in(state: &HealthState, registered: &[PathBuf], project: &Path, agent: &str) -> u8 {
    if !registered.iter().any(|candidate| candidate == project) {
        return 0;
    }
    state
        .levels
        .iter()
        .find(|entry| entry.project == project && entry.agent == agent)
        .map_or(0, |entry| entry.level)
}

/// Drop what no longer belongs in the file: projects removed from
/// `projects.toml`, and reports past the retention.
fn prune(state: &mut HealthState, registered: &[PathBuf], now: u64) {
    state
        .levels
        .retain(|entry| registered.contains(&entry.project));
    state
        .reports
        .retain(|report| registered.contains(&report.project) && !expired(report, now));
}

fn expired(report: &HealthReport, now: u64) -> bool {
    received(report) + RETENTION_DAYS * DAY < now
}

fn received(report: &HealthReport) -> u64 {
    // Every saved time was checked when the file was read.
    parse_utc(&report.received_at).unwrap_or(0)
}

/// The writer lease and the state file's lock, held from reading the file to
/// replacing it (independent review §3). A second writer at the same moment,
/// in this process or another, waits for the first instead of losing its
/// report.
pub(crate) fn writing(vault: &Vault) -> Result<(state::WriteGuard, local_state::StateLock)> {
    local_state::writing(vault, FILE_PREFIX)
}

fn load(vault: &Vault) -> Result<Loaded> {
    let path = local_state::vault_scoped_path(vault, FILE_PREFIX)?;
    let prior = local_state::read(&path)?;
    let state = match &prior {
        Some(snapshot) => decode(snapshot.bytes().ok_or_else(unreadable)?)?,
        None => HealthState {
            version: STATE_VERSION,
            ..HealthState::default()
        },
    };
    Ok(Loaded { path, prior, state })
}

fn decode(bytes: &[u8]) -> Result<HealthState> {
    let state: HealthState = serde_json::from_slice(bytes).map_err(|_| unreadable())?;
    let valid = state.version == STATE_VERSION
        && state
            .levels
            .iter()
            .all(|entry| entry.level == 1 && AGENTS.contains(&entry.agent.as_str()))
        && state.reports.iter().all(|report| {
            AGENTS.contains(&report.agent.as_str())
                && OUTCOMES.contains(&report.outcome.as_str())
                && parse_utc(&report.received_at).is_some()
                && saved_id(&report.id)
        });
    if valid { Ok(state) } else { Err(unreadable()) }
}

/// Whether a saved report id has the form [`report_id`] writes: `hr1.` and
/// 64 lowercase hex digits. The id is shown as saved, so nothing else is.
fn saved_id(id: &str) -> bool {
    id.strip_prefix("hr1.").is_some_and(|hex| {
        hex.len() == 64 && hex.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
    })
}

fn encode(state: &HealthState) -> Result<Vec<u8>> {
    serde_json::to_vec(state).map_err(|_| {
        Error::new(
            "REPORT_STATE_UNREADABLE",
            "The skill health state could not be encoded",
        )
    })
}

fn report_id(report: &HealthReport) -> String {
    let mut hasher = blake3::Hasher::new();
    hasher.update(b"kinana-health-report-v1\0");
    let mut part = |bytes: &[u8]| {
        hasher.update(&(bytes.len() as u64).to_le_bytes());
        hasher.update(bytes);
    };
    part(report.skill_id.as_bytes());
    part(report.skill_digest.as_bytes());
    part(report.agent.as_bytes());
    part(report.project.as_os_str().as_encoded_bytes());
    part(report.received_at.as_bytes());
    part(report.outcome.as_bytes());
    for field in [&report.tried, &report.expected, &report.happened] {
        match field {
            Some(text) => part(format!("s{text}").as_bytes()),
            None => part(b"w"),
        }
    }
    match &report.fix {
        Some(Some(text)) => part(format!("s{text}").as_bytes()),
        Some(None) => part(b"w"),
        None => part(b"a"),
    }
    format!("hr1.{}", hasher.finalize().to_hex())
}

fn off_token(loaded: &Loaded, project: &Path, agent: &str) -> String {
    let mut hasher = blake3::Hasher::new();
    hasher.update(b"kinana-health-off-v1\0");
    let state = loaded
        .prior
        .as_ref()
        .and_then(Snapshot::bytes)
        .unwrap_or_default();
    for part in [
        project.as_os_str().as_encoded_bytes(),
        agent.as_bytes(),
        state,
    ] {
        hasher.update(&(part.len() as u64).to_le_bytes());
        hasher.update(part);
    }
    format!("ho1.{}", hasher.finalize().to_hex())
}

/// `YYYY-MM-DDTHH:MM:SSZ` for seconds since the epoch.
pub fn format_utc(seconds: u64) -> String {
    let days = (seconds / DAY) as i64;
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    let rest = seconds % DAY;
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        rest / 3600,
        (rest / 60) % 60,
        rest % 60
    )
}

/// The inverse of [`format_utc`]; `None` for any other text.
pub fn parse_utc(text: &str) -> Option<u64> {
    let b = text.as_bytes();
    if b.len() != 20
        || b[4] != b'-'
        || b[7] != b'-'
        || b[10] != b'T'
        || b[13] != b':'
        || b[16] != b':'
        || b[19] != b'Z'
    {
        return None;
    }
    let number = |range: std::ops::Range<usize>| -> Option<i64> {
        let digits = text.get(range)?;
        digits
            .bytes()
            .all(|d| d.is_ascii_digit())
            .then(|| digits.parse().ok())
            .flatten()
    };
    let (year, month, day) = (number(0..4)?, number(5..7)?, number(8..10)?);
    let (hour, minute, second) = (number(11..13)?, number(14..16)?, number(17..19)?);
    if !(1..=12).contains(&month) || hour > 23 || minute > 59 || second > 59 {
        return None;
    }
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (month + 9) % 12;
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    let seconds = u64::try_from(days * 86_400 + hour * 3600 + minute * 60 + second).ok()?;
    // Rejects days a month does not have.
    (format_utc(seconds) == text).then_some(seconds)
}

/// Reports shown by `kinana health`, newest first.
pub const HEALTH_ITEMS: usize = 10;

/// What `kinana health <skill-id> --json` prints (`docs/0.6-json-proposal.md`
/// §2): the levels, the skill's reports, C18, `evals.json`, since 0.8
/// `evals/EVAL.md`, and since 0.9 the approved improvement. Read only.
#[derive(Clone, Debug, Serialize)]
pub struct Health {
    pub skill_id: String,
    /// The skill's content hash now.
    pub skill_digest: String,
    pub levels: Vec<LevelEntry>,
    pub reports: HealthReports,
    pub agent_load: Vec<crate::agent_load::AgentLoad>,
    pub evals: crate::evals::Evals,
    /// `evals/EVAL.md` (0.8), read from the same copy as `evals`.
    pub eval_guide: crate::eval_guide::EvalGuide,
    /// 0.9 «اقترح تحسينًا»: absent until an improvement is approved.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub improvement: Option<crate::improvement::health::HealthImprovement>,
}

#[derive(Clone, Debug, Serialize)]
pub struct HealthReports {
    /// The skill's reports within the retention, from registered projects.
    pub total: usize,
    pub by_outcome: ByOutcome,
    pub retention_days: u64,
    pub items: Vec<HealthItem>,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct ByOutcome {
    pub failed: usize,
    pub partial: usize,
    pub worked: usize,
}

/// One report in `kinana health`. The free text is there only when asked for
/// (`--text`, question 5): an agent that reads this output does not receive
/// another agent's words by default.
#[derive(Clone, Debug, Serialize)]
pub struct HealthItem {
    pub id: String,
    pub agent: String,
    pub project: PathBuf,
    pub received_at: String,
    pub outcome: String,
    /// Whether the report was sent for the skill's current content.
    pub same_skill_version: bool,
    pub withheld: Vec<String>,
    #[serde(flatten, skip_serializing_if = "Option::is_none")]
    pub text: Option<HealthText>,
}

/// The saved text of a report, as in `kinana report` (`null` when withheld;
/// `fix` absent when not sent).
#[derive(Clone, Debug, Serialize)]
pub struct HealthText {
    pub tried: Option<String>,
    pub expected: Option<String>,
    pub happened: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fix: Option<Option<String>>,
}

/// The skill's health. Nothing is written, no process is started, and the
/// level does not matter: it governs writing only (§1.4).
pub fn health(vault: &Vault, id: &str, text: bool) -> Result<Health> {
    health_at(vault, id, text, now()?)
}

/// [`health`] at a given time (seconds since the epoch).
pub fn health_at(vault: &Vault, id: &str, text: bool, now: u64) -> Result<Health> {
    let skill_digest = digest(vault, id)?;
    let loaded = load(vault)?;
    let registered = registered(vault)?;
    // Hidden as they will be removed at the next write: reports past the
    // retention and reports of projects no longer registered.
    let mine: Vec<&HealthReport> = loaded
        .state
        .reports
        .iter()
        .filter(|r| r.skill_id == id && !expired(r, now) && registered.contains(&r.project))
        .collect();
    let mut levels: Vec<LevelEntry> = loaded
        .state
        .levels
        .iter()
        .filter(|entry| registered.contains(&entry.project))
        .cloned()
        .collect();
    // Level 0 is left out, except for a project and agent with saved reports.
    for report in &mine {
        let known = levels
            .iter()
            .any(|entry| entry.project == report.project && entry.agent == report.agent);
        if !known {
            levels.push(LevelEntry {
                project: report.project.clone(),
                agent: report.agent.clone(),
                level: 0,
            });
        }
    }
    let agent_rank = |agent: &str| AGENTS.iter().position(|a| *a == agent);
    levels.sort_by(|a, b| {
        a.project
            .cmp(&b.project)
            .then_with(|| agent_rank(&a.agent).cmp(&agent_rank(&b.agent)))
    });
    let mut by_outcome = ByOutcome::default();
    for report in &mine {
        match report.outcome.as_str() {
            "failed" => by_outcome.failed += 1,
            "partial" => by_outcome.partial += 1,
            _ => by_outcome.worked += 1,
        }
    }
    let items = mine
        .iter()
        .rev()
        .take(HEALTH_ITEMS)
        .map(|report| {
            // The saved text is tested again (A1): the local file may have
            // been edited, or written under other rules. Nothing is rewritten.
            // The saved list of withheld fields is a claim too: only the
            // four field names are shown from it.
            let mut withheld = report
                .withheld
                .iter()
                .filter(|name| ["tried", "expected", "happened", "fix"].contains(&name.as_str()))
                .cloned()
                .collect::<Vec<_>>();
            let mut shown = |name: &str, value: &Option<String>| {
                let value = value.as_ref()?;
                if audit::may_reveal_secret(value) {
                    if !withheld.iter().any(|field| field == name) {
                        withheld.push(name.to_owned());
                    }
                    None
                } else {
                    Some(value.clone())
                }
            };
            let tried = shown("tried", &report.tried);
            let expected = shown("expected", &report.expected);
            let happened = shown("happened", &report.happened);
            let fix = report.fix.as_ref().map(|fix| shown("fix", fix));
            HealthItem {
                id: report.id.clone(),
                agent: report.agent.clone(),
                project: report.project.clone(),
                received_at: report.received_at.clone(),
                outcome: report.outcome.clone(),
                same_skill_version: report.skill_digest == skill_digest,
                withheld,
                text: text.then_some(HealthText {
                    tried,
                    expected,
                    happened,
                    fix,
                }),
            }
        })
        .collect();
    let skill_dir = health_skill_dir(vault, id)?;
    Ok(Health {
        skill_id: id.into(),
        skill_digest,
        levels,
        reports: HealthReports {
            total: mine.len(),
            by_outcome,
            retention_days: RETENTION_DAYS,
            items,
        },
        agent_load: crate::agent_load::check(&skill_dir)?,
        evals: crate::evals::read(&skill_dir)?,
        eval_guide: crate::eval_guide::read(&skill_dir)?,
        improvement: crate::improvement::health::for_health(vault, id, now)?,
    })
}

/// The copy an agent loads: the built copy in `dist` (with the approved
/// description), or the source when no copy is built yet.
pub fn health_skill_dir(vault: &Vault, id: &str) -> Result<PathBuf> {
    vault::validate_id(id)?;
    let built = index::validate_path(&vault.root.join("dist").join(id))?;
    if state::exists(&built)? {
        return Ok(built);
    }
    index::validate_path(&vault.root.join("skills").join(id))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn l5_absolute_paths_are_written_home_or_path() {
        let home = Some("/Users/someone");
        let cases = [
            (
                "Opened /Users/someone/work/api/src/lib.rs and failed.",
                "Opened ~/work/api/src/lib.rs and failed.",
            ),
            (
                "The vault at /Users/someone is fine.",
                "The vault at ~ is fine.",
            ),
            (
                "Wrote /private/var/folders/x/T/out.json, then /tmp.",
                "Wrote <path>, then <path>.",
            ),
            (
                "cd \"/Volumes/Work Disk\" failed",
                "cd \"<path> Disk\" failed",
            ),
            // Review of L5, 2026-12-06: where a path may start and end.
            ("file:///Users/other/acme/x.rs", "file://<path>"),
            (
                "error:/Users/other/acme/x.rs:3 failed",
                "error:<path> failed",
            ),
            ("**/Users/other/acme/x.rs**", "**<path>**"),
            ("cc -I/Users/other/acme/include", "cc -I<path>"),
            ("«/Users/other/acme/a»", "«<path>»"),
            ("مسار:/Users/other/acme/a", "مسار:<path>"),
            (r"Open \\fileserver\acme\plan.docx now", "Open <path> now"),
            (r"Run C:\Program Files\Acme\x.exe now", "Run <path> now"),
            (
                "Opened /Users/someone/My Projects/acme/a.rs today",
                "Opened ~/My Projects/acme/a.rs today",
            ),
            (
                "Read /Users/other/My Projects/acme/a.rs today",
                "Read <path> today",
            ),
            ("path=/opt/homebrew/bin/jq", "path=<path>"),
            // Round 2 of the review: a root folder starts a path after
            // anything.
            (
                "file://localhost/Users/other/acme/x.rs",
                "file://localhost<path>",
            ),
            (
                "vscode://file/Users/other/acme/x.rs:3",
                "vscode://file<path>",
            ),
            ("مسار/Users/other/acme/a", "مسار<path>"),
            ("--out/Users/other/acme/a", "--out<path>"),
            // Round 3: a root folder in any case.
            ("--out/users/other/acme/a", "--out<path>"),
            ("Saw /TMP alone", "Saw <path> alone"),
            (r"Open \\?\C:\Users\other\x.txt now", "Open <path> now"),
            (r"Open \\.\pipe\acme now", "Open <path> now"),
            (
                "Kept ~/Library/Caches/x as is.",
                "Kept ~/Library/Caches/x as is.",
            ),
            (
                r"Saved to C:\Users\someone\x.txt today",
                "Saved to <path> today",
            ),
            // Another user's folder is not the home folder.
            ("Read /Users/someoneelse/notes.md", "Read <path>"),
            // Left as they are: a URL, a slash in a word, a command name.
            (
                "See https://example.invalid/a/b and/or run /help.",
                "See https://example.invalid/a/b and/or run /help.",
            ),
            (
                "Already ~/work/x and 1/2 of it.",
                "Already ~/work/x and 1/2 of it.",
            ),
        ];
        for (text, expected) in cases {
            assert_eq!(paths_redacted(text, home), expected, "{text:?}");
        }
        // Without a home folder, a path under it is `<path>` too.
        assert_eq!(
            paths_redacted("Opened /Users/someone/work/a.rs.", None),
            "Opened <path>."
        );
    }

    #[test]
    fn utc_times_round_trip_and_reject_other_text() {
        for seconds in [0, 951_782_400, 1_764_288_000, 1_798_675_199, 4_102_444_800] {
            assert_eq!(parse_utc(&format_utc(seconds)), Some(seconds));
        }
        assert_eq!(format_utc(1_764_288_000), "2025-11-28T00:00:00Z");
        for text in [
            "2026-02-30T00:00:00Z",
            "2026-13-01T00:00:00Z",
            "2026-11-28 00:00:00Z",
            "2026-11-28T24:00:00Z",
            "+026-11-28T00:00:00Z",
            "2026-11-28T00:00:00",
        ] {
            assert_eq!(parse_utc(text), None, "{text}");
        }
    }

    #[test]
    fn health_reads_the_recorded_hash_without_hashing_a_source_folder() {
        let root = std::env::temp_dir().canonicalize().unwrap().join(format!(
            "kinana-health-digest-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir(&root).unwrap();
        struct Cleanup(PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let _cleanup = Cleanup(root.clone());
        let state = root.join("state");
        let vault = Vault::new(root.join("vault"), state.join(index::FILE_NAME));
        vault.init(false).unwrap();
        let source = root.join("source");
        std::fs::create_dir(&source).unwrap();
        std::fs::write(
            source.join("SKILL.md"),
            "---\nname: api\ndescription: Review API contracts\n---\nBody\n",
        )
        .unwrap();
        crate::import::add(
            &vault,
            source.to_str().unwrap(),
            &root.join("scratch"),
            &crate::ImportOptions::default(),
        )
        .unwrap();
        // After an upgrade from the beta: its index beside, this version's
        // index not built yet, and the skill's source folder still there.
        let _ = std::fs::remove_file(&vault.index_path);
        rusqlite::Connection::open(state.join("index.db"))
            .unwrap()
            .execute_batch(
                "PRAGMA application_id = 1396856881; PRAGMA user_version = 1;
                 CREATE TABLE skills (vault TEXT NOT NULL, id TEXT NOT NULL);",
            )
            .unwrap();
        let hashes = || crate::hash::PAYLOAD_HASHES.with(std::cell::Cell::get);
        let start = hashes();
        vault.show("api").unwrap();
        assert!(hashes() > start, "the fixture must reach the source folder");
        let start = hashes();
        health_at(&vault, "api", false, now().unwrap()).unwrap();
        assert_eq!(hashes(), start, "health hashed a source folder");
        assert!(!vault.index_path.exists());
    }

    #[test]
    fn the_timestamp_matches_the_existing_format() {
        let now = now().unwrap();
        let existing = crate::import::timestamp().unwrap();
        let ours = format_utc(now);
        assert_eq!(existing.len(), ours.len());
        assert!(parse_utc(&existing).is_some_and(|t| t.abs_diff(now) <= 2));
    }
}
