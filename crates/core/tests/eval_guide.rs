//! H19 (0.8, owner's decision of 2026-11-30): `evals/EVAL.md` read without
//! running anything, on synthetic files only. The three states, the counts
//! SkillEvaluator's parser would make, links never followed, and no text of
//! the file in the result.
//!
//! The race between the listing and the opening (a file or the `evals`
//! directory swapped for a link at that moment) is tested in the module
//! itself, where the test-only hook lives (`crates/core/src/eval_guide.rs`).
use kinana_core::eval_guide::{
    self, EVAL_GUIDE_DIR, EVAL_GUIDE_FILE, EvalGuide, EvalGuideReason, EvalGuideSections,
    MAX_EVAL_GUIDE_BYTES,
};
use kinana_core::hash;
use serde_json::json;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT: AtomicU64 = AtomicU64::new(0);

/// A synthetic skill in a private directory under the real (not linked)
/// temporary directory, with `outside/` next to it.
struct Skill {
    base: PathBuf,
    root: PathBuf,
}

impl Skill {
    fn new() -> Self {
        let base = std::env::temp_dir().canonicalize().unwrap();
        let base = loop {
            let path = base.join(format!(
                "kinana-eval-md-{:x}-{:x}",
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
        fs::create_dir(base.join("outside")).unwrap();
        Self { base, root }
    }

    fn evals_dir(&self) -> PathBuf {
        self.root.join(EVAL_GUIDE_DIR)
    }

    fn guide_path(&self) -> PathBuf {
        self.evals_dir().join(EVAL_GUIDE_FILE)
    }

    /// Write `bytes` as `evals/EVAL.md` and read it.
    fn guide(&self, bytes: impl AsRef<[u8]>) -> EvalGuide {
        fs::create_dir_all(self.evals_dir()).unwrap();
        fs::write(self.guide_path(), bytes).unwrap();
        self.read()
    }

    fn read(&self) -> EvalGuide {
        eval_guide::read(&self.root).unwrap()
    }
}

impl Drop for Skill {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.base);
    }
}

fn sections(
    questions: usize,
    behaviors: usize,
    negatives: usize,
    notes: usize,
) -> EvalGuideSections {
    EvalGuideSections {
        questions,
        behaviors,
        negatives,
        notes,
    }
}

fn invalid(reason_code: EvalGuideReason) -> EvalGuide {
    EvalGuide::Invalid { reason_code }
}

const MARKER: &str = "KINANA_EVAL_MARKER_7f3a";

/// Every kind of section and line. The expected counts were also checked
/// against a Python copy of SkillEvaluator's parser on the same bytes.
const FULL: &str = "Intro note KINANA_EVAL_MARKER_7f3a
- note bullet

#  Questions to ask
- How do I review a pull request?
* What about the tests?
Plain question line
### Sub heading inside questions
##Glued heading is no heading
- after the sub heading

## EXPECTED BEHAVIORS
- Names the bug
    - nested bullet
-
*

## Off-skill requests
- Write a poem
## Counterexamples
* Book a flight
## Negative prompts
Plain negative

## Background
Setext title
============
<!-- a comment line -->
#hashtag is skipped
\t
";

#[test]
fn absent_without_the_directory_the_file_or_the_exact_name() {
    let skill = Skill::new();
    // No `evals` directory.
    assert_eq!(skill.read(), EvalGuide::Absent);
    // `evals` without EVAL.md.
    fs::create_dir(skill.evals_dir()).unwrap();
    assert_eq!(skill.read(), EvalGuide::Absent);
    // Only `eval.md` in lower case: absent, judged from the listing, even
    // where the file system would open it as EVAL.md.
    fs::write(skill.evals_dir().join("eval.md"), "## Questions\n- a\n").unwrap();
    assert_eq!(skill.read(), EvalGuide::Absent);
    fs::remove_file(skill.evals_dir().join("eval.md")).unwrap();
    // `EVAL.md` at the skill root, or under `Evals`, is not the file either.
    fs::write(skill.root.join(EVAL_GUIDE_FILE), "## Questions\n- a\n").unwrap();
    assert_eq!(skill.read(), EvalGuide::Absent);
    fs::remove_dir(skill.evals_dir()).unwrap();
    fs::create_dir(skill.root.join("Evals")).unwrap();
    fs::write(skill.root.join("Evals/EVAL.md"), "## Questions\n- a\n").unwrap();
    assert_eq!(skill.read(), EvalGuide::Absent);
    assert_eq!(
        serde_json::to_value(skill.read()).unwrap(),
        json!({"status": "absent"})
    );
}

#[test]
fn present_counts_every_section_as_skillevaluator_does() {
    let skill = Skill::new();
    let guide = skill.guide(FULL);
    assert_eq!(
        guide,
        EvalGuide::Present {
            bytes: FULL.len() as u64,
            lines: 30,
            substantive: true,
            // questions: two bullets, a plain line, and the bullet after
            // `### Sub` (not a heading, not an item); `##Glued` is neither.
            // behaviors: a bullet, a nested bullet, a bare `-` and `*`.
            // negatives: three sections, negatives winning over `prompt`.
            // notes: two before any heading, the setext pair counted as two
            // lines, and the comment line; `#hashtag` and blanks are not.
            sections: sections(4, 4, 3, 5),
        }
    );
    assert_eq!(
        serde_json::to_value(&guide).unwrap(),
        json!({
            "status": "present",
            "bytes": FULL.len(),
            "lines": 30,
            "substantive": true,
            "sections": {"questions": 4, "behaviors": 4, "negatives": 3, "notes": 5}
        })
    );
    let back: EvalGuide = serde_json::from_value(serde_json::to_value(&guide).unwrap()).unwrap();
    assert_eq!(back, guide);
}

#[test]
fn no_text_of_the_file_is_in_the_result() {
    let skill = Skill::new();
    let text = serde_json::to_string(&skill.guide(FULL)).unwrap();
    for secret in [
        MARKER,
        "pull request",
        "Questions to ask",
        "Book a flight",
        "Setext",
    ] {
        assert!(!text.contains(secret), "{secret} in {text}");
    }
}

#[test]
fn headings_comments_and_setext_pairs_only_are_not_substantive() {
    let skill = Skill::new();
    let text = "# Title\n\nSubtitle\n--------\n<!-- only a\ncomment -->\n## Questions\n### More\n";
    assert_eq!(
        skill.guide(text),
        EvalGuide::Present {
            bytes: text.len() as u64,
            lines: 8,
            substantive: false,
            // The parser still counts the setext pair and the comment lines
            // as notes; `substantive` is what tells them apart.
            sections: sections(0, 0, 0, 4),
        }
    );
    // An unclosed comment runs to the end of the file.
    let text = "<!-- unclosed\n# H\ntext";
    assert_eq!(
        skill.guide(text),
        EvalGuide::Present {
            bytes: text.len() as u64,
            lines: 3,
            substantive: false,
            sections: sections(0, 0, 0, 2),
        }
    );
    // Empty file.
    assert_eq!(
        skill.guide(""),
        EvalGuide::Present {
            bytes: 0,
            lines: 0,
            substantive: false,
            sections: sections(0, 0, 0, 0),
        }
    );
    // A setext underline needs three marks, as in SkillEvaluator v1.2.1:
    // over `--` or `==` the line is text.
    for (text, expected) in [
        ("Heading\n--\n", true),
        ("Heading\n==\n", true),
        ("Heading\n---\n", false),
        ("Heading\n  ===  \n", false),
    ] {
        assert!(
            matches!(skill.guide(text), EvalGuide::Present { substantive, .. } if substantive == expected),
            "{text:?}"
        );
    }
    // A single word is enough.
    assert!(matches!(
        skill.guide("# Title\nword"),
        EvalGuide::Present {
            substantive: true,
            ..
        }
    ));
}

#[test]
fn bom_crlf_and_lone_cr() {
    let skill = Skill::new();
    // A UTF-8 BOM is not part of the first line; `bytes` is the file's size.
    assert_eq!(
        skill.guide(b"\xef\xbb\xbf## Behaviors\n- a\n"),
        EvalGuide::Present {
            bytes: 20,
            lines: 2,
            substantive: true,
            sections: sections(0, 1, 0, 0),
        }
    );
    // CRLF: split on "\n", the "\r" trimmed with the line.
    assert_eq!(
        skill.guide("## Questions\r\n- a\r\n- b\r\n"),
        EvalGuide::Present {
            bytes: 24,
            lines: 3,
            substantive: true,
            sections: sections(2, 0, 0, 0),
        }
    );
    // A lone CR ends a line too, as Python's text-mode reading makes it.
    assert_eq!(
        skill.guide("## Questions\r- a\r- b"),
        EvalGuide::Present {
            bytes: 20,
            lines: 3,
            substantive: true,
            sections: sections(2, 0, 0, 0),
        }
    );
}

#[test]
fn the_size_limit_is_256_kib() {
    let skill = Skill::new();
    // Exactly at the limit: read.
    let line = "- a\n";
    let at_limit = line.repeat(MAX_EVAL_GUIDE_BYTES as usize / line.len());
    assert_eq!(at_limit.len() as u64, MAX_EVAL_GUIDE_BYTES);
    assert_eq!(
        skill.guide(&at_limit),
        EvalGuide::Present {
            bytes: MAX_EVAL_GUIDE_BYTES,
            lines: 65_536,
            substantive: true,
            sections: sections(0, 0, 0, 65_536),
        }
    );
    // One byte over: refused for its size, whatever it holds.
    let over = format!("{at_limit}x");
    assert_eq!(skill.guide(over), invalid(EvalGuideReason::TooLarge));
    assert_eq!(
        serde_json::to_value(skill.read()).unwrap(),
        json!({"status": "invalid", "reason_code": "EVAL_MD_TOO_LARGE"})
    );
    // Also when it is not text.
    let mut bytes = vec![0xff_u8; MAX_EVAL_GUIDE_BYTES as usize + 1];
    bytes[0] = b'#';
    assert_eq!(skill.guide(bytes), invalid(EvalGuideReason::TooLarge));
}

#[test]
fn invalid_utf8() {
    let skill = Skill::new();
    for bytes in [
        &b"## Questions\n- \xff\n"[..],
        b"\xef\xbb\xbf\xc3",
        b"\xfe\xff",
    ] {
        assert_eq!(skill.guide(bytes), invalid(EvalGuideReason::NotUtf8));
    }
    assert_eq!(
        serde_json::to_value(skill.read()).unwrap(),
        json!({"status": "invalid", "reason_code": "EVAL_MD_NOT_UTF8"})
    );
}

/// The outside file is unreadable: had it been opened through the link,
/// the read would fail instead of answering.
#[cfg(unix)]
#[test]
fn eval_md_as_a_link_is_not_followed() {
    use std::os::unix::fs::PermissionsExt;
    let skill = Skill::new();
    let outside = skill.base.join("outside/EVAL.md");
    fs::write(&outside, "## Questions\n- outside\n").unwrap();
    fs::set_permissions(&outside, fs::Permissions::from_mode(0o000)).unwrap();
    fs::create_dir(skill.evals_dir()).unwrap();
    std::os::unix::fs::symlink(&outside, skill.guide_path()).unwrap();
    let result = eval_guide::read(&skill.root);
    fs::set_permissions(&outside, fs::Permissions::from_mode(0o600)).unwrap();
    assert_eq!(result.unwrap(), invalid(EvalGuideReason::NotRegular));
    assert_eq!(
        serde_json::to_value(skill.read()).unwrap(),
        json!({"status": "invalid", "reason_code": "EVAL_MD_NOT_REGULAR"})
    );
    // A link to a file inside the skill is not followed either.
    fs::write(skill.root.join("guide.md"), "## Questions\n- a\n").unwrap();
    fs::remove_file(skill.guide_path()).unwrap();
    std::os::unix::fs::symlink(skill.root.join("guide.md"), skill.guide_path()).unwrap();
    assert_eq!(skill.read(), invalid(EvalGuideReason::NotRegular));
}

#[cfg(unix)]
#[test]
fn evals_as_a_link_to_a_directory_outside_is_not_passed_through() {
    let skill = Skill::new();
    fs::write(
        skill.base.join("outside/EVAL.md"),
        "## Questions\n- outside\n",
    )
    .unwrap();
    std::os::unix::fs::symlink(skill.base.join("outside"), skill.evals_dir()).unwrap();
    assert_eq!(skill.read(), invalid(EvalGuideReason::NotRegular));
}

#[test]
fn a_directory_where_a_file_is_expected_and_a_file_where_the_directory_is() {
    let skill = Skill::new();
    fs::create_dir_all(skill.guide_path()).unwrap();
    fs::write(skill.guide_path().join("inner.md"), "## Questions\n- a\n").unwrap();
    assert_eq!(skill.read(), invalid(EvalGuideReason::NotRegular));
    fs::remove_dir_all(skill.evals_dir()).unwrap();
    fs::write(skill.evals_dir(), "not a directory").unwrap();
    assert_eq!(skill.read(), invalid(EvalGuideReason::NotRegular));
}

#[test]
fn reading_writes_nothing() {
    let skill = Skill::new();
    fs::create_dir(skill.evals_dir()).unwrap();
    fs::write(skill.guide_path(), FULL).unwrap();
    let before = hash::hash_directory(&skill.root).unwrap();
    let _ = skill.read();
    let _ = skill.read();
    assert_eq!(hash::hash_directory(&skill.root).unwrap(), before);
}

#[test]
fn a_skill_directory_that_is_a_link_is_an_error() {
    let skill = Skill::new();
    #[cfg(unix)]
    {
        let linked = skill.base.join("linked-skill");
        std::os::unix::fs::symlink(&skill.root, &linked).unwrap();
        assert!(eval_guide::read(&linked).is_err());
    }
    assert!(eval_guide::read(&skill.base.join("missing")).is_err());
}
