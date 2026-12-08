//! 0.9 (owner, 2026-12-05 after RC2; docs/0.9-plan.md, items the owner
//! added after RC1, 5): `auto_approve_descriptions = false` is written to
//! box.toml explicitly. 0.8 wrote the line only while the approval was on,
//! and 0.7 reads its absence as on, so a vault opened with 0.7 after 0.8
//! approved descriptions automatically again.
//!
//! - A new vault holds the line with `false`.
//! - A vault as 0.8 left it (no line) gets the line, and only that line, in a
//!   commit of its own before the first commit a writer of this version
//!   makes; a later write adds nothing more and `undo` reverts the user's
//!   commit, not the line.
//! - Read commands, previews and `--dry-run` never write it, and `undo` as
//!   the first write reverts the user's commit and records nothing.
//!
//! That the published 0.7 and 0.8 read the line as off is in
//! `beta_auto_approval_explicit.rs` (ignored by default).
#![cfg(unix)]
#[allow(dead_code)]
mod support;

use serde_json::Value;
use std::{fs, process::Command};
use support::Sandbox;

const LINE: &str = "auto_approve_descriptions = false";

fn git(s: &Sandbox, args: &[&str]) -> String {
    let out = Command::new("git")
        .arg("-C")
        .arg(&s.vault)
        // The test sets its own Git identity (owner, 2026-11-30).
        .args([
            "-c",
            "user.name=Kinana Test",
            "-c",
            "user.email=kinana-test@example.invalid",
        ])
        .args(args)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap().trim().to_owned()
}

/// Runs this version with `--json`; returns the exit code and the answer.
fn kinana(s: &Sandbox, args: &[&str]) -> (Option<i32>, Value) {
    let mut all = args.to_vec();
    all.push("--json");
    let out = s.run(&all);
    let value = serde_json::from_slice(&out.stdout).unwrap_or_else(|_| {
        panic!(
            "{args:?}: {} {}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        )
    });
    (out.status.code(), value)
}

fn succeed(s: &Sandbox, args: &[&str]) -> Value {
    let (code, value) = kinana(s, args);
    assert_eq!(code, Some(0), "{args:?}: {value}");
    value
}

fn source(s: &Sandbox, id: &str) -> String {
    let path = s.root.join(format!("source-{id}"));
    fs::create_dir_all(&path).unwrap();
    fs::write(
        path.join("SKILL.md"),
        format!("---\nname: {id}\ndescription: Review API contracts.\n---\n# {id}\n\nCheck every endpoint.\n"),
    )
    .unwrap();
    path.to_str().unwrap().to_owned()
}

/// A bundle file with `alpha`, for `bundle create --file`.
fn bundle_file(s: &Sandbox) -> String {
    let path = s.root.join("pair.toml");
    fs::write(
        &path,
        "name = \"pair\"\ntitle = \"Pair\"\nagents = [\"claude\"]\n\n[[skills]]\nid = \"alpha\"\nrole = \"primary\"\n",
    )
    .unwrap();
    path.to_str().unwrap().to_owned()
}

fn box_toml(s: &Sandbox) -> String {
    fs::read_to_string(s.vault.join("box.toml")).unwrap()
}

fn subjects(s: &Sandbox) -> Vec<String> {
    git(s, &["log", "--format=%s"])
        .lines()
        .map(str::to_owned)
        .collect()
}

/// A vault with one skill, `alpha`, whose box.toml is as 0.8 wrote it: no
/// `auto_approve_descriptions` line while the approval is off. The line is
/// taken out in a commit of the test's own.
fn vault_as_left_by_0_8(s: &Sandbox) -> String {
    s.initialize();
    succeed(s, &["add", &source(s, "alpha")]);
    let text = box_toml(s);
    assert_eq!(text.matches(LINE).count(), 1, "{text}");
    let old: String = text
        .lines()
        .filter(|line| *line != LINE)
        .map(|line| format!("{line}\n"))
        .collect();
    assert!(!old.contains("auto_approve_descriptions"), "{old}");
    fs::write(s.vault.join("box.toml"), &old).unwrap();
    git(s, &["commit", "-qam", "box.toml as 0.8 wrote it"]);
    old
}

/// The automatic approval as this version reads box.toml (the CLI's JSON
/// does not show it; the desktop preview does).
fn auto_approve(s: &Sandbox) -> bool {
    kinana_core::vault::Vault::new(s.vault.clone(), s.home.join(".kinana/index-v2.db"))
        .config()
        .unwrap()
        .auto_approve_descriptions
}

#[test]
fn a_new_vault_records_the_automatic_approval_as_off() {
    let defaults = kinana_core::models::BoxConfig::default();
    assert!(!defaults.auto_approve_descriptions);
    let written = toml::to_string_pretty(&defaults).unwrap();
    assert!(written.lines().any(|line| line == LINE), "{written}");

    let s = Sandbox::new();
    s.initialize();
    let text = box_toml(&s);
    assert_eq!(
        text.lines().filter(|line| *line == LINE).count(),
        1,
        "{text}"
    );
    // Written by `init` in its own commit; nothing else is needed.
    assert_eq!(subjects(&s), ["Initialize Kinana vault"]);
    assert_eq!(git(&s, &["status", "--porcelain"]), "");
    succeed(&s, &["add", &source(&s, "alpha")]);
    assert_eq!(box_toml(&s), text, "a later write changed box.toml");
    assert_eq!(subjects(&s).len(), 2, "{:?}", subjects(&s));
    assert!(!auto_approve(&s));
}

#[test]
fn a_vault_from_0_8_gets_only_the_line_in_its_own_commit_before_the_first_write() {
    let s = Sandbox::new();
    let old = vault_as_left_by_0_8(&s);
    let head = git(&s, &["rev-parse", "HEAD"]);
    // This version reads the missing line as off, as 0.8 did.
    assert!(!auto_approve(&s));

    // Read commands, previews and every `--dry-run` write nothing.
    let other = source(&s, "beta");
    let bundle = bundle_file(&s);
    let reads: &[&[&str]] = &[
        &["list"],
        &["list", "--brief"],
        &["search", "contracts"],
        &["show", "alpha"],
        &["status"],
        &["groups"],
        &["doctor"],
        &["health", "alpha"],
        &["review", "alpha"],
        &["bundle", "list"],
        &["refresh-audit"],
        &["pin", "alpha", "--dry-run"],
        &["category", "alpha", "other", "--dry-run"],
        &["remove", "alpha", "--dry-run"],
        &["classify", "alpha", "--agent", "keywords", "--dry-run"],
        &["add", &other, "--dry-run"],
        &["bundle", "create", "--file", &bundle, "--dry-run"],
        &["refresh-audit", "--dry-run"],
        &["undo", "--dry-run"],
        &["build", "--dry-run"],
    ];
    for args in reads {
        let (code, value) = kinana(&s, args);
        assert!(matches!(code, Some(0..=2)), "{args:?}: {code:?} {value}");
        assert_eq!(box_toml(&s), old, "{args:?} wrote box.toml");
        assert_eq!(git(&s, &["rev-parse", "HEAD"]), head, "{args:?} committed");
        assert_eq!(git(&s, &["status", "--porcelain"]), "", "{args:?}");
    }

    // The first write: the line, in a commit of its own, then the user's.
    let report = succeed(&s, &["pin", "alpha"]);
    assert_eq!(report["committed"], true, "{report}");
    assert_eq!(box_toml(&s), format!("{LINE}\n{old}"));
    assert_eq!(
        subjects(&s)[..3],
        [
            "Set favorite for alpha: true",
            kinana_core::settings::AUTO_APPROVAL_OFF_SUBJECT,
            "box.toml as 0.8 wrote it",
        ]
    );
    assert_eq!(git(&s, &["rev-parse", "HEAD~2"]), head);
    // Kinana's Git attributes show box.toml as binary in a diff; compare
    // the committed files instead.
    assert_eq!(
        git(&s, &["diff", "--name-only", "HEAD~2", "HEAD~1"]),
        "box.toml",
        "the commit holds box.toml and nothing else"
    );
    assert_eq!(git(&s, &["show", "HEAD~2:box.toml"]), old.trim_end());
    assert_eq!(
        git(&s, &["show", "HEAD~1:box.toml"]),
        format!("{LINE}\n{old}").trim_end()
    );
    assert_eq!(
        git(&s, &["diff", "--name-only", "HEAD~1", "HEAD"]),
        "meta/alpha.toml"
    );
    assert_eq!(git(&s, &["status", "--porcelain"]), "");
    assert!(!auto_approve(&s));

    // A later write adds nothing to box.toml and no second commit.
    let count = subjects(&s).len();
    succeed(&s, &["pin", "alpha", "--unset"]);
    assert_eq!(subjects(&s).len(), count + 1);
    assert_eq!(box_toml(&s), format!("{LINE}\n{old}"));

    // `undo` reverts the user's commit; the line stays.
    succeed(&s, &["undo"]);
    assert_eq!(box_toml(&s), format!("{LINE}\n{old}"));
    let pinned: toml::Value =
        toml::from_str(&fs::read_to_string(s.vault.join("meta/alpha.toml")).unwrap()).unwrap();
    assert_eq!(pinned["pinned"].as_bool(), Some(true));
}

/// Every writer that commits records the line first, not only `pin`.
#[test]
fn each_committing_writer_records_the_line_first() {
    for case in ["category", "remove", "bundle", "classify"] {
        let s = Sandbox::new();
        let old = vault_as_left_by_0_8(&s);
        let bundle = bundle_file(&s);
        let args: &[&str] = match case {
            "category" => &["category", "alpha", "testing-qa"],
            "remove" => &["remove", "alpha"],
            "bundle" => &["bundle", "create", "--file", &bundle],
            _ => &["classify", "alpha", "--agent", "keywords"],
        };
        let head = git(&s, &["rev-parse", "HEAD"]);
        let (code, value) = kinana(&s, args);
        assert_eq!(code, Some(0), "{args:?}: {value}");
        assert_eq!(box_toml(&s), format!("{LINE}\n{old}"), "{args:?}");
        let log = subjects(&s);
        assert_eq!(
            log[1],
            kinana_core::settings::AUTO_APPROVAL_OFF_SUBJECT,
            "{args:?}: {log:?}"
        );
        assert_eq!(git(&s, &["rev-parse", "HEAD~2"]), head, "{args:?}: {log:?}");
        assert_eq!(
            git(&s, &["diff", "--name-only", "HEAD~2", "HEAD~1"]),
            "box.toml",
            "{args:?}"
        );
        assert_eq!(git(&s, &["status", "--porcelain"]), "", "{args:?}");
    }
}

/// `undo` as the first write from this version reverts the user's last
/// commit and records nothing: a commit of the line before it would be
/// what it reverts.
#[test]
fn undo_as_the_first_write_reverts_the_user_s_commit_and_records_nothing() {
    let s = Sandbox::new();
    let old = vault_as_left_by_0_8(&s);
    // A favorite set the way 0.8 commits it.
    let meta = s.vault.join("meta/alpha.toml");
    let mut value: toml::Value = toml::from_str(&fs::read_to_string(&meta).unwrap()).unwrap();
    value
        .as_table_mut()
        .unwrap()
        .insert("pinned".into(), toml::Value::Boolean(true));
    fs::write(&meta, toml::to_string_pretty(&value).unwrap()).unwrap();
    git(&s, &["commit", "-qam", "Set favorite for alpha: true"]);
    let count = subjects(&s).len();

    succeed(&s, &["undo"]);
    assert_eq!(box_toml(&s), old, "undo wrote box.toml");
    let log = subjects(&s);
    assert_eq!(log.len(), count + 1, "{log:?}");
    assert!(
        !log.iter()
            .any(|subject| subject == kinana_core::settings::AUTO_APPROVAL_OFF_SUBJECT),
        "{log:?}"
    );
    let value: toml::Value = toml::from_str(&fs::read_to_string(&meta).unwrap()).unwrap();
    assert_ne!(
        value.get("pinned").and_then(toml::Value::as_bool),
        Some(true)
    );
    // The next write records it.
    succeed(&s, &["pin", "alpha"]);
    assert_eq!(box_toml(&s), format!("{LINE}\n{old}"));
}

/// The line is the first of the file: a key at the top is a top-level key
/// whatever tables follow, and the file parses to the same settings.
#[test]
fn the_line_keeps_every_other_setting() {
    let s = Sandbox::new();
    let old = vault_as_left_by_0_8(&s);
    // A table after the top-level keys, as a saved Claude choice leaves it.
    let old = format!("{old}\n[classification_claude]\nmodel = \"sonnet\"\neffort = \"high\"\n");
    fs::write(s.vault.join("box.toml"), &old).unwrap();
    git(&s, &["commit", "-qam", "a Claude choice as 0.8 saved it"]);
    let before: toml::Value = toml::from_str(&old).unwrap();
    succeed(&s, &["pin", "alpha"]);
    assert_eq!(box_toml(&s), format!("{LINE}\n{old}"));
    let mut after: toml::Value = toml::from_str(&box_toml(&s)).unwrap();
    assert_eq!(
        after
            .as_table_mut()
            .unwrap()
            .remove("auto_approve_descriptions"),
        Some(toml::Value::Boolean(false))
    );
    assert_eq!(after, before);
}
