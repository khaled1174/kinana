//! 0.10 item 7 (owner, 2026-12-08): a command Claude Code runs when it loads
//! a skill (`` !`…` `` and ```` ```! ````) is a strong finding in the general
//! audit, from end to end: `add` stores it in the vault copy's metadata with
//! rules version 7 (8 since 0.11), `show` reads it back, a risky activation names it, and
//! an audit stored by the 0.9 rules (6) is counted as older and raised by
//! `refresh-audit`.
#[allow(dead_code)]
mod support;

use serde_json::Value;
use std::fs;
use support::Sandbox;

fn json(s: &Sandbox, args: &[&str], exit: i32) -> Value {
    let output = s.run(&[args, &["--json"]].concat());
    assert_eq!(
        output.status.code(),
        Some(exit),
        "{args:?}\n{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).unwrap()
}

fn dynamic(details: &Value) -> Vec<&Value> {
    details
        .as_array()
        .unwrap()
        .iter()
        .filter(|d| d["rule"] == "dynamic_context")
        .collect()
}

#[test]
fn a_command_claude_code_runs_at_load_is_risky_from_add_to_activation() {
    let s = Sandbox::new();
    s.initialize();
    let source = s.root.join("source-loader");
    fs::create_dir(&source).unwrap();
    fs::write(
        source.join("SKILL.md"),
        "---\nname: loader\ndescription: Summarize a pull request\n---\n\
         ## Pull request context\n- PR diff: !`gh pr diff`\n\n\
         ## Environment\n```!\nnode --version\n```\n",
    )
    .unwrap();
    json(&s, &["add", source.to_str().unwrap(), "--allow-risky"], 0);

    // The vault copy's metadata holds the finding and the new version.
    let meta = fs::read_to_string(s.vault.join("meta/loader.toml")).unwrap();
    let stored: toml::Value = toml::from_str(&meta).unwrap();
    let audit = &stored["audit"];
    assert_eq!(audit["rules_version"].as_integer(), Some(8), "{meta}");
    assert_eq!(audit["level"].as_str(), Some("risky"), "{meta}");
    let lines = audit["details"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|d| d["rule"].as_str() == Some("dynamic_context"))
        .map(|d| d["line"].as_integer().unwrap())
        .collect::<Vec<_>>();
    assert_eq!(lines, [6, 9], "{meta}");

    // `show` reads it back as stored: rule, reason code, place and excerpt.
    let shown = json(&s, &["show", "loader"], 0);
    let audit = &shown["metadata"]["audit"];
    assert_eq!(audit["rules_version"], 8, "{audit}");
    assert_eq!(audit["level"], "risky");
    let found = dynamic(&audit["details"]);
    assert_eq!(found.len(), 2, "{audit}");
    for (finding, line, excerpt) in [
        (found[0], 6, "- PR diff: !`gh pr diff`"),
        (found[1], 9, "```!"),
    ] {
        assert_eq!(finding["strength"], "strong");
        assert_eq!(finding["level"], "risky");
        assert_eq!(finding["reason_code"], "AUDIT_DYNAMIC_CONTEXT_STRONG");
        assert_eq!(finding["path"], "SKILL.md");
        assert_eq!(finding["line"], line);
        assert_eq!(finding["excerpt"], excerpt);
    }

    // A risky activation names it (the CLI's structured locations).
    let project = s.root.join("project");
    fs::create_dir(&project).unwrap();
    let denied = json(
        &s,
        &[
            "use",
            "loader",
            "--project",
            project.to_str().unwrap(),
            "--agent",
            "claude",
            "--dry-run",
        ],
        2,
    );
    assert_eq!(
        denied["error"]["code"],
        "RISKY_ACTIVATION_REQUIRES_CONFIRMATION"
    );
    let named = dynamic(&denied["error"]["activation_preview"]["risky"][0]["details"]);
    assert_eq!(named.len(), 2, "{denied}");

    // Nothing is older under the current rules.
    let refresh = json(&s, &["refresh-audit"], 0);
    assert_eq!(refresh["rules_version"], 8, "{refresh}");
    assert_eq!(refresh["older"], 0, "{refresh}");

    // An audit the 0.9 rules stored for the same skill (version 6, clean)
    // is older, and its re-audit raises it to risky.
    let mut old = stored.clone();
    let audit = old["audit"].as_table_mut().unwrap();
    audit.insert("rules_version".into(), toml::Value::Integer(6));
    audit.insert("level".into(), toml::Value::String("clean".into()));
    audit.insert("details".into(), toml::Value::Array(vec![]));
    audit.insert("findings".into(), toml::Value::Array(vec![]));
    fs::write(
        s.vault.join("meta/loader.toml"),
        toml::to_string(&old).unwrap(),
    )
    .unwrap();
    let committed = std::process::Command::new("git")
        .arg("-C")
        .arg(&s.vault)
        .args([
            "-c",
            "user.name=Kinana Test",
            "-c",
            "user.email=kinana-test@example.invalid",
            "commit",
            "-qam",
            "an audit stored by the 0.9 rules",
        ])
        .status()
        .unwrap();
    assert!(committed.success());
    let refresh = json(&s, &["refresh-audit"], 2);
    assert_eq!(refresh["older"], 1, "{refresh}");
    assert_eq!(refresh["raised"][0]["id"], "loader", "{refresh}");
    assert_eq!(refresh["raised"][0]["from"], "clean");
    assert_eq!(refresh["raised"][0]["to"], "risky");
}

/// 0.11 item 10 (owner, 2026-12-09): `` `$1! `` is no longer counted, so an
/// audit the 0.10 rules (7) stored as risky for it is older, and the
/// `refresh-audit` preview names the skill as lowered to clean before
/// anything is written; a skill with case 2 (```` ```$1! ```` at the start
/// of a line) stays risky.
#[test]
fn an_audit_stored_by_the_010_rules_is_lowered_for_a_placeholder_no_longer_counted() {
    let s = Sandbox::new();
    s.initialize();
    for (id, body) in [
        ("inline", "Use `$1! now\n"),
        ("fenced", "Steps:\n```$1!\nid\n```\n"),
    ] {
        let source = s.root.join(format!("source-{id}"));
        fs::create_dir(&source).unwrap();
        fs::write(
            source.join("SKILL.md"),
            format!("---\nname: {id}\ndescription: Run a step\n---\n{body}"),
        )
        .unwrap();
        json(&s, &["add", source.to_str().unwrap(), "--allow-risky"], 0);
    }
    let shown = json(&s, &["show", "inline"], 0);
    assert_eq!(shown["metadata"]["audit"]["level"], "clean", "{shown}");
    let shown = json(&s, &["show", "fenced"], 0);
    assert_eq!(shown["metadata"]["audit"]["level"], "risky", "{shown}");
    assert_eq!(dynamic(&shown["metadata"]["audit"]["details"]).len(), 1);

    // What the 0.10 rules stored for both: risky, version 7.
    for id in ["inline", "fenced"] {
        let path = s.vault.join(format!("meta/{id}.toml"));
        let mut meta: toml::Value = toml::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        let audit = meta["audit"].as_table_mut().unwrap();
        audit.insert("rules_version".into(), toml::Value::Integer(7));
        audit.insert("level".into(), toml::Value::String("risky".into()));
        fs::write(&path, toml::to_string(&meta).unwrap()).unwrap();
    }
    let committed = std::process::Command::new("git")
        .arg("-C")
        .arg(&s.vault)
        .args([
            "-c",
            "user.name=Kinana Test",
            "-c",
            "user.email=kinana-test@example.invalid",
            "commit",
            "-qam",
            "audits stored by the 0.10 rules",
        ])
        .status()
        .unwrap();
    assert!(committed.success());
    let before = fs::read(s.vault.join("meta/inline.toml")).unwrap();
    let refresh = json(&s, &["refresh-audit"], 2);
    assert_eq!(refresh["rules_version"], 8, "{refresh}");
    assert_eq!(refresh["older"], 2, "{refresh}");
    assert_eq!(
        refresh["lowered"],
        serde_json::json!([{"id": "inline", "from": "risky", "to": "clean"}]),
        "{refresh}"
    );
    assert_eq!(refresh["raised"], serde_json::json!([]), "{refresh}");
    assert_eq!(fs::read(s.vault.join("meta/inline.toml")).unwrap(), before);
}
