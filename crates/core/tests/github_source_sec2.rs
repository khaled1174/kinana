//! Security review sec2 of 0.11: round 2 of the round-1 fixes (sec1-1..5,
//! X3, X6, X8). Base `next/0.11` at 7c0620e. See `docs/0.11-review-sec2.md`.
//!
//! Tests named `sec2_new_*` show a problem the fixes brought or left, and
//! fail on 7c0620e. The other tests try to get around a fix and pass on
//! 7c0620e: they are the evidence for its verdict.
//!
//! The harness is a trimmed copy of `tests/github_source_sec1.rs` (itself
//! from `tests/github_source.rs`): every fetch goes to a synthetic local
//! repository through a `git` wrapper first on PATH; no test reaches the
//! network. Each fetching test runs in a child copy of this binary. The
//! watcher tests run the watcher script exactly as it is in
//! `src/sources.rs` (read at build time) and signal only process groups this
//! test created and recorded.
#![cfg(unix)]

use kinana_core::import::ImportControl;
use kinana_core::sources::{self, FetchLimits};
use kinana_core::{Error, Result};
use std::fs;
use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

static NEXT: AtomicU64 = AtomicU64::new(0);
const URL: &str = "https://github.com/acme/skills";

struct Temp(PathBuf);
impl Temp {
    fn new() -> Result<Self> {
        let root = std::env::temp_dir().canonicalize()?.join(format!(
            "kinana-sec2-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&root)?;
        Ok(Self(root))
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        let _cleanup = fs::remove_dir_all(&self.0);
    }
}

fn other(message: impl Into<String>) -> Error {
    std::io::Error::other(message.into()).into()
}

fn real_git() -> Result<PathBuf> {
    let path = std::env::var_os("PATH").ok_or_else(|| other("PATH is missing"))?;
    for directory in std::env::split_paths(&path) {
        let executable = directory.join("git");
        if executable.is_file() {
            return Ok(executable.canonicalize()?);
        }
    }
    Err(other("git executable is missing"))
}

/// The fixture's own git, with `input` on stdin.
fn git_with(root: &Path, arguments: &[&str], input: &[u8]) -> Result<String> {
    let mut command = Command::new(real_git()?);
    for (key, _) in std::env::vars_os() {
        if key.to_string_lossy().starts_with("GIT_") {
            command.env_remove(key);
        }
    }
    let mut child = command
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_TERMINAL_PROMPT", "0")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .args([
            "-c",
            "core.hooksPath=/dev/null",
            "-c",
            "user.name=Source Test",
            "-c",
            "user.email=source@test.invalid",
            "-c",
            "protocol.file.allow=always",
            "-c",
            "gc.auto=0",
            "-c",
            "maintenance.auto=false",
            "-C",
        ])
        .arg(root)
        .args(arguments)
        .spawn()?;
    let mut stdin = child.stdin.take().ok_or_else(|| other("no stdin"))?;
    stdin.write_all(input)?;
    drop(stdin);
    let output = child.wait_with_output()?;
    if !output.status.success() {
        return Err(other(format!(
            "git {arguments:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        )));
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
}

fn git(root: &Path, arguments: &[&str]) -> Result<String> {
    git_with(root, arguments, b"")
}

/// A repository at `<root>/repo` with `skills/demo/SKILL.md`: three tree
/// entries (`skills`, `skills/demo`, `skills/demo/SKILL.md`).
fn repository(root: &Path) -> Result<PathBuf> {
    let repo = root.join("repo");
    fs::create_dir_all(repo.join("skills/demo"))?;
    git(
        &repo,
        &["init", "--quiet", "--initial-branch=main", "--template="],
    )?;
    fs::write(
        repo.join("skills/demo/SKILL.md"),
        "---\nname: demo\ndescription: Review source fixtures\n---\n# Demo\nRead the fixture.\n",
    )?;
    git(&repo, &["add", "--all"])?;
    git(&repo, &["commit", "--quiet", "-m", "Source fixture"])?;
    Ok(repo)
}

/// Stage `bytes` at `path` without Git's conversions.
fn stage_blob(repo: &Path, path: &str, bytes: &[u8]) -> Result<String> {
    let oid = git_with(
        repo,
        &["hash-object", "-w", "--no-filters", "--stdin"],
        bytes,
    )?;
    git(
        repo,
        &[
            "update-index",
            "--add",
            "--cacheinfo",
            &format!("100644,{oid},{path}"),
        ],
    )?;
    Ok(oid)
}

fn commit_index(repo: &Path, message: &str) -> Result<String> {
    git(repo, &["commit", "--quiet", "-m", message])?;
    git(repo, &["rev-parse", "HEAD"])
}

/// Replace `skills/demo` of HEAD with SKILL.md plus `entries` (mktree lines),
/// on a new branch `branch` (main is left as it was).
fn demo_branch(repo: &Path, branch: &str, entries: &str) -> Result<String> {
    let manifest = git(repo, &["rev-parse", "main:skills/demo/SKILL.md"])?;
    let demo = git_with(
        repo,
        &["mktree"],
        format!("100644 blob {manifest}\tSKILL.md\n{entries}").as_bytes(),
    )?;
    let skills = git_with(
        repo,
        &["mktree"],
        format!("040000 tree {demo}\tdemo\n").as_bytes(),
    )?;
    let root = git_with(
        repo,
        &["mktree"],
        format!("040000 tree {skills}\tskills\n").as_bytes(),
    )?;
    let parent = git(repo, &["rev-parse", "main"])?;
    let commit = git(repo, &["commit-tree", &root, "-p", &parent, "-m", branch])?;
    git(repo, &["branch", branch, &commit])?;
    Ok(commit)
}

/// The wrapper of `tests/github_source.rs`: it points the GitHub URL at
/// `<root>/repo` and allows the file protocol for that one operation.
const WRAPPER: &str = r#"#!/bin/sh
set -eu
# Whatever a redirect below misses fails here: real git may open no network.
export GIT_ALLOW_PROTOCOL=file
root="$KINANA_FAKE_ROOT"
operation=
count=$#
for argument do
  if [ "$argument" = "https://github.com/acme/skills.git" ]; then argument="file://$root/repo"; fi
  if [ -z "$operation" ] && { [ "$argument" = clone ] || [ "$argument" = fetch ]; }; then
    operation=$argument
    set -- "$@" -c protocol.file.allow=always "$argument"
  else
    set -- "$@" "$argument"
  fi
done
shift "$count"
exec "$KINANA_FAKE_REAL_GIT" "$@"
"#;

struct Fixture {
    root: PathBuf,
    state: PathBuf,
}

impl Fixture {
    fn scratch_left(&self) -> Result<Vec<String>> {
        if !self.state.exists() {
            return Ok(vec![]);
        }
        let mut names = fs::read_dir(&self.state)?
            .map(|entry| entry.map(|entry| entry.file_name().to_string_lossy().into_owned()))
            .collect::<std::result::Result<Vec<_>, _>>()?;
        names.retain(|name| name.starts_with("source-"));
        Ok(names)
    }

    fn prepare(&self, input: &str, limits: FetchLimits) -> Result<sources::PreparedSource> {
        sources::prepare_github_with_limits(input, &self.state, &ImportControl::default(), limits)
    }
}

/// Runs `setup` here (it builds `<root>/repo`), then `body` in a child copy of
/// this test binary whose PATH starts with the wrapper.
fn with_fake_git(
    name: &str,
    setup: impl FnOnce(&Path) -> Result<()>,
    body: impl FnOnce(&Fixture) -> Result<()>,
) -> Result<()> {
    if let Some(running) = std::env::var_os("KINANA_FAKE_TEST") {
        if running != name {
            return Ok(());
        }
        let root = PathBuf::from(
            std::env::var_os("KINANA_FAKE_ROOT").ok_or_else(|| other("missing root"))?,
        );
        let fixture = Fixture {
            state: root.join("state"),
            root,
        };
        return body(&fixture);
    }
    let temp = Temp::new()?;
    setup(&temp.0)?;
    let binary = temp.0.join("bin");
    fs::create_dir(&binary)?;
    let wrapper = binary.join("git");
    fs::write(&wrapper, WRAPPER)?;
    fs::set_permissions(&wrapper, fs::Permissions::from_mode(0o700))?;
    let inherited = std::env::var_os("PATH").ok_or_else(|| other("PATH is missing"))?;
    let path =
        std::env::join_paths(std::iter::once(binary).chain(std::env::split_paths(&inherited)))
            .map_err(|error| other(error.to_string()))?;
    let output = Command::new(std::env::current_exe()?)
        .args(["--exact", name, "--nocapture", "--test-threads=1"])
        .env("PATH", path)
        .env("KINANA_FAKE_TEST", name)
        .env("KINANA_FAKE_ROOT", &temp.0)
        .env("KINANA_FAKE_REAL_GIT", real_git()?)
        .stdin(Stdio::null())
        .output()?;
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    for line in stderr.lines().filter(|line| line.starts_with("sec2:")) {
        eprintln!("{line}");
    }
    assert!(
        output.status.success() && stdout.contains("1 passed"),
        "child {name} failed:\n{stdout}\n{stderr}"
    );
    Ok(())
}

// ---------------------------------------------------------------------------
// sec1-1: the watcher. Its script is run exactly as `src/sources.rs` has it.
// ---------------------------------------------------------------------------

/// `GUARD_SCRIPT` of `src/sources.rs`, as compiled into Kinana.
fn guard_script() -> &'static str {
    const SOURCE: &str = include_str!("../src/sources.rs");
    const START: &str = "const GUARD_SCRIPT: &str = r#\"";
    let start = SOURCE.find(START).expect("GUARD_SCRIPT in sources.rs") + START.len();
    let end = SOURCE[start..].find("\"#;").expect("end of GUARD_SCRIPT");
    &SOURCE[start..start + end]
}

/// Start the watcher the way `Scratch::guard` does, with `shell` in place of
/// `/bin/sh`, write `lines`, then close its input as the end of Kinana does.
fn start_watcher(shell: &str, parent: &Path, name: &str, lines: &str) -> Result<Child> {
    let mut watcher = Command::new(shell)
        .arg("-c")
        .arg(guard_script())
        .arg("kinana-source-guard")
        .arg(parent)
        .arg(name)
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .current_dir("/")
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .process_group(0)
        .spawn()?;
    let mut input = watcher
        .stdin
        .take()
        .ok_or_else(|| other("no watcher input"))?;
    input.write_all(lines.as_bytes())?;
    drop(input);
    Ok(watcher)
}

fn wait_for(child: &mut Child, limit: Duration) -> Result<Option<std::process::ExitStatus>> {
    let started = Instant::now();
    loop {
        if let Some(status) = child.try_wait()? {
            return Ok(Some(status));
        }
        if started.elapsed() > limit {
            return Ok(None);
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// A stand-in for Git: a `sleep` that leads its own process group, as the
/// gate does. Only this child (its recorded PID) is ever signalled here.
fn stand_in_git() -> Result<Child> {
    Ok(Command::new("/bin/sleep")
        .arg("30")
        .stdin(Stdio::null())
        .process_group(0)
        .spawn()?)
}

/// One run of the watcher after Kinana ended during a fetch. Returns whether
/// the stand-in Git was killed, whether the scratch is gone, and the
/// watcher's stderr.
fn watcher_after_kinana_ended(shell: &str) -> Result<(bool, bool, String)> {
    let temp = Temp::new()?;
    let name = "source-0-0-0";
    let scratch = temp.0.join(name);
    fs::create_dir_all(scratch.join("checkout"))?;
    fs::write(scratch.join("checkout/file"), "x")?;
    let mut git = stand_in_git()?;
    let mut watcher = start_watcher(shell, &temp.0, name, &format!("g{}\n", git.id()))?;
    // Reap the stand-in while the watcher waits for its group to end.
    let started = Instant::now();
    let mut git_status = None;
    let mut watcher_done = false;
    while started.elapsed() < Duration::from_secs(15) && !(watcher_done && git_status.is_some()) {
        if git_status.is_none() {
            git_status = git.try_wait()?;
        }
        if !watcher_done {
            watcher_done = watcher.try_wait()?.is_some();
        }
        if watcher_done && started.elapsed() > Duration::from_secs(3) {
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    let killed = git_status.is_some_and(|status| status.signal() == Some(9));
    if git_status.is_none() {
        // Only the PID this test started and recorded.
        let _ = git.kill();
        let _ = git.wait();
    }
    if !watcher_done {
        let _ = watcher.kill();
    }
    let output = watcher.wait_with_output()?;
    let removed = !scratch.exists();
    Ok((
        killed,
        removed,
        String::from_utf8_lossy(&output.stderr).trim().to_string(),
    ))
}

/// sec1-1: the watcher stops Git with the shell's built-in `kill`. macOS lets
/// the user make `/bin/sh` run bash (the default, and this Mac's), dash or
/// zsh (`/private/var/select/sh`). Under each, the group named by `g` is
/// killed and the scratch removed once the watcher's input closes.
#[test]
fn sec2_the_watcher_stops_git_whichever_shell_runs_it() -> Result<()> {
    let mut failures = Vec::new();
    for shell in ["/bin/sh", "/bin/bash", "/bin/dash", "/bin/zsh"] {
        if !Path::new(shell).is_file() {
            eprintln!("sec2: {shell}: not on this Mac, skipped");
            continue;
        }
        let (killed, removed, stderr) = watcher_after_kinana_ended(shell)?;
        eprintln!(
            "sec2: watcher under {shell}: git killed = {killed}; scratch removed = {removed}; stderr = {stderr:?}"
        );
        if !killed || !removed {
            failures.push(format!(
                "{shell}: git killed = {killed}, scratch removed = {removed}, stderr = {stderr:?}"
            ));
        }
    }
    assert!(failures.is_empty(), "{failures:#?}");
    Ok(())
}

/// sec1-1 (rm -rf): what the watcher may remove. With no Git group named, it
/// removes the scratch only when it is a real `source-*` folder directly in
/// the very parent Kinana named. A link named like the scratch, a parent
/// reached through a link, a name with a `/`, or a name that is not
/// `source-*` remove nothing; links inside a real scratch are removed as
/// links, never followed.
#[test]
fn sec2_the_watcher_removes_only_the_real_scratch_it_was_given() -> Result<()> {
    let temp = Temp::new()?;
    let parent = temp.0.join("state");
    fs::create_dir(&parent)?;
    let victim = temp.0.join("victim");
    fs::create_dir_all(victim.join("inner"))?;
    fs::write(victim.join("inner/keep.md"), "keep")?;
    let victim_files = || victim.join("inner/keep.md").is_file() && victim.join("inner").is_dir();
    let run = |parent: &Path, name: &str| -> Result<()> {
        let mut watcher = start_watcher("/bin/sh", parent, name, "")?;
        let status = wait_for(&mut watcher, Duration::from_secs(10))?;
        assert!(status.is_some(), "watcher for {name} did not end");
        Ok(())
    };
    // 1. The scratch name is a link to another folder.
    std::os::unix::fs::symlink(&victim, parent.join("source-1-2-3"))?;
    run(&parent, "source-1-2-3")?;
    assert!(victim_files(), "a linked scratch name removed its target");
    assert!(fs::symlink_metadata(parent.join("source-1-2-3")).is_ok());
    // 2. The parent is reached through a link: `pwd -P` differs, nothing goes.
    fs::create_dir(parent.join("source-4-5-6"))?;
    let linked_parent = temp.0.join("linked-state");
    std::os::unix::fs::symlink(&parent, &linked_parent)?;
    run(&linked_parent, "source-4-5-6")?;
    assert!(
        parent.join("source-4-5-6").is_dir(),
        "removed through a linked parent"
    );
    // 3. Names the watcher must refuse.
    fs::create_dir(parent.join("other-1"))?;
    run(&parent, "other-1")?;
    assert!(parent.join("other-1").is_dir());
    run(&parent, "source-x/../../victim")?;
    run(&temp.0, "source-x/../victim")?;
    assert!(victim_files(), "a name with / reached another folder");
    // 4. A real scratch holding links: the scratch goes, their targets stay.
    let real = parent.join("source-7-8-9");
    fs::create_dir_all(real.join("checkout"))?;
    std::os::unix::fs::symlink(&victim, real.join("checkout/link"))?;
    std::os::unix::fs::symlink(victim.join("inner"), real.join("inner-link"))?;
    fs::hard_link(victim.join("inner/keep.md"), real.join("hard.md"))?;
    run(&parent, "source-7-8-9")?;
    assert!(!real.exists(), "the real scratch was not removed");
    assert!(
        victim_files(),
        "removing the scratch reached a link's target"
    );
    assert_eq!(fs::read_to_string(victim.join("inner/keep.md"))?, "keep");
    eprintln!(
        "sec2: watcher rm -rf: linked name, linked parent, other names kept; real scratch removed; targets of links kept"
    );
    Ok(())
}

/// Defence in depth (sec2 info): the watcher refuses the groups `''`, `0`
/// and `1`, but its filter lets a leading zero through, and the shell's
/// `kill -- -01` is `kill(-1)`: every process of the user. Kinana only ever
/// writes `g` and a decimal PID, so this is not reachable today. Shown with
/// the filter line from the script and signal 0, which signals nothing.
#[test]
fn sec2_the_watcher_group_filter_and_leading_zeros() -> Result<()> {
    let script = guard_script();
    let filter = script
        .lines()
        .find(|line| line.starts_with("case $group in"))
        .ok_or_else(|| other("filter line"))?;
    let output = Command::new("/bin/sh")
        .arg("-c")
        .arg(format!(
            "set -- 0 1 00 01 001 12a; for value do group=$value; {filter}\nprintf '%s->[%s] ' \"$value\" \"$group\"; done; if kill -0 -- -01 2>/dev/null; then printf 'kill -0 -- -01 = kill(-1,0): accepted'; else printf 'kill -0 -- -01 refused'; fi"
        ))
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .output()?;
    let text = String::from_utf8_lossy(&output.stdout).to_string();
    eprintln!("sec2: watcher group filter: {text}");
    assert!(text.contains("0->[]") && text.contains("1->[]"));
    // sec2-3: a value with a leading zero would reach `kill -- -01`.
    for value in ["00", "01", "001", "12a"] {
        assert!(
            text.contains(&format!(" {value}->[] ")) || text.starts_with(&format!("{value}->[] ")),
            "{value} passed the filter: {text}"
        );
    }
    Ok(())
}

/// sec1-1: Kinana ends (SIGKILL) after Git finished, while it still holds a
/// prepared source (the app showing a preview). Git's group was already
/// reported ended (`e`), so nothing is signalled; the watcher still removes
/// the scratch.
#[test]
fn sec2_a_held_prepared_source_is_removed_when_kinana_ends() -> Result<()> {
    const NAME: &str = "sec2_a_held_prepared_source_is_removed_when_kinana_ends";
    if std::env::var_os("KINANA_SEC2_VICTIM").is_some() {
        let root = PathBuf::from(
            std::env::var_os("KINANA_FAKE_ROOT").ok_or_else(|| other("missing root"))?,
        );
        let prepared = sources::prepare(URL, &root.join("state"))?;
        fs::write(
            root.join("ready"),
            prepared.root.to_string_lossy().as_bytes(),
        )?;
        std::thread::sleep(Duration::from_secs(30));
        drop(prepared);
        return Ok(());
    }
    with_fake_git(
        NAME,
        |root| repository(root).map(drop),
        |f| {
            let mut kinana = Command::new(std::env::current_exe()?)
                .args(["--exact", NAME, "--nocapture", "--test-threads=1"])
                .env("KINANA_SEC2_VICTIM", "1")
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .process_group(0)
                .spawn()?;
            let started = Instant::now();
            while !f.root.join("ready").exists() {
                if started.elapsed() > Duration::from_secs(20) {
                    let _ = kinana.kill();
                    let _ = kinana.wait();
                    return Err(other("the prepared source never appeared"));
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            let held = f.scratch_left()?;
            // Only the PID this test started.
            kinana.kill()?;
            kinana.wait()?;
            let ended = Instant::now();
            while !f.scratch_left()?.is_empty() && ended.elapsed() < Duration::from_secs(5) {
                std::thread::sleep(Duration::from_millis(50));
            }
            let left = f.scratch_left()?;
            eprintln!(
                "sec2: held prepared source {held:?}; after SIGKILL to Kinana: left {left:?} after {:?}",
                ended.elapsed()
            );
            assert_eq!(held.len(), 1);
            assert!(left.is_empty(), "scratch left: {left:?}");
            Ok(())
        },
    )
}

// ---------------------------------------------------------------------------
// sec1-1 (stale scratch): what `remove_stale_scratch` may remove, through the
// real entry point (`prepare` of a GitHub link).
// ---------------------------------------------------------------------------

#[test]
fn sec2_the_stale_scratch_sweep_removes_only_dead_kinana_scratch() -> Result<()> {
    with_fake_git(
        "sec2_the_stale_scratch_sweep_removes_only_dead_kinana_scratch",
        |root| repository(root).map(drop),
        |f| {
            let mut ended = Command::new("/usr/bin/true").spawn()?;
            let gone = ended.id();
            ended.wait()?;
            let victim = f.root.join("victim");
            fs::create_dir_all(victim.join("inner"))?;
            fs::write(victim.join("inner/keep.md"), "keep")?;
            fs::create_dir_all(&f.state)?;
            // A link named like dead scratch, and a dead scratch holding links.
            std::os::unix::fs::symlink(&victim, f.state.join(format!("source-{gone}-1-2")))?;
            let dead = f.state.join(format!("source-{gone}-3-4"));
            fs::create_dir_all(dead.join("checkout"))?;
            std::os::unix::fs::symlink(&victim, dead.join("checkout/link"))?;
            fs::hard_link(victim.join("inner/keep.md"), dead.join("hard.md"))?;
            // Names that are not Kinana scratch, and the scratch of a live
            // process (this one's parent test runner).
            let parent = std::os::unix::process::parent_id();
            let keep = [
                format!("source-{gone}-1"),
                format!("source-{gone}-1-2-3"),
                format!("source-{gone}-x-1"),
                format!("Source-{gone}-5-6"),
                format!("source-{parent}-1-2"),
                "source-0-1-2".to_string(),
                "updates".to_string(),
            ];
            for name in &keep {
                fs::create_dir(f.state.join(name))?;
                fs::write(f.state.join(name).join("file"), "keep")?;
            }
            let prepared = f.prepare(URL, FetchLimits::default())?;
            drop(prepared);
            assert!(!dead.exists(), "dead scratch was kept");
            assert_eq!(fs::read_to_string(victim.join("inner/keep.md"))?, "keep");
            assert!(
                fs::symlink_metadata(f.state.join(format!("source-{gone}-1-2")))?
                    .file_type()
                    .is_symlink()
            );
            for name in &keep {
                assert!(
                    f.state.join(name).join("file").is_file(),
                    "{name} was removed"
                );
            }
            eprintln!(
                "sec2: stale sweep removed only source-{gone}-3-4 (a dead Kinana scratch); links, other names and live scratch kept"
            );
            Ok(())
        },
    )
}

// ---------------------------------------------------------------------------
// sec1-2: other routes for attributes.
// ---------------------------------------------------------------------------

#[test]
fn sec2_attributes_from_other_routes_do_not_change_the_bytes() -> Result<()> {
    const BODY: &[u8] = b"$Id$\nline two\n";
    with_fake_git(
        "sec2_attributes_from_other_routes_do_not_change_the_bytes",
        |root| {
            let repo = repository(root)?;
            // A macro (top-level only), a nested .gitattributes, the legacy
            // `crlf` attribute, `text=auto`, a filter with no driver, and a
            // dot file; each file holds `$Id$` and bare newlines.
            stage_blob(
                &repo,
                ".gitattributes",
                b"[attr]grow ident text eol=crlf working-tree-encoding=UTF-16\n*.m grow\n*.legacy crlf\n*.auto text=auto eol=crlf\n.hidden ident eol=crlf\n*.f filter=nowhere\n",
            )?;
            stage_blob(
                &repo,
                "skills/demo/.gitattributes",
                b"* ident text eol=crlf working-tree-encoding=UTF-32\n",
            )?;
            for name in ["a.m", "b.legacy", "c.auto", ".hidden", "d.f", "nested.txt"] {
                stage_blob(&repo, &format!("skills/demo/{name}"), BODY)?;
            }
            commit_index(&repo, "Attributes by other routes")?;
            Ok(())
        },
        |f| {
            let prepared = f.prepare(URL, FetchLimits::default())?;
            let mut sizes = Vec::new();
            for name in ["a.m", "b.legacy", "c.auto", ".hidden", "d.f", "nested.txt"] {
                let bytes = fs::read(prepared.root.join("skills/demo").join(name))?;
                sizes.push(format!("{name}={}", bytes.len()));
                assert_eq!(bytes, BODY, "{name} changed on checkout");
            }
            let info = fs::read_to_string(prepared.root.join(".git/info/attributes"))?;
            eprintln!(
                "sec2: blob {} bytes; checked out {}; .git/info/attributes = {:?}",
                BODY.len(),
                sizes.join(" "),
                info.trim()
            );
            Ok(())
        },
    )
}

/// A tree that names `.git/info/attributes` (or its HFS alias) cannot replace
/// Kinana's guard: Git refuses the path, and nothing is left behind.
#[test]
fn sec2_a_tree_cannot_write_its_own_info_attributes() -> Result<()> {
    with_fake_git(
        "sec2_a_tree_cannot_write_its_own_info_attributes",
        |root| {
            let repo = repository(root)?;
            let attributes = git_with(
                &repo,
                &["hash-object", "-w", "--stdin"],
                b"* ident eol=crlf\n",
            )?;
            for (branch, dot) in [
                ("dotgit", ".git"),
                ("hfs", ".gi\u{200c}t"),
                ("upper", ".GIT"),
            ] {
                let info = git_with(
                    &repo,
                    &["mktree"],
                    format!("100644 blob {attributes}\tattributes\n").as_bytes(),
                )?;
                let dotgit = git_with(
                    &repo,
                    &["mktree"],
                    format!("040000 tree {info}\tinfo\n").as_bytes(),
                )?;
                let manifest = git(&repo, &["rev-parse", "main:skills/demo/SKILL.md"])?;
                let demo = git_with(
                    &repo,
                    &["mktree"],
                    format!("100644 blob {manifest}\tSKILL.md\n").as_bytes(),
                )?;
                let skills = git_with(
                    &repo,
                    &["mktree"],
                    format!("040000 tree {demo}\tdemo\n").as_bytes(),
                )?;
                let top = git_with(
                    &repo,
                    &["mktree"],
                    format!("040000 tree {dotgit}\t{dot}\n040000 tree {skills}\tskills\n")
                        .as_bytes(),
                )?;
                let commit = git(&repo, &["commit-tree", &top, "-m", branch])?;
                git(&repo, &["branch", branch, &commit])?;
            }
            Ok(())
        },
        |f| {
            for branch in ["dotgit", "hfs", "upper"] {
                let result = f.prepare(&format!("{URL}/tree/{branch}"), FetchLimits::default());
                let code = result.as_ref().err().map(|error| error.code.clone());
                eprintln!("sec2: tree naming {branch} .git/info/attributes: {code:?}");
                assert!(
                    result.is_err(),
                    "{branch}: a tree path under .git was checked out"
                );
            }
            assert!(f.scratch_left()?.is_empty());
            Ok(())
        },
    )
}

// ---------------------------------------------------------------------------
// sec1-3: counts at the limit, gitlinks, multibyte names, a long listing.
// ---------------------------------------------------------------------------

/// The fixture has 3 entries (`skills`, `skills/demo`, SKILL.md); 5 gitlinks
/// make 8. The count before checkout and the one after it agree at the
/// limit: 8 entries pass a limit of 8, and a limit of 7 refuses them.
#[test]
fn sec2_the_entry_count_is_exact_at_the_limit_with_gitlinks() -> Result<()> {
    with_fake_git(
        "sec2_the_entry_count_is_exact_at_the_limit_with_gitlinks",
        |root| {
            let repo = repository(root)?;
            let head = git(&repo, &["rev-parse", "HEAD"])?;
            let entries = (0..5)
                .map(|n| format!("160000 commit {head}\tg{n}\n"))
                .collect::<String>();
            demo_branch(&repo, "links", &entries).map(drop)
        },
        |f| {
            let link = format!("{URL}/tree/links");
            let at = |files: usize| {
                f.prepare(
                    &link,
                    FetchLimits {
                        files,
                        ..FetchLimits::default()
                    },
                )
                .map(drop)
                .map_err(|error| error.code)
            };
            let (at_limit, over) = (at(8), at(7));
            eprintln!(
                "sec2: 8 entries (3 + 5 gitlinks): limit 8 -> {at_limit:?}; limit 7 -> {over:?}"
            );
            assert_eq!(at_limit, Ok(()));
            assert_eq!(over, Err("SOURCE_TOO_MANY_FILES".to_string()));
            assert!(f.scratch_left()?.is_empty());
            Ok(())
        },
    )
}

/// The ZIP counts a member name's bytes; so does the GitHub check. Four
/// folders of 127 Arabic letters (254 bytes each) make a 1,036-byte path of
/// 528 characters: refused with its code before checkout.
#[test]
fn sec2_multibyte_names_count_in_bytes() -> Result<()> {
    with_fake_git(
        "sec2_multibyte_names_count_in_bytes",
        |root| {
            let repo = repository(root)?;
            let name = "ب".repeat(127);
            let blob = git_with(&repo, &["hash-object", "-w", "--stdin"], b"Long\n")?;
            let mut tree = git_with(
                &repo,
                &["mktree"],
                format!("100644 blob {blob}\tf.md\n").as_bytes(),
            )?;
            for _ in 1..4 {
                tree = git_with(
                    &repo,
                    &["mktree"],
                    format!("040000 tree {tree}\t{name}\n").as_bytes(),
                )?;
            }
            demo_branch(&repo, "wide", &format!("040000 tree {tree}\t{name}\n")).map(drop)
        },
        |f| {
            let result = f.prepare(&format!("{URL}/tree/wide"), FetchLimits::default());
            let error = result
                .err()
                .ok_or_else(|| other("a 1,036-byte path was prepared"))?;
            eprintln!("sec2: 1,036-byte path of 528 characters: {}", error.code);
            assert_eq!(error.code, "SOURCE_PATH_TOO_DEEP");
            assert!(f.scratch_left()?.is_empty());
            Ok(())
        },
    )
}

/// NEW (sec2-3, low): the tree listing now carries each path, and is bounded
/// at (files + 1) x 1,056 bytes. Paths far longer than the ZIP's 1,024 bytes
/// fill that bound with few entries, and the listing's overflow is reported
/// as SOURCE_TOO_MANY_FILES ("more than 10000 files and folders") for a tree
/// of 5 entries, instead of SOURCE_PATH_TOO_DEEP. Still refused before
/// checkout; only the code and its text are wrong (owner, item 1: «رمز لكل
/// حد»).
#[test]
fn sec2_new_a_few_very_long_paths_get_the_path_code() -> Result<()> {
    with_fake_git(
        "sec2_new_a_few_very_long_paths_get_the_path_code",
        |root| {
            let repo = repository(root)?;
            let blob = git_with(&repo, &["hash-object", "-w", "--stdin"], b"Long\n")?;
            // Two names of 6 MB each: 12 MB of listing, past the 10.56 MB
            // bound of the default 10,000-entry limit.
            let entries = ["a", "b"]
                .iter()
                .map(|letter| format!("100644 blob {blob}\t{}\n", letter.repeat(6_000_000)))
                .collect::<String>();
            demo_branch(&repo, "long", &entries).map(drop)
        },
        |f| {
            let result = f.prepare(&format!("{URL}/tree/long"), FetchLimits::default());
            let error = result
                .err()
                .ok_or_else(|| other("6 MB names were prepared"))?;
            eprintln!(
                "sec2: tree of 5 entries with two 6 MB names: {}: {}",
                error.code,
                error.message.chars().take(120).collect::<String>()
            );
            assert!(f.scratch_left()?.is_empty());
            assert_eq!(error.code, "SOURCE_PATH_TOO_DEEP", "{}", error.message);
            Ok(())
        },
    )
}
