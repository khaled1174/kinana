//! Reading a skill's `evals/EVAL.md` without running anything (0.8, owner's
//! decision of 2026-11-30; `docs/SPEC.md`, the subsection after §1.5 of the
//! 0.6 section).
//!
//! `evals/EVAL.md` is NVIDIA SkillEvaluator's optional, free-form Markdown
//! guidance for generating eval datasets (v1.2.1). Kinana reads it the way
//! SkillEvaluator's parser does (`tier3/generate_dataset.py`,
//! `_extract_eval_hints` and `_has_substantive_guidance`), and keeps the
//! counts only: never a heading, an item or any other text of the file.
//!
//! The same principles as `evals.rs`: the skill directory, `evals` and
//! `EVAL.md` are opened through descriptors without following a link and
//! judged by what was opened (`pinned.rs`); the size is refused before
//! reading; nothing runs, nothing is written, nothing leaves the machine.
//! The file is part of the skill, so the existing audit already scans it.

use crate::pinned::{Dir, Kind, Opened};
use crate::{Result, evals};
use serde::{Deserialize, Serialize};
use std::ffi::OsStr;
use std::io::Read;
use std::path::Path;

/// The directory inside the skill directory, by its exact listed name.
pub const EVAL_GUIDE_DIR: &str = "evals";
/// The file inside [`EVAL_GUIDE_DIR`], by its exact listed name.
pub const EVAL_GUIDE_FILE: &str = "EVAL.md";
/// Above this size the file is refused before it is read, as `evals.json`.
pub const MAX_EVAL_GUIDE_BYTES: u64 = 256 * 1024;

/// Why an `evals/EVAL.md` is `invalid`. The codes are the contract's.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum EvalGuideReason {
    #[serde(rename = "EVAL_MD_TOO_LARGE")]
    TooLarge,
    #[serde(rename = "EVAL_MD_NOT_UTF8")]
    NotUtf8,
    /// `EVAL.md` or `evals` is a symbolic link, a directory where a file is
    /// expected, a file where the directory is expected, or a special file.
    #[serde(rename = "EVAL_MD_NOT_REGULAR")]
    NotRegular,
}

impl EvalGuideReason {
    pub fn code(self) -> &'static str {
        match self {
            EvalGuideReason::TooLarge => "EVAL_MD_TOO_LARGE",
            EvalGuideReason::NotUtf8 => "EVAL_MD_NOT_UTF8",
            EvalGuideReason::NotRegular => "EVAL_MD_NOT_REGULAR",
        }
    }
}

/// Items counted under each kind of section, as SkillEvaluator sorts them.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EvalGuideSections {
    pub questions: usize,
    pub behaviors: usize,
    pub negatives: usize,
    pub notes: usize,
}

/// The `eval_guide` object of `kinana health`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case", deny_unknown_fields)]
pub enum EvalGuide {
    Absent,
    Present {
        /// The file's size in bytes, as read.
        bytes: u64,
        /// Lines after newlines are normalized; a final newline does not
        /// start another line.
        lines: usize,
        /// Whether anything but headings, comments and punctuation is left.
        substantive: bool,
        sections: EvalGuideSections,
    },
    Invalid {
        reason_code: EvalGuideReason,
    },
}

/// Read `evals/EVAL.md` in `skill_dir`.
///
/// Errors are only for the skill directory itself (a link on the way, or
/// not a directory); anything about `evals` or `EVAL.md` is a result.
pub fn read(skill_dir: &Path) -> Result<EvalGuide> {
    let root = evals::checked_skill_root(skill_dir)?;
    read_in(&evals::open_skill(&root)?)
}

/// [`read`] for a skill directory already opened.
pub(crate) fn read_in(root: &Dir) -> Result<EvalGuide> {
    let dir_name = OsStr::new(EVAL_GUIDE_DIR);
    // The listing decides first: not listed under its exact name is absent
    // (also on a case-insensitive file system), anything but a directory is
    // not opened.
    match root.kind(dir_name)? {
        None => return Ok(EvalGuide::Absent),
        Some(Kind::Directory) => {}
        Some(_) => return Ok(not_regular()),
    }
    #[cfg(test)]
    crate::swap_hook::reached("evals directory");
    let Some(dir) = root.dir(dir_name)? else {
        // Listed as a directory a moment ago; gone now, or a link or
        // something else, which is not passed through.
        return Ok(match root.kind(dir_name)? {
            None => EvalGuide::Absent,
            Some(_) => not_regular(),
        });
    };
    let file_name = OsStr::new(EVAL_GUIDE_FILE);
    match dir.kind(file_name)? {
        None => return Ok(EvalGuide::Absent),
        Some(Kind::File) => {}
        Some(_) => return Ok(not_regular()),
    }
    #[cfg(test)]
    crate::swap_hook::reached("EVAL.md");
    // The file opened without following a link: its type and size come
    // from the open descriptor, not from the listing before.
    let (file, metadata) = match dir.file(file_name)? {
        Opened::Missing => return Ok(EvalGuide::Absent),
        Opened::NotRegular => return Ok(not_regular()),
        Opened::File(file, metadata) => (file, metadata),
    };
    if metadata.len() > MAX_EVAL_GUIDE_BYTES {
        return Ok(invalid(EvalGuideReason::TooLarge));
    }
    let mut bytes = Vec::new();
    file.take(MAX_EVAL_GUIDE_BYTES + 1)
        .read_to_end(&mut bytes)?;
    // The file grew after it was opened.
    if bytes.len() as u64 > MAX_EVAL_GUIDE_BYTES {
        return Ok(invalid(EvalGuideReason::TooLarge));
    }
    let size = bytes.len() as u64;
    let body = bytes.strip_prefix("\u{feff}".as_bytes()).unwrap_or(&bytes);
    let Ok(text) = std::str::from_utf8(body) else {
        return Ok(invalid(EvalGuideReason::NotUtf8));
    };
    let text = universal_newlines(text);
    Ok(EvalGuide::Present {
        bytes: size,
        lines: text.lines().count(),
        substantive: substantive(&text),
        sections: sections(&text),
    })
}

fn invalid(reason_code: EvalGuideReason) -> EvalGuide {
    EvalGuide::Invalid { reason_code }
}

fn not_regular() -> EvalGuide {
    invalid(EvalGuideReason::NotRegular)
}

/// Python's text-mode reading (`Path.read_text`): `\r\n` and a lone `\r`
/// both become `\n`.
fn universal_newlines(text: &str) -> String {
    text.replace("\r\n", "\n").replace('\r', "\n")
}

/// Python's `str.isspace`: Unicode `White_Space`, and also U+001C–U+001F,
/// which Python counts and Rust's `char::is_whitespace` does not.
fn py_space(c: char) -> bool {
    c.is_whitespace() || ('\u{1c}'..='\u{1f}').contains(&c)
}

/// `_extract_eval_hints`, counting instead of collecting.
///
/// Each line is stripped and lowercased. A line starting `## ` or `# ` is a
/// heading and switches the section by its words (negatives first); any
/// other heading level, such as `### Sub`, is not a heading here and, as it
/// starts with `#`, not an item either. Every other nonempty line is one
/// item of the current section: SkillEvaluator's two branches (a `- ` or
/// `* ` bullet, and any line not starting with `#`) both add one item.
fn sections(text: &str) -> EvalGuideSections {
    let mut counts = EvalGuideSections::default();
    let mut current = Section::Notes;
    for line in text.split('\n') {
        let stripped = line.trim_matches(py_space);
        let lower = stripped.to_lowercase();
        if lower.starts_with("## ") || lower.starts_with("# ") {
            let heading = lower.trim_start_matches(['#', ' ']).trim_matches(py_space);
            current = Section::of(heading);
            continue;
        }
        if !stripped.is_empty() && !stripped.starts_with('#') {
            *counts.slot(current) += 1;
        }
    }
    counts
}

#[derive(Clone, Copy)]
enum Section {
    Questions,
    Behaviors,
    Negatives,
    Notes,
}

impl Section {
    fn of(heading: &str) -> Self {
        let any = |words: &[&str]| words.iter().any(|word| heading.contains(word));
        if any(&["negative", "off-skill", "off skill", "counterexample"]) {
            Section::Negatives
        } else if any(&["question", "prompt", "query", "scenario"]) {
            Section::Questions
        } else if any(&["behavior", "expectation", "criteria"]) {
            Section::Behaviors
        } else {
            Section::Notes
        }
    }
}

impl EvalGuideSections {
    fn slot(&mut self, section: Section) -> &mut usize {
        match section {
            Section::Questions => &mut self.questions,
            Section::Behaviors => &mut self.behaviors,
            Section::Negatives => &mut self.negatives,
            Section::Notes => &mut self.notes,
        }
    }
}

/// `_has_substantive_guidance`: HTML comments (an unclosed one runs to the
/// end), then setext heading pairs (a line followed by a line of `=` or
/// `-`), then ATX heading lines are removed; whatever word character is
/// left makes the guidance substantive.
fn substantive(text: &str) -> bool {
    let text = without_comments(text);
    let lines: Vec<&str> = text.split('\n').collect();
    let mut kept = Vec::with_capacity(lines.len());
    let mut index = 0;
    while index < lines.len() {
        if !lines[index].is_empty() && lines.get(index + 1).is_some_and(|next| underline(next)) {
            index += 2;
            continue;
        }
        kept.push(lines[index]);
        index += 1;
    }
    kept.into_iter()
        .filter(|line| !atx_heading(line))
        .any(|line| line.chars().any(|c| c.is_alphanumeric() || c == '_'))
}

fn without_comments(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find("<!--") {
        out.push_str(&rest[..start]);
        let after = &rest[start + 4..];
        match after.find("-->") {
            Some(end) => rest = &after[end + 3..],
            None => return out,
        }
    }
    out.push_str(rest);
    out
}

/// `^[ \t]*(?:={3,}|-{3,})[ \t]*$`, as SkillEvaluator v1.2.1 writes it
/// (`_has_substantive_guidance`): three marks at least, so `Heading` over
/// `--` is text, not a heading.
fn underline(line: &str) -> bool {
    let core = line.trim_matches([' ', '\t']);
    core.chars().count() >= 3
        && (core.chars().all(|c| c == '=') || core.chars().all(|c| c == '-'))
}

/// `^[ \t]*#{1,6}([ \t].*)?$`
fn atx_heading(line: &str) -> bool {
    let rest = line.trim_start_matches([' ', '\t']);
    let hashes = rest.len() - rest.trim_start_matches('#').len();
    if !(1..=6).contains(&hashes) {
        return false;
    }
    let after = &rest[hashes..];
    after.is_empty() || after.starts_with([' ', '\t'])
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU64, Ordering};

    static NEXT: AtomicU64 = AtomicU64::new(0);

    /// A skill directory in a private directory under the real temporary
    /// directory, with `outside/` next to it.
    struct Skill {
        base: PathBuf,
        root: PathBuf,
    }
    impl Skill {
        fn new() -> Self {
            let base = std::env::temp_dir().canonicalize().unwrap();
            let base = loop {
                let path = base.join(format!(
                    "kinana-eval-guide-{:x}-{:x}",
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
            fs::create_dir_all(root.join(EVAL_GUIDE_DIR)).unwrap();
            fs::create_dir(base.join("outside")).unwrap();
            Self { base, root }
        }
    }
    impl Drop for Skill {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.base);
        }
    }

    /// Swap `path` for a symbolic link to `target`, now: a directory is
    /// moved aside next to it, a file removed.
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

    /// `read` with the hook at `point` swapping `path` for a link to
    /// `target`; how many swaps were made.
    #[cfg(unix)]
    fn with_swap(
        point: &'static str,
        path: &Path,
        target: &Path,
        root: &Path,
    ) -> (EvalGuide, usize) {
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
        let result = read(root);
        crate::swap_hook::clear();
        (result.unwrap(), swaps.get())
    }

    const INSIDE: &str = "## Questions\n- one\n";
    const OUTSIDE: &str = "## Negatives\n- a\n- b\n- c\n";

    /// Between the listing of `EVAL.md` and its opening, the file is
    /// swapped for a link to one outside the skill: it is not read through
    /// the link.
    #[cfg(unix)]
    #[test]
    fn eval_md_swapped_for_a_link_between_check_and_open_is_not_read() {
        let skill = Skill::new();
        let outside = skill.base.join("outside/EVAL.md");
        fs::write(&outside, OUTSIDE).unwrap();
        let path = skill.root.join("evals/EVAL.md");
        fs::write(&path, INSIDE).unwrap();
        let (result, swaps) = with_swap("EVAL.md", &path, &outside, &skill.root);
        assert_eq!(swaps, 1, "the point was not reached");
        assert_eq!(
            result,
            EvalGuide::Invalid {
                reason_code: EvalGuideReason::NotRegular
            }
        );
    }

    /// The same for the `evals` directory: swapped for a link to a directory
    /// outside between its listing and its opening, it is not passed through.
    #[cfg(unix)]
    #[test]
    fn evals_directory_swapped_for_a_link_between_check_and_open_is_not_passed_through() {
        let skill = Skill::new();
        fs::write(skill.base.join("outside/EVAL.md"), OUTSIDE).unwrap();
        fs::write(skill.root.join("evals/EVAL.md"), INSIDE).unwrap();
        let (result, swaps) = with_swap(
            "evals directory",
            &skill.root.join(EVAL_GUIDE_DIR),
            &skill.base.join("outside"),
            &skill.root,
        );
        assert_eq!(swaps, 1, "the point was not reached");
        assert_eq!(
            result,
            EvalGuide::Invalid {
                reason_code: EvalGuideReason::NotRegular
            }
        );
    }

    #[test]
    fn python_whitespace_and_heading_helpers() {
        assert!(py_space('\u{1f}') && py_space('\u{a0}') && !py_space('x'));
        for line in ["#", "# x", "  ###### x", "##\tx", "##"] {
            assert!(atx_heading(line), "{line}");
        }
        for line in ["#######", "#x", "text # x", "    "] {
            assert!(!atx_heading(line), "{line}");
        }
        for line in ["===", " --- ", "-----", "\t===\t"] {
            assert!(underline(line), "{line}");
        }
        // Fewer than three marks is text (SkillEvaluator v1.2.1: `={3,}|-{3,}`).
        for line in ["", "  ", "-", "==", "\t=\t", "=-=", "- x", "***"] {
            assert!(!underline(line), "{line}");
        }
        assert_eq!(without_comments("a<!-- x -->b<!-- y"), "ab");
        assert_eq!(without_comments("<!---->ok<!-->x-->z"), "okz");
    }

    #[test]
    fn every_reason_code_serializes_as_its_code() {
        for reason in [
            EvalGuideReason::TooLarge,
            EvalGuideReason::NotUtf8,
            EvalGuideReason::NotRegular,
        ] {
            assert_eq!(
                serde_json::to_value(reason).unwrap(),
                serde_json::json!(reason.code())
            );
        }
    }
}
