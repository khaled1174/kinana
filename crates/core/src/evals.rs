//! Reading a skill's `evals.json` without running it (0.6,
//! `docs/0.6-spec-proposal.md` §1.5).
//!
//! One responsibility: read the file and check it against skill-creator's
//! format. Nothing here runs an eval, starts an agent or calls a model, and
//! nothing is written. The result carries counts and lengths only: never the
//! text of a prompt, an expected output or an expectation.
//!
//! The file is part of the skill, so the existing audit already scans it with
//! the rest of the skill's files; there is no second security check here.
//!
//! The skill directory, `SKILL.md`, `evals.json` and every directory on the
//! way to a `files[]` entry are opened through descriptors without following
//! a link, and judged by what was opened (independent review §5; see
//! `pinned.rs`).
//!
//! Format (skill-creator, `references/schemas.md`, read on 2026-11-28):
//! `skill_name`, then `evals[]` with `id`, `prompt`, `expected_output`, an
//! optional `files[]` (paths relative to the skill root) and an optional
//! `expectations[]`. Other keys are left alone.
//!
//! 0.8 item 45 (owner, KIN-16 item 1): the official place is
//! `evals/evals.json` and the official field `assertions[]` (agentskills.io);
//! `evals.json` at the root and `expectations[]` are read for compatibility.
//! The official one is read first; the other only when it is absent, with a
//! warning, and when both are there the official wins, with a warning too.

use crate::pinned::{Dir, Kind, Opened};
use crate::{Error, Result, hash};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::BTreeSet;
use std::ffi::OsStr;
use std::io::Read;
use std::path::{Component, Path, PathBuf};

/// The file's name, in `evals/` (official) or at the root (compatibility).
pub const EVALS_FILE: &str = "evals.json";
/// The folder of the official place, `evals/evals.json`.
pub const EVALS_DIR: &str = "evals";
/// Above this size the file is refused before it is read (§1.5).
pub const MAX_EVALS_BYTES: u64 = 256 * 1024;

/// Why an `evals.json` is `invalid`. The codes are the contract's.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum EvalsReason {
    #[serde(rename = "EVALS_TOO_LARGE")]
    TooLarge,
    #[serde(rename = "EVALS_NOT_JSON")]
    NotJson,
    #[serde(rename = "EVALS_SCHEMA")]
    Schema,
    #[serde(rename = "EVALS_NAME_MISMATCH")]
    NameMismatch,
    #[serde(rename = "EVALS_DUPLICATE_ID")]
    DuplicateId,
    #[serde(rename = "EVALS_FILE_MISSING")]
    FileMissing,
}

impl EvalsReason {
    pub fn code(self) -> &'static str {
        match self {
            EvalsReason::TooLarge => "EVALS_TOO_LARGE",
            EvalsReason::NotJson => "EVALS_NOT_JSON",
            EvalsReason::Schema => "EVALS_SCHEMA",
            EvalsReason::NameMismatch => "EVALS_NAME_MISMATCH",
            EvalsReason::DuplicateId => "EVALS_DUPLICATE_ID",
            EvalsReason::FileMissing => "EVALS_FILE_MISSING",
        }
    }
}

/// Which file was read (0.8 item 45).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum EvalsFile {
    #[serde(rename = "evals/evals.json")]
    Official,
    #[serde(rename = "evals.json")]
    Root,
}

/// What the reader took instead of, or over, something else (0.8 item 45).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum EvalsWarning {
    /// `evals.json` at the root was read: there is no `evals/evals.json`.
    #[serde(rename = "EVALS_ROOT_FILE")]
    RootFile,
    /// Both files exist: `evals/evals.json` was read, the root one was not.
    #[serde(rename = "EVALS_BOTH_FILES")]
    BothFiles,
    /// An eval has `expectations` and no `assertions`: they were counted.
    #[serde(rename = "EVALS_EXPECTATIONS_FIELD")]
    ExpectationsField,
    /// An eval has both: `assertions` were counted, `expectations` not.
    #[serde(rename = "EVALS_BOTH_FIELDS")]
    BothFields,
}

impl EvalsWarning {
    pub fn code(self) -> &'static str {
        match self {
            EvalsWarning::RootFile => "EVALS_ROOT_FILE",
            EvalsWarning::BothFiles => "EVALS_BOTH_FILES",
            EvalsWarning::ExpectationsField => "EVALS_EXPECTATIONS_FIELD",
            EvalsWarning::BothFields => "EVALS_BOTH_FIELDS",
        }
    }
}

/// One eval, as counts and lengths only. `expectations` keeps its 0.6 name
/// and counts the eval's `assertions`, or its `expectations` without them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EvalItem {
    pub id: String,
    pub prompt_chars: usize,
    pub has_expected_output: bool,
    pub files: usize,
    pub expectations: usize,
}

/// The `evals` object of the contract (`docs/0.6-json-proposal.md` §2).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case", deny_unknown_fields)]
pub enum Evals {
    Absent,
    Valid {
        count: usize,
        items: Vec<EvalItem>,
        file: EvalsFile,
        warnings: Vec<EvalsWarning>,
    },
    Invalid {
        reason_code: EvalsReason,
        file: EvalsFile,
        warnings: Vec<EvalsWarning>,
    },
}

/// Read and check `evals.json` in `skill_dir`, comparing `skill_name` with
/// the name in the skill's `SKILL.md` frontmatter.
///
/// Errors are only for the skill itself (a linked or missing skill
/// directory, an unreadable `SKILL.md`); anything wrong with `evals.json` is
/// an `Invalid` result.
pub fn read(skill_dir: &Path) -> Result<Evals> {
    let root = checked_skill_root(skill_dir)?;
    let manifest_path = root.join("SKILL.md");
    if !hash::checked_metadata(&manifest_path)?.is_file() {
        return Err(Error::new(
            "UNSUPPORTED_FILE",
            format!(
                "SKILL.md is not a regular file: {}",
                manifest_path.display()
            ),
        ));
    }
    let dir = open_skill(&root)?;
    let manifest = crate::frontmatter::parse_skill(&read_manifest(&dir, &manifest_path)?)?;
    read_in(&dir, &manifest.name)
}

/// The skill directory checked by `checked_skill_root`, opened. Refused
/// with `FILE_CHANGED` when, by the time it is opened, a component is a
/// link, is gone or is not a directory.
pub(crate) fn open_skill(root: &Path) -> Result<Dir> {
    Dir::open(root)?.ok_or_else(|| {
        Error::new(
            "FILE_CHANGED",
            format!("Path changed while it was read: {}", root.display()),
        )
    })
}

/// `SKILL.md` read from the opened skill directory (`manifest_path` names
/// it in errors); a link or anything but a regular file at that moment is
/// refused, as it is beforehand.
pub(crate) fn read_manifest(dir: &Dir, manifest_path: &Path) -> Result<String> {
    match dir.file(OsStr::new("SKILL.md"))? {
        Opened::File(mut file, _) => {
            let mut text = String::new();
            file.read_to_string(&mut text)?;
            Ok(text)
        }
        Opened::Missing => Err(Error::new(
            "FILE_CHANGED",
            format!(
                "Path changed while it was read: {}",
                manifest_path.display()
            ),
        )),
        Opened::NotRegular => Err(Error::new(
            "UNSUPPORTED_FILE",
            format!(
                "SKILL.md is not a regular file: {}",
                manifest_path.display()
            ),
        )),
    }
}

/// The skill directory as an absolute path reached without a symbolic link.
pub(crate) fn checked_skill_root(skill_dir: &Path) -> Result<PathBuf> {
    let root = hash::checked_absolute_path(skill_dir)?;
    if !hash::checked_metadata(&root)?.is_dir() {
        return Err(Error::new(
            "NOT_A_DIRECTORY",
            format!("Skill path is not a directory: {}", root.display()),
        ));
    }
    Ok(root)
}

/// `read` for a skill directory opened by `open_skill`, with the skill's
/// frontmatter name already parsed. `evals/evals.json` first; `evals.json`
/// at the root only when the official one is absent (0.8 item 45).
pub(crate) fn read_in(root: &Dir, skill_name: &str) -> Result<Evals> {
    let root_file = root.kind(OsStr::new(EVALS_FILE))?.is_some();
    // The `evals` folder as the root lists it: a link is not followed, and
    // the official place behind it cannot be read.
    match root.kind(OsStr::new(EVALS_DIR))? {
        Some(Kind::Directory) => {
            let Some(folder) = root.dir(OsStr::new(EVALS_DIR))? else {
                // Listed as a directory a moment ago, a link or gone now.
                return Ok(invalid(EvalsReason::Schema, EvalsFile::Official, vec![]));
            };
            if folder.kind(OsStr::new(EVALS_FILE))?.is_some() {
                let warnings = if root_file {
                    vec![EvalsWarning::BothFiles]
                } else {
                    vec![]
                };
                return read_file(&folder, root, skill_name, EvalsFile::Official, warnings);
            }
        }
        Some(Kind::Link) => {
            return Ok(invalid(EvalsReason::Schema, EvalsFile::Official, vec![]));
        }
        _ => {}
    }
    if !root_file {
        return Ok(Evals::Absent);
    }
    read_file(
        root,
        root,
        skill_name,
        EvalsFile::Root,
        vec![EvalsWarning::RootFile],
    )
}

/// Read `evals.json` in `folder`; `files[]` are relative to the skill `root`.
fn read_file(
    folder: &Dir,
    root: &Dir,
    skill_name: &str,
    file: EvalsFile,
    mut warnings: Vec<EvalsWarning>,
) -> Result<Evals> {
    // What the directory lists first: absent, or a link, a directory or a
    // special file, is decided without opening anything, as before.
    match folder.kind(OsStr::new(EVALS_FILE))? {
        None => return Ok(Evals::Absent),
        Some(Kind::File) => {}
        Some(_) => return Ok(invalid(EvalsReason::Schema, file, warnings)),
    }
    #[cfg(test)]
    crate::swap_hook::reached("evals.json");
    // Then the file itself, opened without following a link: its type and
    // size come from the open descriptor, not from the look before.
    let (handle, metadata) = match folder.file(OsStr::new(EVALS_FILE))? {
        Opened::Missing => return Ok(Evals::Absent),
        Opened::NotRegular => return Ok(invalid(EvalsReason::Schema, file, warnings)),
        Opened::File(handle, metadata) => (handle, metadata),
    };
    if metadata.len() > MAX_EVALS_BYTES {
        return Ok(invalid(EvalsReason::TooLarge, file, warnings));
    }
    let mut bytes = Vec::new();
    handle.take(MAX_EVALS_BYTES + 1).read_to_end(&mut bytes)?;
    // The file grew after it was opened.
    if bytes.len() as u64 > MAX_EVALS_BYTES {
        return Ok(invalid(EvalsReason::TooLarge, file, warnings));
    }
    let bytes = bytes.strip_prefix("\u{feff}".as_bytes()).unwrap_or(&bytes);
    let Ok(value) = serde_json::from_slice::<Value>(bytes) else {
        return Ok(invalid(EvalsReason::NotJson, file, warnings));
    };
    Ok(match check(root, skill_name, &value) {
        Ok((items, fields)) => {
            warnings.extend(fields);
            warnings.sort();
            warnings.dedup();
            Evals::Valid {
                count: items.len(),
                items,
                file,
                warnings,
            }
        }
        Err(reason) => invalid(reason, file, warnings),
    })
}

fn invalid(reason_code: EvalsReason, file: EvalsFile, warnings: Vec<EvalsWarning>) -> Evals {
    Evals::Invalid {
        reason_code,
        file,
        warnings,
    }
}

/// An eval as read, before the cross-eval and file checks.
struct Parsed {
    id: String,
    item: EvalItem,
    files: Vec<PathBuf>,
    field: Option<EvalsWarning>,
}

/// The checks in a fixed order: the whole shape (including every path) first,
/// then the name, then duplicate ids, then the files on disk.
fn check(
    root: &Dir,
    skill_name: &str,
    value: &Value,
) -> std::result::Result<(Vec<EvalItem>, Vec<EvalsWarning>), EvalsReason> {
    let object = value.as_object().ok_or(EvalsReason::Schema)?;
    let name = nonempty_string(object, "skill_name")?;
    let evals = object
        .get("evals")
        .and_then(Value::as_array)
        .ok_or(EvalsReason::Schema)?;
    let parsed = evals
        .iter()
        .map(parse_eval)
        .collect::<std::result::Result<Vec<_>, _>>()?;
    if name != skill_name {
        return Err(EvalsReason::NameMismatch);
    }
    let mut seen = BTreeSet::new();
    if !parsed.iter().all(|eval| seen.insert(eval.id.as_str())) {
        return Err(EvalsReason::DuplicateId);
    }
    for eval in &parsed {
        for file in &eval.files {
            if !file_inside(root, file)? {
                return Err(EvalsReason::FileMissing);
            }
        }
    }
    let fields = parsed.iter().filter_map(|eval| eval.field).collect();
    Ok((parsed.into_iter().map(|eval| eval.item).collect(), fields))
}

fn parse_eval(value: &Value) -> std::result::Result<Parsed, EvalsReason> {
    let object = value.as_object().ok_or(EvalsReason::Schema)?;
    // skill-creator: "Unique integer identifier". A nonempty string is also
    // taken (the contract shows the id as a string); both compare as text.
    let id = match object.get("id") {
        Some(Value::Number(number)) if number.is_u64() => number.to_string(),
        Some(Value::String(text)) if !text.trim().is_empty() => text.clone(),
        _ => return Err(EvalsReason::Schema),
    };
    let prompt = nonempty_string(object, "prompt")?;
    let expected = match object.get("expected_output") {
        Some(Value::String(text)) => text,
        _ => return Err(EvalsReason::Schema),
    };
    let files = match object.get("files") {
        None => Vec::new(),
        Some(value) => strings(value)?
            .into_iter()
            .map(relative_inside)
            .collect::<std::result::Result<Vec<_>, _>>()?,
    };
    // `assertions` is the official field; `expectations` is read without it
    // and left alone beside it (0.8 item 45).
    let (expectations, field) = match (object.get("assertions"), object.get("expectations")) {
        (Some(assertions), Some(_)) => (strings(assertions)?.len(), Some(EvalsWarning::BothFields)),
        (Some(assertions), None) => (strings(assertions)?.len(), None),
        (None, Some(expectations)) => (
            strings(expectations)?.len(),
            Some(EvalsWarning::ExpectationsField),
        ),
        (None, None) => (0, None),
    };
    Ok(Parsed {
        id: id.clone(),
        item: EvalItem {
            id,
            prompt_chars: prompt.chars().count(),
            has_expected_output: !expected.trim().is_empty(),
            files: files.len(),
            expectations,
        },
        files,
        field,
    })
}

fn nonempty_string<'a>(
    object: &'a Map<String, Value>,
    key: &str,
) -> std::result::Result<&'a str, EvalsReason> {
    match object.get(key) {
        Some(Value::String(text)) if !text.trim().is_empty() => Ok(text),
        _ => Err(EvalsReason::Schema),
    }
}

fn strings(value: &Value) -> std::result::Result<Vec<&str>, EvalsReason> {
    value
        .as_array()
        .ok_or(EvalsReason::Schema)?
        .iter()
        .map(|item| item.as_str().ok_or(EvalsReason::Schema))
        .collect()
}

/// A `files[]` entry as a path that stays inside the skill directory, judged
/// from its text alone: an absolute path, a `..` component, an empty path or
/// a control character is a schema error, and nothing is opened.
fn relative_inside(text: &str) -> std::result::Result<PathBuf, EvalsReason> {
    if text.is_empty() || text.chars().any(char::is_control) {
        return Err(EvalsReason::Schema);
    }
    let mut path = PathBuf::new();
    for component in Path::new(text).components() {
        match component {
            Component::Normal(part) => path.push(part),
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return Err(EvalsReason::Schema);
            }
        }
    }
    if path.as_os_str().is_empty() {
        return Err(EvalsReason::Schema);
    }
    Ok(path)
}

/// Whether `relative` names a regular file inside `root`. Each directory on
/// the way is opened relative to the one before, without following a link,
/// and each name is judged by its parent's listing: a symbolic link on the
/// way is a schema error and is not followed, and the file itself is never
/// opened.
fn file_inside(root: &Dir, relative: &Path) -> std::result::Result<bool, EvalsReason> {
    let mut current: Option<Dir> = None;
    let mut components = relative.components().peekable();
    while let Some(component) = components.next() {
        let name = component.as_os_str();
        let dir = current.as_ref().unwrap_or(root);
        let kind = match dir.kind(name) {
            Ok(Some(kind)) => kind,
            Ok(None) | Err(_) => return Ok(false),
        };
        if kind == Kind::Link {
            return Err(EvalsReason::Schema);
        }
        if components.peek().is_none() {
            return Ok(kind == Kind::File);
        }
        if kind != Kind::Directory {
            return Ok(false);
        }
        #[cfg(test)]
        crate::swap_hook::reached("files[] directory");
        match dir.dir(name) {
            Ok(Some(next)) => current = Some(next),
            // Listed as a directory a moment ago, a link or gone now.
            Ok(None) => return Err(EvalsReason::Schema),
            Err(_) => return Ok(false),
        }
    }
    Ok(false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::fs;
    use std::sync::atomic::{AtomicU64, Ordering};

    static NEXT: AtomicU64 = AtomicU64::new(0);

    /// A synthetic skill named `review-tool` in a private directory under
    /// the real (not linked) temporary directory.
    struct Skill {
        base: PathBuf,
        root: PathBuf,
    }
    impl Skill {
        fn new() -> Self {
            let base = std::env::temp_dir().canonicalize().unwrap();
            let base = loop {
                let path = base.join(format!(
                    "kinana-evals-{:x}-{:x}",
                    std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .map_or(0, |elapsed| elapsed.as_nanos()),
                    NEXT.fetch_add(1, Ordering::Relaxed)
                ));
                if fs::create_dir(&path).is_ok() {
                    break path;
                }
            };
            let root = base.join("review-tool");
            fs::create_dir(&root).unwrap();
            fs::write(
                root.join("SKILL.md"),
                "---\nname: review-tool\ndescription: Reviews pull requests for bugs\n---\nBody\n",
            )
            .unwrap();
            Self { base, root }
        }
        fn evals(&self, value: &Value) -> Evals {
            fs::write(self.root.join(EVALS_FILE), value.to_string()).unwrap();
            read(&self.root).unwrap()
        }
    }
    impl Drop for Skill {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.base);
        }
    }

    fn valid() -> Value {
        json!({
            "skill_name": "review-tool",
            "evals": [
                {
                    "id": 1,
                    "prompt": "Review this diff",
                    "expected_output": "A list of bugs",
                    "files": ["evals/files/sample.diff"],
                    "expectations": ["Names the null check", "Names the missing test"]
                },
                {"id": 2, "prompt": "Review again", "expected_output": ""}
            ]
        })
    }

    fn reason(evals: Evals) -> EvalsReason {
        match evals {
            Evals::Invalid { reason_code, .. } => reason_code,
            other => panic!("expected invalid, got {other:?}"),
        }
    }

    #[test]
    fn absent_when_there_is_no_file() {
        let skill = Skill::new();
        assert_eq!(read(&skill.root).unwrap(), Evals::Absent);
    }

    #[test]
    fn a_valid_file_reports_counts_and_lengths_only() {
        let skill = Skill::new();
        fs::create_dir_all(skill.root.join("evals/files")).unwrap();
        fs::write(skill.root.join("evals/files/sample.diff"), "diff\n").unwrap();
        let evals = skill.evals(&valid());
        assert_eq!(
            evals,
            Evals::Valid {
                count: 2,
                items: vec![
                    EvalItem {
                        id: "1".into(),
                        prompt_chars: 16,
                        has_expected_output: true,
                        files: 1,
                        expectations: 2,
                    },
                    EvalItem {
                        id: "2".into(),
                        prompt_chars: 12,
                        has_expected_output: false,
                        files: 0,
                        expectations: 0,
                    },
                ],
                file: EvalsFile::Root,
                warnings: vec![EvalsWarning::RootFile, EvalsWarning::ExpectationsField],
            }
        );
        let text = serde_json::to_string(&evals).unwrap();
        for secret in [
            "Review this diff",
            "A list of bugs",
            "null check",
            "sample.diff",
        ] {
            assert!(!text.contains(secret), "{secret}");
        }
        assert_eq!(
            serde_json::to_value(&evals).unwrap()["items"][0],
            json!({"id": "1", "prompt_chars": 16, "has_expected_output": true, "files": 1, "expectations": 2})
        );
        assert_eq!(serde_json::to_value(&evals).unwrap()["status"], "valid");
        let back: Evals = serde_json::from_value(serde_json::to_value(&evals).unwrap()).unwrap();
        assert_eq!(back, evals);
    }

    #[test]
    fn too_large_is_refused_before_reading() {
        let skill = Skill::new();
        // Exactly at the limit: read (and here, not JSON).
        fs::write(
            skill.root.join(EVALS_FILE),
            vec![b' '; MAX_EVALS_BYTES as usize],
        )
        .unwrap();
        assert_eq!(reason(read(&skill.root).unwrap()), EvalsReason::NotJson);
        // One byte over: refused for its size, whatever it holds.
        fs::write(
            skill.root.join(EVALS_FILE),
            vec![b'{'; MAX_EVALS_BYTES as usize + 1],
        )
        .unwrap();
        let evals = read(&skill.root).unwrap();
        assert_eq!(reason(evals.clone()), EvalsReason::TooLarge);
        assert_eq!(
            serde_json::to_value(&evals).unwrap(),
            json!({"status": "invalid", "reason_code": "EVALS_TOO_LARGE",
                   "file": "evals.json", "warnings": ["EVALS_ROOT_FILE"]})
        );
    }

    #[test]
    fn not_json() {
        let skill = Skill::new();
        for bytes in [&b"{\"skill_name\": "[..], b"\xff\xfe", b""] {
            fs::write(skill.root.join(EVALS_FILE), bytes).unwrap();
            assert_eq!(reason(read(&skill.root).unwrap()), EvalsReason::NotJson);
        }
    }

    #[test]
    fn schema_errors() {
        let skill = Skill::new();
        let mut cases = vec![
            json!([]),
            json!({"evals": []}),
            json!({"skill_name": "review-tool"}),
            json!({"skill_name": "review-tool", "evals": {}}),
            json!({"skill_name": "", "evals": []}),
        ];
        for (key, bad) in [
            ("id", json!(-1)),
            ("id", json!(1.5)),
            ("id", json!("")),
            ("id", Value::Null),
            ("prompt", json!("")),
            ("prompt", json!(3)),
            ("expected_output", Value::Null),
            ("files", json!("one.txt")),
            ("files", json!([1])),
            ("expectations", json!([true])),
        ] {
            let mut value = valid();
            value["evals"][1][key] = bad;
            cases.push(value);
        }
        let mut missing = valid();
        missing["evals"][1]
            .as_object_mut()
            .unwrap()
            .remove("expected_output");
        cases.push(missing);
        for value in cases {
            assert_eq!(reason(skill.evals(&value)), EvalsReason::Schema, "{value}");
        }
    }

    // Symbolic links: Unix only (independent review §9).
    #[cfg(unix)]
    #[test]
    fn a_path_leaving_the_skill_is_a_schema_error_and_is_not_opened() {
        let skill = Skill::new();
        // A real file outside the skill: it must not count as present.
        fs::write(skill.base.join("outside.txt"), "outside\n").unwrap();
        let outside = skill.base.join("outside.txt");
        for path in [
            "../outside.txt",
            "evals/../../outside.txt",
            outside.to_str().unwrap(),
            "/etc/hosts",
            "",
            ".",
        ] {
            let mut value = valid();
            value["evals"][1]["files"] = json!([path]);
            assert_eq!(reason(skill.evals(&value)), EvalsReason::Schema, "{path}");
        }
        // A link inside the skill that points outside: not followed.
        std::os::unix::fs::symlink(&outside, skill.root.join("linked.txt")).unwrap();
        std::os::unix::fs::symlink(&skill.base, skill.root.join("up")).unwrap();
        for path in ["linked.txt", "up/outside.txt"] {
            let mut value = valid();
            value["evals"][0]["files"] = json!([]);
            value["evals"][1]["files"] = json!([path]);
            assert_eq!(reason(skill.evals(&value)), EvalsReason::Schema, "{path}");
        }
        // evals.json itself as a link is not opened either.
        let target = skill.base.join("target.json");
        fs::write(&target, valid().to_string()).unwrap();
        fs::remove_file(skill.root.join(EVALS_FILE)).unwrap();
        std::os::unix::fs::symlink(&target, skill.root.join(EVALS_FILE)).unwrap();
        assert_eq!(reason(read(&skill.root).unwrap()), EvalsReason::Schema);
    }

    /// Swap `path` for a symbolic link to `target`, now: a directory is
    /// moved aside next to it, a file removed. Already a link: left as is.
    #[cfg(unix)]
    fn swap_for_link(path: &Path, target: &Path) {
        let metadata = fs::symlink_metadata(path).unwrap();
        if metadata.file_type().is_symlink() {
            return;
        }
        if metadata.is_dir() {
            let name = path.file_name().unwrap().to_string_lossy();
            fs::rename(path, path.with_file_name(format!(".{name}-real"))).unwrap();
        } else {
            fs::remove_file(path).unwrap();
        }
        std::os::unix::fs::symlink(target, path).unwrap();
    }

    /// Run `read` with the hook at `point` swapping `path` for a link to
    /// `target` every time it is reached; how many swaps were made.
    #[cfg(unix)]
    fn with_swap<T>(
        point: &'static str,
        path: &Path,
        target: &Path,
        read: impl FnOnce() -> T,
    ) -> (T, usize) {
        use std::cell::Cell;
        use std::rc::Rc;
        let swaps = Rc::new(Cell::new(0));
        let (path, target, counted) = (path.to_path_buf(), target.to_path_buf(), swaps.clone());
        crate::swap_hook::set(move |reached| {
            if reached == point {
                swap_for_link(&path, &target);
                counted.set(counted.get() + 1);
            }
        });
        let result = read();
        crate::swap_hook::clear();
        (result, swaps.get())
    }

    /// Verification of ab2ab08 (owner, 2026-11-28), deterministic: at the
    /// point between the check of `evals.json` and its opening, the file is
    /// swapped for a link to one outside the skill, every time. It is never
    /// read through the link.
    #[cfg(unix)]
    #[test]
    fn evals_json_swapped_for_a_link_between_check_and_open_is_not_read() {
        let skill = Skill::new();
        let eval = |id: u64| json!({"id": id, "prompt": "Review", "expected_output": ""});
        let outside = skill.base.join("outside.json");
        fs::write(
            &outside,
            json!({"skill_name": "review-tool", "evals": [eval(9)]}).to_string(),
        )
        .unwrap();
        fs::write(
            skill.root.join(EVALS_FILE),
            json!({"skill_name": "review-tool", "evals": [eval(1), eval(2)]}).to_string(),
        )
        .unwrap();
        let (result, swaps) =
            with_swap("evals.json", &skill.root.join(EVALS_FILE), &outside, || {
                read(&skill.root)
            });
        assert_eq!(swaps, 1, "the point was not reached");
        assert!(
            !matches!(result, Ok(Evals::Valid { count: 1, .. })),
            "read through the link: {result:?}"
        );
    }

    /// The same for a `files[]` directory: swapped for a link to a directory
    /// outside between its check and the next step, it is not passed through.
    #[cfg(unix)]
    #[test]
    fn a_files_directory_swapped_for_a_link_between_check_and_open_is_not_passed_through() {
        let skill = Skill::new();
        fs::create_dir_all(skill.base.join("elsewhere")).unwrap();
        fs::write(skill.base.join("elsewhere/secret.txt"), "outside\n").unwrap();
        fs::create_dir(skill.root.join("data")).unwrap();
        fs::write(
            skill.root.join(EVALS_FILE),
            json!({"skill_name": "review-tool", "evals": [
                {"id": 1, "prompt": "Review", "expected_output": "", "files": ["data/secret.txt"]}
            ]})
            .to_string(),
        )
        .unwrap();
        let (result, swaps) = with_swap(
            "files[] directory",
            &skill.root.join("data"),
            &skill.base.join("elsewhere"),
            || read(&skill.root),
        );
        assert_eq!(swaps, 1, "the point was not reached");
        assert!(
            !matches!(result, Ok(Evals::Valid { .. })),
            "found data/secret.txt through the link: {result:?}"
        );
    }

    #[test]
    fn name_mismatch() {
        let skill = Skill::new();
        let mut value = valid();
        value["skill_name"] = json!("other-skill");
        assert_eq!(reason(skill.evals(&value)), EvalsReason::NameMismatch);
    }

    #[test]
    fn duplicate_id() {
        let skill = Skill::new();
        fs::create_dir_all(skill.root.join("evals/files")).unwrap();
        fs::write(skill.root.join("evals/files/sample.diff"), "diff\n").unwrap();
        for second in [json!(1), json!("1")] {
            let mut value = valid();
            value["evals"][1]["id"] = second.clone();
            assert_eq!(
                reason(skill.evals(&value)),
                EvalsReason::DuplicateId,
                "{second}"
            );
        }
    }

    #[test]
    fn file_missing() {
        let skill = Skill::new();
        // Not created at all.
        assert_eq!(reason(skill.evals(&valid())), EvalsReason::FileMissing);
        // A directory where a file is named.
        fs::create_dir_all(skill.root.join("evals/files/sample.diff")).unwrap();
        assert_eq!(reason(skill.evals(&valid())), EvalsReason::FileMissing);
        fs::remove_dir(skill.root.join("evals/files/sample.diff")).unwrap();
        // A file where a directory is named.
        fs::remove_dir(skill.root.join("evals/files")).unwrap();
        fs::write(skill.root.join("evals/files"), "not a directory").unwrap();
        assert_eq!(reason(skill.evals(&valid())), EvalsReason::FileMissing);
    }

    #[test]
    fn reading_writes_nothing() {
        let skill = Skill::new();
        fs::write(skill.root.join(EVALS_FILE), valid().to_string()).unwrap();
        let before = hash::hash_directory(&skill.root).unwrap();
        let _ = read(&skill.root).unwrap();
        assert_eq!(hash::hash_directory(&skill.root).unwrap(), before);
    }

    /// 0.8 item 45 (owner, KIN-16 item 1): `evals/evals.json` and
    /// `assertions` are the official place and field; they are read first.
    #[test]
    fn item45_the_official_evals_folder_and_assertions_are_read() {
        let skill = Skill::new();
        fs::create_dir(skill.root.join("evals")).unwrap();
        fs::write(
            skill.root.join("evals/evals.json"),
            json!({"skill_name": "review-tool", "evals": [
                {"id": 1, "prompt": "Review", "expected_output": "Bugs",
                 "assertions": ["Names the null check", "Names the test", "Is short"]},
                {"id": 2, "prompt": "Again", "expected_output": ""}
            ]})
            .to_string(),
        )
        .unwrap();
        let evals = read(&skill.root).unwrap();
        let Evals::Valid { count, items, .. } = &evals else {
            panic!("evals/evals.json was not read: {evals:?}");
        };
        assert_eq!(*count, 2);
        assert_eq!(items[0].expectations, 3, "assertions were not counted");
        assert_eq!(items[1].expectations, 0);
    }

    fn official(skill: &Skill, value: &Value) {
        fs::create_dir_all(skill.root.join(EVALS_DIR)).unwrap();
        fs::write(skill.root.join("evals/evals.json"), value.to_string()).unwrap();
    }

    fn warnings(evals: &Evals) -> (EvalsFile, Vec<EvalsWarning>) {
        match evals {
            Evals::Valid { file, warnings, .. } | Evals::Invalid { file, warnings, .. } => {
                (*file, warnings.clone())
            }
            Evals::Absent => panic!("absent"),
        }
    }

    /// 0.8 item 45: when both files exist the official one is read, with a
    /// warning; when only the root one exists it is read, with a warning; the
    /// official file read alone has none.
    #[test]
    fn item45_root_evals_json_is_read_only_without_the_official_and_with_a_warning() {
        let skill = Skill::new();
        let one = |id: u64| json!({"id": id, "prompt": "Review", "expected_output": "", "assertions": ["a"]});
        official(
            &skill,
            &json!({"skill_name": "review-tool", "evals": [one(1), one(2)]}),
        );
        assert_eq!(
            warnings(&read(&skill.root).unwrap()),
            (EvalsFile::Official, vec![])
        );
        fs::write(
            skill.root.join(EVALS_FILE),
            json!({"skill_name": "review-tool", "evals": [one(9)]}).to_string(),
        )
        .unwrap();
        let both = read(&skill.root).unwrap();
        assert!(matches!(both, Evals::Valid { count: 2, .. }), "{both:?}");
        assert_eq!(
            warnings(&both),
            (EvalsFile::Official, vec![EvalsWarning::BothFiles])
        );
        fs::remove_file(skill.root.join("evals/evals.json")).unwrap();
        let root = read(&skill.root).unwrap();
        assert!(matches!(root, Evals::Valid { count: 1, .. }), "{root:?}");
        assert_eq!(
            warnings(&root),
            (EvalsFile::Root, vec![EvalsWarning::RootFile])
        );
        // An `evals` folder with only EVAL.md: the root file is read.
        fs::write(skill.root.join("evals/EVAL.md"), "## Questions\n").unwrap();
        assert_eq!(warnings(&read(&skill.root).unwrap()).0, EvalsFile::Root);
    }

    /// 0.8 item 45: `assertions` first; `expectations` without them is
    /// counted with a warning; with both, `assertions` count and a warning.
    #[test]
    fn item45_expectations_are_counted_only_without_assertions_and_with_a_warning() {
        let skill = Skill::new();
        official(
            &skill,
            &json!({"skill_name": "review-tool", "evals": [
                {"id": 1, "prompt": "P", "expected_output": "", "expectations": ["a", "b"]},
                {"id": 2, "prompt": "P", "expected_output": "", "assertions": ["a"], "expectations": ["x", "y", "z"]},
                {"id": 3, "prompt": "P", "expected_output": "", "assertions": ["a", "b", "c", "d"]}
            ]}),
        );
        let evals = read(&skill.root).unwrap();
        let Evals::Valid { items, .. } = &evals else {
            panic!("{evals:?}")
        };
        assert_eq!(
            items
                .iter()
                .map(|item| item.expectations)
                .collect::<Vec<_>>(),
            [2, 1, 4]
        );
        assert_eq!(
            warnings(&evals),
            (
                EvalsFile::Official,
                vec![EvalsWarning::ExpectationsField, EvalsWarning::BothFields]
            )
        );
        let value = serde_json::to_value(&evals).unwrap();
        assert_eq!(value["file"], "evals/evals.json");
        assert_eq!(
            value["warnings"],
            json!(["EVALS_EXPECTATIONS_FIELD", "EVALS_BOTH_FIELDS"])
        );
        // A malformed `assertions` is a schema error, as `expectations` was.
        official(
            &skill,
            &json!({"skill_name": "review-tool", "evals": [
                {"id": 1, "prompt": "P", "expected_output": "", "assertions": [true]}
            ]}),
        );
        assert_eq!(reason(read(&skill.root).unwrap()), EvalsReason::Schema);
    }

    /// 0.8 item 45: an official file that is invalid is reported as such; the
    /// root file is not read in its place. An `evals` link is not followed.
    #[test]
    fn item45_an_invalid_official_file_is_not_replaced_by_the_root_one() {
        let skill = Skill::new();
        fs::write(skill.root.join(EVALS_FILE), valid().to_string()).unwrap();
        official(&skill, &json!({"skill_name": "other-skill", "evals": []}));
        let evals = read(&skill.root).unwrap();
        assert_eq!(
            evals,
            Evals::Invalid {
                reason_code: EvalsReason::NameMismatch,
                file: EvalsFile::Official,
                warnings: vec![EvalsWarning::BothFiles],
            }
        );
        #[cfg(unix)]
        {
            let elsewhere = skill.base.join("elsewhere");
            fs::create_dir(&elsewhere).unwrap();
            fs::write(
                elsewhere.join(EVALS_FILE),
                json!({"skill_name": "review-tool", "evals": []}).to_string(),
            )
            .unwrap();
            fs::remove_dir_all(skill.root.join(EVALS_DIR)).unwrap();
            std::os::unix::fs::symlink(&elsewhere, skill.root.join(EVALS_DIR)).unwrap();
            assert_eq!(
                read(&skill.root).unwrap(),
                Evals::Invalid {
                    reason_code: EvalsReason::Schema,
                    file: EvalsFile::Official,
                    warnings: vec![],
                }
            );
        }
    }

    #[test]
    fn item45_every_warning_serializes_as_its_code() {
        for warning in [
            EvalsWarning::RootFile,
            EvalsWarning::BothFiles,
            EvalsWarning::ExpectationsField,
            EvalsWarning::BothFields,
        ] {
            assert_eq!(
                serde_json::to_value(warning).unwrap(),
                json!(warning.code())
            );
        }
    }

    #[test]
    fn every_reason_code_serializes_as_its_code() {
        for reason in [
            EvalsReason::TooLarge,
            EvalsReason::NotJson,
            EvalsReason::Schema,
            EvalsReason::NameMismatch,
            EvalsReason::DuplicateId,
            EvalsReason::FileMissing,
        ] {
            assert_eq!(serde_json::to_value(reason).unwrap(), json!(reason.code()));
        }
    }
}
