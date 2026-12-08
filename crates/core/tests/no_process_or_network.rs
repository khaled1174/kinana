//! Owner, 2026-11-28 (independent review §7): a static check, with no change
//! to test isolation. The code behind `kinana report`, `kinana health`, C18
//! (`agent_load`), the `evals.json` reader and, since 0.8, the
//! `evals/EVAL.md` reader, and since 0.9 health's `improvement` field and
//! its follow-up, name nothing from
//! `std::process` or `std::net`, no network library, and declares no
//! process or socket call of the C library. The remaining limit (calls into
//! other Kinana modules) is written in `docs/0.6-run-log.md`.
//!
//! Owner, after the review's verification of 8cbb1e8: every protected file
//! is read whole, its tests included, and the commands' bodies live in their
//! own CLI file; in `main.rs` their match arms only hand over to it.
use std::fs;
use std::path::{Path, PathBuf};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// Read whole, unit tests included.
const FILES: [&str; 13] = [
    // report and health
    "crates/core/src/skill_health.rs",
    // 0.9: health's `improvement` field, its follow-up and the state of the
    // waiting proposal (read with the check's view of the skill)
    "crates/core/src/improvement/health.rs",
    "crates/core/src/improvement/follow.rs",
    "crates/core/src/improvement/pending.rs",
    "crates/core/src/improvement/check.rs",
    "crates/core/src/improvement/diff.rs",
    // the state file report writes
    "crates/core/src/local_state.rs",
    // C18
    "crates/core/src/agent_load.rs",
    "crates/core/src/evals.rs",
    // evals/EVAL.md (0.8), read by `kinana health`
    "crates/core/src/eval_guide.rs",
    // the descriptor reader agent_load and evals open files with
    "crates/core/src/pinned.rs",
    // the bodies of `kinana report`, `kinana health` and `kinana show`
    "crates/cli/src/skill_health_commands.rs",
    // what those bodies print with
    "crates/cli/src/output.rs",
];

/// The commands whose match arms in `main.rs` must only hand over.
const COMMANDS: [&str; 3] = ["Report", "Health", "Show"];

/// Code without comments, so a doc line saying "no process is started" is
/// not taken for a use.
fn code(text: &str) -> String {
    text.lines()
        .map(|line| line.split_once("//").map_or(line, |(code, _)| code))
        .collect::<Vec<_>>()
        .join("\n")
}

/// The block of the match arm `Commands::<name> { .. } => { .. }` in `text`,
/// braces matched; `None` when there is no such arm. A pattern such as
/// `Commands::Report { .. } | ...` in a condition is not an arm.
fn arm<'a>(text: &'a str, name: &str) -> Option<&'a str> {
    let pattern = format!("Commands::{name} ");
    let mut from = 0;
    while let Some(found) = text[from..].find(&pattern) {
        let start = from + found + pattern.len();
        from = start;
        let rest = &text[start..];
        let Some(fields) = rest.strip_prefix('{') else {
            if let Some(body) = rest.strip_prefix("=> {") {
                return block(text, text.len() - body.len() - 1);
            }
            continue;
        };
        let close = fields.find('}')?;
        let after = fields[close + 1..].trim_start();
        if let Some(body) = after.strip_prefix("=> {") {
            return block(text, text.len() - body.len() - 1);
        }
    }
    None
}

/// The text from the `{` at `open` to its matching `}`, both included.
fn block(text: &str, open: usize) -> Option<&str> {
    let mut depth = 0usize;
    for (offset, character) in text[open..].char_indices() {
        match character {
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    return Some(&text[open..=open + offset]);
                }
            }
            _ => {}
        }
    }
    None
}

/// What is wrong with the arm of `name` in `main`: forbidden names in it,
/// or a body that does more than hand over to `skill_health_commands`.
fn arm_problems(main: &str, name: &str) -> Vec<String> {
    let Some(block) = arm(main, name) else {
        return vec![format!("no match arm for Commands::{name}")];
    };
    let mut problems = forbidden(block);
    let code = code(block);
    let calls = code.matches("skill_health_commands::").count();
    let statements = code.matches(';').count();
    // `Report` builds its input first: one `let` and the call.
    let allowed = if name == "Report" { 2 } else { 1 };
    if calls != 1 || statements > allowed {
        problems.push(format!(
            "Commands::{name} does more than hand over to skill_health_commands"
        ));
    }
    problems
}

/// Every forbidden name found in `text`, after comments are removed.
fn forbidden(text: &str) -> Vec<String> {
    let code = code(text);
    let mut found = Vec::new();
    for name in [
        "std::process",
        "std::net",
        "os::unix::process",
        "os::unix::net",
        "os::windows::process",
        "process::Command",
        "Command::new",
        "TcpStream",
        "TcpListener",
        "UdpSocket",
        "UnixStream",
        "UnixListener",
        "UnixDatagram",
        "reqwest",
        "ureq",
        "hyper",
        "isahc",
        "surf::",
        "attohttpc",
        "curl::",
        "tokio",
        "async_std",
        "socket2",
        "mio::",
        "tungstenite",
        "http_req",
    ] {
        if code.contains(name) {
            found.push(name.to_string());
        }
    }
    // `use std::{fs, process}` and the like.
    for group in code.split("std::{").skip(1) {
        let inside = group.split('}').next().unwrap_or_default();
        for word in inside.split(|c: char| !c.is_alphanumeric() && c != '_') {
            if word == "process" || word == "net" {
                found.push(format!("std::{{.. {word} ..}}"));
            }
        }
    }
    // C library calls that start a program or open a socket.
    for call in [
        "fork",
        "vfork",
        "execv",
        "execve",
        "execvp",
        "execl",
        "posix_spawn",
        "posix_spawnp",
        "system",
        "popen",
        "socket",
        "connect",
        "bind",
        "sendto",
        "getaddrinfo",
    ] {
        if code.contains(&format!("fn {call}(")) {
            found.push(format!("extern fn {call}"));
        }
    }
    found
}

#[test]
fn report_health_c18_and_evals_name_no_process_or_network_api() {
    let root = root();
    for file in FILES {
        let text = fs::read_to_string(root.join(file)).unwrap();
        let found = forbidden(&text);
        assert!(found.is_empty(), "{file}: {found:?}");
    }
    let main = fs::read_to_string(root.join("crates/cli/src/main.rs")).unwrap();
    for name in COMMANDS {
        let problems = arm_problems(&main, name);
        assert!(problems.is_empty(), "main.rs: {problems:?}");
    }
}

/// The review's case: an import of `std::process` inside the body of
/// `report`, in its own file or back in `main.rs`, is seen.
#[test]
fn an_import_inside_the_report_body_is_seen() {
    let root = root();
    let import = "\n    use std::process::Command;\n";
    let commands =
        fs::read_to_string(root.join("crates/cli/src/skill_health_commands.rs")).unwrap();
    let body = commands.find("pub(crate) fn report(").unwrap();
    let open =
        body + commands[body..].find(") -> Result<()> {").unwrap() + ") -> Result<()> {".len();
    let injected = format!("{}{import}{}", &commands[..open], &commands[open..]);
    assert!(forbidden(&injected).contains(&"std::process".to_string()));

    let main = fs::read_to_string(root.join("crates/cli/src/main.rs")).unwrap();
    let arm = arm(&main, "Report").expect("the Report arm");
    let at = main.find(arm).unwrap() + 1;
    let injected = format!("{}{import}{}", &main[..at], &main[at..]);
    let problems = arm_problems(&injected, "Report");
    assert!(
        problems.iter().any(|problem| problem == "std::process"),
        "{problems:?}"
    );
    // And a body moved back into main.rs is refused even without an import.
    let moved = main.replace(
        "skill_health_commands::report(&vault, &input, args.dry_run, args.json)?;",
        "let cwd = std::env::current_dir()?;\n            skill_health_commands::report(&vault, &input, args.dry_run, args.json)?;",
    );
    assert!(!arm_problems(&moved, "Report").is_empty());
    // The arm is found past the `Commands::Report { .. } |` condition.
    assert!(main.find("Commands::Report { .. }").unwrap() < main.find(arm).unwrap());
}

/// The control: the check sees each kind of use it is there to catch, and
/// ignores a mention in a comment.
#[test]
fn the_check_sees_what_it_forbids() {
    for (source, name) in [
        ("use std::process::Command;", "std::process"),
        (
            "let _ = std::process::Command::new(\"git\");",
            "Command::new",
        ),
        ("use std::{fs, process};", "std::{.. process ..}"),
        ("use std::{io, net::TcpStream};", "std::{.. net ..}"),
        ("let s = std::net::TcpStream::connect(a);", "std::net"),
        ("use std::os::unix::net::UnixStream;", "os::unix::net"),
        ("let r = reqwest::blocking::get(u);", "reqwest"),
        ("let r = ureq::get(u).call();", "ureq"),
        (
            "unsafe extern \"C\" { fn posix_spawn(",
            "extern fn posix_spawn",
        ),
        ("unsafe extern \"C\" { fn socket(d: i32", "extern fn socket"),
    ] {
        assert!(
            forbidden(source).iter().any(|found| found == name),
            "{source}: {:?}",
            forbidden(source)
        );
    }
    assert!(forbidden("/// No process is started; see std::process.\nfn f() {}").is_empty());
}
