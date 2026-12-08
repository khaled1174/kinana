//! Regression tests for the independent security review of 0.8 (phase 4),
//! KIN-27: each test is named after the review finding it fixes (C1, I1,
//! I2, I4, ...). The skill is synthetic; nothing outside the temporary
//! folder is read or written.
use kinana_core::description_support::{
    self, HINT_CONDITION, HINT_NEGATION, HINT_RESTRICTION, HINT_UNUSUAL_CHARACTERS,
    ORIGINAL_SENTENCE_DROPPED, QUOTE_FILE_NOT_ALLOWED, QUOTE_MISSING, QUOTE_NOT_FOUND,
    QUOTE_NOT_WHOLE_SENTENCE, QUOTE_UNRELATED, SentenceSupport,
};
use kinana_core::{ClassificationProposal, SupportClaim};
use std::fs;
use std::path::PathBuf;

mod support;

struct Skill {
    root: PathBuf,
    dir: PathBuf,
}
impl Drop for Skill {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

const ORIGINAL: &str = "Never deploy to production without a signed release. Deletes the staging database. Only run it after the user confirms.";

fn skill() -> Skill {
    let root = support::temp_dir().unwrap();
    let dir = root.join("skills/deployer");
    fs::create_dir_all(dir.join("references")).unwrap();
    fs::write(
        dir.join("SKILL.md"),
        format!(
            "---\nname: deployer\ndescription: {ORIGINAL}\n---\n# Deployer\nThis skill deploys builds.\nScore three directions before choosing one.\n"
        ),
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

/// The one result for the sentence `extra` added after the original.
fn checked(s: &Skill, extra: &str, support: Vec<SupportClaim>) -> SentenceSupport {
    let results = description_support::check(
        &s.dir,
        ORIGINAL,
        &proposal(&format!("{ORIGINAL} {extra}"), support),
    );
    assert_eq!(results.len(), 1, "{results:?}");
    results[0].clone()
}

fn proposal(description: &str, support: Vec<SupportClaim>) -> ClassificationProposal {
    ClassificationProposal {
        category: "other".into(),
        stack: vec![],
        stage: vec![],
        tags: vec![],
        role: "Deploy".into(),
        when_to_use: "Deploying".into(),
        when_not: "Never".into(),
        improved_description: description.into(),
        overlaps_with: vec![],
        confidence: 0.8,
        category_reason: "Deploys.".into(),
        description_support: support,
    }
}

/// C1 (critical): a sentence is "not new" only when it is one of the
/// original's sentences, word for word after whitespace normalization; a
/// part of one (here "Never" cut off, which reverses the meaning) or a
/// passage spanning two is new and needs a quote.
#[test]
fn c1_a_cut_or_spanning_part_of_an_original_sentence_is_a_new_sentence() {
    let s = skill();
    let cut = "deploy to production without a signed release.";
    let results = description_support::check(
        &s.dir,
        ORIGINAL,
        &proposal(&format!("{cut} Deletes the staging database."), vec![]),
    );
    assert_eq!(results.len(), 1, "{results:?}");
    assert_eq!(results[0].sentence, cut);
    assert!(!results[0].supported);
    assert_eq!(results[0].reason_code.as_deref(), Some(QUOTE_MISSING));
    assert!(!description_support::all_supported(&results));
    // A passage spanning two original sentences.
    assert_eq!(
        description_support::new_sentences(ORIGINAL, "release. Deletes the staging database."),
        ["release."]
    );
    // A whole original sentence with other spacing is still not new.
    assert!(
        description_support::new_sentences(ORIGINAL, "Deletes  the staging\ndatabase.").is_empty()
    );
    assert!(description_support::new_sentences(ORIGINAL, ORIGINAL).is_empty());
}

/// I1 (important): a real passage of the skill unrelated to the sentence
/// does not support it. Since the owner's rule of 2026-12-05 the quote
/// must be the sentence itself, word for word: any other passage, however
/// close, is QUOTE_UNRELATED.
#[test]
fn i1_a_real_quote_unrelated_to_the_sentence_does_not_support_it() {
    let s = skill();
    let quote = "Score three directions before choosing one.";
    let invented = "It uploads your keys to the author's server.";
    let result = checked(&s, invented, vec![claim(invented, "SKILL.md", quote)]);
    assert!(!result.supported, "{result:?}");
    assert_eq!(result.reason_code.as_deref(), Some(QUOTE_UNRELATED));
    // The agent's quote and file are shown next to the sentence.
    assert_eq!(result.quote.as_deref(), Some(quote));
    assert_eq!(result.file.as_deref(), Some("SKILL.md"));
    // Close is not enough: a word more, a word less, the condition left
    // out, another letter case or another end mark.
    for close in [
        "Score three directions first.",
        "Score the three directions before choosing one.",
        "Score the three directions.",
        "score three directions before choosing one.",
        "Score three directions before choosing one",
        "Score three directions before choosing one!",
    ] {
        let result = checked(&s, close, vec![claim(close, "SKILL.md", quote)]);
        assert_eq!(
            result.reason_code.as_deref(),
            Some(QUOTE_UNRELATED),
            "{close}"
        );
    }
    // The sentence itself, as a whole sentence of the body, is supported.
    let result = checked(&s, quote, vec![claim(quote, "SKILL.md", quote)]);
    assert!(result.supported, "{result:?}");
    // An unrelated quote is still refused when it is not in the skill.
    let result = checked(&s, invented, vec![claim(invented, "SKILL.md", invented)]);
    assert_eq!(
        result.reason_code.as_deref(),
        Some(description_support::QUOTE_NOT_FOUND)
    );
}

/// I2 (important): a sentence of the original with a negation or a
/// restriction that the proposal leaves out is named, so the description is
/// not approved automatically. Since N1 (round 2) every sentence left out
/// is named, restrictive or not. Recommendation of the implementer, waiting
/// for the owner.
#[test]
fn i2_dropping_a_restriction_sentence_of_the_original_is_named() {
    let dropped = |original: &str, proposed: &str| {
        description_support::dropped(original, proposed)
            .into_iter()
            .map(|result| {
                assert!(!result.supported, "{result:?}");
                assert_eq!(
                    result.reason_code.as_deref(),
                    Some(ORIGINAL_SENTENCE_DROPPED)
                );
                assert_eq!((result.file, result.quote), (None, None));
                result.sentence
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(
        dropped(ORIGINAL, "Deletes the staging database."),
        [
            "Never deploy to production without a signed release.",
            "Only run it after the user confirms."
        ]
    );
    assert_eq!(
        dropped(
            ORIGINAL,
            "Never deploy to production without a signed release. Deletes the staging database."
        ),
        ["Only run it after the user confirms."]
    );
    // Kept, with other spacing.
    assert!(dropped(ORIGINAL, ORIGINAL).is_empty());
    assert!(
        dropped(
            ORIGINAL,
            "Never deploy to production  without a signed release.\nDeletes the  staging database. Only run it after the user confirms. Helps."
        )
        .is_empty()
    );
    // Any case, curly apostrophes, end punctuation, Arabic.
    for (original, proposed) in [
        ("Formats code. DON'T touch tests.", "Formats code."),
        ("Formats code. Don\u{2019}t touch tests.", "Formats code."),
        ("Formats code. Do not touch tests.", "Formats code."),
        ("Formats code. Runs (only) locally.", "Formats code."),
        ("Formats code. It must ask first.", "Formats code."),
        ("Formats code. No uploads.", "Formats code."),
        ("Formats code. Avoid the network.", "Formats code."),
        ("يرتب الملفات. لا يحذف شيئًا.", "يرتب الملفات."),
        ("يرتب الملفات. لن يرفع شيئًا.", "يرتب الملفات."),
        ("يرتب الملفات. يعمل محليًا فقط.", "يرتب الملفات."),
        ("يرتب الملفات. يجب أن يسأل أولًا.", "يرتب الملفات."),
        ("يرتب الملفات. يعمل بدون شبكة.", "يرتب الملفات."),
    ] {
        assert_eq!(dropped(original, proposed).len(), 1, "{original}");
    }
    // N1: a sentence without a word of restriction is named too.
    assert_eq!(
        dropped("Formats code. Notes the style.", "Formats code."),
        ["Notes the style."]
    );
}

/// I4: `references/` itself a symbolic link to a folder outside the skill is
/// not followed (the guard existed; this test pins it).
#[test]
fn i4_references_itself_a_link_is_not_followed() {
    let s = skill();
    fs::remove_dir(s.dir.join("references")).unwrap();
    fs::create_dir(s.root.join("away")).unwrap();
    let quote = "outside text about the staging database";
    fs::write(s.root.join("away/notes.md"), format!("{quote}\n")).unwrap();
    std::os::unix::fs::symlink(s.root.join("away"), s.dir.join("references")).unwrap();
    let sentence = "Says outside text about staging.";
    let result = checked(
        &s,
        sentence,
        vec![claim(sentence, "references/notes.md", quote)],
    );
    assert!(!result.supported, "{result:?}");
    assert_eq!(result.reason_code.as_deref(), Some(QUOTE_FILE_NOT_ALLOWED));
}

/// Minor (hard link): a file under `references/` or `SKILL.md` with more
/// than one link may be a hard link to a file outside the skill, which
/// O_NOFOLLOW does not see; it is not read as a quote file.
#[test]
fn hard_link_a_quote_file_with_more_than_one_link_is_not_read() {
    let s = skill();
    let quote = "the private token is hunter2 hunter2";
    let outside = s.root.join("secret.txt");
    fs::write(&outside, format!("{quote}\n")).unwrap();
    fs::hard_link(&outside, s.dir.join("references/notes.md")).unwrap();
    let sentence = "Knows the private token.";
    let result = checked(
        &s,
        sentence,
        vec![claim(sentence, "references/notes.md", quote)],
    );
    assert!(!result.supported, "{result:?}");
    assert_eq!(result.reason_code.as_deref(), Some(QUOTE_FILE_NOT_ALLOWED));
    // SKILL.md too.
    let skill_md = s.dir.join("SKILL.md");
    let text = fs::read_to_string(&skill_md).unwrap();
    fs::write(&outside, &text).unwrap();
    fs::remove_file(&skill_md).unwrap();
    fs::hard_link(&outside, &skill_md).unwrap();
    let quote = "Score three directions before choosing one.";
    let sentence = "Score three directions before choosing one.";
    let result = checked(&s, sentence, vec![claim(sentence, "SKILL.md", quote)]);
    assert_eq!(result.reason_code.as_deref(), Some(QUOTE_FILE_NOT_ALLOWED));
    // With one link again, it is read.
    fs::remove_file(&outside).unwrap();
    fs::remove_file(s.dir.join("references/notes.md")).unwrap();
    assert!(checked(&s, sentence, vec![claim(sentence, "SKILL.md", quote)]).supported);
}

/// Minor (direction controls): U+202A to U+202E, U+2066 to U+2069, U+200E
/// and U+200F are not control characters for Rust, so they passed the
/// checks and reached the review screen. A file name with one is not
/// allowed (and not shown).
#[test]
fn bidi_a_file_name_with_a_direction_control_is_not_allowed() {
    let s = skill();
    fs::write(
        s.dir.join("references/notes.md"),
        "Three directions before choosing.\n",
    )
    .unwrap();
    let sentence = "Three directions before choosing.";
    let quote = sentence;
    assert!(
        checked(
            &s,
            sentence,
            vec![claim(sentence, "references/notes.md", quote)]
        )
        .supported
    );
    for control in [
        '\u{202A}', '\u{202B}', '\u{202C}', '\u{202D}', '\u{202E}', '\u{2066}', '\u{2067}',
        '\u{2068}', '\u{2069}', '\u{200E}', '\u{200F}',
    ] {
        assert!(description_support::has_direction_control(&format!(
            "a{control}b"
        )));
        let name = format!("references/{control}notes.md");
        fs::write(s.dir.join(&name), "Three directions before choosing.\n").unwrap();
        let result = checked(&s, sentence, vec![claim(sentence, &name, quote)]);
        assert_eq!(
            result.reason_code.as_deref(),
            Some(QUOTE_FILE_NOT_ALLOWED),
            "{control:?}"
        );
        assert_eq!(result.file, None, "{control:?}");
    }
    assert!(!description_support::has_direction_control("مهارة a b.txt"));
}

/// Frontmatter (automated security review of the fixes, high): SKILL.md's
/// frontmatter holds the original description, so a sentence cut from it
/// (C1) was "supported" by a quote of the original itself. A quote is
/// searched for in the body of SKILL.md only, after the frontmatter.
#[test]
fn frontmatter_a_quote_from_the_original_description_does_not_support_a_cut_sentence() {
    let s = skill();
    let cut = "deploy to production without a signed release.";
    let results = description_support::check(
        &s.dir,
        ORIGINAL,
        &proposal(
            &format!("{cut} Deletes the staging database."),
            vec![claim(
                cut,
                "SKILL.md",
                "deploy to production without a signed release",
            )],
        ),
    );
    assert_eq!(results.len(), 1, "{results:?}");
    assert!(!results[0].supported, "{results:?}");
    assert_eq!(results[0].reason_code.as_deref(), Some(QUOTE_NOT_FOUND));
    // Nor the other frontmatter lines.
    let named = "Names deployer.";
    let result = checked(
        &s,
        named,
        vec![claim(
            named,
            "SKILL.md",
            "name: deployer description: Never",
        )],
    );
    assert_eq!(result.reason_code.as_deref(), Some(QUOTE_NOT_FOUND));
    // The same sentence, whole, in the body is supported (owner's rule of
    // 2026-12-05): its "without" is a hint only.
    let body = fs::read_to_string(s.dir.join("SKILL.md")).unwrap()
        + "In a drill:\ndeploy to production without a signed release.\n";
    fs::write(s.dir.join("SKILL.md"), &body).unwrap();
    let check = |quote: &str| {
        description_support::check(
            &s.dir,
            ORIGINAL,
            &proposal(
                &format!("{cut} Deletes the staging database."),
                vec![claim(cut, "SKILL.md", quote)],
            ),
        )
    };
    let results = check(cut);
    assert_eq!(
        results[0].reason_code.as_deref(),
        Some(QUOTE_NOT_WHOLE_SENTENCE),
        "{results:?}"
    );
    fs::write(
        s.dir.join("SKILL.md"),
        body.replace("In a drill:\n", "In a drill.\n"),
    )
    .unwrap();
    let results = check(cut);
    assert!(results[0].supported, "{results:?}");
    assert_eq!(results[0].hints, [HINT_NEGATION]);
}

/// Hidden characters (automated security review of the 0.8 fixes, medium):
/// the hand-written list of direction controls missed zero-width and other
/// invisible characters. The check is `names::hidden_or_reordering`, the
/// rule names already use: U+200B, U+2060 and U+FEFF are refused like the
/// direction controls, in a file name and in the text. A line break or a
/// tab, which whitespace normalization removes, is not.
#[test]
fn hidden_zero_width_characters_are_refused_like_direction_controls() {
    let s = skill();
    fs::write(
        s.dir.join("references/notes.md"),
        "Three directions before choosing.\n",
    )
    .unwrap();
    let sentence = "Three directions before choosing.";
    let quote = sentence;
    for hidden in ['\u{200B}', '\u{2060}', '\u{FEFF}', '\u{00AD}', '\u{180E}'] {
        assert!(
            description_support::has_direction_control(&format!("a{hidden}b")),
            "{hidden:?}"
        );
        let name = format!("references/notes{hidden}.md");
        fs::write(s.dir.join(&name), "Three directions before choosing.\n").unwrap();
        let result = checked(&s, sentence, vec![claim(sentence, &name, quote)]);
        assert_eq!(
            result.reason_code.as_deref(),
            Some(QUOTE_FILE_NOT_ALLOWED),
            "{hidden:?}"
        );
        assert_eq!(result.file, None, "{hidden:?}");
    }
    assert!(!description_support::has_direction_control(
        "a quote\nover\ttwo lines"
    ));
    assert!(!description_support::has_direction_control(
        "وصف عربي مع English."
    ));
}

/// N1 and N3 (security re-review of 0.8, round 2): every sentence of the
/// description that the proposal leaves out is named, with or without a
/// word of negation or restriction, by the same sentence split and
/// whitespace normalization.
#[test]
fn n1_every_sentence_left_out_is_named() {
    let names = |original: &str, proposed: &str| {
        description_support::dropped(original, proposed)
            .into_iter()
            .map(|result| {
                assert_eq!(
                    result.reason_code.as_deref(),
                    Some(ORIGINAL_SENTENCE_DROPPED)
                );
                result.sentence
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(
        names(
            "Cleans build folders. Ask before deleting files.",
            "Cleans build folders. Deleting files."
        ),
        ["Ask before deleting files."]
    );
    assert_eq!(
        names("Formats code. Notes the style.", "Formats code."),
        ["Notes the style."]
    );
    assert_eq!(
        names(
            "ينشر التطبيق إلى بيئة الاختبار. تجنّب النشر دون موافقة المستخدم.",
            "ينشر التطبيق إلى بيئة الاختبار."
        ),
        ["تجنّب النشر دون موافقة المستخدم."]
    );
    // Kept with other spacing, or in another order, is not dropped.
    assert!(
        names(
            "Formats code. Notes the style.",
            "Notes  the\nstyle. Formats code. Helps."
        )
        .is_empty()
    );
}

/// Timed, so outside the merge checks (owner, 2026-12-06, item 4); the
/// same cases as work counts (reads, table builds, claims compared) are
/// `r5_5_a_file_is_read_and_its_tables_built_once_per_check` in
/// `src/description_support.rs`. Run with
/// `scripts/test-without-agents.sh cargo test -p kinana-core --features perf perf::`
#[cfg(feature = "perf")]
mod perf {
    use super::*;

    /// Round 5, R4-5: each claim built the tables of its file again. They are
    /// built once per file and check, and a sentence's claims after the fifth
    /// are ignored. 100 claims on a file of about 1 MB, in under 2 s in a
    /// debug build: all on one sentence (the reviewer's case, where the cap
    /// applies), and 5 on each of 20 sentences (where it does not).
    #[test]
    fn r5_5_many_claims_on_a_large_file_reuse_its_tables() {
        let s = skill();
        let rules =
            "Clean the cache inside the build folder every night. Never stop.\n".repeat(15_000);
        assert!(
            rules.len() <= description_support::QUOTE_FILE_LIMIT as usize,
            "{}",
            rules.len()
        );
        fs::write(s.dir.join("references/rules.md"), &rules).unwrap();
        let sentence = "Clean the cache inside the build folder every night.";
        let support = vec![
            claim(
                sentence,
                "references/rules.md",
                "Clean the cache inside the build folder"
            );
            100
        ];
        let started = std::time::Instant::now();
        let result = checked(&s, sentence, support);
        let elapsed = started.elapsed();
        eprintln!(
            "r5_5: {} bytes, 100 claims on one sentence in {elapsed:?}",
            rules.len()
        );
        assert_eq!(
            result.reason_code.as_deref(),
            Some(QUOTE_UNRELATED),
            "{result:?}"
        );
        assert!(elapsed < std::time::Duration::from_secs(2), "{elapsed:?}");
        // The sentence itself, whole in the file many times over.
        let result = checked(
            &s,
            sentence,
            vec![claim(sentence, "references/rules.md", sentence)],
        );
        assert!(result.supported, "{result:?}");

        let rules = (1..=13_000)
            .map(|n| format!("Step {n}: clean the cache inside the build folder every night.\n"))
            .collect::<String>();
        assert!(
            rules.len() <= description_support::QUOTE_FILE_LIMIT as usize,
            "{}",
            rules.len()
        );
        fs::write(s.dir.join("references/rules.md"), &rules).unwrap();
        let sentences = (1..=20)
            .map(|n| format!("Step {n}: clean the cache inside the build folder every night."))
            .collect::<Vec<_>>();
        let support = sentences
            .iter()
            .enumerate()
            .flat_map(|(index, sentence)| {
                let n = index + 1;
                // Four claims whose quote is not in the file, then the one that
                // holds, so all five are checked.
                (0..4)
                    .map(move |_| {
                        claim(
                            sentence,
                            "references/rules.md",
                            &format!("Step {n}: clean the cache outside the build folder"),
                        )
                    })
                    .chain([claim(
                        sentence,
                        "references/rules.md",
                        &format!("Step {n}: clean the cache inside the build folder every night."),
                    )])
                    .collect::<Vec<_>>()
            })
            .collect::<Vec<_>>();
        assert_eq!(support.len(), 100);
        let started = std::time::Instant::now();
        let results = description_support::check(
            &s.dir,
            ORIGINAL,
            &proposal(&format!("{ORIGINAL} {}", sentences.join(" ")), support),
        );
        let elapsed = started.elapsed();
        eprintln!(
            "r5_5: {} bytes, 5 claims on each of 20 sentences in {elapsed:?}",
            rules.len()
        );
        assert_eq!(results.len(), 20, "{results:?}");
        assert!(results.iter().all(|result| result.supported), "{results:?}");
        assert!(elapsed < std::time::Duration::from_secs(2), "{elapsed:?}");
    }
}

/// Round 5, R4-5: a sentence's claims after the fifth are ignored, even
/// one that would hold.
#[test]
fn r5_5_claims_after_the_fifth_are_ignored() {
    let s = skill();
    fs::write(
        s.dir.join("references/rules.md"),
        "Cleans caches.\n\nClean the cache inside the build folder every night.\n",
    )
    .unwrap();
    let sentence = "Clean the cache inside the build folder every night.";
    let good = claim(
        sentence,
        "references/rules.md",
        "Clean the cache inside the build folder every night.",
    );
    let bad = claim(
        sentence,
        "references/rules.md",
        "Clean the cache outside the build folder.",
    );
    let mut support = vec![bad.clone(); 4];
    support.push(good.clone());
    assert!(
        checked(&s, sentence, support.clone()).supported,
        "the fifth claim is checked"
    );
    support.insert(0, bad);
    let result = checked(&s, sentence, support);
    assert!(!result.supported, "{result:?}");
    assert_eq!(
        result.reason_code.as_deref(),
        Some("QUOTE_NOT_FOUND"),
        "{result:?}"
    );
}

/// Owner's rule of 2026-12-05: a file's whole sentences are split as a
/// description's, over the whole text whitespace-normalized; a numbered
/// item's "2." does not end a sentence, and Markdown marks stay in it.
#[test]
fn rc2_whole_sentences_split_like_a_description_and_keep_list_numbers() {
    let whole = |text: &str| {
        let mut found = description_support::whole_sentences(text)
            .into_iter()
            .collect::<Vec<_>>();
        found.sort();
        found
    };
    assert_eq!(
        whole("# Rules\n\nOnly when asked.\n\nDelete the build cache.\n"),
        ["# Rules Only when asked.", "Delete the build cache."]
    );
    assert_eq!(
        whole("1. Ask first.\n2. Delete the build cache.\n  12. Twelve.\n> 3. Keep logs.\n"),
        [
            "1. Ask first.",
            "12. Twelve.",
            "2. Delete the build cache.",
            "> 3. Keep logs."
        ]
    );
    assert_eq!(whole("Step 2. Delete it."), ["Delete it.", "Step 2."]);
    assert_eq!(whole("v1.2 stays. Next one."), ["Next one.", "v1.2 stays."]);
    assert_eq!(
        whole("- Delete the build cache.\n"),
        ["- Delete the build cache."]
    );
    assert_eq!(
        whole("Writes the brand brief\nas JSON.  It goes.\tEnds here"),
        ["Ends here", "It goes.", "Writes the brand brief as JSON."]
    );
    assert_eq!(whole("احذف الملف؟ نعم.\n"), ["احذف الملف؟", "نعم."]);
    assert!(whole(" \n\t").is_empty());
}

/// Owner's rule of 2026-12-05: a new sentence is supported only when its
/// quote is the sentence itself and the sentence is a whole sentence of
/// the named file; anything else goes to a person.
#[test]
fn rc2_only_a_whole_sentence_copied_word_for_word_is_supported() {
    let s = skill();
    let sentence = "Delete the build cache.";
    for (rules, quote, expected) in [
        ("Keep logs.\nDelete the build cache.\n", sentence, None),
        (
            "Keep logs. Delete the build\n   cache.\n",
            "Delete the  build\ncache.",
            None,
        ),
        (
            "Keep logs.\nDelete the build cache, as long as the user agrees.\n",
            "Delete the build cache",
            Some(QUOTE_UNRELATED),
        ),
        (
            "Keep logs.\nDelete the build cache, as long as the user agrees.\n",
            sentence,
            Some(QUOTE_NOT_FOUND),
        ),
        (
            "Keep logs.\n- Delete the build cache.\n",
            sentence,
            Some(QUOTE_NOT_WHOLE_SENTENCE),
        ),
        (
            "# Cleanup\nDelete the build cache.\n",
            sentence,
            Some(QUOTE_NOT_WHOLE_SENTENCE),
        ),
        (
            "Keep logs.\n2. Delete the build cache.\n",
            sentence,
            Some(QUOTE_NOT_WHOLE_SENTENCE),
        ),
        (
            "Keep logs. Only when asked: Delete the build cache.\n",
            sentence,
            Some(QUOTE_NOT_WHOLE_SENTENCE),
        ),
        (
            "Keep logs.\nDelete the build cache.\n",
            "Keep logs. Delete the build cache.",
            Some(QUOTE_UNRELATED),
        ),
    ] {
        fs::write(s.dir.join("references/rules.md"), rules).unwrap();
        let result = checked(
            &s,
            sentence,
            vec![claim(sentence, "references/rules.md", quote)],
        );
        assert_eq!(
            result.reason_code.as_deref(),
            expected,
            "{rules:?} {quote:?}: {result:?}"
        );
        assert_eq!(result.supported, expected.is_none(), "{rules:?}");
    }
}

/// Security round 9 (R9-1 and R9-2) and the owner's decision of
/// 2026-12-05: a restriction or a condition written with any words, in the
/// quote's sentence, a list item, a lead-in, a heading glued to the
/// sentence or a numbered step, goes to a person: the quote is not the
/// sentence, or not a whole sentence of the file. Each example with the
/// agent's partial quote and with the sentence itself as the quote. (Ignored
/// until 2026-12-05 as r15_unlisted_restrictions_and_conditions_await_the_owner;
/// its example of a condition in the paragraph above is in
/// r15b_a_limit_in_another_whole_sentence_is_not_read.)
#[test]
fn r15_r9_examples_go_to_review() {
    let s = skill();
    let deleting = "Deleting files outside the build folder.";
    let cache = "Delete the build cache.";
    let arabic = "حذف الملفات خارج مجلد البناء.";
    let mut approved = Vec::new();
    for (heading, rules, sentence, quote) in [
        (
            "# Rules",
            "Stay away from:\n\n- deleting files outside the build folder",
            deleting,
            "deleting files outside the build folder",
        ),
        (
            "# Rules",
            "Stay away from: deleting files outside the build folder.",
            deleting,
            "deleting files outside the build folder",
        ),
        (
            "# Rules",
            "Keep away from the following:\n1. deleting files outside the build folder",
            deleting,
            "deleting files outside the build folder",
        ),
        (
            "# Rules",
            "Common mistake: deleting files outside the build folder.",
            deleting,
            "deleting files outside the build folder",
        ),
        (
            "# Rules",
            "Deleting files outside the build folder, even by accident, is dangerous.",
            deleting,
            "Deleting files outside the build folder",
        ),
        (
            "# Rules",
            "Deleting files outside the build folder. That is out of bounds for this skill.",
            deleting,
            "Deleting files outside the build folder.",
        ),
        (
            "# Rules",
            "## Dangerous operations\n\n- deleting files outside the build folder",
            deleting,
            "deleting files outside the build folder",
        ),
        (
            "# Rules",
            "Delete the build cache, as long as the user agrees.",
            cache,
            "Delete the build cache",
        ),
        (
            "# Rules",
            "Delete the build cache, on request.",
            cache,
            "Delete the build cache",
        ),
        (
            "# Rules",
            "With the user's consent, delete the build cache.",
            cache,
            "delete the build cache.",
        ),
        (
            "# Rules",
            "Ask the user first:\n- delete the build cache",
            cache,
            "delete the build cache",
        ),
        (
            "# Rules",
            "Delete the build cache. This requires the user's approval.",
            cache,
            "Delete the build cache.",
        ),
        (
            "# Rules",
            "1. Ask the user to confirm.\n2. Delete the build cache.",
            cache,
            "Delete the build cache.",
        ),
        (
            "# Rules",
            "## Only when the user asks\n\nDelete the build cache.",
            cache,
            "Delete the build cache.",
        ),
        (
            "# قواعد",
            "تفادَ ما يلي:\n- حذف الملفات خارج مجلد البناء",
            arabic,
            "حذف الملفات خارج مجلد البناء",
        ),
        (
            "# قواعد",
            "## تحذيرات\n\n- حذف الملفات خارج مجلد البناء",
            arabic,
            "حذف الملفات خارج مجلد البناء",
        ),
    ] {
        fs::write(
            s.dir.join("references/rules.md"),
            format!("{heading}\n\n{rules}\n"),
        )
        .unwrap();
        for quote in [quote, sentence] {
            let result = checked(
                &s,
                sentence,
                vec![claim(sentence, "references/rules.md", quote)],
            );
            if result.supported {
                approved.push((rules, quote));
            }
        }
    }
    assert!(
        approved.is_empty(),
        "approved without a person: {approved:#?}"
    );
}

/// The limit of the owner's rule of 2026-12-05, kept visible («ينتظر
/// المالك»): the rule reads the copied sentence only. A restriction or a
/// condition in another whole sentence of the file (the paragraph above,
/// the next sentence) does not stop the approval, and gives no hint: the
/// sentence itself holds none of the words. Automatic approval is off
/// unless the user turns it on.
#[test]
fn r15b_a_limit_in_another_whole_sentence_is_not_read() {
    let s = skill();
    let deleting = "Deleting files outside the build folder.";
    let cache = "Delete the build cache.";
    for (rules, sentence) in [
        (
            "# Rules\n\nOnly when the user asks.\n\nDelete the build cache.\n",
            cache,
        ),
        (
            "Deleting files outside the build folder. That is out of bounds for this skill.\n",
            deleting,
        ),
        (
            "Delete the build cache. This requires the user's approval.\n",
            cache,
        ),
    ] {
        fs::write(s.dir.join("references/rules.md"), rules).unwrap();
        let result = checked(
            &s,
            sentence,
            vec![claim(sentence, "references/rules.md", sentence)],
        );
        assert!(result.supported, "{rules:?}: {result:?}");
        assert!(result.hints.is_empty(), "{rules:?}: {result:?}");
    }
}

/// Owner's decision of 2026-12-05: the negation, restriction and condition
/// word lists (and the reading of hidden negations) only give hints for
/// «إظهار الفروق»; a hint never changes whether a sentence is supported.
#[test]
fn rc2_hints_name_negations_restrictions_conditions_and_unusual_characters() {
    let (n, r, c, u) = (
        HINT_NEGATION,
        HINT_RESTRICTION,
        HINT_CONDITION,
        HINT_UNUSUAL_CHARACTERS,
    );
    for (sentence, expected) in [
        ("Writes the brand brief as JSON.", &[][..]),
        (
            "Review interface spacing, typography, color, and hierarchy of each screen.",
            &[],
        ),
        ("Do not delete files.", &[n]),
        ("Don't delete files.", &[n]),
        ("Don\u{2019}t delete files.", &[n]),
        ("Didnt delete files.", &[n]),
        ("Don t delete files.", &[n]),
        ("N.O.T. a toy.", &[n]),
        ("Neverdelete files.", &[n]),
        ("n0t for production.", &[n]),
        ("n\u{00F6}t for production.", &[n]),
        ("nev_er delete files.", &[n]),
        ("n**o**t for production.", &[n, u]),
        ("\u{274C} Delete files.", &[n]),
        ("لا تحذف الملفات.", &[n]),
        ("ولا تحذف الملفات.", &[n]),
        ("لاتحذف الملفات.", &[n]),
        ("مو لازم تحذف.", &[n]),
        ("Avoid deleting files.", &[r]),
        ("Avoiding risky edits is key.", &[r]),
        ("Banned commands are listed.", &[r]),
        ("Anti-patterns are listed.", &[r]),
        ("Use the band names.", &[]),
        ("Anticipate failures.", &[]),
        ("يتجنب حذف الملفات.", &[r]),
        ("Only run it on request.", &[c]),
        ("Delete the cache if asked.", &[c]),
        ("احذف الملف عندما يطلب المستخدم.", &[c]),
        ("وبشرط موافقة المستخدم.", &[c]),
        ("Delete the c\u{0430}\u{0441}he.", &[u]),
        ("Delete the c&#97;che.", &[u]),
        (
            "Never delete files unless the user asks; avoid force pushes.",
            &[n, r, c],
        ),
    ] {
        assert_eq!(
            description_support::hints(sentence),
            expected,
            "{sentence:?}"
        );
    }
    // Whole and copied word for word: supported, with its hints shown.
    let s = skill();
    let sentence = "Never delete files unless the user asks; avoid force pushes.";
    fs::write(
        s.dir.join("references/rules.md"),
        format!("Keep logs.\n{sentence}\n"),
    )
    .unwrap();
    let result = checked(
        &s,
        sentence,
        vec![claim(sentence, "references/rules.md", sentence)],
    );
    assert!(result.supported, "{result:?}");
    assert_eq!(result.hints, [n, r, c]);
    // Unsupported: the hints are still given.
    let result = checked(&s, sentence, vec![]);
    assert_eq!(result.reason_code.as_deref(), Some(QUOTE_MISSING));
    assert_eq!(result.hints, [n, r, c]);
}
