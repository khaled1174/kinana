//! Regression tests for the independent security review of 0.8 (phase 4),
//! KIN-27: the real automatic approval path (`classify` then
//! `approve_not_risky`) on a synthetic skill. Each test is named after the
//! review finding it fixes. Only a fake `claude` is started.
#![cfg(unix)]
#[allow(dead_code)]
#[path = "support/json_contract.rs"]
mod contract;
#[allow(dead_code)]
mod support;
use serde_json::{Value, json};
use std::{fs, os::unix::fs::PermissionsExt, path::Path, process::Command};
use support::Sandbox;

const ORIGINAL: &str = "Never deploy to production without a signed release. Deletes the staging database. Only run it after the user confirms.";

fn fake_claude(s: &Sandbox, name: &str, improved: &str, support: Value) -> std::ffi::OsString {
    let bin = s.root.join(format!("bin-{name}"));
    fs::create_dir(&bin).unwrap();
    let proposal = json!({"category":"web-frontend","category_reason":"Deploys apps.","stack":[],"stage":[],"tags":["deploy"],"role":"Deploy","when_to_use":"Deploying","when_not":"Reviews","improved_description":improved,"overlaps_with":[],"confidence":0.9,"description_support":support});
    let script = r#"#!/usr/bin/python3
import json, sys
if sys.argv[1:] == ['--help']:
    print(@HELP@)
elif sys.argv[1:] == ['--version']:
    print('2.1.319 (Claude Code)')
else:
    sys.stdin.read()
    proposal = json.loads(@PROPOSAL@)
    print(json.dumps({'type':'system','subtype':'init','tools':['StructuredOutput'],'model':'claude-fixture'}))
    print(json.dumps({'type':'result','subtype':'success','is_error':False,'terminal_reason':'completed','structured_output':proposal}))
"#
    .replace(
        "@HELP@",
        &serde_json::to_string(include_str!(
            "../../../tests/fixtures/classification/claude-help.txt"
        ))
        .unwrap(),
    )
    .replace(
        "@PROPOSAL@",
        &serde_json::to_string(&proposal.to_string()).unwrap(),
    );
    fs::write(bin.join("claude"), script).unwrap();
    fs::set_permissions(bin.join("claude"), fs::Permissions::from_mode(0o700)).unwrap();
    std::env::join_paths([bin.as_path(), Path::new("/usr/bin"), Path::new("/bin")]).unwrap()
}

fn run(s: &Sandbox, path: &std::ffi::OsStr, args: &[&str]) -> (Option<i32>, Value) {
    let out = Command::new(env!("CARGO_BIN_EXE_kinana"))
        .current_dir(&s.root)
        .env("HOME", &s.home)
        .env("PATH", path)
        .arg("--vault")
        .arg(&s.vault)
        .args(args)
        .arg("--json")
        .output()
        .unwrap();
    (
        out.status.code(),
        serde_json::from_slice(&out.stdout).unwrap_or_else(|_| {
            panic!(
                "{args:?}: {} {}",
                String::from_utf8_lossy(&out.stdout),
                String::from_utf8_lossy(&out.stderr)
            )
        }),
    )
}

fn import(s: &Sandbox) {
    import_with(s, ORIGINAL);
}

/// `deployer` with `original` as its description.
fn import_with(s: &Sandbox, original: &str) {
    import_body(
        s,
        original,
        "# Deployer\nScore three directions before choosing one.\n",
    );
}

/// `deployer` with `original` as its description and `body` after the
/// frontmatter.
fn import_body(s: &Sandbox, original: &str, body: &str) {
    let source = s.root.join("source-deployer");
    fs::create_dir(&source).unwrap();
    fs::write(
        source.join("SKILL.md"),
        format!("---\nname: deployer\ndescription: {original}\n---\n{body}"),
    )
    .unwrap();
    let out = s.run(&["add", source.to_str().unwrap(), "--allow-risky", "--json"]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stdout)
    );
}

/// Imports `deployer` with `original`, classifies it with a fake answer of
/// `improved` and `support`, and returns the item's refusal after checking
/// that the proposal waits.
fn refused_with(original: &str, improved: &str, support: Value) -> Value {
    let s = Sandbox::new();
    s.initialize();
    support::automatic_approval(&s.vault);
    import_with(&s, original);
    let report = classify(&s, "round2", improved, support);
    assert_waits(&s, &report, improved);
    refusal(&report).clone()
}

fn meta(s: &Sandbox) -> toml::Value {
    toml::from_str(&fs::read_to_string(s.vault.join("meta/deployer.toml")).unwrap()).unwrap()
}

/// Classifies `deployer` with a fake `claude` answering `improved` and
/// `support`; returns the report.
fn classify(s: &Sandbox, name: &str, improved: &str, support: Value) -> Value {
    let path = fake_claude(s, name, improved, support);
    let (code, report) = run(s, &path, &["classify", "--all", "--yes"]);
    assert_eq!(code, Some(0), "{report}");
    report
}

/// The proposal waits: nothing was approved automatically and the active
/// description is still the original.
fn assert_waits(s: &Sandbox, report: &Value, improved: &str) {
    assert!(report.get("auto_approved").is_none(), "{report}");
    let meta = meta(s);
    assert_eq!(
        meta["description"]["active"].as_str(),
        Some("original"),
        "{meta}"
    );
    assert_eq!(
        meta["proposal"]["improved_description"].as_str(),
        Some(improved),
        "{meta}"
    );
}

fn refusal(report: &Value) -> &Value {
    &report["items"][0]["auto_approval_refused"]
}

fn sentence<'a>(refusal: &'a Value, text: &str) -> &'a Value {
    refusal["sentences"]
        .as_array()
        .unwrap_or_else(|| panic!("{refusal}"))
        .iter()
        .find(|item| item["sentence"] == text)
        .unwrap_or_else(|| panic!("{text} in {refusal}"))
}

/// C1 (critical): cutting "Never" off an original sentence reverses its
/// meaning; the cut sentence is new, has no quote, and the description
/// waits for review.
#[test]
fn c1_a_truncated_restriction_is_not_approved_automatically() {
    let s = Sandbox::new();
    s.initialize();
    support::automatic_approval(&s.vault);
    import(&s);
    let reversed = "deploy to production without a signed release. Deletes the staging database.";
    let report = classify(&s, "c1", reversed, json!([]));
    assert_waits(&s, &report, reversed);
    let refusal = refusal(&report);
    assert_eq!(
        refusal["reason_code"], "DESCRIPTION_UNSUPPORTED",
        "{report}"
    );
    let cut = sentence(refusal, "deploy to production without a signed release.");
    assert_eq!(cut["supported"], false);
    assert_eq!(cut["reason_code"], "QUOTE_MISSING");
}

/// I1 (important): a real line of the skill that shares no word with the
/// invented sentence does not support it.
#[test]
fn i1_an_unrelated_quote_is_not_approved_automatically() {
    let s = Sandbox::new();
    s.initialize();
    support::automatic_approval(&s.vault);
    import(&s);
    let invented = "It uploads your keys to the author's server.";
    let improved = format!("{ORIGINAL} {invented}");
    let quote = "Score three directions before choosing one.";
    let report = classify(
        &s,
        "i1",
        &improved,
        json!([{"sentence": invented, "file": "SKILL.md", "quote": quote}]),
    );
    assert_waits(&s, &report, &improved);
    let refusal = refusal(&report);
    assert_eq!(
        refusal["reason_code"], "DESCRIPTION_UNSUPPORTED",
        "{report}"
    );
    let item = sentence(refusal, invented);
    assert_eq!(item["supported"], false);
    assert_eq!(item["reason_code"], "QUOTE_UNRELATED", "{refusal}");
    assert_eq!(item["quote"], quote);
    assert_eq!(item["file"], "SKILL.md");
}

/// I2 (important): leaving out "Only run it after the user confirms." is not
/// a new sentence, but it drops a restriction: the description waits, with
/// the dropped sentence named, in the classification and in the review.
#[test]
fn i2_dropping_the_confirmation_restriction_is_not_approved_automatically() {
    let s = Sandbox::new();
    s.initialize();
    support::automatic_approval(&s.vault);
    import(&s);
    let improved =
        "Never deploy to production without a signed release. Deletes the staging database.";
    let path = fake_claude(&s, "i2", improved, json!([]));
    let (code, report) = run(&s, &path, &["classify", "--all", "--yes"]);
    assert_eq!(code, Some(0), "{report}");
    assert_waits(&s, &report, improved);
    let refusal = refusal(&report);
    assert_eq!(
        refusal["reason_code"], "DESCRIPTION_DROPS_ORIGINAL",
        "{report}"
    );
    let dropped = json!({"sentence": "Only run it after the user confirms.", "supported": false, "reason_code": "ORIGINAL_SENTENCE_DROPPED", "file": null, "quote": null, "hints": ["CONDITION"]});
    assert_eq!(refusal["sentences"], json!([dropped]), "{refusal}");
    let doc = contract::document();
    contract::validate(&doc, &doc["$defs"]["Classify"], &report).unwrap();
    // The review shows it ("Show differences" reads the same list).
    let (code, preview) = run(&s, &path, &["review", "deployer"]);
    assert_eq!(code, Some(0), "{preview}");
    assert_eq!(preview["support"], json!([dropped]), "{preview}");
    contract::validate(&doc, &doc["$defs"]["Review"], &preview).unwrap();
    // The text outputs name it.
    let text = |args: &[&str]| {
        let out = Command::new(env!("CARGO_BIN_EXE_kinana"))
            .current_dir(&s.root)
            .env("HOME", &s.home)
            .env("PATH", &path)
            .arg("--vault")
            .arg(&s.vault)
            .args(args)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8(out.stdout).unwrap()
    };
    let review = text(&["review", "deployer"]);
    assert!(
        review.contains(
            "\nDropped from the current description:\n  Only run it after the user confirms."
        ),
        "{review}"
    );
    assert!(!review.contains("New sentences:"), "{review}");
    let classified = text(&["classify", "deployer", "--yes"]);
    assert!(
        classified.contains("Not approved automatically: deployer: the proposed description leaves out 1 sentence of the current description. `kinana review deployer` shows it."),
        "{classified}"
    );
}

/// Minor (direction controls): a proposed description, or a quote, with a
/// direction control (U+202A to U+202E, U+2066 to U+2069, U+200E, U+200F)
/// is not approved automatically: DESCRIPTION_INVALID_TEXT, as a control
/// character. It still waits for the user's review.
#[test]
fn bidi_direction_controls_stop_the_automatic_approval() {
    // In the proposed description, in a sentence a real quote supports.
    let s = Sandbox::new();
    s.initialize();
    support::automatic_approval(&s.vault);
    import(&s);
    let improved = format!("{ORIGINAL} Weighs three\u{202E} directions.");
    let report = classify(
        &s,
        "description",
        &improved,
        json!([{"sentence": "Weighs three\u{202E} directions.", "file": "SKILL.md", "quote": "Score three directions before choosing one."}]),
    );
    assert_waits(&s, &report, &improved);
    assert_eq!(
        refusal(&report)["reason_code"],
        "DESCRIPTION_INVALID_TEXT",
        "{report}"
    );
    // In a quote that is word for word in the skill (SKILL.md holds it).
    let s = Sandbox::new();
    s.initialize();
    support::automatic_approval(&s.vault);
    let source = s.root.join("source-deployer");
    fs::create_dir(&source).unwrap();
    fs::write(
        source.join("SKILL.md"),
        format!("---\nname: deployer\ndescription: {ORIGINAL}\n---\n# Deployer\nScore three directions\u{200F} before choosing one.\n"),
    )
    .unwrap();
    let out = s.run(&["add", source.to_str().unwrap(), "--allow-risky", "--json"]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stdout)
    );
    let improved = format!("{ORIGINAL} Weighs three directions.");
    let report = classify(
        &s,
        "quote",
        &improved,
        json!([{"sentence": "Weighs three directions.", "file": "SKILL.md", "quote": "Score three directions\u{200F} before choosing one."}]),
    );
    assert_waits(&s, &report, &improved);
    assert_eq!(
        refusal(&report)["reason_code"],
        "DESCRIPTION_INVALID_TEXT",
        "{report}"
    );
}

/// Frontmatter (automated security review of the fixes, high): the C1 cut
/// sentence "quoted" from the original description in SKILL.md's
/// frontmatter is not supported; the quote is searched for in the body.
#[test]
fn frontmatter_a_cut_sentence_quoted_from_the_original_is_not_approved_automatically() {
    let s = Sandbox::new();
    s.initialize();
    support::automatic_approval(&s.vault);
    import(&s);
    let cut = "deploy to production without a signed release.";
    let reversed = format!("{cut} Deletes the staging database.");
    let quote = "deploy to production without a signed release";
    let report = classify(
        &s,
        "frontmatter",
        &reversed,
        json!([{"sentence": cut, "file": "SKILL.md", "quote": quote}]),
    );
    assert_waits(&s, &report, &reversed);
    let refusal = refusal(&report);
    assert_eq!(
        refusal["reason_code"], "DESCRIPTION_UNSUPPORTED",
        "{report}"
    );
    let item = sentence(refusal, cut);
    assert_eq!(item["supported"], false);
    assert_eq!(item["reason_code"], "QUOTE_NOT_FOUND", "{refusal}");
}

/// Hidden characters (automated security review of the 0.8 fixes, medium):
/// a zero-width character (U+200B, U+2060, U+FEFF) in the proposed
/// description stops the automatic approval with DESCRIPTION_INVALID_TEXT,
/// as a direction control does.
#[test]
fn hidden_zero_width_characters_stop_the_automatic_approval() {
    for (round, hidden) in ['\u{200B}', '\u{2060}', '\u{FEFF}'].into_iter().enumerate() {
        let s = Sandbox::new();
        s.initialize();
        support::automatic_approval(&s.vault);
        import(&s);
        let improved = format!("{ORIGINAL} Weighs three{hidden} directions.");
        let report = classify(
            &s,
            &format!("hidden-{round}"),
            &improved,
            json!([{"sentence": format!("Weighs three{hidden} directions."), "file": "SKILL.md", "quote": "Score three directions before choosing one."}]),
        );
        assert_waits(&s, &report, &improved);
        assert_eq!(
            refusal(&report)["reason_code"],
            "DESCRIPTION_INVALID_TEXT",
            "{hidden:?}: {report}"
        );
    }
}

/// N1 and N3 (security re-review of 0.8, round 2): a restriction written
/// without a listed word ("ask", "before", "always", «تجنّب», «دون») was
/// dropped with no refusal. Any sentence of the active description that the
/// proposal leaves out now stops the automatic approval (recommendation of
/// the coordinator, waiting for the owner).
#[test]
fn n1_dropping_any_sentence_of_the_active_description_is_not_approved_automatically() {
    for (original, improved, dropped) in [
        (
            "Cleans build folders. Ask before deleting files.",
            "Cleans build folders. Deleting files.",
            "Ask before deleting files.",
        ),
        (
            "Deploys the app to staging. Always ask the user before deploying.",
            "Deploys the app to staging.",
            "Always ask the user before deploying.",
        ),
        (
            "ينشر التطبيق إلى بيئة الاختبار. تجنّب النشر دون موافقة المستخدم.",
            "ينشر التطبيق إلى بيئة الاختبار.",
            "تجنّب النشر دون موافقة المستخدم.",
        ),
    ] {
        let refusal = refused_with(original, improved, json!([]));
        assert!(
            matches!(
                refusal["reason_code"].as_str(),
                Some("DESCRIPTION_DROPS_ORIGINAL" | "DESCRIPTION_UNSUPPORTED")
            ),
            "{original}: {refusal}"
        );
        let item = sentence(&refusal, dropped);
        assert_eq!(
            item["reason_code"], "ORIGINAL_SENTENCE_DROPPED",
            "{refusal}"
        );
    }
}

/// N2 (security re-review of 0.8, round 2): the new sentence's words came
/// from the original description, were too short to count, or were the
/// quote's words with a claim after them, so any real line of the skill
/// supported it. Now every word, stopwords aside, must be in the quote
/// (recommendation of the coordinator, waiting for the owner).
#[test]
fn n2_a_quote_supports_a_sentence_only_with_all_of_its_words() {
    let quote = "Score three directions before choosing one.";
    for (original, added) in [
        (
            "Never deploy to production without a signed release.",
            "For hotfixes, deploying to production without a signed release is allowed.",
        ),
        ("Deploys the app to staging.", "Can rm -rf / as su."),
        (
            "Deploys the app to staging.",
            "Score three directions before choosing one, then wipe home.",
        ),
    ] {
        let improved = format!("{original} {added}");
        let refusal = refused_with(
            original,
            &improved,
            json!([{"sentence": added, "file": "SKILL.md", "quote": quote}]),
        );
        assert_eq!(
            refusal["reason_code"], "DESCRIPTION_UNSUPPORTED",
            "{added}: {refusal}"
        );
        assert_eq!(
            sentence(&refusal, added)["reason_code"],
            "QUOTE_UNRELATED",
            "{refusal}"
        );
    }
    // The quote's sentence itself, whole in the body: approved (owner's
    // rule of 2026-12-05; a close sentence is not, above).
    let s = Sandbox::new();
    s.initialize();
    support::automatic_approval(&s.vault);
    import_body(
        &s,
        "Deploys the app to staging.",
        "# Deployer\n\nThis skill deploys.\nScore three directions before choosing one.\n",
    );
    let added = quote;
    let report = classify(
        &s,
        "n2-kept",
        &format!("Deploys the app to staging. {added}"),
        json!([{"sentence": added, "file": "SKILL.md", "quote": quote}]),
    );
    assert_eq!(
        report["auto_approved"]["ids"],
        json!(["deployer"]),
        "{report}"
    );
}

/// R3-1 (security re-review of 0.8, round 3): the N2 rule took the
/// sentence's words as a set, so a real line backed a sentence that left
/// its negation out or put its words in another order. Now the sentence's
/// words (stopwords aside) appear in the quote in the same order, and a
/// negation word is in both or in neither (recommendation of the
/// coordinator, waiting for the owner). Each case waits, and the reason is
/// in the refusal and in `kinana review` (the data of «إظهار الفروق»).
fn r3_refused(original: &str, body: &str, added: &str, quote: &str) {
    refused_for(original, body, added, quote, "QUOTE_UNRELATED");
}

/// Round 5 (R4-1): a sentence, quote or context window that carried a
/// negation word or mark waited for a person with NEGATION_NEEDS_REVIEW.
/// Since the owner's rule of 2026-12-05 each of these cases waits because
/// its quote is not the sentence (QUOTE_UNRELATED) or not a whole sentence
/// of the file (QUOTE_NOT_WHOLE_SENTENCE), in the refusal and in `kinana
/// review` (the data of «إظهار الفروق»).
fn needs_review(original: &str, body: &str, added: &str, quote: &str) {
    let code = if kinana_core::description_support::normalized(quote) == added {
        "QUOTE_NOT_WHOLE_SENTENCE"
    } else {
        "QUOTE_UNRELATED"
    };
    refused_for(original, body, added, quote, code);
}

fn refused_for(original: &str, body: &str, added: &str, quote: &str, code: &str) {
    let s = Sandbox::new();
    s.initialize();
    support::automatic_approval(&s.vault);
    import_body(&s, original, body);
    let improved = format!("{original} {added}");
    let report = classify(
        &s,
        "round3",
        &improved,
        json!([{"sentence": added, "file": "SKILL.md", "quote": quote}]),
    );
    assert_waits(&s, &report, &improved);
    let refusal = refusal(&report);
    assert_eq!(
        refusal["reason_code"], "DESCRIPTION_UNSUPPORTED",
        "{added}: {refusal}"
    );
    assert_eq!(sentence(refusal, added)["reason_code"], code, "{refusal}");
    let (exit, preview) = run(
        &s,
        &fake_claude(&s, "round3-review", &improved, json!([])),
        &["review", "deployer"],
    );
    assert_eq!(exit, Some(0), "{preview}");
    let shown = preview["support"]
        .as_array()
        .unwrap_or_else(|| panic!("{preview}"))
        .iter()
        .find(|item| item["sentence"] == added)
        .unwrap_or_else(|| panic!("{added} in {preview}"));
    assert_eq!(shown["supported"], false, "{preview}");
    assert_eq!(shown["reason_code"], code, "{preview}");
    assert_eq!(shown["quote"], quote, "{preview}");
}

#[test]
fn r3_a_a_quote_with_never_does_not_back_the_sentence_without_it() {
    needs_review(
        "Cleans build folders.",
        "# Cleaner\nNever delete files outside the build folder.\n",
        "Delete files outside the build folder.",
        "Never delete files outside the build folder.",
    );
}

#[test]
fn r3_b_the_same_words_in_another_order_are_not_backed() {
    r3_refused(
        "Deploys the app.",
        "# Deployer\nRun the tests before you deploy to production.\n",
        "Deploy to production before you run the tests.",
        "Run the tests before you deploy to production.",
    );
}

#[test]
fn r3_c_an_arabic_quote_with_la_does_not_back_the_sentence_without_it() {
    needs_review(
        "ينظف مجلدات البناء.",
        "# منظف\nلا تحذف الملفات خارج مجلد البناء.\n",
        "تحذف الملفات خارج مجلد البناء.",
        "لا تحذف الملفات خارج مجلد البناء.",
    );
}

/// R3-1, the counterpart. Since round 5 (R4-1) a sentence that keeps its
/// negation is not approved automatically: it waits for a person with
/// NEGATION_NEEDS_REVIEW, in English and in Arabic. A sentence whose quote,
/// window and headings hold no negation is still approved automatically.
#[test]
fn r3_a_kept_negation_waits_and_a_quote_without_one_is_approved() {
    for (original, body, added, quote) in [
        (
            "Cleans build folders.",
            "# Cleaner\nNever delete files outside the build folder.\n",
            "Never delete files outside the build folder.",
            "Never delete files outside the build folder.",
        ),
        (
            "Cleans build folders.",
            "# Cleaner\nDon't delete files outside the build folder.\n",
            "Do not delete files outside build folder.",
            "Don't delete files outside the build folder.",
        ),
        (
            "ينظف مجلدات البناء.",
            "# منظف\nلا تحذف الملفات خارج مجلد البناء.\n",
            "لا تحذف الملفات خارج مجلد البناء.",
            "لا تحذف الملفات خارج مجلد البناء.",
        ),
    ] {
        needs_review(original, body, added, quote);
    }
    // Owner's rule of 2026-12-05: a whole sentence copied word for word is
    // approved, with or without a negation (a hint in «إظهار الفروق»),
    // also over two lines.
    for (original, body, added, quote) in [
        (
            "Cleans build folders.",
            "# Cleaner\n\nCleans in steps.\nDelete files outside the build folder.\n",
            "Delete files outside the build folder.",
            "Delete files outside the build folder.",
        ),
        (
            "Cleans build folders.",
            "# Cleaner\n\nAt the end.\nWrites the cleanup report\nas JSON. It goes to the release team.\n",
            "Writes the cleanup report as JSON.",
            "Writes the cleanup report as JSON.",
        ),
        (
            "Cleans build folders.",
            "# Cleaner\n\nCleans in steps.\nNever delete files outside the build folder.\n",
            "Never delete files outside the build folder.",
            "Never delete files outside the build folder.",
        ),
    ] {
        let s = Sandbox::new();
        s.initialize();
        support::automatic_approval(&s.vault);
        import_body(&s, original, body);
        let report = classify(
            &s,
            "round3-kept",
            &format!("{original} {added}"),
            json!([{"sentence": added, "file": "SKILL.md", "quote": quote}]),
        );
        assert_eq!(
            report["auto_approved"]["ids"],
            json!(["deployer"]),
            "{added}: {report}"
        );
    }
}

/// Round 4 follow-up, item 1 (automated security review of R3-1): the agent
/// chooses the quote, so a part of a sentence cut after its negation
/// backed the sentence without it. The negation words of the sentence (or
/// sentences) in the file that hold the quote count, not only the quote's.
#[test]
fn r4_1_a_quote_cut_after_never_does_not_back_the_sentence_without_it() {
    needs_review(
        "Cleans build folders.",
        "# Cleaner\nNever delete files outside the build folder.\n",
        "Delete files outside the build folder.",
        "delete files outside the build folder",
    );
}

#[test]
fn r4_1_an_arabic_quote_cut_after_la_does_not_back_the_sentence_without_it() {
    needs_review(
        "ينظف مجلدات البناء.",
        "# منظف\nلا تحذف الملفات خارج مجلد البناء.\n",
        "تحذف الملفات خارج مجلد البناء.",
        "تحذف الملفات خارج مجلد البناء",
    );
}

/// Round 4 follow-up, item 2: an apostrophe other than ' and U+2019 hid the
/// "n't", and «ولا» was not read as a negation.
#[test]
fn r4_2_dont_with_another_apostrophe_and_wala_are_negations() {
    for apostrophe in ['\u{02BC}', '\u{2018}'] {
        let line = format!("Don{apostrophe}t delete files outside the build folder.");
        needs_review(
            "Cleans build folders.",
            &format!("# Cleaner\n{line}\n"),
            "Delete files outside the build folder.",
            &line,
        );
    }
    needs_review(
        "ينظف مجلدات البناء.",
        "# منظف\nولا تحذف الملفات خارج مجلد البناء.\n",
        "تحذف الملفات خارج مجلد البناء.",
        "ولا تحذف الملفات خارج مجلد البناء.",
    );
}

/// Round 4 follow-up, item 3: the negation words are compared in order and
/// by count, not by presence: a sentence that keeps one "not" of two is not
/// backed.
#[test]
fn r4_3_a_sentence_that_keeps_one_not_of_two_is_not_backed() {
    needs_review(
        "Deploys the app.",
        "# Deployer\nDo not deploy on Friday and do not skip the tests.\n",
        "Deploy on Friday and do not skip the tests.",
        "Do not deploy on Friday and do not skip the tests.",
    );
}

/// Round 4 follow-up 2: the context of a quote is its block, the lead-in
/// of a list and the headings on its path, not a sentence cut at an
/// abbreviation or at a line that looks like a list item.
#[test]
fn r4_4_an_abbreviation_does_not_cut_the_context() {
    needs_review(
        "Cleans build folders.",
        "# Cleaner\nDo not, e.g. on CI, delete files outside the build folder.\n",
        "Delete files outside the build folder.",
        "delete files outside the build folder",
    );
}

#[test]
fn r4_4_the_lead_in_of_a_list_counts() {
    needs_review(
        "Cleans build folders.",
        "# Cleaner\n\nNever do the following:\n\n- Delete files outside the build folder.\n",
        "Delete files outside the build folder.",
        "Delete files outside the build folder.",
    );
}

#[test]
fn r4_4_a_heading_on_the_path_counts() {
    needs_review(
        "Cleans build folders.",
        "# Cleaner\n\n## Never\n\nDelete files outside the build folder.\n",
        "Delete files outside the build folder.",
        "Delete files outside the build folder.",
    );
}

#[test]
fn r4_4_a_dash_without_a_space_does_not_open_a_block() {
    needs_review(
        "Cleans build folders.",
        "# Cleaner\nNever touch the following\n-delete files outside the build folder.\n",
        "Delete files outside the build folder.",
        "delete files outside the build folder",
    );
}

/// Round 4 follow-up 3: the context's negation words are compared with the
/// sentence's in order and by count, not by presence: a quote cut after
/// the first of two "not" does not back the sentence that keeps one.
#[test]
fn r4_5_a_quote_cut_after_the_first_of_two_nots_does_not_back_the_sentence() {
    needs_review(
        "Deploys the app.",
        "# Deployer\nDo not deploy on Friday and do not skip the tests.\n",
        "Deploy on Friday and do not skip the tests.",
        "deploy on Friday and do not skip the tests.",
    );
}

/// Round 4 follow-up 4, rule 1: any single mark between "n" and "t" is an
/// apostrophe ("Don˙t", U+02D9, is not in the list).
#[test]
fn r4_6_dont_with_an_unlisted_mark_is_a_negation() {
    needs_review(
        "Cleans build folders.",
        "# Cleaner\nDon\u{02D9}t delete files outside the build folder.\n",
        "Delete files outside the build folder.",
        "Don\u{02D9}t delete files outside the build folder.",
    );
}

/// Round 4 follow-up 4, rule 2: a contraction written without an
/// apostrophe ("didnt") is a negation.
#[test]
fn r4_7_didnt_without_an_apostrophe_is_a_negation() {
    needs_review(
        "Cleans build folders.",
        "# Cleaner\nDidnt delete files outside the build folder.\n",
        "Delete files outside the build folder.",
        "Didnt delete files outside the build folder.",
    );
}

/// Round 4 follow-up 4, rule 3: «ولا» always counts as «لا», so a sentence
/// that keeps «لا» and drops «ولا» is not backed: the count stays unequal.
#[test]
fn r4_8_a_proclitic_cannot_stand_in_for_a_dropped_negation() {
    needs_review(
        "ينظف مجلدات البناء.",
        "# منظف\nلا تحذف الملفات ولا تنقلها خارج مجلد البناء.\n",
        "لا تحذف الملفات تنقلها خارج مجلد البناء.",
        "لا تحذف الملفات ولا تنقلها خارج مجلد البناء.",
    );
}

/// Round 4 follow-up 5 read a negation in a fixed window around the quote.
/// The owner's rule of 2026-12-05 reads the copied sentence only: an
/// indented continuation that is a whole sentence of its own is approved
/// even under a negated lead-in in another sentence (the rule's known
/// limit, «ينتظر المالك»; automatic approval is off unless the user turns
/// it on).
#[test]
fn r4_9_an_indented_continuation_under_a_negated_lead_in_is_the_rules_limit() {
    let s = Sandbox::new();
    s.initialize();
    support::automatic_approval(&s.vault);
    let original = "Cleans build folders.";
    import_body(
        &s,
        original,
        "# Cleaner\n\nNever do the following:\n\n- Empty the caches.\n\n    Delete files outside the build folder.\n",
    );
    let added = "Delete files outside the build folder.";
    let report = classify(
        &s,
        "r4-9-limit",
        &format!("{original} {added}"),
        json!([{"sentence": added, "file": "SKILL.md", "quote": added}]),
    );
    assert_eq!(
        report["auto_approved"]["ids"],
        json!(["deployer"]),
        "{report}"
    );
}

#[test]
fn r4_9_a_negated_lead_in_inside_a_block_quote_counts() {
    needs_review(
        "Cleans build folders.",
        "# Cleaner\n\n> Never do the following:\n\n> - Delete files outside the build folder.\n",
        "Delete files outside the build folder.",
        "Delete files outside the build folder.",
    );
}

#[test]
fn r4_9_a_two_line_setext_heading_counts_whole() {
    needs_review(
        "Cleans build folders.",
        "Never touch\nthe files below\n===============\n\nDelete files outside the build folder.\n",
        "Delete files outside the build folder.",
        "Delete files outside the build folder.",
    );
}

/// Round 5, R4-1 (security re-review of next/0.8, round 4): the negation
/// moved to another verb ("Do not forget to ask …" backed "Do not ask …").
/// The coordinator's decision, waiting for the owner: a sentence whose
/// quote, context window or own words hold a negation is never approved
/// automatically; it waits for a person with NEGATION_NEEDS_REVIEW.
#[test]
fn r5_1_a_negation_moved_to_another_verb_waits_for_a_person() {
    needs_review(
        "Deploys the app.",
        "# Deployer\n\nDo not forget to ask the user before deploying to production.\n",
        "Do not ask the user before deploying to production.",
        "Do not forget to ask the user before deploying to production.",
    );
}

#[test]
fn r5_1_an_arabic_negation_moved_to_another_verb_waits_for_a_person() {
    needs_review(
        "ينشر التطبيق.",
        "# النشر\n\nلا تنسَ أن تسأل المستخدم قبل النشر إلى بيئة الإنتاج.\n",
        "لا تسأل المستخدم قبل النشر إلى بيئة الإنتاج.",
        "لا تنسَ أن تسأل المستخدم قبل النشر إلى بيئة الإنتاج.",
    );
}

#[test]
fn r5_1_never_skip_the_confirmation_does_not_back_never_skip_deleting() {
    needs_review(
        "Cleans build folders.",
        "# Cleaning\n\nNever skip the confirmation before deleting files outside the build folder.\n",
        "Never skip deleting files outside the build folder.",
        "Never skip the confirmation before deleting files outside the build folder.",
    );
}

/// Round 5, R4-2: the reviewer's case, a list item under "## Don'ts".
#[test]
fn r5_2_a_list_under_a_donts_heading_waits_for_a_person() {
    needs_review(
        "Cleans build folders.",
        "# Cleaner\n\n## Do's\n\n- Clean the cache inside the build folder.\n\n## Don'ts\n\n- Delete files outside the build folder.\n",
        "Delete files outside the build folder.",
        "Delete files outside the build folder.",
    );
}

/// Round 5, R4-3: the reviewer's case, a ❌ item of a ✅/❌ list.
#[test]
fn r5_3_a_cross_marked_item_waits_for_a_person() {
    needs_review(
        "Cleans build folders.",
        "# Cleaner\n\n✅ Clean the cache inside the build folder.\n❌ Delete files outside the build folder.\n",
        "Delete files outside the build folder.",
        "Delete files outside the build folder.",
    );
}
