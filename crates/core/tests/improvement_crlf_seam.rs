//! 0.9 «اقترح تحسينًا», N1 of the security re-review (round 2, on 12388e1):
//! a replacement whose `old` takes the line feed of a CRLF line ending
//! leaves a carriage return alone in the body, though `new` holds none.
//! The check names it and the approval writes nothing. No model is called.
mod support;

use kinana_core::{
    ImportOptions, build, import,
    improvement::Edit,
    improvement::apply::{self, RoundInput},
    improvement::check::{self, Evidence, ProposedEdit, Reply, Target},
    vault::Vault,
};
use std::fs;

const ID: &str = "drafts";

fn crlf_vault() -> (std::path::PathBuf, Vault) {
    let root = support::temp_dir().unwrap();
    let vault = Vault::new(root.join("vault"), root.join("state/index.db"));
    vault.init(false).unwrap();
    let source = root.join("source");
    fs::create_dir(&source).unwrap();
    let body = "# Drafts\r\n\r\nWrite a draft.\r\nRun the tests.\r\nKeep it short.\r\n";
    fs::write(
        source.join("SKILL.md"),
        format!("---\r\nname: {ID}\r\ndescription: Write drafts.\r\n---\r\n{body}"),
    )
    .unwrap();
    import::add(
        &vault,
        source.to_str().unwrap(),
        &root.join("scratch"),
        &ImportOptions::default(),
    )
    .unwrap();
    build::build(&vault, &[], false).unwrap();
    (root, vault)
}

fn reply(old: &str, new: &str) -> Reply {
    Reply {
        edits: vec![ProposedEdit {
            old: old.into(),
            new: new.into(),
            evidence: vec![Evidence::Rule {
                rule: "ST-1".into(),
            }],
        }],
        description: None,
        summary: "Say it plainly.".into(),
    }
}

fn round(old: &str, new: &str) -> RoundInput {
    RoundInput {
        edits: vec![Edit {
            old: old.into(),
            new: new.into(),
        }],
        description: None,
        evidence: vec!["rule:ST-1".into()],
    }
}

#[test]
fn n1_a_line_feed_taken_from_crlf_is_a_hidden_character() {
    let (root, vault) = crlf_vault();
    let dist = vault.root.join("dist").join(ID).join("SKILL.md");
    let before = fs::read(&dist).unwrap();
    // `old` starts with the line feed of "Write a draft.\r\n"; `new` does not.
    for (old, new) in [
        ("\nRun the tests.", "Run all the tests."),
        ("\nRun the tests.\r\n", ""),
    ] {
        let checked = check::check(&vault, ID, &reply(old, new)).unwrap();
        assert!(!checked.approvable, "{old:?} -> {new:?}");
        assert!(
            checked
                .problems
                .iter()
                .any(|p| p.target == Target::Edit { index: 0 } && p.reason == "hidden_characters"),
            "{:?}",
            checked.problems
        );
        let expected = apply::expected(&vault, ID).unwrap();
        let error = apply::commit_round(&vault, ID, &round(old, new), &expected).unwrap_err();
        assert_eq!(error.code, "DESCRIPTION_INVALID_TEXT", "{error:?}");
        assert_eq!(fs::read(&dist).unwrap(), before, "nothing written");
    }
    // Keeping the line feed, or replacing it with one, stays approvable.
    for (old, new) in [
        ("\nRun the tests.", "\nRun all the tests."),
        ("Run the tests.", "Run all the tests."),
    ] {
        let checked = check::check(&vault, ID, &reply(old, new)).unwrap();
        assert!(
            checked
                .problems
                .iter()
                .all(|p| p.reason != "hidden_characters"),
            "{old:?}: {:?}",
            checked.problems
        );
    }
    let expected = apply::expected(&vault, ID).unwrap();
    let report = apply::commit_round(
        &vault,
        ID,
        &round("\nRun the tests.", "\nRun all the tests."),
        &expected,
    )
    .unwrap();
    assert!(report.committed);
    let written = fs::read_to_string(&dist).unwrap();
    assert!(written.contains("Write a draft.\r\nRun all the tests.\r\n"));
    assert!(
        !written
            .char_indices()
            .any(|(i, c)| c == '\r' && !written[i + 1..].starts_with('\n')),
        "{written:?}"
    );
    let _ = fs::remove_dir_all(&root);
}
