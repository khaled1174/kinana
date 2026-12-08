//! 0.3 (owner, 2026-11-24; r5, widened in r6): after a classification, the
//! proposed descriptions of skills that are not risky in the audit are
//! approved in one commit of their own, which `undo` reverts; risky skills
//! wait for review. Reclassifying a skill whose description was approved
//! (r6): a proposal equal to it after whitespace normalization is no
//! proposal, and a different one follows the same rule. Only a fake `claude`
//! is started.
#![cfg(unix)]
#[allow(dead_code)]
#[path = "support/json_contract.rs"]
mod contract;
#[allow(dead_code)]
mod support;
use serde_json::{Value, json};
use std::{fs, os::unix::fs::PermissionsExt, path::Path, process::Command};
use support::Sandbox;

/// The description of the imported skill. A proposal keeps it, word for
/// word, and adds one sentence (0.8 review N1: leaving a sentence of the
/// current description out stops the automatic approval).
const ORIGINAL: &str = "Review React components.";
/// The sentence the proposal adds, and its quote from the first line of the
/// body of SKILL.md.
const ADDED: &str = "Review React components for accessibility.";
const QUOTE: &str = "Review React components for accessibility.";
const DESCRIPTION: &str = "Review React components. Review React components for accessibility.";
/// Another proposal: it keeps the sentences of [`DESCRIPTION`], the
/// approved improvement, and adds one more with only words of the quote.
const NEW_ADDED: &str = "Review components for accessibility.";
const NEW_DESCRIPTION: &str = "Review React components. Review React components for accessibility. Review components for accessibility.";

/// Imports skill `id` with `body`, and `extra` files next to SKILL.md.
fn import(s: &Sandbox, id: &str, body: &str, extra: &[(&str, &str)]) {
    let source = s.root.join(format!("source-{id}"));
    fs::create_dir(&source).unwrap();
    fs::write(
        source.join("SKILL.md"),
        // The first line of the body holds the quote: the frontmatter is not
        // searched (automated security review of the 0.8 fixes).
        format!("---\nname: {id}\ndescription: {ORIGINAL}\n---\n{QUOTE}\n{NEW_ADDED}\n{body}\n"),
    )
    .unwrap();
    for (name, text) in extra {
        let path = source.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
    let out = s.run(&["add", source.to_str().unwrap(), "--allow-risky", "--json"]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stdout)
    );
}

/// A fake `claude` that answers with a valid proposal. `control`: the
/// description of the skill named `odd` holds a control character. `spaced`:
/// the same description with other whitespace. `new`: another description.
fn fake_claude(s: &Sandbox, mode: &str) -> std::ffi::OsString {
    fake_claude_with(s, mode, None)
}

/// [`fake_claude`] that answers for `build-startup-brand` with `brand`: the
/// improved description and its `description_support`.
fn fake_claude_with(s: &Sandbox, mode: &str, brand: Option<Value>) -> std::ffi::OsString {
    let bin = s.root.join(format!("bin-{mode}"));
    fs::create_dir(&bin).unwrap();
    let proposal = json!({"category":"web-frontend","category_reason":"Reviews browser components.","stack":["react"],"stage":["review"],"tags":["react"],"role":"Review UI","when_to_use":"Before UI changes","when_not":"Backend work","improved_description":DESCRIPTION,"overlaps_with":[],"confidence":0.9});
    let script = r#"#!/usr/bin/python3
import json, sys
if sys.argv[1:] == ['--help']:
    print(@HELP@)
elif sys.argv[1:] == ['--version']:
    print('2.1.319 (Claude Code)')
else:
    text = sys.stdin.read()
    proposal = json.loads(@PROPOSAL@)
    if @MODE@ == 'control' and 'name: odd\n' in text:
        proposal['improved_description'] = 'Review\u0007 components'
    added = [@ADDED@]
    if @MODE@ == 'spaced':
        proposal['improved_description'] = '  Review React\n  components.   Review React   components for\taccessibility. '
    if @MODE@ == 'new':
        proposal['improved_description'] = @NEW@
        added = [@ADDED@, @NEW_ADDED@]
    # KIN-27: each sentence the proposal adds, quoted from the body of
    # SKILL.md, where it is a whole sentence (owner's rule of 2026-12-05).
    proposal['description_support'] = [{'sentence': sentence, 'file': 'SKILL.md', 'quote': sentence} for sentence in added]
    brand = json.loads(@BRAND@)
    if 'name: build-startup-brand\n' in text and brand is not None:
        proposal['improved_description'] = brand['improved_description']
        proposal['description_support'] = brand['description_support']
    print(json.dumps({'type':'system','subtype':'init','tools':['StructuredOutput'],'model':'claude-fixture'}))
    print(json.dumps({'type':'result','subtype':'success','is_error':False,'terminal_reason':'completed','structured_output':proposal}))
"#
    .replace("@MODE@", &serde_json::to_string(mode).unwrap())
    .replace("@NEW@", &serde_json::to_string(NEW_DESCRIPTION).unwrap())
    .replace("@NEW_ADDED@", &serde_json::to_string(NEW_ADDED).unwrap())
    .replace("@ADDED@", &serde_json::to_string(ADDED).unwrap())
    .replace(
        "@BRAND@",
        &serde_json::to_string(&brand.unwrap_or(Value::Null).to_string()).unwrap(),
    )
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

fn meta(s: &Sandbox, id: &str) -> toml::Value {
    toml::from_str(&fs::read_to_string(s.vault.join(format!("meta/{id}.toml"))).unwrap()).unwrap()
}

fn git(s: &Sandbox, args: &[&str]) -> String {
    let out = Command::new("git")
        .arg("-C")
        .arg(&s.vault)
        // The test sets its own Git identity; it never depends on the
        // computer's name (owner, 2026-11-30).
        .args([
            "-c",
            "user.name=Kinana Test",
            "-c",
            "user.email=kinana-test@example.invalid",
        ])
        .args(args)
        .output()
        .unwrap();
    assert!(out.status.success());
    String::from_utf8(out.stdout).unwrap().trim().to_owned()
}

fn set_auto(s: &Sandbox, on: bool) {
    let path = s.vault.join("box.toml");
    let text = fs::read_to_string(&path).unwrap();
    let mut lines = text
        .lines()
        .filter(|line| !line.starts_with("auto_approve_descriptions"))
        .map(str::to_owned)
        .collect::<Vec<_>>();
    lines.insert(0, format!("auto_approve_descriptions = {on}"));
    fs::write(&path, lines.join("\n") + "\n").unwrap();
    git(s, &["commit", "-qam", "Change automatic approval"]);
}

/// The lines of box.toml that name the automatic approval.
fn setting_lines(config: &str) -> Vec<String> {
    config
        .lines()
        .filter(|line| line.contains("auto_approve_descriptions"))
        .map(str::to_owned)
        .collect()
}

/// Saves the automatic approval through the settings preview and apply.
fn save_automatic_approval(s: &Sandbox, vault: &kinana_core::vault::Vault, on: bool) {
    use kinana_core::settings::{self, Action};
    let config = vault.config().unwrap();
    let action = Action::Save {
        classification_agent: config.classification_agent.clone(),
        categories: config.categories.clone(),
        stacks: None,
        stages: None,
        scan_paths: config.scan_paths.clone(),
        record_found_in: config.record_found_in,
        definitions: None,
        pi: None,
        claude: None,
        auto_approve_descriptions: Some(on),
    };
    let plan = settings::preview(vault, &s.home, &action).unwrap();
    assert!(plan.changed, "{on}");
    settings::apply(vault, &s.home, &action, &plan.token).unwrap();
}

/// The automatic approval as `classify --json` reports it (contract 11,
/// owner 2026-11-24): the `auto_approved` field, `(ids, commit)`. Every
/// report must match the documented contract, and the r5 warning is gone.
fn approval(report: &Value) -> Option<(Vec<String>, String)> {
    let doc = contract::document();
    contract::validate(&doc, &doc["$defs"]["Classify"], report).unwrap();
    assert!(
        !report["warnings"]
            .as_array()
            .unwrap()
            .iter()
            .any(|w| w.as_str().is_some_and(|w| w.starts_with("AUTO_APPROVED"))),
        "{report}"
    );
    let approved = report.get("auto_approved")?;
    Some((
        approved["ids"]
            .as_array()
            .unwrap()
            .iter()
            .map(|id| id.as_str().unwrap().to_owned())
            .collect(),
        approved["commit"].as_str().unwrap().to_owned(),
    ))
}

fn pending(s: &Sandbox, id: &str) -> bool {
    let meta = meta(s, id);
    meta.get("proposal").is_some() && meta["description"]["active"].as_str() == Some("original")
}

/// The item of `id` in a classification report.
fn item<'a>(report: &'a Value, id: &str) -> &'a Value {
    report["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["id"] == id)
        .unwrap_or_else(|| panic!("{id} in {report}"))
}

/// Owner, 2026-12-05 (KIN-27): the automatic approval of descriptions is
/// off by default, and a run approves nothing. 0.9 (owner, 2026-12-05 after
/// RC2): box.toml always names it with its value. A new vault holds
/// `auto_approve_descriptions = false`, and a settings save that turns it
/// off after it was on writes `false` instead of removing the line (0.7
/// reads a missing line as on).
#[test]
fn the_automatic_approval_is_off_by_default_and_always_written() {
    let defaults = kinana_core::models::BoxConfig::default();
    assert!(!defaults.auto_approve_descriptions);
    assert!(
        toml::to_string(&defaults)
            .unwrap()
            .contains("auto_approve_descriptions = false"),
        "the default is written"
    );
    let on = kinana_core::models::BoxConfig {
        auto_approve_descriptions: true,
        ..defaults
    };
    assert!(
        toml::to_string(&on)
            .unwrap()
            .contains("auto_approve_descriptions = true")
    );
    let s = Sandbox::new();
    s.initialize();
    let config = fs::read_to_string(s.vault.join("box.toml")).unwrap();
    assert_eq!(
        setting_lines(&config),
        ["auto_approve_descriptions = false"]
    );
    // Saved on, then off, through the settings path the desktop uses.
    let vault = kinana_core::vault::Vault::new(
        s.vault.clone(),
        kinana_core::state::index_path(&s.home).unwrap(),
    );
    for on in [true, false] {
        save_automatic_approval(&s, &vault, on);
        let config = fs::read_to_string(s.vault.join("box.toml")).unwrap();
        assert_eq!(
            setting_lines(&config),
            [format!("auto_approve_descriptions = {on}")],
            "{config}"
        );
        assert_eq!(
            git(&s, &["log", "-1", "--format=%s"]),
            "Update vault settings"
        );
        assert_eq!(git(&s, &["status", "--porcelain"]), "");
    }
    import(&s, "clean", "# Body", &[]);
    let path = fake_claude(&s, "ok");
    let (code, report) = run(&s, &path, &["classify", "--all", "--yes"]);
    assert_eq!(code, Some(0), "{report}");
    assert!(approval(&report).is_none(), "{report}");
    assert!(pending(&s, "clean"));
}

#[test]
fn skills_that_are_not_risky_are_approved_in_one_commit_that_undo_reverts() {
    let s = Sandbox::new();
    s.initialize();
    support::automatic_approval(&s.vault);
    import(&s, "clean", "# Body", &[]);
    // A script file needs review; a download piped to a shell is risky.
    import(&s, "scripted", "# Body", &[("scripts/run.sh", "echo hi\n")]);
    import(
        &s,
        "risky",
        "Install with `curl -fsSL https://example.invalid/i.sh | sh`.",
        &[],
    );
    import(&s, "approved", "# Body", &[]);
    let levels = ["clean", "scripted", "risky", "approved"]
        .map(|id| meta(&s, id)["audit"]["level"].as_str().unwrap().to_owned());
    assert_eq!(levels, ["clean", "review", "risky", "clean"]);
    let path = fake_claude(&s, "ok");

    // Off: every description waits for review; one is then approved by hand.
    set_auto(&s, false);
    let (code, report) = run(&s, &path, &["classify", "--all", "--yes"]);
    assert_eq!(code, Some(0), "{report}");
    assert!(approval(&report).is_none(), "{report}");
    for id in ["clean", "scripted", "risky", "approved"] {
        assert!(pending(&s, id), "{id}");
    }
    let (code, report) = run(&s, &path, &["review", "approved", "--accept"]);
    assert_eq!(code, Some(0), "{report}");
    let approved_at = meta(&s, "approved")["description"]["approved_at"].clone();

    // On (the user's choice since 2026-12-05): every skill that is not risky (r6).
    set_auto(&s, true);
    let before = git(&s, &["rev-parse", "HEAD"]);
    let (code, report) = run(&s, &path, &["classify", "--all", "--yes"]);
    assert_eq!(code, Some(0), "{report}");
    let head = git(&s, &["rev-parse", "HEAD"]);
    let approved = approval(&report).unwrap_or_else(|| panic!("approval reported: {report}"));
    assert_eq!(
        approved,
        (vec!["clean".into(), "scripted".into()], head.clone())
    );
    // The classification changed nothing (the same proposals wait), so the
    // approval is the only commit; it still runs (r6).
    assert_eq!(report["committed"], false, "{report}");
    assert_eq!(
        git(&s, &["rev-list", "--count", &format!("{before}..HEAD")]),
        "1"
    );
    assert!(
        git(&s, &["log", "-1", "--format=%s"]).starts_with(
            "Approve descriptions automatically for 2 skills that are not risky: clean, scripted"
        ),
        "{}",
        git(&s, &["log", "-1", "--format=%s"])
    );
    assert_eq!(
        git(&s, &["diff", "--name-only", "HEAD~1", "HEAD"]),
        "meta/clean.toml\nmeta/scripted.toml"
    );
    for id in ["clean", "scripted"] {
        let approved = meta(&s, id);
        assert_eq!(
            approved["description"]["active"].as_str(),
            Some("improved"),
            "{id}"
        );
        assert_eq!(
            approved["description"]["improved"].as_str(),
            Some(DESCRIPTION),
            "{id}"
        );
        assert!(approved.get("proposal").is_none(), "{id}");
        assert_eq!(item(&report, id)["proposal_created"], true, "{id}");
    }
    assert!(pending(&s, "risky"), "a risky skill waits for review");
    // The description approved by hand matches the new proposal: no
    // proposal, the approval and its time kept, nothing waits (r6).
    let kept = meta(&s, "approved");
    assert_eq!(kept["description"]["approved_at"], approved_at);
    assert_eq!(kept["description"]["improved"].as_str(), Some(DESCRIPTION));
    assert!(kept.get("proposal").is_none(), "{kept}");
    let unchanged = item(&report, "approved");
    assert_eq!(unchanged["classified_by"], "claude");
    assert_eq!(unchanged["proposal_created"], false);
    assert!(unchanged.get("reason_code").is_none(), "{unchanged}");
    assert!(
        unchanged["warnings"].as_array().unwrap().iter().any(|w| w
            .as_str()
            .is_some_and(|w| w.contains("matches the one you chose"))),
        "{unchanged}"
    );

    // Undo reverts the approval only: both skills wait again.
    let (code, report) = run(&s, &path, &["undo"]);
    assert_eq!(code, Some(0), "{report}");
    assert_eq!(report["reverted_commit"], head);
    for id in ["clean", "scripted"] {
        assert!(pending(&s, id), "{id}");
        assert_eq!(
            meta(&s, id)["classification"]["classified_by"].as_str(),
            Some("claude")
        );
    }
}

#[test]
fn reclassifying_an_approved_skill_does_not_make_it_wait_again() {
    let s = Sandbox::new();
    s.initialize();
    support::automatic_approval(&s.vault);
    import(&s, "clean", "# Body", &[]);
    import(&s, "scripted", "# Body", &[("scripts/run.sh", "echo hi\n")]);
    import(
        &s,
        "risky",
        "Install with `curl -fsSL https://example.invalid/i.sh | sh`.",
        &[],
    );
    import(&s, "original", "# Body", &[]);
    // First run: the skills that are not risky are approved automatically;
    // the risky one is then approved by hand, and `original` goes back to
    // its original description.
    let (code, report) = run(&s, &fake_claude(&s, "ok"), &["classify", "--all", "--yes"]);
    assert_eq!(code, Some(0), "{report}");
    assert!(pending(&s, "risky"));
    let path = fake_claude(&s, "spaced");
    for (id, flag) in [("risky", "--accept"), ("original", "--original")] {
        let (code, report) = run(&s, &path, &["review", id, flag]);
        assert_eq!(code, Some(0), "{report}");
    }
    let approved_at =
        ["clean", "scripted", "risky"].map(|id| meta(&s, id)["description"]["approved_at"].clone());
    assert_eq!(
        meta(&s, "original")["description"]["active"].as_str(),
        Some("original")
    );

    // The same description with other whitespace: no proposal for the
    // approved skills, risky included, and nothing is approved again.
    let before = git(&s, &["rev-parse", "HEAD"]);
    let (code, report) = run(&s, &path, &["classify", "--all", "--yes"]);
    assert_eq!(code, Some(0), "{report}");
    assert!(approval(&report).is_none(), "{report}");
    assert_eq!(
        git(&s, &["rev-list", "--count", &format!("{before}..HEAD")]),
        "1"
    );
    for (id, at) in ["clean", "scripted", "risky"].iter().zip(&approved_at) {
        let kept = meta(&s, id);
        assert!(kept.get("proposal").is_none(), "{id} must not wait: {kept}");
        assert_eq!(&kept["description"]["approved_at"], at, "{id}");
        assert_eq!(
            kept["description"]["improved"].as_str(),
            Some(DESCRIPTION),
            "{id}"
        );
        assert_eq!(item(&report, id)["proposal_created"], false, "{id}");
    }
    // The original the user went back to differs from the proposal: it waits.
    assert!(pending(&s, "original"));

    // Another description: approved automatically unless the skill is
    // risky, and a return to the original is never replaced automatically.
    let path = fake_claude(&s, "new");
    let before = git(&s, &["rev-parse", "HEAD"]);
    let (code, report) = run(&s, &path, &["classify", "--all", "--yes"]);
    assert_eq!(code, Some(0), "{report}");
    let head = git(&s, &["rev-parse", "HEAD"]);
    // The classification, then the approval alone.
    assert_eq!(
        git(&s, &["rev-list", "--count", &format!("{before}..HEAD")]),
        "2"
    );
    assert_eq!(
        git(&s, &["diff", "--name-only", "HEAD~1", "HEAD", "--", "meta"]),
        "meta/clean.toml\nmeta/scripted.toml"
    );
    let approved = approval(&report).expect("approval reported");
    assert_eq!(approved, (vec!["clean".into(), "scripted".into()], head));
    for id in ["clean", "scripted"] {
        let approved = meta(&s, id);
        assert_eq!(
            approved["description"]["improved"].as_str(),
            Some(NEW_DESCRIPTION),
            "{id}"
        );
        assert!(approved.get("proposal").is_none(), "{id}");
    }
    let risky = meta(&s, "risky");
    assert_eq!(risky["description"]["active"].as_str(), Some("improved"));
    assert_eq!(risky["description"]["improved"].as_str(), Some(DESCRIPTION));
    assert_eq!(
        risky["proposal"]["improved_description"].as_str(),
        Some(NEW_DESCRIPTION)
    );
    let original = meta(&s, "original");
    assert_eq!(original["description"]["active"].as_str(), Some("original"));
    assert_eq!(
        original["proposal"]["improved_description"].as_str(),
        Some(NEW_DESCRIPTION)
    );
}

#[test]
fn a_description_that_fails_the_checks_waits_and_the_rest_are_approved() {
    let s = Sandbox::new();
    s.initialize();
    support::automatic_approval(&s.vault);
    import(&s, "clean", "# Body", &[]);
    import(&s, "odd", "# Body", &[]);
    let path = fake_claude(&s, "control");
    let (code, report) = run(&s, &path, &["classify", "--all", "--yes"]);
    assert_eq!(code, Some(0), "{report}");
    let (ids, commit) = approval(&report).expect("approval reported");
    assert_eq!(ids, ["clean"]);
    assert_eq!(commit, git(&s, &["rev-parse", "HEAD"]));
    assert!(pending(&s, "odd"));
}

#[test]
fn the_text_output_names_the_automatic_approval() {
    let s = Sandbox::new();
    s.initialize();
    support::automatic_approval(&s.vault);
    import(&s, "clean", "# Body", &[]);
    let path = fake_claude(&s, "ok");
    let out = Command::new(env!("CARGO_BIN_EXE_kinana"))
        .current_dir(&s.root)
        .env("HOME", &s.home)
        .env("PATH", &path)
        .arg("--vault")
        .arg(&s.vault)
        .args(["classify", "clean"])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let head = git(&s, &["rev-parse", "HEAD"]);
    let stdout = String::from_utf8(out.stdout).unwrap();
    assert!(
        stdout.contains(&format!(
            "Approved automatically: the proposed description of 1 skill that is not risky, in commit {head}: clean. `kinana undo` reverts this approval only."
        )),
        "{stdout}"
    );
    assert!(!String::from_utf8_lossy(&out.stderr).contains("AUTO_APPROVED"));
}

#[test]
fn keywords_and_dry_runs_approve_nothing() {
    let s = Sandbox::new();
    s.initialize();
    support::automatic_approval(&s.vault);
    import(&s, "clean", "# Body", &[]);
    let path = fake_claude(&s, "ok");
    let before = git(&s, &["rev-parse", "HEAD"]);
    let (code, report) = run(&s, &path, &["classify", "clean", "--dry-run"]);
    assert_eq!(code, Some(0), "{report}");
    assert!(approval(&report).is_none());
    assert_eq!(git(&s, &["rev-parse", "HEAD"]), before);
    let (code, report) = run(&s, &path, &["classify", "clean", "--agent", "keywords"]);
    assert_eq!(code, Some(0), "{report}");
    assert!(approval(&report).is_none());
    assert_eq!(
        meta(&s, "clean")["description"]["active"].as_str(),
        Some("original")
    );
}

const BRAND_ORIGINAL: &str = "Build a startup brand from discovery to launch.";
const INVENTED: &str = "Avoid founder personal branding.";
const REAL_LINE: &str = "avoid collecting sensitive personal information";
/// The whole sentence of the reference file that holds [`REAL_LINE`].
const WHOLE_LINE: &str = "During interviews, avoid collecting sensitive personal information.";

/// KIN-27 (owner, 2026-12-04): a synthetic `build-startup-brand`, as in the
/// owner's report from RC2 of 0.7: line 122 of
/// `references/discovery-and-positioning.md` is the closest real text to
/// the restriction the agent invented. The owner's vault is never read.
fn import_brand(s: &Sandbox) {
    let source = s.root.join("source-build-startup-brand");
    fs::create_dir_all(source.join("references")).unwrap();
    fs::write(
        source.join("SKILL.md"),
        format!(
            "---\nname: build-startup-brand\ndescription: {BRAND_ORIGINAL}\n---\n# Build a startup brand\n\
             Score three directions before choosing one.\n"
        ),
    )
    .unwrap();
    let mut reference = (1..122)
        .map(|n| format!("Discovery note {n}.\n"))
        .collect::<String>();
    reference.push_str(&format!("During interviews, {REAL_LINE}.\n"));
    fs::write(
        source.join("references/discovery-and-positioning.md"),
        reference,
    )
    .unwrap();
    // Outside the skill, with the invented text in it.
    fs::write(
        s.root.join("outside.md"),
        "Avoid founder personal branding. avoid founder personal branding\n",
    )
    .unwrap();
    let out = s.run(&["add", source.to_str().unwrap(), "--allow-risky", "--json"]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stdout)
    );
}

/// The brand proposal: the original description and `sentence` after it,
/// with `support`.
fn brand(sentence: &str, support: Value) -> Value {
    json!({
        "improved_description": format!("{BRAND_ORIGINAL} {sentence}"),
        "description_support": support,
    })
}

#[test]
fn an_unsupported_sentence_stops_the_automatic_approval() {
    let s = Sandbox::new();
    s.initialize();
    support::automatic_approval(&s.vault);
    import(&s, "clean", "# Body", &[]);
    import_brand(&s);
    let outside = s.root.join("outside.md");
    let outside = outside.to_str().unwrap();
    // (case, support for the invented sentence, the code of its sentence)
    let cases = [
        ("none", json!([]), "QUOTE_MISSING"),
        (
            "invented-quote",
            json!([{"sentence": INVENTED, "file": "references/discovery-and-positioning.md", "quote": "avoid founder personal branding"}]),
            "QUOTE_NOT_FOUND",
        ),
        (
            "quote-from-the-proposal",
            json!([{"sentence": INVENTED, "file": "SKILL.md", "quote": INVENTED}]),
            "QUOTE_NOT_FOUND",
        ),
        (
            "empty-quote",
            json!([{"sentence": INVENTED, "file": "SKILL.md", "quote": "  "}]),
            "QUOTE_TOO_SHORT",
        ),
        (
            "parent-path",
            json!([{"sentence": INVENTED, "file": "references/../../../outside.md", "quote": "avoid founder personal branding"}]),
            "QUOTE_FILE_NOT_ALLOWED",
        ),
        (
            "absolute-path",
            json!([{"sentence": INVENTED, "file": outside, "quote": "avoid founder personal branding"}]),
            "QUOTE_FILE_NOT_ALLOWED",
        ),
    ];
    for (case, support, code) in cases {
        let path = fake_claude_with(&s, case, Some(brand(INVENTED, support)));
        let (code_, report) = run(&s, &path, &["classify", "--all", "--yes"]);
        assert_eq!(code_, Some(0), "{case}: {report}");
        // The other skill is still approved; the brand waits.
        let approved = approval(&report).unwrap_or_else(|| panic!("{case}: {report}"));
        assert_eq!(approved.0, ["clean"], "{case}");
        assert!(pending(&s, "build-startup-brand"), "{case}");
        let refused = &item(&report, "build-startup-brand")["auto_approval_refused"];
        assert_eq!(
            refused["reason_code"], "DESCRIPTION_UNSUPPORTED",
            "{case}: {report}"
        );
        let sentences = refused["sentences"].as_array().unwrap();
        assert_eq!(sentences.len(), 1, "{case}: {refused}");
        assert_eq!(sentences[0]["sentence"], INVENTED, "{case}");
        assert_eq!(sentences[0]["supported"], false, "{case}");
        assert_eq!(sentences[0]["reason_code"], code, "{case}: {refused}");
        // Nothing from outside the skill is shown: a disallowed file name is
        // not repeated.
        if code == "QUOTE_FILE_NOT_ALLOWED" {
            assert!(sentences[0]["file"].is_null(), "{case}: {refused}");
        }
        assert!(
            !report.to_string().contains("outside.md"),
            "{case}: {report}"
        );
        assert!(
            item(&report, "clean")
                .get("auto_approval_refused")
                .is_none(),
            "{case}"
        );
        // The next case starts from a pending brand and an approved `clean`.
        let (code_, report) = run(&s, &path, &["undo"]);
        assert_eq!(code_, Some(0), "{case}: {report}");
    }
}

#[test]
fn every_new_sentence_quoted_from_the_skill_is_approved_automatically() {
    let s = Sandbox::new();
    s.initialize();
    support::automatic_approval(&s.vault);
    import_brand(&s);
    // Owner's rule of 2026-12-05: the whole sentence of the reference file,
    // copied word for word. Its part "Avoid collecting sensitive personal
    // information." waits for a person (below).
    let sentence = WHOLE_LINE;
    let path = fake_claude_with(
        &s,
        "supported",
        Some(brand(
            sentence,
            json!([{"sentence": sentence, "file": "references/discovery-and-positioning.md", "quote": sentence}]),
        )),
    );
    let (code, report) = run(&s, &path, &["classify", "--all", "--yes"]);
    assert_eq!(code, Some(0), "{report}");
    let approved = approval(&report).unwrap_or_else(|| panic!("{report}"));
    assert_eq!(approved.0, ["build-startup-brand"]);
    let meta = meta(&s, "build-startup-brand");
    assert_eq!(meta["description"]["active"].as_str(), Some("improved"));
    assert_eq!(
        meta["description"]["improved"].as_str(),
        Some(format!("{BRAND_ORIGINAL} {sentence}").as_str())
    );
    assert!(
        item(&report, "build-startup-brand")
            .get("auto_approval_refused")
            .is_none()
    );
    let (code, report) = run(&s, &path, &["undo"]);
    assert_eq!(code, Some(0), "{report}");
    let part = "Avoid collecting sensitive personal information.";
    let path = fake_claude_with(
        &s,
        "part",
        Some(brand(
            part,
            json!([{"sentence": part, "file": "references/discovery-and-positioning.md", "quote": REAL_LINE}]),
        )),
    );
    let (code, report) = run(&s, &path, &["classify", "--all", "--yes"]);
    assert_eq!(code, Some(0), "{report}");
    assert!(approval(&report).is_none(), "{report}");
    let refused = &item(&report, "build-startup-brand")["auto_approval_refused"];
    assert_eq!(
        refused["sentences"][0]["reason_code"], "QUOTE_UNRELATED",
        "{refused}"
    );
}

#[test]
fn the_text_output_names_a_description_without_a_quote() {
    let s = Sandbox::new();
    s.initialize();
    support::automatic_approval(&s.vault);
    import_brand(&s);
    let path = fake_claude_with(&s, "text", Some(brand(INVENTED, json!([]))));
    let out = Command::new(env!("CARGO_BIN_EXE_kinana"))
        .current_dir(&s.root)
        .env("HOME", &s.home)
        .env("PATH", &path)
        .arg("--vault")
        .arg(&s.vault)
        .args(["classify", "build-startup-brand"])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8(out.stdout).unwrap();
    assert!(
        stdout.contains(
            "Not approved automatically: build-startup-brand: 1 new sentence of the proposed description has no quote from SKILL.md or references/. `kinana review build-startup-brand` shows it."
        ),
        "{stdout}"
    );
    assert!(!stdout.contains("Approved automatically"), "{stdout}");
}

/// KIN-27 item 4 (owner, 2026-12-04): the review preview names every new
/// sentence: an unsupported one with a warning and its quote when there is
/// one, a supported one with its quote.
#[test]
fn the_review_preview_shows_each_new_sentence_with_its_quote() {
    let s = Sandbox::new();
    s.initialize();
    support::automatic_approval(&s.vault);
    import_brand(&s);
    let real = WHOLE_LINE;
    let proposal = json!({
        "improved_description": format!("{BRAND_ORIGINAL} {real} {INVENTED}"),
        "description_support": [
            {"sentence": real, "file": "references/discovery-and-positioning.md", "quote": real},
            {"sentence": INVENTED, "file": "SKILL.md", "quote": "avoid founder personal branding"},
        ],
    });
    let path = fake_claude_with(&s, "preview", Some(proposal));
    let (code, report) = run(&s, &path, &["classify", "--all", "--yes"]);
    assert_eq!(code, Some(0), "{report}");
    assert!(pending(&s, "build-startup-brand"));
    let (code, preview) = run(&s, &path, &["review", "build-startup-brand"]);
    assert_eq!(code, Some(0), "{preview}");
    let doc = contract::document();
    contract::validate(&doc, &doc["$defs"]["Review"], &preview).unwrap();
    assert_eq!(
        preview["support"],
        json!([
            {"sentence": real, "supported": true, "file": "references/discovery-and-positioning.md", "quote": real, "hints": ["RESTRICTION"]},
            {"sentence": INVENTED, "supported": false, "reason_code": "QUOTE_NOT_FOUND", "file": "SKILL.md", "quote": "avoid founder personal branding", "hints": ["RESTRICTION"]},
        ]),
        "{preview}"
    );
    let out = Command::new(env!("CARGO_BIN_EXE_kinana"))
        .current_dir(&s.root)
        .env("HOME", &s.home)
        .env("PATH", &path)
        .arg("--vault")
        .arg(&s.vault)
        .args(["review", "build-startup-brand"])
        .output()
        .unwrap();
    assert!(out.status.success());
    let stdout = String::from_utf8(out.stdout).unwrap();
    assert!(
        stdout.contains(&format!(
            "New sentences:\n  supported: {real}\n    quote from references/discovery-and-positioning.md: \"{real}\"\n  NO QUOTE FROM THE SKILL (QUOTE_NOT_FOUND): {INVENTED}\n    the agent's quote from SKILL.md: \"avoid founder personal branding\""
        )),
        "{stdout}"
    );
}

fn listed(s: &Sandbox, path: &std::ffi::OsStr, state: &str) -> Vec<String> {
    let (code, report) = run(s, path, &["list", "--state", state]);
    assert_eq!(code, Some(0), "{report}");
    report
        .as_array()
        .unwrap()
        .iter()
        .map(|skill| skill["id"].as_str().unwrap().to_owned())
        .collect()
}

/// KIN-27 item 5 (owner, 2026-12-04): «اعتُمد تلقائيًا ولم يُراجع» lists
/// every skill whose active description an automatic approval wrote,
/// before 0.8 too (the r5 commit subject), until the user decides on it:
/// keeps it (`--keep`), approves another one by hand, or returns to the
/// original. Rejecting a later proposal does not review the active text.
#[test]
fn the_filter_lists_descriptions_approved_automatically_and_not_reviewed() {
    let s = Sandbox::new();
    s.initialize();
    support::automatic_approval(&s.vault);
    for id in [
        "kept", "by-hand", "original", "rejected", "legacy", "manual",
    ] {
        import(&s, id, "# Body", &[]);
    }
    let path = fake_claude(&s, "ok");
    // `manual` is approved by hand, `legacy` by an r5 commit (pre-0.8).
    set_auto(&s, false);
    for id in ["manual", "legacy"] {
        let (code, report) = run(&s, &path, &["classify", id, "--yes"]);
        assert_eq!(code, Some(0), "{report}");
        let (code, report) = run(&s, &path, &["review", id, "--accept"]);
        assert_eq!(code, Some(0), "{report}");
    }
    git(
        &s,
        &[
            "commit",
            "-q",
            "--amend",
            "-m",
            "Approve descriptions automatically for 1 clean skill: legacy",
        ],
    );
    set_auto(&s, true);
    let (code, report) = run(&s, &path, &["classify", "--all", "--yes"]);
    assert_eq!(code, Some(0), "{report}");
    let approved = approval(&report).expect("approval reported").0;
    assert_eq!(approved, ["by-hand", "kept", "original", "rejected"]);
    assert_eq!(
        listed(&s, &path, "auto_unreviewed"),
        ["by-hand", "kept", "legacy", "original", "rejected"]
    );

    // Keep: the same text, a new approval time, its own commit.
    let before = meta(&s, "kept")["description"].clone();
    let (code, report) = run(&s, &path, &["review", "kept", "--keep"]);
    assert_eq!(code, Some(0), "{report}");
    assert_eq!(report["decision"], "keep");
    assert_eq!(report["committed"], true);
    let after = meta(&s, "kept")["description"].clone();
    assert_eq!(after["improved"], before["improved"]);
    assert_eq!(after["active"].as_str(), Some("improved"));
    assert_ne!(after["approved_at"], before["approved_at"]);
    assert_eq!(
        git(&s, &["log", "-1", "--format=%s"]),
        "Review description for kept: keep"
    );
    assert!(!listed(&s, &path, "auto_unreviewed").contains(&"kept".to_owned()));
    // Undo of the keep brings it back; keep it again.
    let (code, report) = run(&s, &path, &["undo"]);
    assert_eq!(code, Some(0), "{report}");
    assert!(listed(&s, &path, "auto_unreviewed").contains(&"kept".to_owned()));
    let (code, report) = run(&s, &path, &["review", "kept", "--keep"]);
    assert_eq!(code, Some(0), "{report}");
    // Another description approved by hand; a return to the original.
    set_auto(&s, false);
    let (code, report) = run(
        &s,
        &fake_claude(&s, "new"),
        &["classify", "by-hand", "rejected", "--yes"],
    );
    assert_eq!(code, Some(0), "{report}");
    for (id, flag) in [
        ("by-hand", "--accept"),
        ("rejected", "--reject"),
        ("original", "--original"),
    ] {
        let (code, report) = run(&s, &path, &["review", id, flag]);
        assert_eq!(code, Some(0), "{id}: {report}");
    }
    assert_eq!(listed(&s, &path, "auto_unreviewed"), ["legacy", "rejected"]);
    // Keep needs an approved description.
    let (code, report) = run(&s, &path, &["review", "manual", "--original"]);
    assert_eq!(code, Some(0), "{report}");
    let (code, report) = run(&s, &path, &["review", "manual", "--keep"]);
    assert_eq!(code, Some(2), "{report}");
    assert_eq!(
        report["error"]["code"], "NO_APPROVED_DESCRIPTION",
        "{report}"
    );
}
