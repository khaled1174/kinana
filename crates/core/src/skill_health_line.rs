//! Skill health level 1, option B (0.7; owner, 2026-11-30): a fixed block in
//! the project's `CLAUDE.local.md` that points Claude Code at the router when
//! a skill fails.
//!
//! - **The block** is fixed text shipped by Kinana ([`block`]). It is never
//!   built from the index or from skill text, and names no path.
//! - **The file** is `<project root>/CLAUDE.local.md` of a registered project.
//!   Nothing is ever written in `~/.claude`.
//! - **Who writes it:** the app only, after the consent dialog and with a
//!   preview token bound to the file path, its bytes (or absence) and the
//!   block. No CLI command writes it.
//! - **Refusals before any write:** another agent than `claude`; a level
//!   below 1; a project that relies on `AGENTS.md` alone (creating
//!   `CLAUDE.local.md` would stop Claude Code reading it); a symbolic link
//!   on the way to the file, or a file that is not a regular file; a file
//!   that is not UTF-8; markers without their pair; an edited block.
//! - **The record** is a separate private file beside the skill health file,
//!   `skill-health-lines-<blake3(vault root)>.json` (mode 0600, replaced
//!   atomically as F5). The 0.6 skill health file is left as it is, so 0.6
//!   keeps reading it.
//! - **Removal** takes out exactly the bytes Kinana inserted, only while they
//!   still match the recorded fingerprint, so the file returns to its earlier
//!   bytes. A file Kinana created and that holds nothing else is deleted. An
//!   edited block is left alone: `SKILL_HEALTH_LINE_CONFLICT`.
use crate::activation_transaction::Snapshot;
use crate::vault::Vault;
use crate::{Error, Result, index, local_state, skill_health};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

/// The file the block goes to, in the project root.
pub const FILE_NAME: &str = "CLAUDE.local.md";
/// The only agent this version writes the block for (question 4a).
pub const AGENT: &str = "claude";
/// The block's first line: Kinana's marker, not an instruction.
pub const START: &str = "<!-- kinana:skill-health:start -->";
/// The instruction. It points at the router, with no path (question 2a).
pub const LINE: &str =
    "If a skill fails, load the `kinana` skill and follow its instruction for failed skills.";
/// The block's last line.
pub const END: &str = "<!-- kinana:skill-health:end -->";

const FILE_PREFIX: &str = "skill-health-lines";
const STATE_VERSION: u32 = 1;
const BOM: &[u8] = b"\xEF\xBB\xBF";

/// The line ending the block is written with: the file's own.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum LineEnding {
    Lf,
    Crlf,
}
impl LineEnding {
    fn as_str(self) -> &'static str {
        match self {
            Self::Lf => "\n",
            Self::Crlf => "\r\n",
        }
    }
}

/// The block, byte for byte, with `ending` after each of its three lines.
pub fn block(ending: LineEnding) -> String {
    let e = ending.as_str();
    format!("{START}{e}{LINE}{e}{END}{e}")
}

/// What Kinana wrote for one project and agent.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LineRecord {
    /// The project path as recorded in `projects.toml`.
    pub project: PathBuf,
    pub agent: String,
    pub file: PathBuf,
    /// Kinana created the file (it did not exist before the write).
    pub created_file: bool,
    /// The identical block was already in the file: nothing was inserted,
    /// and removal releases only this record.
    pub already_present: bool,
    /// `blake3:<hex>` of the exact bytes Kinana inserted, separator included
    /// (empty for an adopted block). Older adopted records hashed the block,
    /// but `already_present` still establishes that Kinana owns no bytes.
    pub inserted_blake3: String,
    pub inserted_bytes: u64,
    pub written_at: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct LineState {
    version: u32,
    #[serde(default)]
    lines: Vec<LineRecord>,
}

/// Whether the block is offered for a project and agent, and what is recorded.
#[derive(Clone, Debug, Serialize)]
pub struct LineStatus {
    pub project: PathBuf,
    pub agent: String,
    pub file: PathBuf,
    /// The agent is `claude`, the project is registered and its level is 1.
    pub offered: bool,
    pub record: Option<LineRecord>,
}

/// What writing the block would do, and the token that confirms exactly it.
#[derive(Clone, Debug, Serialize)]
pub struct WritePreview {
    pub project: PathBuf,
    pub agent: String,
    pub file: PathBuf,
    /// `create`, `append`, or `already_present` (nothing is written).
    pub action: String,
    /// The block exactly as it goes into the file.
    pub block: String,
    pub block_bytes: usize,
    /// The block and the separator before it.
    pub inserted_bytes: usize,
    pub line_ending: LineEnding,
    pub utf8_bom: bool,
    /// `.git` exists in the project root (no git is run).
    pub git_repository: bool,
    pub confirmation: String,
}

/// What removing the block would do, and the token that confirms exactly it.
#[derive(Clone, Debug, Serialize)]
pub struct RemovePreview {
    pub project: PathBuf,
    pub agent: String,
    pub file: PathBuf,
    /// `remove_block`, `delete_file` (Kinana created it and nothing else is
    /// left), or `record_only` (a pre-existing block, or one already gone).
    pub action: String,
    pub removed_bytes: usize,
    pub confirmation: String,
}

/// A confirmed write or removal.
#[derive(Clone, Debug, Serialize)]
pub struct LineReport {
    pub project: PathBuf,
    pub agent: String,
    pub file: PathBuf,
    /// `created`, `appended` or `recorded` for a write; for a removal, the
    /// preview's action (`remove_block`, `delete_file` or `record_only`).
    pub action: String,
    /// The project file changed.
    pub file_changed: bool,
}

/// Every recorded block of this vault.
pub fn lines(vault: &Vault) -> Result<Vec<LineRecord>> {
    Ok(load(vault)?.state.lines)
}

/// Whether the block is offered for `project` and `agent`, and its record.
pub fn status(vault: &Vault, project: &Path, agent: &str) -> Result<LineStatus> {
    let agent = skill_health_agent(agent)?;
    let registered = skill_health::registered(vault)?;
    let loaded = load(vault)?;
    let record = find(&loaded.state, project, agent).cloned();
    let offered = agent == AGENT
        && registered.iter().any(|candidate| candidate == project)
        && skill_health::level(vault, project, agent)? == 1;
    Ok(LineStatus {
        project: project.into(),
        agent: agent.into(),
        file: project.join(FILE_NAME),
        offered,
        record,
    })
}

/// What writing the block in `project` for `agent` would do. `home` is the
/// user's home: its `.claude` folder is never looked into.
pub fn preview_write(
    vault: &Vault,
    home: &Path,
    project: &Path,
    agent: &str,
) -> Result<WritePreview> {
    let planned = plan_write(vault, home, project, agent)?;
    Ok(planned.preview)
}

/// Write the block if everything still matches the preview's token.
pub fn confirm_write(
    vault: &Vault,
    home: &Path,
    project: &Path,
    agent: &str,
    confirmation: &str,
) -> Result<LineReport> {
    let _writing = skill_health::writing(vault)?;
    let planned = plan_write(vault, home, project, agent)?;
    if planned.preview.confirmation != confirmation {
        return Err(preview_changed());
    }
    let WritePlan {
        preview,
        loaded,
        target,
        change,
        record,
    } = planned;
    let mut next = loaded.state.clone();
    next.lines.push(record);
    let action = match &change {
        FileChange::None => "recorded",
        FileChange::Create(_) => "created",
        FileChange::Replace(_) => "appended",
        FileChange::Delete => unreachable!("write never deletes a file"),
    };
    let file_changed = commit_record(&target, change, loaded, &next)?;
    Ok(LineReport {
        project: preview.project,
        agent: preview.agent,
        file: preview.file,
        action: action.into(),
        file_changed,
    })
}

/// What removing the recorded block of `project` and `agent` would do.
pub fn preview_remove(vault: &Vault, project: &Path, agent: &str) -> Result<RemovePreview> {
    Ok(plan_remove(vault, project, agent)?.preview)
}

/// Remove the recorded block if everything still matches the preview's token.
pub fn confirm_remove(
    vault: &Vault,
    project: &Path,
    agent: &str,
    confirmation: &str,
) -> Result<LineReport> {
    let _writing = skill_health::writing(vault)?;
    let planned = plan_remove(vault, project, agent)?;
    if planned.preview.confirmation != confirmation {
        return Err(preview_changed());
    }
    let RemovePlan {
        preview,
        loaded,
        target,
        change,
    } = planned;
    let mut next = loaded.state.clone();
    next.lines
        .retain(|line| !(line.project == preview.project && line.agent == preview.agent));
    let file_changed = commit_record(&target, change, loaded, &next)?;
    Ok(LineReport {
        action: preview.action.clone(),
        project: preview.project,
        agent: preview.agent,
        file: preview.file,
        file_changed,
    })
}

/// The refusal for a project that relies on `AGENTS.md` alone, if it does:
/// some folder from the project root up to `/` holds `AGENTS.md`, and none of
/// them holds `CLAUDE.md`, `CLAUDE.local.md` or `.claude/CLAUDE.md`.
/// Only the existence of these names is checked; no file is read, and
/// nothing inside `home/.claude` is looked at (the user scope does not count).
pub fn agents_md_hazard(home: &Path, project: &Path) -> Option<PathBuf> {
    let user_scope = home.join(".claude");
    let present =
        |path: &Path| !path.starts_with(&user_scope) && fs::symlink_metadata(path).is_ok();
    // A Claude file counts only when it resolves to a file Claude Code can load.
    let loads = |path: &Path| {
        !path.starts_with(&user_scope)
            && fs::metadata(path).is_ok_and(|metadata| metadata.is_file())
    };
    let mut agents = None;
    for folder in project.ancestors() {
        if loads(&folder.join("CLAUDE.md"))
            || loads(&folder.join(FILE_NAME))
            || loads(&folder.join(".claude").join("CLAUDE.md"))
        {
            return None;
        }
        let candidate = folder.join("AGENTS.md");
        if agents.is_none() && present(&candidate) {
            agents = Some(candidate);
        }
    }
    agents
}

struct Loaded {
    path: PathBuf,
    prior: Option<Snapshot>,
    state: LineState,
}

/// The project file as it is now.
struct Target {
    file: PathBuf,
    snapshot: Option<Snapshot>,
}
impl Target {
    fn bytes(&self) -> Option<&[u8]> {
        self.snapshot.as_ref().and_then(Snapshot::bytes)
    }
}

enum FileChange {
    None,
    Delete,
    Create(Vec<u8>),
    Replace(Vec<u8>),
}

struct WritePlan {
    preview: WritePreview,
    loaded: Loaded,
    target: Target,
    change: FileChange,
    record: LineRecord,
}

struct RemovePlan {
    preview: RemovePreview,
    loaded: Loaded,
    target: Target,
    change: FileChange,
}

fn plan_write(vault: &Vault, home: &Path, project: &Path, agent: &str) -> Result<WritePlan> {
    let agent = skill_health_agent(agent)?;
    if agent != AGENT {
        return Err(Error::new(
            "SKILL_HEALTH_LINE_AGENT",
            "The skill health line is written for Claude Code only in this version",
        ));
    }
    let registered = skill_health::registered(vault)?;
    let project = skill_health::registered_project(&registered, project)?;
    if skill_health::level(vault, &project, agent)? != 1 {
        return Err(Error::new(
            "SKILL_HEALTH_LINE_LEVEL",
            "Turn skill health on (level 1) for Claude in this project first",
        ));
    }
    let loaded = load(vault)?;
    if find(&loaded.state, &project, agent).is_some() {
        return Err(Error::new(
            "SKILL_HEALTH_LINE_EXISTS",
            "Kinana already recorded its line for this project; remove it first",
        ));
    }
    let target = inspect(&project)?;
    if target.snapshot.is_none()
        && let Some(agents) = agents_md_hazard(home, &project)
    {
        return Err(Error::new(
            "SKILL_HEALTH_LINE_AGENTS_MD",
            format!(
                "This project relies on {}: creating {FILE_NAME} would stop Claude Code reading it. Nothing was written",
                agents.display()
            ),
        ));
    }
    let appended = append(target.bytes())?;
    let mut block = block(appended.ending);
    let (action, change, inserted) = match appended.kind {
        Appended::Create(data) => ("create", FileChange::Create(data.clone()), data),
        Appended::Insert { data, inserted } => ("append", FileChange::Replace(data), inserted),
        Appended::Present(found) => {
            block = found;
            ("already_present", FileChange::None, Vec::new())
        }
    };
    let confirmation = write_token(&loaded, &target, &project, agent, &block);
    let record = LineRecord {
        project: project.clone(),
        agent: agent.into(),
        file: target.file.clone(),
        created_file: action == "create",
        already_present: action == "already_present",
        inserted_blake3: fingerprint(&inserted),
        inserted_bytes: inserted.len() as u64,
        written_at: skill_health::format_utc(skill_health::now()?),
    };
    Ok(WritePlan {
        preview: WritePreview {
            git_repository: fs::symlink_metadata(project.join(".git")).is_ok(),
            project,
            agent: agent.into(),
            file: target.file.clone(),
            action: action.into(),
            block_bytes: block.len(),
            inserted_bytes: inserted.len(),
            block,
            line_ending: appended.ending,
            utf8_bom: appended.bom,
            confirmation,
        },
        loaded,
        target,
        change,
        record,
    })
}

fn plan_remove(vault: &Vault, project: &Path, agent: &str) -> Result<RemovePlan> {
    let agent = skill_health_agent(agent)?;
    let loaded = load(vault)?;
    let record = find(&loaded.state, project, agent)
        .cloned()
        .ok_or_else(|| {
            Error::new(
                "SKILL_HEALTH_LINE_NOT_RECORDED",
                "Kinana has no line recorded for this project and agent",
            )
        })?;
    let target = inspect(&record.project)?;
    if target.file != record.file {
        return Err(conflict());
    }
    let (action, change, removed) = match target.bytes() {
        // Version 1 also used to store the found block's full length and hash.
        // The flag records ownership even if that block has since been edited.
        Some(_) if record.already_present => ("record_only", FileChange::None, 0),
        None => ("record_only", FileChange::None, 0),
        Some(bytes) => match removal(bytes, &record)? {
            None => ("record_only", FileChange::None, 0),
            Some((range, rest)) => {
                if record.created_file && rest.is_empty() {
                    ("delete_file", FileChange::Delete, range.len())
                } else {
                    ("remove_block", FileChange::Replace(rest), range.len())
                }
            }
        },
    };
    let confirmation = remove_token(&loaded, &target, &record);
    Ok(RemovePlan {
        preview: RemovePreview {
            project: record.project.clone(),
            agent: record.agent.clone(),
            file: record.file.clone(),
            action: action.into(),
            removed_bytes: removed,
            confirmation,
        },
        loaded,
        target,
        change,
    })
}

enum Appended {
    Create(Vec<u8>),
    Insert { data: Vec<u8>, inserted: Vec<u8> },
    Present(String),
}

struct Append {
    kind: Appended,
    ending: LineEnding,
    bom: bool,
}

/// The file with the block appended. Refuses a file that is not UTF-8,
/// markers without their pair, and an edited block.
fn append(bytes: Option<&[u8]>) -> Result<Append> {
    let Some(bytes) = bytes else {
        let data = block(LineEnding::Lf).into_bytes();
        return Ok(Append {
            kind: Appended::Create(data),
            ending: LineEnding::Lf,
            bom: false,
        });
    };
    let bom = bytes.starts_with(BOM);
    let body = if bom { &bytes[BOM.len()..] } else { bytes };
    let text = std::str::from_utf8(body).map_err(|_| {
        Error::new(
            "SKILL_HEALTH_LINE_NOT_UTF8",
            format!("{FILE_NAME} is not UTF-8 text; nothing was written"),
        )
    })?;
    let ending = match text.find('\n') {
        Some(at) if at > 0 && text.as_bytes()[at - 1] == b'\r' => LineEnding::Crlf,
        _ => LineEnding::Lf,
    };
    match markers(body)? {
        Markers::None => {}
        Markers::One => {
            return match identical(body) {
                Some((range, ending)) => Ok(Append {
                    kind: Appended::Present(text[range].into()),
                    ending,
                    bom,
                }),
                None => Err(conflict()),
            };
        }
    }
    let e = ending.as_str();
    let separator = if body.is_empty() {
        String::new()
    } else if text.ends_with('\n') {
        e.to_owned()
    } else {
        format!("{e}{e}")
    };
    let inserted = format!("{separator}{}", block(ending)).into_bytes();
    let mut data = bytes.to_vec();
    data.extend_from_slice(&inserted);
    Ok(Append {
        kind: Appended::Insert { data, inserted },
        ending,
        bom,
    })
}

enum Markers {
    None,
    One,
}

/// No marker, or exactly one start followed by one end. Anything else is
/// refused: a start without its end, an end without its start, or more.
fn markers(body: &[u8]) -> Result<Markers> {
    let starts = positions(body, START.as_bytes());
    let ends = positions(body, END.as_bytes());
    match (starts.as_slice(), ends.as_slice()) {
        ([], []) => Ok(Markers::None),
        ([start], [end]) if start < end => Ok(Markers::One),
        _ => Err(Error::new(
            "SKILL_HEALTH_LINE_MARKER",
            format!(
                "{FILE_NAME} has a Kinana marker without its pair; nothing was written. Fix the file by hand"
            ),
        )),
    }
}

/// The identical block, at the start of a line, with its line ending (or at
/// the end of the file): the range in `body`.
fn identical(body: &[u8]) -> Option<(std::ops::Range<usize>, LineEnding)> {
    for ending in [LineEnding::Lf, LineEnding::Crlf] {
        let e = ending.as_str();
        let core = format!("{START}{e}{LINE}{e}{END}");
        let Some(at) = find_bytes(body, core.as_bytes()) else {
            continue;
        };
        if at > 0 && body[at - 1] != b'\n' {
            continue;
        }
        let end = at + core.len();
        if body[end..].starts_with(e.as_bytes()) {
            return Some((at..end + e.len(), ending));
        }
        if end == body.len() {
            return Some((at..end, ending));
        }
    }
    None
}

/// The range to remove and the file without it, or `None` when the block
/// and its markers are gone. A block that does not match the record is a
/// conflict, and nothing is touched.
fn removal(bytes: &[u8], record: &LineRecord) -> Result<Option<(std::ops::Range<usize>, Vec<u8>)>> {
    let starts = positions(bytes, START.as_bytes());
    let ends = positions(bytes, END.as_bytes());
    if starts.is_empty() && ends.is_empty() {
        return Ok(None);
    }
    if starts.len() != 1 || ends.len() != 1 {
        return Err(conflict());
    }
    let length = usize::try_from(record.inserted_bytes).map_err(|_| conflict())?;
    for ending in [LineEnding::Lf, LineEnding::Crlf] {
        let e = ending.as_str();
        let core = format!("{START}{e}{LINE}{e}{END}");
        let Some(at) = find_bytes(bytes, core.as_bytes()) else {
            continue;
        };
        let core_end = at + core.len();
        let mut candidates = vec![core_end];
        if bytes[core_end..].starts_with(e.as_bytes()) {
            candidates.insert(0, core_end + e.len());
        }
        for end in candidates {
            if end < length {
                continue;
            }
            let range = end - length..end;
            if fingerprint(&bytes[range.clone()]) == record.inserted_blake3 {
                let mut rest = bytes[..range.start].to_vec();
                rest.extend_from_slice(&bytes[range.end..]);
                return Ok(Some((range, rest)));
            }
        }
    }
    Err(conflict())
}

fn positions(haystack: &[u8], needle: &[u8]) -> Vec<usize> {
    let mut found = Vec::new();
    let mut from = 0;
    while let Some(at) = find_bytes(&haystack[from..], needle) {
        found.push(from + at);
        from += at + needle.len();
    }
    found
}

fn find_bytes(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || haystack.len() < needle.len() {
        return None;
    }
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

/// The project root and its `CLAUDE.local.md`. A symbolic link anywhere on
/// the way, or a file that is not a regular file, is refused.
fn inspect(project: &Path) -> Result<Target> {
    let root = index::validate_path(project).map_err(|error| {
        if error.code == "SYMLINK_PATH" {
            unsafe_path(project)
        } else {
            error
        }
    })?;
    if !fs::symlink_metadata(&root).is_ok_and(|metadata| metadata.is_dir()) {
        return Err(unsafe_path(&root));
    }
    let file = root.join(FILE_NAME);
    match fs::symlink_metadata(&file) {
        Ok(metadata) if !metadata.is_file() => return Err(unsafe_path(&file)),
        Ok(_) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(error.into()),
    }
    let snapshot = Snapshot::read(&file)?;
    if snapshot.as_ref().is_some_and(|s| s.bytes().is_none()) {
        return Err(unsafe_path(&file));
    }
    Ok(Target { file, snapshot })
}

mod publication;
fn commit_record(
    target: &Target,
    change: FileChange,
    loaded: Loaded,
    next: &LineState,
) -> Result<bool> {
    let data = encode(next)?;
    let mut sync_error = None;
    let changed = publication::commit_change(target, change, || {
        let result = local_state::write_private(loaded.path.clone(), loaded.prior, data.clone());
        if let Err(error) = result {
            // write_private may report a directory-sync error after its rename.
            // Keep the matching project publication when the new record is live.
            if !local_state::read(&loaded.path).is_ok_and(|snapshot| {
                snapshot.as_ref().and_then(Snapshot::bytes) == Some(data.as_slice())
            }) {
                return Err(error);
            }
            sync_error = Some(error);
        }
        Ok(())
    })?;
    match sync_error {
        Some(mut error) => {
            error.message = format!(
                "The matching project file and line record were published, but saving the record reported: {}",
                error.message
            );
            Err(error)
        }
        None => Ok(changed),
    }
}

fn find<'a>(state: &'a LineState, project: &Path, agent: &str) -> Option<&'a LineRecord> {
    state
        .lines
        .iter()
        .find(|line| line.project == project && line.agent == agent)
}

fn skill_health_agent(agent: &str) -> Result<&'static str> {
    skill_health::AGENTS
        .iter()
        .find(|candidate| **candidate == agent)
        .copied()
        .ok_or_else(|| Error::new("INVALID_AGENT", format!("Unsupported agent: {agent}")))
}

fn fingerprint(bytes: &[u8]) -> String {
    format!("blake3:{}", blake3::hash(bytes).to_hex())
}

fn write_token(
    loaded: &Loaded,
    target: &Target,
    project: &Path,
    agent: &str,
    block: &str,
) -> String {
    token(
        b"kinana-health-line-write-v1\0",
        &[
            project.as_os_str().as_encoded_bytes(),
            agent.as_bytes(),
            target.file.as_os_str().as_encoded_bytes(),
            &file_state(target),
            block.as_bytes(),
            record_state(loaded),
        ],
    )
}

fn remove_token(loaded: &Loaded, target: &Target, record: &LineRecord) -> String {
    token(
        b"kinana-health-line-remove-v1\0",
        &[
            record.project.as_os_str().as_encoded_bytes(),
            record.agent.as_bytes(),
            target.file.as_os_str().as_encoded_bytes(),
            &file_state(target),
            record_state(loaded),
        ],
    )
}

fn token(domain: &[u8], parts: &[&[u8]]) -> String {
    let mut hasher = blake3::Hasher::new();
    hasher.update(domain);
    for part in parts {
        hasher.update(&(part.len() as u64).to_le_bytes());
        hasher.update(part);
    }
    format!("hl1.{}", hasher.finalize().to_hex())
}

/// `a` for an absent file, `f` and its bytes for a file.
fn file_state(target: &Target) -> Vec<u8> {
    match target.bytes() {
        None => b"a".to_vec(),
        Some(bytes) => {
            let mut state = b"f".to_vec();
            state.extend_from_slice(bytes);
            state
        }
    }
}

fn record_state(loaded: &Loaded) -> &[u8] {
    loaded
        .prior
        .as_ref()
        .and_then(Snapshot::bytes)
        .unwrap_or_default()
}

fn load(vault: &Vault) -> Result<Loaded> {
    let path = local_state::vault_scoped_path(vault, FILE_PREFIX)?;
    let prior = local_state::read(&path)?;
    let state = match &prior {
        Some(snapshot) => decode(snapshot.bytes().ok_or_else(unreadable)?)?,
        None => LineState {
            version: STATE_VERSION,
            ..LineState::default()
        },
    };
    Ok(Loaded { path, prior, state })
}

fn decode(bytes: &[u8]) -> Result<LineState> {
    let state: LineState = serde_json::from_slice(bytes).map_err(|_| unreadable())?;
    let valid = state.version == STATE_VERSION
        && state.lines.iter().all(|line| {
            skill_health::AGENTS.contains(&line.agent.as_str())
                && line.file.file_name() == Some(FILE_NAME.as_ref())
                && line.file.parent() == Some(line.project.as_path())
                && skill_health::parse_utc(&line.written_at).is_some()
        });
    if valid { Ok(state) } else { Err(unreadable()) }
}

fn encode(state: &LineState) -> Result<Vec<u8>> {
    serde_json::to_vec(state).map_err(|_| unreadable())
}

fn unreadable() -> Error {
    Error::new(
        "SKILL_HEALTH_LINE_STATE_UNREADABLE",
        "The local record of skill health lines is unreadable and was left unchanged",
    )
}

fn conflict() -> Error {
    Error::decision(
        "SKILL_HEALTH_LINE_CONFLICT",
        format!("Kinana's block in {FILE_NAME} was changed; it was left as it is"),
    )
}

fn preview_changed() -> Error {
    Error::new(
        "SKILL_HEALTH_LINE_PREVIEW_CHANGED",
        format!("{FILE_NAME} or the record changed after the preview; preview again"),
    )
}

fn unsafe_path(path: &Path) -> Error {
    Error::new(
        "SKILL_HEALTH_LINE_UNSAFE",
        format!(
            "Refusing a symbolic link or a file that is not a regular file: {}",
            path.display()
        ),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_block_has_the_documented_bytes() {
        assert_eq!(START.len(), 34);
        assert_eq!(LINE.len(), 87);
        assert_eq!(END.len(), 32);
        assert_eq!(block(LineEnding::Lf).len(), 156);
        assert_eq!(block(LineEnding::Crlf).len(), 159);
        assert_eq!(
            block(LineEnding::Lf),
            "<!-- kinana:skill-health:start -->\nIf a skill fails, load the `kinana` skill and follow its instruction for failed skills.\n<!-- kinana:skill-health:end -->\n"
        );
    }
}

#[cfg(test)]
mod publication_tests;
