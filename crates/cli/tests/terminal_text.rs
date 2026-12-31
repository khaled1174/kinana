//! Text written by others (a skill's author, a classifier, Git) reaches the
//! terminal without control characters, direction controls or invisible
//! characters, in every kind of text output; JSON and ordinary text stay as
//! they were.
#![cfg(unix)]
#[allow(dead_code)]
mod support;
use kinana_core::{ClassificationProposal, SupportClaim, edit, vault::Vault};
use serde_json::Value;
use std::{
    collections::BTreeMap,
    fs,
    os::unix::fs::PermissionsExt,
    path::Path,
    process::{Command, Output},
};
use support::Sandbox;

const HOSTILE: &str = "a\u{1b}[31mb\u{1b}]0;t\u{7}c\u{9b}2Jd\u{7f}e\u{8}f\rg\u{202e}h\u{2066}i\u{200f}j\u{200b}k\u{2060}l\u{2028}m";
const SHOWN: &str = "a\\u{1b}[31mb\\u{1b}]0;t\\u{7}c\\u{9b}2Jd\\u{7f}e\\u{8}f\\u{d}g\\u{202e}h\\u{2066}i\\u{200f}j\\u{200b}k\\u{2060}l\\u{2028}m";
const ORDINARY: &str = "مراجعة العقود 👩\u{200d}💻 ❤\u{fe0f} می\u{200c}خواهم 1\u{200f}/1\u{200f}/2027 1445\u{200d}ه C:\\temp\nsecond line\tcolumn";

fn assert_clean(what: &str, bytes: &[u8]) {
    let text = std::str::from_utf8(bytes).unwrap_or_else(|e| panic!("{what}: {e}"));
    let found: Vec<char> = text
        .chars()
        .filter(|c| {
            (c.is_control() && !matches!(c, '\n' | '\t'))
                || matches!(c, '\u{200b}' | '\u{200e}' | '\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{2069}')
        })
        .collect();
    assert!(found.is_empty(), "{what}: {found:?} in {text:?}");
}

/// The text output of `args`: standard output, or standard error when the
/// command refused, both clean.
fn text(what: &str, output: Output) -> String {
    assert_clean(what, &output.stdout);
    assert_clean(what, &output.stderr);
    String::from_utf8([output.stdout, output.stderr].concat()).unwrap()
}

fn json(output: Output) -> Value {
    serde_json::from_slice(&output.stdout).unwrap()
}

fn add(s: &Sandbox, id: &str, description: &str, body: &str) {
    let source = s.root.join(format!("source-{id}"));
    fs::create_dir(&source).unwrap();
    // A JSON string is a YAML one.
    let description = serde_json::to_string(description).unwrap();
    fs::write(
        source.join("SKILL.md"),
        format!("---\nname: {id}\ndescription: {description}\n---\n{body}\n"),
    )
    .unwrap();
    let output = s.run(&["add", source.to_str().unwrap(), "--allow-risky"]);
    assert!(output.status.success(), "{output:?}");
}

fn propose(s: &Sandbox, id: &str, text: &str) {
    let vault = Vault::new(
        s.vault.clone(),
        kinana_core::state::index_path(&s.home).unwrap(),
    );
    let mut metadata = edit::read_metadata(&vault, id).unwrap();
    metadata.proposal = Some(ClassificationProposal {
        category: "backend-api".into(),
        stack: vec![],
        stage: vec![],
        tags: vec![],
        role: "Review".into(),
        when_to_use: "Before endpoints".into(),
        when_not: "Deployments".into(),
        improved_description: text.into(),
        overlaps_with: vec![],
        confidence: 0.8,
        category_reason: String::new(),
        description_support: vec![SupportClaim {
            sentence: text.into(),
            file: "SKILL.md".into(),
            quote: text.into(),
        }],
    });
    let updates = BTreeMap::from([(id.to_owned(), metadata)]);
    edit::apply(&vault, &updates, "Pending fixture", false).unwrap();
}

fn bundle(s: &Sandbox, title: &str) {
    let file = s.root.join("bundle.toml");
    let title = toml::Value::String(title.into());
    fs::write(
        &file,
        format!("name = \"set\"\ntitle = {title}\nagents = [\"claude\"]\n\n[[skills]]\nid = \"one\"\nrole = \"primary\"\n"),
    )
    .unwrap();
    let output = s.run(&["bundle", "create", "--file", file.to_str().unwrap()]);
    assert!(output.status.success(), "{output:?}");
}

const READS: &[&[&str]] = &[
    &["list"],
    &["search", "one"],
    &["show", "one"],
    &["review", "one"],
    &["review", "one", "two", "--accept"],
    &["bundle", "list"],
    &["bundle", "show", "set"],
];

fn vault_with(text: &str) -> Sandbox {
    let s = Sandbox::new();
    s.initialize();
    for id in ["one", "two"] {
        add(&s, id, text, text);
        propose(&s, id, text);
    }
    bundle(&s, text);
    s
}

#[test]
fn text_from_others_cannot_act_on_the_terminal_and_json_keeps_it() {
    let s = vault_with(HOSTILE);
    for args in READS {
        let shown = text(&format!("{args:?}"), s.run(args));
        assert!(shown.contains(SHOWN), "{args:?}: {shown}");
    }
    let list = json(s.run(&["list", "--json"]));
    assert_eq!(list[0]["description"], HOSTILE);
    let raw = json(s.run(&["show", "one", "--json"]));
    assert!(raw["raw_skill_md"].as_str().unwrap().contains(HOSTILE));

    // Errors: an unknown command, an unknown skill, and a file the parser quotes.
    text("arguments", s.run(&[&format!("no{HOSTILE}")]));
    let id = format!("x{HOSTILE}");
    assert!(text("unknown skill", s.run(&["show", &id])).contains(SHOWN));
    let error = json(s.run(&["show", &id, "--json"]));
    assert!(
        error["error"]["message"]
            .as_str()
            .unwrap()
            .contains(HOSTILE)
    );
    let config = s.vault.join("box.toml");
    let broken = fs::read_to_string(&config).unwrap() + "\nbad\u{1b}[31m\u{202e} = 1\n";
    fs::write(&config, broken).unwrap();
    let output = s.run(&["list"]);
    assert!(!output.status.success());
    text("configuration", output);
}

#[test]
fn ordinary_text_is_shown_as_it_is() {
    let s = vault_with(ORDINARY);
    let one_line = ORDINARY.replace('\n', " ");
    for args in READS {
        let output = s.run(args);
        let shown = String::from_utf8(output.stdout).unwrap();
        // One row for each skill or bundle; the views of one keep its lines.
        let row = matches!(args[..], ["list"] | ["search", _] | ["bundle", "list"]);
        assert!(
            shown.contains(if row { &one_line } else { ORDINARY }),
            "{args:?}: {shown}"
        );
        assert!(!shown.contains("\\u{"), "{args:?}: {shown}");
    }
    // The whole of `show`, with the line ends and byte order mark of a file
    // written on Windows.
    let file = s.vault.join("skills/one/SKILL.md");
    let raw = fs::read_to_string(&file).unwrap().replace('\n', "\r\n");
    fs::write(&file, format!("\u{feff}{raw}")).unwrap();
    let shown = String::from_utf8(s.run(&["show", "one"]).stdout).unwrap();
    // The mark itself shows as nothing, printed or not.
    let shown = shown.replace('\u{feff}', "");
    assert!(shown.ends_with(&format!("\n\n{raw}\n")), "{shown:?}");
}

#[test]
fn a_description_or_title_never_starts_a_row_of_its_own() {
    let s = Sandbox::new();
    s.initialize();
    add(&s, "one", "Plain\ntrusted\tsecurity\r\nForged", "Body");
    bundle(&s, "Title\nForged");
    let project = s.root.join("project");
    fs::create_dir(&project).unwrap();
    let category = s.run(&["category", "one", "web-frontend"]);
    assert!(category.status.success(), "{category:?}");
    fs::write(
        project.join("package.json"),
        "{\"dependencies\":{\"next\":\"1\"}}",
    )
    .unwrap();
    let project = project.to_str().unwrap();
    for (args, row) in [
        (&["list"][..], "Plain trusted\tsecurity Forged\n"),
        (&["search", "one"], "Plain trusted\tsecurity Forged\n"),
        (
            &["suggest", "--project", project],
            "Plain trusted\tsecurity Forged\n",
        ),
        (&["suggest", "--project", project], "\tTitle Forged\n"),
        (&["bundle", "list"], "set\tTitle Forged\t"),
    ] {
        let shown = text(&format!("{args:?}"), s.run(args));
        assert!(shown.contains(row), "{args:?}: {shown}");
    }
    let list = json(s.run(&["list", "--json"]));
    assert_eq!(list[0]["description"], "Plain\ntrusted\tsecurity\r\nForged");
}

#[test]
fn a_project_folder_is_shown_as_a_name() {
    let s = Sandbox::new();
    s.initialize();
    add(&s, "one", "Plain", "Body");
    // The mark would be ordinary in a sentence; in a name it is hidden.
    let project = s.root.join("مشروع\u{200f}أ");
    fs::create_dir(&project).unwrap();
    let project = project.to_str().unwrap();
    let on = |args: &[&str]| s.run(&[args, &["--project", project]].concat());
    for args in [
        &["use", "one", "--agent", "claude", "--mode", "copy"][..],
        &["status"],
        &["network-project"],
        &["unuse", "one", "--agent", "claude"],
    ] {
        let output = on(args);
        assert!(output.status.success(), "{args:?}: {output:?}");
        let shown = String::from_utf8(output.stdout).unwrap();
        assert!(shown.contains("مشروع\\u{200f}أ"), "{args:?}: {shown}");
        assert!(!shown.contains('\u{200f}'), "{args:?}: {shown}");
    }

    // A line break in the folder's name, and in a warning that names it.
    let project = s.root.join("p\nWarning: forged");
    fs::create_dir(&project).unwrap();
    fs::create_dir(project.join("package.json")).unwrap();
    let project = project.to_str().unwrap();
    for args in [&["status"][..], &["network-project"], &["suggest"]] {
        let shown = text(
            &format!("{args:?}"),
            s.run(&[args, &["--project", project]].concat()),
        );
        assert!(shown.contains("Warning: forged"), "{args:?}: {shown}");
        assert!(
            !shown
                .lines()
                .any(|line| line.starts_with("Warning: forged")),
            "{args:?}: {shown}"
        );
    }
}

/// `output.rs` cleans what it writes, so nothing else may write: a warning
/// printed beside it would reach the terminal as it came.
#[test]
fn only_output_rs_writes_to_the_terminal() {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut read = 0;
    for entry in fs::read_dir(source).unwrap() {
        let path = entry.unwrap().path();
        if path.file_name().unwrap() == "output.rs" {
            continue;
        }
        let code = fs::read_to_string(&path).unwrap();
        for direct in ["print!(", "println!(", "stdout()", "stderr()", "dbg!("] {
            assert!(!code.contains(direct), "{}: {direct}", path.display());
        }
        read += 1;
    }
    assert!(read >= 3);
}

/// Serves the one GitHub address below from a local repository; with a file
/// `refuse` beside it, fails with that file as Git's message.
const FAKE_GIT: &str = r#"#!/bin/sh
root=$(cd "$(dirname "$0")/.." && pwd -P)
GIT_ALLOW_PROTOCOL=file
export GIT_ALLOW_PROTOCOL
network=
for argument; do
  shift
  if [ "$argument" = https://github.com/fixture/skills.git ]; then
    network=1
    argument=$root/upstream
  fi
  set -- "$@" "$argument"
  case $argument in protocol.file.allow=never) set -- "$@" -c protocol.file.allow=always ;; esac
done
if [ -n "$network" ] && [ -e "$root/refuse" ]; then
  cat "$root/refuse" >&2
  exit 128
fi
exec /usr/bin/git "$@"
"#;

fn git(root: &Path, args: &[&str]) {
    let output = Command::new("/usr/bin/git")
        .arg("-C")
        .arg(root)
        .args(["-c", "user.name=Kinana Test"])
        .args(["-c", "user.email=kinana-test@example.invalid"])
        .args(args)
        .output()
        .unwrap();
    assert!(output.status.success(), "{args:?}: {output:?}");
}

#[test]
fn a_source_update_and_gits_own_messages_are_shown_safely() {
    let s = Sandbox::new();
    s.initialize();
    let upstream = s.root.join("upstream");
    let skill = upstream.join("skills/one");
    fs::create_dir_all(&skill).unwrap();
    let manifest = |body: &str| format!("---\nname: one\ndescription: Plain\n---\n{body}\n");
    fs::write(skill.join("SKILL.md"), manifest("Before.")).unwrap();
    git(&upstream, &["init", "-q", "--template=", "-b", "main"]);
    git(&upstream, &["add", "--all"]);
    git(&upstream, &["commit", "-qm", "first"]);
    let bin = s.root.join("bin");
    fs::create_dir(&bin).unwrap();
    fs::write(bin.join("git"), FAKE_GIT).unwrap();
    fs::set_permissions(bin.join("git"), fs::Permissions::from_mode(0o700)).unwrap();
    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_kinana"))
            .env("HOME", &s.home)
            .env("USERPROFILE", &s.home)
            .env("PATH", format!("{}:/usr/bin:/bin", bin.display()))
            .arg("--vault")
            .arg(&s.vault)
            .args(args)
            .output()
            .unwrap()
    };
    let source = "https://github.com/fixture/skills/tree/main/skills";
    let added = run(&["add", source, "--all"]);
    assert!(added.status.success(), "{added:?}");

    fs::write(skill.join("SKILL.md"), manifest(HOSTILE)).unwrap();
    let name = "notes\u{1b}[2K\nForged line";
    fs::write(skill.join(name), "x\n").unwrap();
    git(&upstream, &["add", "--all"]);
    git(&upstream, &["commit", "-qm", "second"]);
    let shown = text("update", run(&["update", "one"]));
    assert!(shown.contains(&format!("+{SHOWN}\n")), "{shown}");
    assert!(shown.contains("added notes\\u{1b}[2K\\u{a}Forged line\n"));
    assert!(shown.contains("+++ b/notes\\u{1b}[2K\\u{a}Forged line\n"));
    assert!(!shown.lines().any(|line| line.starts_with("Forged")));
    let preview = json(run(&["update", "one", "--json"]));
    let files = preview["files"].as_array().unwrap();
    let file = files.iter().find(|file| file["path"] == name).unwrap();
    let diff = file["unified_diff"].as_str().unwrap();
    assert!(diff.starts_with(&format!("--- a/{name}\n+++ b/{name}\n")));

    fs::write(s.root.join("refuse"), format!("remote: {HOSTILE}\n")).unwrap();
    for args in [
        &["outdated"][..],
        &["update", "one"],
        &["add", source, "--all"],
    ] {
        let shown = text(&format!("{args:?}"), run(args));
        assert!(shown.contains(SHOWN), "{args:?}: {shown}");
    }
}
