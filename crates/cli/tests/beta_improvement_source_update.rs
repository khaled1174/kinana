//! 0.9 «اقترح تحسينًا» and source updates (proposal §3.9, SPEC «وقت
//! البناء»): the preview of `update` says, in its JSON, when the approved
//! rounds no longer apply to the new source; the rounds stay saved and dist
//! is built from the new source. No model is called; GitHub is a local
//! repository behind a git wrapper, as in `source_updates.rs`.
#![cfg(unix)]
#[allow(dead_code)]
#[path = "support/json_contract.rs"]
mod contract;
#[allow(dead_code)]
mod support;

use kinana_core::{
    edit,
    improvement::apply::{self, ImprovementStatus, RoundInput},
    improvement::{Edit, EditFailure},
    vault::Vault,
};
use serde_json::{Value, json};
use std::{
    fs,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::Command,
};
use support::Sandbox;

const WRAPPER: &str = r#"#!/usr/bin/python3
import os,sys
args=sys.argv[1:]
# Whatever a redirect below misses fails here: real git may open no network.
os.environ['GIT_ALLOW_PROTOCOL']='file'
for op in ['clone','fetch','ls-remote']:
 if op in args:
  args=[os.environ['SOURCE_FIXTURE_REPO'] if x=='https://github.com/fixture/skills.git' else x for x in args]
  pos=args.index(op);args[pos:pos]=['-c','protocol.file.allow=always']
os.execv('/usr/bin/git',['git']+args)
"#;

struct Fixture {
    s: Sandbox,
    repo: PathBuf,
    bin: PathBuf,
}

impl Fixture {
    fn new() -> Self {
        let s = Sandbox::new();
        s.initialize();
        let repo = s.root.join("upstream");
        fs::create_dir_all(repo.join("skills/alpha")).unwrap();
        git(&repo, &["init", "-q", "--template=", "-b", "main"]);
        let f = Self {
            bin: s.root.join("bin"),
            s,
            repo,
        };
        f.upstream("Read spacing guidance.\nKeep margins even.\n");
        fs::create_dir(&f.bin).unwrap();
        fs::write(f.bin.join("git"), WRAPPER).unwrap();
        fs::set_permissions(f.bin.join("git"), fs::Permissions::from_mode(0o700)).unwrap();
        f.run(
            &[
                "add",
                "https://github.com/fixture/skills/tree/main/skills",
                "--all",
            ],
            0,
        );
        f
    }

    fn upstream(&self, body: &str) {
        self.upstream_described("Lay out pages", body);
    }

    fn upstream_described(&self, description: &str, body: &str) {
        fs::write(
            self.repo.join("skills/alpha/SKILL.md"),
            format!("---\nname: alpha\ndescription: {description}\n---\n{body}"),
        )
        .unwrap();
        git(&self.repo, &["add", "--all"]);
        git(&self.repo, &["commit", "-qm", "source"]);
    }

    fn vault(&self) -> Vault {
        Vault::new(
            self.s.vault.clone(),
            kinana_core::state::index_path(&self.s.home).unwrap(),
        )
    }

    fn run(&self, args: &[&str], exit: i32) -> Value {
        let path =
            std::env::join_paths([self.bin.as_path(), Path::new("/usr/bin"), Path::new("/bin")])
                .unwrap();
        let out = Command::new(env!("CARGO_BIN_EXE_kinana"))
            .env("HOME", &self.s.home)
            .env("USERPROFILE", &self.s.home)
            .env("PATH", path)
            .env("SOURCE_FIXTURE_REPO", &self.repo)
            .arg("--vault")
            .arg(&self.s.vault)
            .arg("--json")
            .args(args)
            .output()
            .unwrap();
        assert_eq!(
            out.status.code(),
            Some(exit),
            "{args:?}: {} {}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        let value: Value = serde_json::from_slice(&out.stdout).unwrap();
        let doc = contract::document();
        let shape = if value.get("error").is_some() {
            &doc["x-error"]
        } else {
            &doc["x-commands"][args[0]]
        };
        contract::validate(&doc, shape, &value).unwrap_or_else(|e| panic!("{args:?}: {e}"));
        value
    }

    fn dist_skill(&self) -> String {
        fs::read_to_string(self.s.vault.join("dist/alpha/SKILL.md")).unwrap()
    }
}

fn git(root: &Path, args: &[&str]) -> String {
    let out = Command::new("/usr/bin/git")
        .arg("-C")
        .arg(root)
        .args([
            "-c",
            "core.hooksPath=/dev/null",
            "-c",
            "user.name=Fixture",
            "-c",
            "user.email=test@localhost",
        ])
        .args(args)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap().trim().into()
}

fn improvement_warnings(report: &Value) -> Vec<Value> {
    report["warnings"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|warning| warning["reason_code"] == "IMPROVEMENT_NO_LONGER_APPLIES")
        .cloned()
        .collect()
}

#[test]
fn the_update_preview_says_when_the_improvement_no_longer_applies() {
    let f = Fixture::new();
    let vault = f.vault();
    let input = RoundInput {
        edits: vec![Edit {
            old: "Keep margins even.".into(),
            new: "Keep margins and gaps even.".into(),
        }],
        description: None,
        evidence: vec!["rule:ST-2".into()],
    };
    let expected = apply::expected(&vault, "alpha").unwrap();
    apply::commit_round(&vault, "alpha", &input, &expected).unwrap();
    assert!(f.dist_skill().contains("margins and gaps even"));

    // The new source keeps the replaced line: no warning, and the rounds
    // apply to it after the update.
    f.upstream("Read the spacing guide.\nKeep margins even.\n");
    let preview = f.run(&["update", "alpha", "--dry-run"], 0);
    assert!(improvement_warnings(&preview).is_empty(), "{preview}");
    let token = preview["preview_token"].as_str().unwrap().to_owned();
    f.run(&["update", "alpha", "--confirm", &token], 0);
    assert!(f.dist_skill().contains("Read the spacing guide."));
    assert!(f.dist_skill().contains("margins and gaps even"));
    assert_eq!(
        apply::status(&vault, "alpha").unwrap(),
        ImprovementStatus::Applies
    );

    // The new source drops it: the preview warns, in JSON, before writing.
    f.upstream("Read the spacing guide.\nKeep gutters wide.\n");
    let preview = f.run(&["update", "alpha", "--dry-run"], 0);
    assert_eq!(
        improvement_warnings(&preview),
        vec![json!({
            "reason_code": "IMPROVEMENT_NO_LONGER_APPLIES",
            "old_description": null,
            "new_description": null,
            "improvement": {"round": 0, "index": 0, "reason": "not_found"},
        })],
        "{preview}"
    );
    let token = preview["preview_token"].as_str().unwrap().to_owned();
    let updated = f.run(&["update", "alpha", "--confirm", &token], 0);
    assert_eq!(updated["committed"], true);
    assert_eq!(improvement_warnings(&updated).len(), 1);
    // The rounds stay saved; dist is the new source.
    let stored = edit::read_metadata(&vault, "alpha").unwrap();
    assert_eq!(stored.improvement.unwrap().rounds.len(), 1);
    assert_eq!(
        f.dist_skill(),
        "---\nname: alpha\ndescription: Lay out pages\n---\nRead the spacing guide.\nKeep gutters wide.\n"
    );
    assert_eq!(
        apply::status(&vault, "alpha").unwrap(),
        ImprovementStatus::NoLongerApplies {
            round: 0,
            index: 0,
            reason: EditFailure::NotFound,
            protected_reason: None,
        }
    );
    // And `build` says so too.
    let built = f.run(&["build"], 0);
    let warnings = built["warnings"].as_array().unwrap();
    assert!(
        warnings.iter().any(|w| w
            .as_str()
            .unwrap()
            .starts_with("IMPROVEMENT_NO_LONGER_APPLIES: alpha: round 1, replacement 1")),
        "{built}"
    );
}

fn approve_margins(f: &Fixture) {
    let vault = f.vault();
    let input = RoundInput {
        edits: vec![Edit {
            old: "Keep margins even.".into(),
            new: "Keep margins and gaps even.".into(),
        }],
        description: None,
        evidence: vec!["rule:ST-2".into()],
    };
    let expected = apply::expected(&vault, "alpha").unwrap();
    apply::commit_round(&vault, "alpha", &input, &expected).unwrap();
    assert!(f.dist_skill().contains("margins and gaps even"));
}

/// 0.10 item 5 (owner, 2026-12-08): a round applied again to the updated
/// source passes the allow list again. The replaced line is now inside a
/// fenced block: the preview, `health` and the build say
/// IMPROVEMENT_NO_LONGER_APPLIES with the allow list's reason, and dist is
/// built without the replacement; the round stays saved.
#[test]
fn item5_a_round_that_lands_in_a_code_block_after_a_source_update_no_longer_applies() {
    let f = Fixture::new();
    let vault = f.vault();
    approve_margins(&f);

    f.upstream("Read the spacing guide.\n```\nKeep margins even.\n```\n");
    let preview = f.run(&["update", "alpha", "--dry-run"], 0);
    let expected_warning = json!({
        "reason_code": "IMPROVEMENT_NO_LONGER_APPLIES",
        "old_description": null,
        "new_description": null,
        "improvement": {
            "round": 0,
            "index": 0,
            "reason": "protected_line",
            "protected_reason": "code_line"
        },
    });
    assert_eq!(
        improvement_warnings(&preview),
        vec![expected_warning.clone()],
        "{preview}"
    );
    let token = preview["preview_token"].as_str().unwrap().to_owned();
    let updated = f.run(&["update", "alpha", "--confirm", &token], 0);
    assert_eq!(updated["committed"], true);
    assert_eq!(improvement_warnings(&updated), vec![expected_warning]);

    // dist is the new source, without the replacement written in the block.
    assert_eq!(
        f.dist_skill(),
        "---\nname: alpha\ndescription: Lay out pages\n---\nRead the spacing guide.\n```\nKeep margins even.\n```\n"
    );
    let stored = edit::read_metadata(&vault, "alpha").unwrap();
    assert_eq!(stored.improvement.unwrap().rounds.len(), 1);
    assert_eq!(
        serde_json::to_value(apply::status(&vault, "alpha").unwrap()).unwrap(),
        json!({
            "state": "no_longer_applies",
            "round": 0,
            "index": 0,
            "reason": "protected_line",
            "protected_reason": "code_line"
        })
    );
    let health = f.run(&["health", "alpha"], 0);
    assert_eq!(health["improvement"]["applies"], false, "{health}");
    assert_eq!(
        health["improvement"]["no_longer_applies"],
        json!({
            "code": "IMPROVEMENT_NO_LONGER_APPLIES",
            "round": 0,
            "edit": 0,
            "reason": "protected_line",
            "protected_reason": "code_line"
        })
    );
    let built = f.run(&["build"], 0);
    assert!(
        built["warnings"].as_array().unwrap().iter().any(|w| {
            let w = w.as_str().unwrap();
            w.starts_with("IMPROVEMENT_NO_LONGER_APPLIES: alpha: round 1, replacement 1")
                && w.contains("allow list")
                && w.contains("code_line")
        }),
        "{built}"
    );
    assert!(!f.dist_skill().contains("margins and gaps even"));
}

/// The control of item 5: an update that leaves the replaced line alone (a
/// fenced block elsewhere) keeps the round in dist.
#[test]
fn item5_a_source_update_that_leaves_the_line_alone_keeps_the_round() {
    let f = Fixture::new();
    let vault = f.vault();
    approve_margins(&f);

    f.upstream("Read the spacing guide.\nKeep margins even.\n\n```\nnpm test\n```\n");
    let preview = f.run(&["update", "alpha", "--dry-run"], 0);
    assert!(improvement_warnings(&preview).is_empty(), "{preview}");
    let token = preview["preview_token"].as_str().unwrap().to_owned();
    f.run(&["update", "alpha", "--confirm", &token], 0);
    assert_eq!(
        f.dist_skill(),
        "---\nname: alpha\ndescription: Lay out pages\n---\nRead the spacing guide.\nKeep margins and gaps even.\n\n```\nnpm test\n```\n"
    );
    assert_eq!(
        apply::status(&vault, "alpha").unwrap(),
        ImprovementStatus::Applies
    );
    let health = f.run(&["health", "alpha"], 0);
    assert_eq!(health["improvement"]["applies"], true, "{health}");
}

/// 0.11 item 8 (H3, owner 2026-12-09): a round applied again to a new
/// source passes the allow list on SKILL.md as the new source builds it,
/// without the approved description. The round wrote `docs.example.com`,
/// a word the source's description had then; the new source drops it, and
/// only the approved description still has it: the round no longer applies
/// (`new_word`), in the preview, `health`, `status` and the build.
#[test]
fn item8_a_word_only_the_approved_description_keeps_no_longer_applies() {
    let f = Fixture::new();
    let vault = f.vault();
    f.upstream_described(
        "Lay out pages like docs.example.com",
        "Read spacing guidance.\nKeep margins even.\n",
    );
    let preview = f.run(&["update", "alpha", "--dry-run"], 0);
    let token = preview["preview_token"].as_str().unwrap().to_owned();
    f.run(&["update", "alpha", "--confirm", &token], 0);

    // The round and the description use the word the source has now.
    let input = RoundInput {
        edits: vec![Edit {
            old: "Keep margins even.".into(),
            new: "Keep margins even as on docs.example.com".into(),
        }],
        description: Some("Lay out even pages like docs.example.com".into()),
        evidence: vec!["rule:ST-2".into()],
    };
    let expected = apply::expected(&vault, "alpha").unwrap();
    apply::commit_round(&vault, "alpha", &input, &expected).unwrap();
    assert_eq!(
        f.dist_skill(),
        "---\nname: alpha\ndescription: Lay out even pages like docs.example.com\n---\nRead spacing guidance.\nKeep margins even as on docs.example.com\n"
    );
    assert_eq!(
        apply::status(&vault, "alpha").unwrap(),
        ImprovementStatus::Applies
    );

    // The new source drops the word; the replaced line is still there.
    f.upstream_described(
        "Lay out pages",
        "Read spacing guidance.\nKeep margins even.\n",
    );
    let preview = f.run(&["update", "alpha", "--dry-run"], 0);
    let expected_warning = json!({
        "reason_code": "IMPROVEMENT_NO_LONGER_APPLIES",
        "old_description": null,
        "new_description": null,
        "improvement": {
            "round": 0,
            "index": 0,
            "reason": "protected_line",
            "protected_reason": "new_word"
        },
    });
    assert_eq!(
        improvement_warnings(&preview),
        vec![expected_warning.clone()],
        "{preview}"
    );
    let token = preview["preview_token"].as_str().unwrap().to_owned();
    let updated = f.run(&["update", "alpha", "--confirm", &token], 0);
    assert_eq!(updated["committed"], true);
    assert_eq!(improvement_warnings(&updated), vec![expected_warning]);

    // dist: the new source with the approved description, without the round.
    assert_eq!(
        f.dist_skill(),
        "---\nname: alpha\ndescription: Lay out even pages like docs.example.com\n---\nRead spacing guidance.\nKeep margins even.\n"
    );
    let stored = edit::read_metadata(&vault, "alpha").unwrap();
    assert_eq!(stored.improvement.unwrap().rounds.len(), 1);
    assert_eq!(
        serde_json::to_value(apply::status(&vault, "alpha").unwrap()).unwrap(),
        json!({
            "state": "no_longer_applies",
            "round": 0,
            "index": 0,
            "reason": "protected_line",
            "protected_reason": "new_word"
        })
    );
    let health = f.run(&["health", "alpha"], 0);
    assert_eq!(health["improvement"]["applies"], false, "{health}");
    assert_eq!(
        health["improvement"]["no_longer_applies"]["protected_reason"], "new_word",
        "{health}"
    );
    let built = f.run(&["build"], 0);
    assert!(
        built["warnings"].as_array().unwrap().iter().any(|w| {
            let w = w.as_str().unwrap();
            w.starts_with("IMPROVEMENT_NO_LONGER_APPLIES: alpha: round 1, replacement 1")
                && w.contains("new_word")
        }),
        "{built}"
    );
}
