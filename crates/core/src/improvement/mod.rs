//! 0.9 «اقترح تحسينًا» (SPEC «0.9 — اقترح تحسينًا», approved by the owner
//! on 2026-12-06, and `docs/0.9-spec-proposal.md`).
//!
//! This module holds what every part of the feature shares: the stored
//! format of an approved improvement in `meta/<id>.toml` (`[improvement]`),
//! the owner's limits, the commit subjects, and the one rule that turns
//! literal replacements into text ([`apply_edits`], [`apply_rounds`]).
//! The text an edit is applied to is always the body of SKILL.md after its
//! frontmatter ([`split`]); the frontmatter is never edited here.

pub mod apply;
pub mod approve;
pub mod check;
pub mod diff;
pub mod follow;
pub mod health;
pub mod pending;
pub mod propose;
pub mod protected;
pub mod revert;

use serde::{Deserialize, Serialize};

/// At most this many replacements in one proposal (owner, 2026-12-06).
pub const MAX_EDITS: usize = 5;
/// `new` of one replacement holds at most this many characters (owner).
pub const MAX_NEW_CHARS: usize = 2_000;
/// Lines added plus lines removed by one proposal, at most (owner).
pub const MAX_CHANGED_LINES: usize = 80;
/// The «ساءت» notice needs at least this many reports after approval (owner).
pub const WORSE_MIN_REPORTS: usize = 3;

/// Subject of the commit that approves an improvement: this, then the id.
pub const APPLY_SUBJECT_PREFIX: &str = "Apply improvement for ";
/// Subject of the commit that reverts one: this, then the id.
pub const REVERT_SUBJECT_PREFIX: &str = "Revert improvement for ";

/// One literal replacement in SKILL.md's body. `old` must occur in the text
/// it is applied to exactly once.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Edit {
    pub old: String,
    pub new: String,
}

/// One approval, as stored in `[[improvement.rounds]]`. Rounds apply in
/// order, each to the result of the one before.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Round {
    pub approved_at: String,
    /// `content_hash` of `skills/<id>/` when it was approved.
    pub source_hash: String,
    /// blake3 of the built SKILL.md before this round, `blake3:<hex>`.
    pub before: String,
    /// blake3 of the built SKILL.md after this round, `blake3:<hex>`.
    pub after: String,
    /// The verified evidence, as `report:<id>` or `rule:<RULE-ID>`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub evidence: Vec<String>,
    #[serde(default)]
    pub edits: Vec<Edit>,
}

/// `[improvement]` in `meta/<id>.toml`. Absent when no improvement was ever
/// approved, or after the last one was reverted.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct Improvement {
    #[serde(default)]
    pub rounds: Vec<Round>,
}

/// Why a replacement could not be applied.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum EditFailure {
    /// `old` is empty.
    Empty,
    /// `old` is not in the text.
    NotFound,
    /// `old` occurs more than once.
    NotUnique,
    /// `old` and `new` are the same.
    Unchanged,
    /// Two replacements touch the same bytes.
    Overlaps,
    /// 0.10 item 5 (owner, 2026-12-08): applied again to SKILL.md as it is
    /// now, the replacement no longer passes the allow list of
    /// [`protected`]. Never made by [`apply_edits`]; the name is the
    /// implementer's recommendation, awaiting the owner.
    ProtectedLine,
}

/// The replacement at `index` (0-based) failed for `reason`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct EditError {
    pub index: usize,
    pub reason: EditFailure,
}

/// Whether `text`, new text for SKILL.md's body, holds a hidden character
/// (proposal §3.1, as in KIN-27): a control character other than a line
/// feed, a tab, or the carriage return of a CRLF line ending; or a hidden
/// or reordering character. A carriage return alone, not followed by a
/// line feed, is hidden (L3, cross review of 0.9): on a terminal it moves
/// back to the start of the line, so what follows covers what precedes.
/// `text` is judged alone: a `\r` at its end is refused even when the
/// body after the replacement starts with a line feed.
pub(crate) fn hidden_in_body(text: &str) -> bool {
    let mut characters = text.chars().peekable();
    while let Some(character) = characters.next() {
        let hidden = match character {
            '\r' => characters.peek() != Some(&'\n'),
            '\n' | '\t' => false,
            other => other.is_control(),
        };
        if hidden {
            return true;
        }
    }
    crate::description_support::has_direction_control(text)
}

/// The first replacement (0-based) that leaves a carriage return alone at
/// its start: the body keeps a `\r` just before the replaced text, and what
/// follows it in the result is not a line feed (N1, security re-review of
/// 0.9). [`hidden_in_body`] judges `new` alone, so `old = "\nRun"` after a
/// CRLF line ending would otherwise turn `\r\n` into a `\r` alone. `None`
/// when no replacement does. Called after [`apply_edits`] succeeded, so each
/// `old` occurs once in `body` and none overlap.
pub(crate) fn lone_carriage_return_at_seam(body: &str, edits: &[Edit]) -> Option<usize> {
    let spans: Vec<(usize, usize)> = edits
        .iter()
        .map(|edit| {
            let start = body.find(edit.old.as_str()).unwrap_or(0);
            (start, start + edit.old.len())
        })
        .collect();
    // The first character of the result from `body` offset `at` on.
    let next_from = |mut at: usize| loop {
        match spans.iter().position(|&(start, _)| start == at) {
            Some(index) => match edits[index].new.chars().next() {
                Some(character) => return Some(character),
                None => at = spans[index].1,
            },
            None => return body[at..].chars().next(),
        }
    };
    spans.iter().enumerate().find_map(|(index, &(start, _))| {
        let kept_before = !spans.iter().any(|&(_, end)| end == start);
        (kept_before && body[..start].ends_with('\r') && next_from(start) != Some('\n'))
            .then_some(index)
    })
}

/// The frontmatter with both `---` lines, and the body after it. `None`
/// when SKILL.md has no closed frontmatter. The two parts concatenate to the
/// text (a leading BOM stays with the frontmatter).
pub fn split(text: &str) -> Option<(&str, &str)> {
    let body = crate::frontmatter::body(text)?;
    Some((&text[..text.len() - body.len()], body))
}

/// Applies `edits` to `body`. Every `old` is found in `body` itself (not in
/// the result of an earlier replacement), exactly once, and no two
/// replacements overlap; otherwise nothing is applied and the first failing
/// replacement is named.
pub fn apply_edits(body: &str, edits: &[Edit]) -> Result<String, EditError> {
    let mut spans: Vec<(usize, usize, usize)> = Vec::with_capacity(edits.len());
    for (index, edit) in edits.iter().enumerate() {
        let fail = |reason| EditError { index, reason };
        if edit.old.is_empty() {
            return Err(fail(EditFailure::Empty));
        }
        if edit.old == edit.new {
            return Err(fail(EditFailure::Unchanged));
        }
        let mut found = body.match_indices(edit.old.as_str());
        let Some((start, _)) = found.next() else {
            return Err(fail(EditFailure::NotFound));
        };
        // A second match, overlapping ones included: searched from the next
        // character, not the next byte, so text that is not ASCII is not
        // cut inside a character (X1, cross review of 0.9). A match starts
        // on a character boundary, so no overlapping one is skipped.
        let next = start + edit.old.chars().next().map_or(1, char::len_utf8);
        if body[next..].contains(edit.old.as_str()) {
            return Err(fail(EditFailure::NotUnique));
        }
        let end = start + edit.old.len();
        if spans.iter().any(|&(s, e, _)| start < e && s < end) {
            return Err(fail(EditFailure::Overlaps));
        }
        spans.push((start, end, index));
    }
    spans.sort_unstable();
    let mut out = String::with_capacity(body.len());
    let mut at = 0;
    for (start, end, index) in spans {
        out.push_str(&body[at..start]);
        out.push_str(&edits[index].new);
        at = end;
    }
    out.push_str(&body[at..]);
    Ok(out)
}

/// `rounds` applied in order. If any replacement of any round fails,
/// nothing is applied (SPEC: IMPROVEMENT_NO_LONGER_APPLIES) and the round
/// (0-based) and its error are returned.
pub fn apply_rounds(body: &str, rounds: &[Round]) -> Result<String, (usize, EditError)> {
    let mut text = body.to_owned();
    for (number, round) in rounds.iter().enumerate() {
        text = apply_edits(&text, &round.edits).map_err(|error| (number, error))?;
    }
    Ok(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn edit(old: &str, new: &str) -> Edit {
        Edit {
            old: old.into(),
            new: new.into(),
        }
    }

    fn round(edits: Vec<Edit>) -> Round {
        Round {
            approved_at: String::new(),
            source_hash: String::new(),
            before: String::new(),
            after: String::new(),
            evidence: Vec::new(),
            edits,
        }
    }

    #[test]
    fn i1_old_must_occur_exactly_once() {
        let body = "Run the tests.\nRun the linter.\n";
        assert_eq!(
            apply_edits(body, &[edit("Run the tests.", "Run all tests.")]).unwrap(),
            "Run all tests.\nRun the linter.\n"
        );
        let error = |reason| EditError { index: 0, reason };
        assert_eq!(
            apply_edits(body, &[edit("Run the", "x")]),
            Err(error(EditFailure::NotUnique))
        );
        assert_eq!(
            apply_edits(body, &[edit("Deploy", "x")]),
            Err(error(EditFailure::NotFound))
        );
        assert_eq!(
            apply_edits(body, &[edit("", "x")]),
            Err(error(EditFailure::Empty))
        );
        assert_eq!(
            apply_edits(body, &[edit("Run the tests.", "Run the tests.")]),
            Err(error(EditFailure::Unchanged))
        );
        // Overlapping matches of `old` itself count twice.
        assert_eq!(
            apply_edits("aaa", &[edit("aa", "b")]),
            Err(error(EditFailure::NotUnique))
        );
    }

    #[test]
    fn edits_are_found_in_the_original_and_must_not_overlap() {
        let body = "one two three";
        // The second `old` is searched in the body, not in "ONE two three".
        assert_eq!(
            apply_edits(body, &[edit("one", "ONE"), edit("three", "3")]).unwrap(),
            "ONE two 3"
        );
        assert_eq!(
            apply_edits(body, &[edit("one two", "x"), edit("two three", "y")]),
            Err(EditError {
                index: 1,
                reason: EditFailure::Overlaps
            })
        );
        // A replacement that would only match after an earlier one is not found.
        assert_eq!(
            apply_edits(body, &[edit("one", "four"), edit("four", "x")]),
            Err(EditError {
                index: 1,
                reason: EditFailure::NotFound
            })
        );
    }

    #[test]
    fn i5_rounds_apply_in_order_or_none() {
        let first = round(vec![edit("draft", "first draft")]);
        let second = round(vec![edit("first draft", "final draft")]);
        assert_eq!(
            apply_rounds("Write a draft.", &[first.clone(), second.clone()]).unwrap(),
            "Write a final draft."
        );
        // The second round no longer applies: nothing is applied.
        let gone = round(vec![edit("missing", "x")]);
        assert_eq!(
            apply_rounds("Write a draft.", &[first, gone]),
            Err((
                1,
                EditError {
                    index: 0,
                    reason: EditFailure::NotFound
                }
            ))
        );
    }

    #[test]
    fn split_keeps_the_frontmatter_whole() {
        let text = "---\nname: x\ndescription: y\n---\nBody.\n";
        let (front, body) = split(text).unwrap();
        assert_eq!(front, "---\nname: x\ndescription: y\n---\n");
        assert_eq!(body, "Body.\n");
        assert_eq!(split("No frontmatter."), None);
    }

    #[test]
    fn the_stored_format_round_trips() {
        let improvement = Improvement {
            rounds: vec![Round {
                approved_at: "2026-12-06T10:00:00Z".into(),
                source_hash: "blake3:aa".into(),
                before: "blake3:bb".into(),
                after: "blake3:cc".into(),
                evidence: vec!["rule:CL-2".into()],
                edits: vec![edit("a", "b")],
            }],
        };
        let text = toml::to_string(&improvement).unwrap();
        assert_eq!(toml::from_str::<Improvement>(&text).unwrap(), improvement);
    }

    #[test]
    fn n1_a_carriage_return_left_alone_at_a_seam_is_named() {
        let body = "a\r\nb c";
        let seam = |edits: &[Edit]| {
            assert!(apply_edits(body, edits).is_ok(), "{edits:?}");
            lone_carriage_return_at_seam(body, edits)
        };
        // The line feed after "a\r" is replaced or removed.
        assert_eq!(seam(&[edit("\nb", "B")]), Some(0));
        assert_eq!(seam(&[edit("\nb", "")]), Some(0));
        assert_eq!(seam(&[edit("\nb c", "")]), Some(0));
        // Through an empty replacement to the next one, which starts with "x".
        assert_eq!(seam(&[edit("b", "x"), edit("\n", "")]), Some(1));
        assert_eq!(seam(&[edit("\n", ""), edit("b", "B")]), Some(0));
        // A line feed follows: kept, new, or the body's own after an empty one.
        assert_eq!(seam(&[edit("\nb", "\nB")]), None);
        assert_eq!(seam(&[edit("\n", "\n\n")]), None);
        assert_eq!(seam(&[edit("b", "B"), edit("c", "C")]), None);
        assert_eq!(seam(&[edit("a\r\n", "")]), None);
        // The `\r` itself is replaced by an adjacent replacement.
        assert_eq!(seam(&[edit("a\r", "A"), edit("\nb", "B")]), None);
        // A carriage return already alone in the body is not the edit's.
        let alone = "a\rb\nc";
        assert_eq!(lone_carriage_return_at_seam(alone, &[edit("c", "C")]), None);
    }
}
