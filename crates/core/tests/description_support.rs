//! KIN-27 (owner, 2026-12-04; rule of 2026-12-05): which sentences of a
//! proposed description are new, and whether each is copied word for word
//! as a whole sentence of the skill's own SKILL.md or references/ (the
//! agent's quote), after whitespace normalization only.
//! The real case of RC2 of 0.7 is built synthetically here: the owner's vault
//! is never read.
use kinana_core::description_support::{
    self, QUOTE_FILE_NOT_ALLOWED, QUOTE_MISSING, QUOTE_NOT_FOUND, QUOTE_TOO_SHORT, QUOTE_UNRELATED,
    SentenceSupport,
};
use kinana_core::{ClassificationProposal, SupportClaim};
use std::fs;
use std::path::PathBuf;

mod support;

const ORIGINAL: &str = "Build a startup brand from discovery to launch.";
/// A whole sentence of SKILL.md's body, over two lines there.
const SUPPORTED: &str = "Writes the brand brief as JSON.";
const INVENTED: &str = "Avoid founder personal branding.";
const REAL_LINE: &str = "avoid collecting sensitive personal information";

struct Skill {
    root: PathBuf,
    dir: PathBuf,
}
impl Drop for Skill {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

/// A synthetic `build-startup-brand` (its SKILL.md holds [`SUPPORTED`] as
/// a whole sentence, owner's rule of 2026-12-05): line 122 of
/// `references/discovery-and-positioning.md` is the closest real text to the
/// invented restriction, as in the owner's report.
fn skill() -> Skill {
    let root = support::temp_dir().unwrap();
    let dir = root.join("skills/build-startup-brand");
    fs::create_dir_all(dir.join("references")).unwrap();
    fs::write(
        dir.join("SKILL.md"),
        format!(
            "---\nname: build-startup-brand\ndescription: {ORIGINAL}\n---\n# Build a startup brand\n\
             This skill builds a brand in steps.\nWrites the brand brief\nas JSON. It goes to the launch team.\n\
             Score three directions, then choose one.\n"
        ),
    )
    .unwrap();
    let mut reference = (1..122)
        .map(|n| format!("Discovery note {n}.\n"))
        .collect::<String>();
    reference.push_str(&format!("During interviews, {REAL_LINE}.\n"));
    fs::write(
        dir.join("references/discovery-and-positioning.md"),
        reference,
    )
    .unwrap();
    // Outside the skill, with the invented text in it.
    fs::write(
        root.join("skills/outside.md"),
        format!("{INVENTED} avoid founder personal branding everywhere\n"),
    )
    .unwrap();
    Skill { root, dir }
}

fn claim(sentence: &str, file: &str, quote: &str) -> SupportClaim {
    SupportClaim {
        sentence: sentence.into(),
        file: file.into(),
        quote: quote.into(),
    }
}

fn proposal(description: &str, support: Vec<SupportClaim>) -> ClassificationProposal {
    ClassificationProposal {
        category: "other".into(),
        stack: vec![],
        stage: vec![],
        tags: vec![],
        role: "Build a brand".into(),
        when_to_use: "Starting a company".into(),
        when_not: "Code review".into(),
        improved_description: description.into(),
        overlaps_with: vec![],
        confidence: 0.8,
        category_reason: "Branding work.".into(),
        description_support: support,
    }
}

fn result_for<'a>(results: &'a [SentenceSupport], sentence: &str) -> &'a SentenceSupport {
    results
        .iter()
        .find(|result| result.sentence == sentence)
        .unwrap_or_else(|| panic!("{sentence} in {results:?}"))
}

#[test]
fn sentences_end_at_a_mark_followed_by_a_space_and_only_new_ones_need_a_quote() {
    assert_eq!(
        description_support::sentences("One.  Two!\nThree? أربعة؟ five, v1.2 stays"),
        ["One.", "Two!", "Three?", "أربعة؟", "five, v1.2 stays"]
    );
    assert!(description_support::sentences(" \n ").is_empty());
    // Word for word in the original after whitespace normalization only;
    // case and punctuation count.
    assert_eq!(
        description_support::new_sentences(
            "Build a startup\nbrand from discovery to launch.",
            &format!("{ORIGINAL} build a startup brand from discovery to launch. {SUPPORTED}")
        ),
        [
            "build a startup brand from discovery to launch.".to_string(),
            SUPPORTED.to_string()
        ]
    );
    assert!(description_support::new_sentences(ORIGINAL, ORIGINAL).is_empty());
}

/// The RC2 case: the invented restriction has no quote, or a quote that is
/// not in the skill; the closest real line does not change that.
#[test]
fn the_invented_founder_restriction_is_not_supported() {
    let s = skill();
    let description = format!("{ORIGINAL} {SUPPORTED} {INVENTED}");
    let supported = claim(SUPPORTED, "SKILL.md", SUPPORTED);
    for support in [
        vec![supported.clone()],
        vec![
            supported.clone(),
            claim(
                INVENTED,
                "references/discovery-and-positioning.md",
                "avoid founder personal branding",
            ),
        ],
        vec![
            supported.clone(),
            claim(
                INVENTED,
                "references/discovery-and-positioning.md",
                REAL_LINE,
            ),
        ],
    ] {
        let results =
            description_support::check(&s.dir, ORIGINAL, &proposal(&description, support.clone()));
        assert_eq!(results.len(), 2, "{results:?}");
        let ok = result_for(&results, SUPPORTED);
        assert!(ok.supported, "{ok:?}");
        assert_eq!(ok.quote.as_deref(), Some(SUPPORTED));
        let invented = result_for(&results, INVENTED);
        if support.len() == 1 {
            assert_eq!(invented.reason_code.as_deref(), Some(QUOTE_MISSING));
            assert_eq!(invented.quote, None);
        } else if support[1].quote == REAL_LINE {
            // The closest real line is found word for word, but it is not
            // the sentence (owner's rule of 2026-12-05).
            assert_eq!(invented.reason_code.as_deref(), Some(QUOTE_UNRELATED));
            assert_eq!(invented.quote.as_deref(), Some(REAL_LINE));
        } else {
            assert_eq!(invented.reason_code.as_deref(), Some(QUOTE_NOT_FOUND));
            assert_eq!(
                invented.quote.as_deref(),
                Some("avoid founder personal branding")
            );
        }
        assert!(!invented.supported);
        assert!(!description_support::all_supported(&results));
    }
}

/// The counterpart: every new sentence copied word for word as a whole
/// sentence, from SKILL.md and from references/, across line breaks and
/// other spacing.
#[test]
fn every_new_sentence_quoted_word_for_word_is_supported() {
    let s = skill();
    let line = "During interviews, avoid collecting sensitive personal information.";
    let description = format!("{ORIGINAL} {SUPPORTED} {line}");
    let results = description_support::check(
        &s.dir,
        ORIGINAL,
        &proposal(
            &description,
            vec![
                claim(SUPPORTED, "SKILL.md", "Writes the brand   brief\nas JSON."),
                claim(line, "references/discovery-and-positioning.md", line),
            ],
        ),
    );
    assert_eq!(results.len(), 2);
    assert!(description_support::all_supported(&results), "{results:?}");
    // The owner's positive case keeps its restriction word: a hint for
    // «إظهار الفروق», which does not stop the approval.
    assert_eq!(
        result_for(&results, line).hints,
        [description_support::HINT_RESTRICTION]
    );
    assert!(result_for(&results, SUPPORTED).hints.is_empty());
    assert_eq!(
        result_for(&results, line).file.as_deref(),
        Some("references/discovery-and-positioning.md")
    );
    // Nothing new: nothing to support.
    assert!(description_support::check(&s.dir, ORIGINAL, &proposal(ORIGINAL, vec![])).is_empty());
    // Case counts: the same words in other letters are not word for word.
    let results = description_support::check(
        &s.dir,
        ORIGINAL,
        &proposal(
            &format!("{ORIGINAL} {SUPPORTED}"),
            vec![claim(
                SUPPORTED,
                "SKILL.md",
                "WRITES THE BRAND BRIEF AS JSON.",
            )],
        ),
    );
    assert_eq!(results[0].reason_code.as_deref(), Some(QUOTE_NOT_FOUND));
    // A second item for the same sentence may hold the right quote.
    let results = description_support::check(
        &s.dir,
        ORIGINAL,
        &proposal(
            &format!("{ORIGINAL} {SUPPORTED}"),
            vec![
                claim(SUPPORTED, "SKILL.md", "returns the brief as JSON"),
                claim(SUPPORTED, "SKILL.md", SUPPORTED),
            ],
        ),
    );
    assert!(results[0].supported, "{results:?}");
}

/// Malicious answers: a path outside the skill, a link, the quote copied from
/// the proposed description, an empty or one-word quote, a file over the
/// limit. None counts, and nothing outside the skill is read.
#[test]
fn quotes_from_outside_the_skill_links_the_proposal_itself_or_too_short_do_not_count() {
    let s = skill();
    let description = format!("{ORIGINAL} {INVENTED}");
    let quote = "avoid founder personal branding everywhere";
    let check = |file: &str, quote: &str| -> SentenceSupport {
        let results = description_support::check(
            &s.dir,
            ORIGINAL,
            &proposal(&description, vec![claim(INVENTED, file, quote)]),
        );
        assert_eq!(results.len(), 1);
        results[0].clone()
    };
    // Outside the skill: the text is there, but the file is never read.
    for file in [
        "../outside.md",
        "references/../../outside.md",
        "references/./discovery-and-positioning.md",
        "references//discovery-and-positioning.md",
        "/etc/hosts",
        &s.root.join("skills/outside.md").display().to_string(),
        "scripts/run.md",
        "references/",
        "references",
        "references\\discovery-and-positioning.md",
        "skill.md",
        "./SKILL.md",
    ] {
        let result = check(file, quote);
        assert_eq!(
            result.reason_code.as_deref(),
            Some(QUOTE_FILE_NOT_ALLOWED),
            "{file}: {result:?}"
        );
        assert!(!result.supported);
        assert_eq!(result.file, None, "{file}");
    }
    // A link to the outside file, and a linked directory, are not followed.
    std::os::unix::fs::symlink(
        s.root.join("skills/outside.md"),
        s.dir.join("references/linked.md"),
    )
    .unwrap();
    fs::create_dir(s.root.join("elsewhere")).unwrap();
    fs::write(s.root.join("elsewhere/notes.md"), format!("{quote}\n")).unwrap();
    std::os::unix::fs::symlink(s.root.join("elsewhere"), s.dir.join("references/away")).unwrap();
    for file in ["references/linked.md", "references/away/notes.md"] {
        let result = check(file, quote);
        assert_eq!(
            result.reason_code.as_deref(),
            Some(QUOTE_FILE_NOT_ALLOWED),
            "{file}"
        );
        // The file name is shown: it has the allowed shape.
        assert_eq!(result.file.as_deref(), Some(file));
    }
    // A link in place of SKILL.md is not followed either.
    let linked = support::temp_dir().unwrap();
    fs::create_dir(linked.join("skill")).unwrap();
    std::os::unix::fs::symlink(
        s.root.join("skills/outside.md"),
        linked.join("skill/SKILL.md"),
    )
    .unwrap();
    let results = description_support::check(
        &linked.join("skill"),
        ORIGINAL,
        &proposal(&description, vec![claim(INVENTED, "SKILL.md", quote)]),
    );
    assert_eq!(
        results[0].reason_code.as_deref(),
        Some(QUOTE_FILE_NOT_ALLOWED)
    );
    fs::remove_dir_all(&linked).unwrap();
    // The quote copied from the proposed description is not in the skill.
    assert_eq!(
        check("SKILL.md", INVENTED).reason_code.as_deref(),
        Some(QUOTE_NOT_FOUND)
    );
    // Empty, blank, one word or too few characters.
    for short in ["", "  \n ", "JSON", "brand brief", "as JSON for"] {
        let result = check("SKILL.md", short);
        assert_eq!(
            result.reason_code.as_deref(),
            Some(QUOTE_TOO_SHORT),
            "{short:?}"
        );
    }
    assert_eq!(check("SKILL.md", "").quote, None);
    // A file over the limit is not read, even with the quote in it.
    let large = s.dir.join("references/large.md");
    let mut text = format!("{quote}\n");
    text.push_str(&"x".repeat(description_support::QUOTE_FILE_LIMIT as usize));
    fs::write(&large, text).unwrap();
    assert_eq!(
        check("references/large.md", quote).reason_code.as_deref(),
        Some(QUOTE_FILE_NOT_ALLOWED)
    );
    // Not UTF-8 text.
    fs::write(s.dir.join("references/binary.md"), [0xff, 0xfe, b'a']).unwrap();
    assert_eq!(
        check("references/binary.md", quote).reason_code.as_deref(),
        Some(QUOTE_FILE_NOT_ALLOWED)
    );
}
