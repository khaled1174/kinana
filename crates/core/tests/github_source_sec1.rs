//! Security review sec1 of 0.11 (fetching from the network). Each test here
//! fails on `next/0.11` at 6e457b7 and names the finding of
//! `docs/0.11-review-sec1.md` it shows. The `measure_*` tests are ignored:
//! they print numbers for the report and assert nothing about the product.
//!
//! The harness is a trimmed copy of `tests/github_source.rs`: every fetch goes
//! to a synthetic local repository through a `git` wrapper first on PATH; no
//! test reaches the network. Each test runs in a child copy of this binary.
#![cfg(unix)]

use kinana_core::import::ImportControl;
use kinana_core::sources::{self, FetchLimits};
use kinana_core::{Error, Result};
use std::fs;
use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

static NEXT: AtomicU64 = AtomicU64::new(0);
const URL: &str = "https://github.com/acme/skills";

struct Temp(PathBuf);
impl Temp {
    fn new() -> Result<Self> {
        let root = std::env::temp_dir().canonicalize()?.join(format!(
            "kinana-sec1-{}-{}",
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

/// A repository at `<root>/repo` with `skills/demo/SKILL.md`.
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

/// Stage `bytes` at `path` without Git's conversions (so a fixture can hold
/// blobs its own `.gitattributes` would otherwise convert on `git add`).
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

/// The wrapper of `tests/github_source.rs`: it points the GitHub URL at
/// `<root>/repo` and allows the file protocol for that one operation. With
/// a `mode` file of `sleep`, the clone or fetch records its PID and stalls.
const WRAPPER: &str = r#"#!/bin/sh
set -eu
# Whatever a redirect below misses fails here: real git may open no network.
export GIT_ALLOW_PROTOCOL=file
root="$KINANA_FAKE_ROOT"
mode=
if [ -f "$root/mode" ]; then mode=$(cat "$root/mode"); fi
operation=
last=
count=$#
for argument do
  if [ "$argument" = "https://github.com/acme/skills.git" ]; then argument="file://$root/repo"; fi
  if [ -z "$operation" ] && { [ "$argument" = clone ] || [ "$argument" = fetch ]; }; then
    operation=$argument
    set -- "$@" -c protocol.file.allow=always "$argument"
  else
    set -- "$@" "$argument"
  fi
  last=$argument
done
shift "$count"
if [ -n "$operation" ] && [ "$mode" = sleep ]; then
  if [ "$operation" = clone ]; then destination=$last; else destination=$PWD; fi
  mkdir -p "$destination/.git/objects/pack"
  echo $$ > "$root/pid.tmp"
  mv "$root/pid.tmp" "$root/pid"
  exec /bin/sleep 30
fi
exec "$KINANA_FAKE_REAL_GIT" "$@"
"#;

struct Fixture {
    root: PathBuf,
    state: PathBuf,
}

impl Fixture {
    fn recorded_pid(&self) -> Option<String> {
        fs::read_to_string(self.root.join("pid"))
            .ok()
            .map(|pid| pid.trim().to_string())
    }

    fn scratch_left(&self) -> Result<Vec<String>> {
        if !self.state.exists() {
            return Ok(vec![]);
        }
        Ok(fs::read_dir(&self.state)?
            .map(|entry| entry.map(|entry| entry.file_name().to_string_lossy().into_owned()))
            .collect::<std::result::Result<Vec<_>, _>>()?)
    }

    fn prepare(&self, input: &str, limits: FetchLimits) -> Result<sources::PreparedSource> {
        sources::prepare_github_with_limits(input, &self.state, &ImportControl::default(), limits)
    }
}

fn alive(pid: &str) -> Result<bool> {
    Ok(Command::new("/bin/kill")
        .args(["-0", pid])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()?
        .success())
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
        .args([
            "--exact",
            name,
            "--nocapture",
            "--test-threads=1",
            "--include-ignored",
        ])
        .env("PATH", path)
        .env("KINANA_FAKE_TEST", name)
        .env("KINANA_FAKE_ROOT", &temp.0)
        .env("KINANA_FAKE_REAL_GIT", real_git()?)
        .stdin(Stdio::null())
        .output()?;
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    // The child's own measurements, for the report.
    for line in stderr.lines().filter(|line| line.starts_with("sec1:")) {
        eprintln!("{line}");
    }
    assert!(
        output.status.success() && stdout.contains("1 passed"),
        "child {name} failed:\n{stdout}\n{stderr}"
    );
    Ok(())
}

fn count_tree(root: &Path) -> (usize, usize, usize) {
    let (mut directories, mut files, mut deepest) = (0, 0, 0);
    for entry in walkdir::WalkDir::new(root)
        .min_depth(1)
        .into_iter()
        .filter_entry(|entry| !(entry.depth() == 1 && entry.file_name() == ".git"))
        .flatten()
    {
        deepest = deepest.max(entry.depth());
        if entry.file_type().is_dir() {
            directories += 1;
        } else {
            files += 1;
        }
    }
    (directories, files, deepest)
}

// ---------------------------------------------------------------------------
// sec1-1: Git outlives Kinana. The fetch runs in its own process group, so a
// Ctrl-C on `kinana add <link>` (SIGINT to the terminal's foreground group)
// or the end of the app's process leaves the clone running with no limit,
// no deadline and its scratch never removed.
// ---------------------------------------------------------------------------

/// The victim process: a `kinana add <link>` that blocks in the clone.
fn victim(state: &Path) {
    let _ = sources::prepare(URL, state);
}

fn interrupted_kinana_stops_git(name: &str, signal: &str, whole_group: bool) -> Result<()> {
    if std::env::var_os("KINANA_SEC1_VICTIM").is_some() {
        let root = PathBuf::from(
            std::env::var_os("KINANA_FAKE_ROOT").ok_or_else(|| other("missing root"))?,
        );
        victim(&root.join("state"));
        return Ok(());
    }
    with_fake_git(
        name,
        |root| repository(root).map(drop),
        |f| {
            fs::write(f.root.join("mode"), "sleep")?;
            // Like a shell job: Kinana leads its own foreground group.
            let mut kinana = Command::new(std::env::current_exe()?)
                .args(["--exact", name, "--nocapture", "--test-threads=1"])
                .env("KINANA_SEC1_VICTIM", "1")
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .process_group(0)
                .spawn()?;
            let started = Instant::now();
            let git_pid = loop {
                if let Some(pid) = f.recorded_pid() {
                    break pid;
                }
                if started.elapsed() > Duration::from_secs(20) {
                    let _ = kinana.kill();
                    return Err(other("git never started"));
                }
                std::thread::sleep(Duration::from_millis(50));
            };
            let target = if whole_group {
                format!("-{}", kinana.id())
            } else {
                kinana.id().to_string()
            };
            Command::new("/bin/kill")
                .args([signal, "--", &target])
                .status()?;
            kinana.wait()?;
            let stopped = Instant::now();
            while alive(&git_pid)? && stopped.elapsed() < Duration::from_secs(3) {
                std::thread::sleep(Duration::from_millis(50));
            }
            let git_alive = alive(&git_pid)?;
            let left = f.scratch_left()?;
            eprintln!(
                "sec1: {signal} to Kinana ({}): git {git_pid} alive after 3 s = {git_alive}; scratch left = {left:?}",
                if whole_group {
                    "its foreground group"
                } else {
                    "its process"
                }
            );
            if git_alive {
                // Only the PID this test recorded.
                let _ = Command::new("/bin/kill").args(["-KILL", &git_pid]).status();
            }
            assert!(!git_alive, "git {git_pid} outlived Kinana");
            assert!(left.is_empty(), "scratch left behind: {left:?}");
            Ok(())
        },
    )
}

#[test]
fn sec1_1_ctrl_c_on_kinana_add_stops_git() -> Result<()> {
    interrupted_kinana_stops_git("sec1_1_ctrl_c_on_kinana_add_stops_git", "-INT", true)
}

#[test]
fn sec1_1_the_end_of_kinana_stops_git() -> Result<()> {
    interrupted_kinana_stops_git("sec1_1_the_end_of_kinana_stops_git", "-KILL", false)
}

// ---------------------------------------------------------------------------
// sec1-2: the repository's own .gitattributes convert files on checkout
// (ident, working-tree-encoding, eol), so what is written is not the tree
// `check_tree` measured: up to ~38 times larger, all of it held in Git's
// memory before it is written.
// ---------------------------------------------------------------------------

const ATTRIBUTES: &[u8] = b"*.txt ident\n*.wide ident text eol=crlf working-tree-encoding=UTF-32\n";

fn attribute_repository(root: &Path, lines: usize) -> Result<Vec<u8>> {
    let repo = repository(root)?;
    let body = b"$Id$\n".repeat(lines);
    stage_blob(&repo, ".gitattributes", ATTRIBUTES)?;
    stage_blob(&repo, "skills/demo/id.txt", &body)?;
    stage_blob(&repo, "skills/demo/id.wide", &body)?;
    commit_index(&repo, "Attributes")?;
    Ok(body)
}

#[test]
fn sec1_2_checked_out_files_are_the_blobs_that_were_measured() -> Result<()> {
    with_fake_git(
        "sec1_2_checked_out_files_are_the_blobs_that_were_measured",
        |root| attribute_repository(root, 1000).map(drop),
        |f| {
            let blob = b"$Id$\n".repeat(1000);
            let prepared = f.prepare(URL, FetchLimits::default())?;
            let id = fs::read(prepared.root.join("skills/demo/id.txt"))?;
            let wide = fs::read(prepared.root.join("skills/demo/id.wide"))?;
            eprintln!(
                "sec1: blob {} bytes; checked out: ident {} bytes ({:.1}x), ident+crlf+UTF-32 {} bytes ({:.1}x)",
                blob.len(),
                id.len(),
                id.len() as f64 / blob.len() as f64,
                wide.len(),
                wide.len() as f64 / blob.len() as f64
            );
            assert_eq!(id.len(), blob.len(), "ident changed the checked-out file");
            assert_eq!(
                wide.len(),
                blob.len(),
                "attributes changed the checked-out file"
            );
            Ok(())
        },
    )
}

/// Not a product test: Git's peak memory for the checkout of one 4 MiB blob
/// with the attributes above, with the fixture's git (no Kinana involved).
#[test]
#[ignore = "measurement for the sec1 report"]
fn measure_sec1_2_git_memory_for_converted_checkout() -> Result<()> {
    let temp = Temp::new()?;
    attribute_repository(&temp.0, 4 * 1024 * 1024 / 5)?;
    let clone = temp.0.join("clone");
    git(
        &temp.0,
        &[
            "clone",
            "--quiet",
            "--no-checkout",
            &format!("file://{}", temp.0.join("repo").display()),
            &clone.to_string_lossy(),
        ],
    )?;
    let output = Command::new("/usr/bin/time")
        .arg("-l")
        .arg(real_git()?)
        .args(["-c", "core.hooksPath=/dev/null", "-C"])
        .arg(&clone)
        .args(["checkout", "--quiet", "--force", "main", "--"])
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .output()?;
    let report = String::from_utf8_lossy(&output.stderr);
    let peak = report
        .lines()
        .find(|line| line.contains("maximum resident set size"))
        .unwrap_or("(no peak reported)")
        .trim()
        .to_string();
    let size = |path: &str| fs::metadata(clone.join(path)).map(|m| m.len()).unwrap_or(0);
    eprintln!(
        "sec1: 4 MiB blobs: id.txt {} bytes, id.wide {} bytes; git checkout {peak}",
        size("skills/demo/id.txt"),
        size("skills/demo/id.wide")
    );
    Ok(())
}

// ---------------------------------------------------------------------------
// sec1-3: directories are not limited. The ZIP path refuses paths deeper
// than 64 parts (or longer than 1024 bytes) and an empty directory costs it
// one of its 10,000 members; a GitHub tree has no depth limit, and a gitlink
// becomes an empty directory that no count sees. Shared subtrees make a pack
// of a few KiB check out as many thousands of directories.
// ---------------------------------------------------------------------------

/// A chain of `depth` directories named `d` that ends in `f.md`; Git stores
/// it once however many trees name it.
fn chain(repo: &Path, depth: usize) -> Result<String> {
    let blob = git_with(
        repo,
        &["hash-object", "-w", "--stdin"],
        b"Deep fixture file\n",
    )?;
    let mut tree = git_with(
        repo,
        &["mktree"],
        format!("100644 blob {blob}\tf.md\n").as_bytes(),
    )?;
    for _ in 1..depth {
        tree = git_with(
            repo,
            &["mktree"],
            format!("040000 tree {tree}\td\n").as_bytes(),
        )?;
    }
    Ok(tree)
}

/// Replace `skills/demo` of HEAD with SKILL.md plus `entries` (mktree lines).
fn demo_with(repo: &Path, entries: &str) -> Result<String> {
    let manifest = git(repo, &["rev-parse", "HEAD:skills/demo/SKILL.md"])?;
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
    let parent = git(repo, &["rev-parse", "HEAD"])?;
    let commit = git(repo, &["commit-tree", &root, "-p", &parent, "-m", "Trees"])?;
    git(repo, &["update-ref", "refs/heads/main", &commit])?;
    Ok(commit)
}

#[test]
fn sec1_3_paths_deeper_than_the_zip_limit_are_refused() -> Result<()> {
    with_fake_git(
        "sec1_3_paths_deeper_than_the_zip_limit_are_refused",
        |root| {
            let repo = repository(root)?;
            // skills/demo/d/…/d/f.md: 2 + 68 + 1 = 71 parts; a ZIP stops at 64.
            let deep = chain(&repo, 68)?;
            demo_with(&repo, &format!("040000 tree {deep}\td\n")).map(drop)
        },
        |f| {
            let result = f.prepare(URL, FetchLimits::default());
            if let Ok(prepared) = &result {
                let (directories, files, deepest) = count_tree(&prepared.root);
                eprintln!(
                    "sec1: deep tree prepared: {directories} directories, {files} files, deepest entry at {deepest} parts"
                );
            }
            assert!(
                result.is_err(),
                "a path of 71 parts was prepared; a ZIP refuses more than 64"
            );
            // Tightened by F1 (0.11): the refusal has its own code, comes
            // before the checkout, and leaves no scratch.
            assert_eq!(
                result.err().map(|error| error.code).as_deref(),
                Some("SOURCE_PATH_TOO_DEEP")
            );
            assert!(f.scratch_left()?.is_empty());
            Ok(())
        },
    )
}

/// F1 (0.11): the ZIP's numbers at their edge. 64 parts are prepared, 65 are
/// refused, and a path of 1025 bytes is refused, both from the tree listing
/// before the checkout writes anything.
#[test]
fn sec1_3_the_zip_depth_and_path_length_apply_at_their_edge() -> Result<()> {
    with_fake_git(
        "sec1_3_the_zip_depth_and_path_length_apply_at_their_edge",
        |root| {
            let repo = repository(root)?;
            // skills/demo + 61 more `d` + f.md = 64 parts.
            let deep = chain(&repo, 61)?;
            demo_with(&repo, &format!("040000 tree {deep}\td\n"))?;
            git(&repo, &["branch", "at64"])?;
            // 65 parts.
            let deeper = chain(&repo, 62)?;
            demo_with(&repo, &format!("040000 tree {deeper}\td\n"))?;
            git(&repo, &["branch", "at65"])?;
            // skills/demo/ (12 bytes) + four folders with their `/` + f.md
            // (4): folders of 250, 250, 251 and 254 bytes make 1025 bytes.
            // (A path of exactly 1024 bytes cannot be checked out on macOS,
            // whose PATH_MAX is 1024 with the final NUL, so only the refusal
            // is tested here.)
            let manifest = git(&repo, &["rev-parse", "main:skills/demo/SKILL.md"])?;
            for (branch, lengths) in [("bytes1025", [250, 250, 251, 254])] {
                let names = lengths
                    .iter()
                    .zip(['a', 'b', 'c', 'd'])
                    .map(|(length, letter)| letter.to_string().repeat(*length))
                    .collect::<Vec<_>>();
                let blob = git_with(&repo, &["hash-object", "-w", "--stdin"], b"Long\n")?;
                let mut inner = git_with(
                    &repo,
                    &["mktree"],
                    format!("100644 blob {blob}\tf.md\n").as_bytes(),
                )?;
                for name in names[1..].iter().rev() {
                    inner = git_with(
                        &repo,
                        &["mktree"],
                        format!("040000 tree {inner}\t{name}\n").as_bytes(),
                    )?;
                }
                let demo = git_with(
                    &repo,
                    &["mktree"],
                    format!(
                        "100644 blob {manifest}\tSKILL.md\n040000 tree {inner}\t{}\n",
                        names[0]
                    )
                    .as_bytes(),
                )?;
                let skills = git_with(
                    &repo,
                    &["mktree"],
                    format!("040000 tree {demo}\tdemo\n").as_bytes(),
                )?;
                let top = git_with(
                    &repo,
                    &["mktree"],
                    format!("040000 tree {skills}\tskills\n").as_bytes(),
                )?;
                let commit = git(&repo, &["commit-tree", &top, "-m", branch])?;
                git(&repo, &["branch", branch, &commit])?;
            }
            Ok(())
        },
        |f| {
            let prepared = f.prepare(&format!("{URL}/tree/at64"), FetchLimits::default())?;
            let (_, _, deepest) = count_tree(&prepared.root);
            assert_eq!(deepest, 64);
            drop(prepared);
            for branch in ["at65", "bytes1025"] {
                let result = f.prepare(&format!("{URL}/tree/{branch}"), FetchLimits::default());
                assert_eq!(
                    result.err().map(|error| error.code).as_deref(),
                    Some("SOURCE_PATH_TOO_DEEP"),
                    "{branch}"
                );
            }
            assert!(f.scratch_left()?.is_empty());
            Ok(())
        },
    )
}

#[test]
fn sec1_3_gitlink_directories_count_toward_the_entry_limit() -> Result<()> {
    with_fake_git(
        "sec1_3_gitlink_directories_count_toward_the_entry_limit",
        |root| {
            let repo = repository(root)?;
            let head = git(&repo, &["rev-parse", "HEAD"])?;
            // 50 gitlinks: Git checks each out as an empty directory, which a
            // ZIP can only make with one directory member each.
            let entries = (0..50)
                .map(|n| format!("160000 commit {head}\tg{n:02}\n"))
                .collect::<String>();
            demo_with(&repo, &entries).map(drop)
        },
        |f| {
            let limits = FetchLimits {
                files: 40,
                ..FetchLimits::default()
            };
            let result = f.prepare(URL, limits);
            if let Ok(prepared) = &result {
                let (directories, files, _) = count_tree(&prepared.root);
                eprintln!(
                    "sec1: entry limit 40: prepared {directories} directories and {files} files"
                );
            }
            assert!(
                result.is_err(),
                "50 gitlink directories were checked out under an entry limit of 40"
            );
            // Tightened by F1 (0.11): the entry limit's own code, and no scratch.
            assert_eq!(
                result.err().map(|error| error.code).as_deref(),
                Some("SOURCE_TOO_MANY_FILES")
            );
            assert!(f.scratch_left()?.is_empty());
            Ok(())
        },
    )
}

/// Not a product test: how large a checkout a small pack makes, and how long
/// the preview of the result takes (the audit and hash recheck every parent
/// of every directory). Default limits: it is prepared.
#[test]
#[ignore = "measurement for the sec1 report"]
fn measure_sec1_3_directory_bomb() -> Result<()> {
    use kinana_core::{ImportOptions, import, vault::Vault};
    const NAMES: usize = 1500;
    const DEPTH: usize = 100;
    with_fake_git(
        "measure_sec1_3_directory_bomb",
        |root| {
            let repo = repository(root)?;
            let shared = chain(&repo, DEPTH)?;
            let entries = (0..NAMES)
                .map(|n| format!("040000 tree {shared}\tt{n}\n"))
                .collect::<String>();
            demo_with(&repo, &entries)?;
            let pack = git(&repo, &["count-objects", "-v"])?;
            eprintln!("sec1: fixture objects: {}", pack.replace('\n', ", "));
            Ok(())
        },
        |f| {
            let started = Instant::now();
            let prepared = f.prepare(URL, FetchLimits::default())?;
            let fetched = started.elapsed();
            let pack_bytes: u64 = walkdir::WalkDir::new(prepared.root.join(".git/objects"))
                .into_iter()
                .flatten()
                .filter(|entry| entry.file_type().is_file())
                .filter_map(|entry| entry.metadata().ok())
                .map(|metadata| metadata.len())
                .sum();
            let (directories, files, deepest) = count_tree(&prepared.root);
            let vault = Vault::new(f.root.join("vault"), f.root.join("index.db"));
            vault.init(false)?;
            let started = Instant::now();
            let report = import::add_prepared(
                &vault,
                URL,
                &prepared,
                &ImportOptions {
                    dry_run: true,
                    ..Default::default()
                },
                None,
            );
            let previewed = started.elapsed();
            let started = Instant::now();
            drop(prepared);
            let removed = started.elapsed();
            eprintln!(
                "sec1: objects {pack_bytes} bytes -> {directories} directories, {files} files, depth {deepest}; fetch+checkout {fetched:?}; preview {previewed:?} ({}); scratch removal {removed:?}",
                match &report {
                    Ok(report) => format!("{} items", report.items.len()),
                    Err(error) => error.code.clone(),
                }
            );
            Ok(())
        },
    )
}

// ---------------------------------------------------------------------------
// sec1-4: a commit link (and every update fetch) puts its scratch in the
// process's temporary directory, not in the state directory the caller
// passed, so `assert_no_scratch` of `tests/github_source.rs` never looks at
// it for those links.
// ---------------------------------------------------------------------------

#[test]
fn sec1_4_a_commit_link_uses_the_state_directory() -> Result<()> {
    with_fake_git(
        "sec1_4_a_commit_link_uses_the_state_directory",
        |root| repository(root).map(drop),
        |f| {
            let commit = git(&f.root.join("repo"), &["rev-parse", "HEAD"])?;
            for input in [URL.to_string(), format!("{URL}/tree/{commit}/skills/demo")] {
                let prepared = f.prepare(&input, FetchLimits::default())?;
                eprintln!("sec1: {input} -> {}", prepared.root.display());
                assert!(
                    prepared.root.starts_with(&f.state),
                    "{input}: scratch outside the state directory: {}",
                    prepared.root.display()
                );
            }
            Ok(())
        },
    )
}

// ---------------------------------------------------------------------------
// No finding: hostile link forms (passes on 6e457b7; kept as a regression
// test). Validation writes nothing and starts no process.
// ---------------------------------------------------------------------------

#[test]
fn sec1_hostile_links_are_refused_without_writes() {
    let refused = [
        "https://github.com/acme/skills/tree/main/%2e%2e/x",
        "https://github.com/acme/skills/tree/main/x%00",
        "https://github.com/acme/skills/tree/-x",
        "https://github.com/acme/skills/tree/--upload-pack=x",
        "https://github.com/acme/skills/tree/@{u}",
        "https://github.com/acme/skills/tree/main@{1}",
        "https://github.com/acme/skills/tree/main~1",
        "https://github.com/acme/skills/tree/main^",
        "https://github.com/acme/skills/tree/a..b",
        "https://github.com/acme/skills/tree/.hidden",
        "https://github.com/acme/skills/tree/x.lock",
        "https://github.com/acme/skills/tree/main:x",
        "https://github.com/acme/skills/tree/main/skills/../..",
        "https://github.com/acme/skills/tree/main/./x",
        "https://github.com/acme/skills/tree/main//x",
        "https://github.com/acme/skills/tree/main/.git",
        "https://github.com/acme/skills/tree/main/x/.GIT/hooks",
        "https://github.com/acme/skills/tree/main/-x",
        "https://github.com/acme/skills/blob/main/../SKILL.md",
        "https://github.com/acme/skills/blob/main/x/skill.md",
        "https://github.com/acme/skills/blob/main/x/run.sh",
        "https://github.com/acme/skills/tree/ma\u{0131}n",
        "https://github.com/acme/skills/tree/\u{ff4d}ain",
        "https://github.com/acme/skills/tree/main/\u{0435}vil",
        "https://github.com/acme/skills/tree/main/x\u{200b}",
        "https://github.com/acme/skills/tree/main\\x",
        "https://github.com/acme/skills\n",
        "https://github.com/acme/skills?ref=x",
        "https://github.com/acme/skills#main",
        "https://user:token@github.com/acme/skills",
        "https://github.com@evil.example/acme/skills",
        "https://github.com.evil.example/acme/skills",
        "https://github.com:443/acme/skills",
        "https://GITHUB.com/acme/skills",
        "http://github.com/acme/skills",
        "git@github.com:acme/skills.git",
        "ssh://git@github.com/acme/skills",
        "file:///etc",
        "https://github.com/-acme/skills",
        "https://github.com/acme/-skills",
        "https://github.com/acme/.git",
        "https://github.com/acme/..git",
        "https://github.com/acme",
        "https://github.com/acme/skills/issues/1",
        "https://github.com/acme/skills/tree",
    ];
    for input in refused {
        assert!(
            sources::validate_input(input).is_err(),
            "accepted {input:?}"
        );
    }
    // A slash written as %2F in the ref has its own code (owner, 0.11 item 3).
    assert_eq!(
        sources::validate_input("https://github.com/acme/skills/tree/feature%2Fx/skills")
            .unwrap_err()
            .code,
        "SOURCE_REF_HAS_SLASH"
    );
    // Accepted syntax, refused later by Git or the checkout (recorded).
    for input in [
        "https://github.com/acme/skills/tree/HEAD/skills/demo",
        "https://github.com/acme/skills/tree/main/x.git",
        "https://github.com/acme/skills.git/",
    ] {
        assert!(sources::validate_input(input).is_ok(), "{input:?}");
    }
}
