//! 0.11, «ثبّت من رابط GitHub» (KIN-29, owner 2026-12-09), items 1, 2, 3, 6
//! and 7. Every fetch goes to a synthetic local repository through a `git`
//! wrapper first on PATH (the test injection point of `sources.rs`); no test
//! reaches the network. Each test runs in a child copy of this binary so
//! that PATH is changed for that process only.
#![cfg(unix)]

use kinana_core::import::ImportControl;
use kinana_core::sources::{self, FetchLimits};
use kinana_core::{Error, Result};
use std::collections::BTreeSet;
use std::fs;
use std::os::unix::fs::PermissionsExt;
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
            "kinana-github-{}-{}",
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

/// The fixture's own git: no user or system configuration, no hooks.
fn git(root: &Path, arguments: &[&str]) -> Result<String> {
    let mut command = Command::new(real_git()?);
    for (key, _) in std::env::vars_os() {
        if key.to_string_lossy().starts_with("GIT_") {
            command.env_remove(key);
        }
    }
    let output = command
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_TERMINAL_PROMPT", "0")
        .stdin(Stdio::null())
        .args([
            "-c",
            "core.hooksPath=/dev/null",
            "-c",
            "user.name=Source Test",
            "-c",
            "user.email=source@test.invalid",
            "-c",
            "protocol.file.allow=always",
            "-C",
        ])
        .arg(root)
        .args(arguments)
        .output()?;
    if !output.status.success() {
        return Err(other(format!(
            "git {arguments:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        )));
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
}

/// A repository at `<root>/repo` with `skills/demo/SKILL.md`, plus `files`.
fn repository(root: &Path, files: &[(&str, &[u8])]) -> Result<String> {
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
    for (path, bytes) in files {
        let path = repo.join(path);
        fs::create_dir_all(path.parent().ok_or_else(|| other("no parent"))?)?;
        fs::write(path, bytes)?;
    }
    commit(&repo, "Source fixture")
}

fn commit(repo: &Path, message: &str) -> Result<String> {
    git(repo, &["add", "--all"])?;
    git(repo, &["commit", "--quiet", "--allow-empty", "-m", message])?;
    git(repo, &["rev-parse", "HEAD"])
}

/// Bytes that do not compress, so the downloaded pack is as large as they are.
fn noise(length: usize) -> Vec<u8> {
    let mut state = 0x2545_f491_4f6c_dd1d_u64;
    (0..length)
        .map(|_| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state as u8
        })
        .collect()
}

/// The wrapper: it points the GitHub URL at `<root>/repo`, allows the file
/// protocol for that one operation, and records each clone/fetch. A `mode`
/// file makes the clone or fetch misbehave instead of running git:
/// `sleep` creates the destination and stalls; `grow` also writes 512 KiB of
/// download data first; `grow-big` writes 130 MiB. Each records its PID.
/// `grow-checkout` runs the checkout, then adds 400 KiB to the written files
/// (a checkout that writes more than its blobs).
const WRAPPER: &str = r#"#!/bin/sh
set -eu
# Whatever a redirect below misses fails here: real git may open no network.
export GIT_ALLOW_PROTOCOL=file
root="$KINANA_FAKE_ROOT"
{
  printf 'home=%s\n' "${HOME-unset}"
  printf 'home_entries=%s\n' "$(/bin/ls -A "${HOME:-/nonexistent}" 2>/dev/null | /usr/bin/tr '\n' ' ')"
  printf 'language=%s\n' "${LANGUAGE-unset}"
  printf 'lc_all=%s\n' "${LC_ALL-unset}"
  printf 'args=%s\n' "$*"
  printf -- '--\n'
} >> "$root/environment"
mode=
if [ -f "$root/mode" ]; then mode=$(cat "$root/mode"); fi
operation=
checkout=
last=
count=$#
for argument do
  if [ "$argument" = "https://github.com/acme/skills.git" ]; then argument="file://$root/repo"; fi
  if [ "$argument" = checkout ]; then checkout=1; fi
  if [ -z "$operation" ] && { [ "$argument" = clone ] || [ "$argument" = fetch ]; }; then
    operation=$argument
    printf '%s\n' "$argument" >> "$root/operations"
    set -- "$@" -c protocol.file.allow=always "$argument"
  else
    set -- "$@" "$argument"
  fi
  last=$argument
done
shift "$count"
if [ -n "$checkout" ] && [ "$mode" = grow-checkout ]; then
  "$KINANA_FAKE_REAL_GIT" "$@"
  /bin/dd if=/dev/zero bs=1024 count=400 >> "$PWD/skills/demo/grown.bin" 2>/dev/null
  exit 0
fi
case "$mode" in grow-checkout) mode= ;; esac
if [ -n "$operation" ] && [ -n "$mode" ]; then
  if [ "$operation" = clone ]; then destination=$last; else destination=$PWD; fi
  mkdir -p "$destination/.git/objects/pack"
  case "$mode" in
    grow) /bin/dd if=/dev/zero of="$destination/.git/objects/pack/tmp_pack_fake" bs=1024 count=512 2>/dev/null ;;
    grow-big) /bin/dd if=/dev/zero of="$destination/.git/objects/pack/tmp_pack_fake" bs=1048576 count=130 2>/dev/null ;;
  esac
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
    fn mode(&self, mode: &str) -> Result<()> {
        Ok(fs::write(self.root.join("mode"), mode)?)
    }

    fn operations(&self) -> Result<String> {
        Ok(fs::read_to_string(self.root.join("operations")).unwrap_or_default())
    }

    /// The process the wrapper recorded, once it has started.
    fn recorded_pid(&self) -> Option<String> {
        fs::read_to_string(self.root.join("pid"))
            .ok()
            .map(|pid| pid.trim().to_string())
    }

    /// Nothing is left in the state directory: the scratch was removed.
    fn assert_no_scratch(&self) -> Result<()> {
        if self.state.exists() {
            let left = fs::read_dir(&self.state)?
                .map(|entry| entry.map(|entry| entry.file_name()))
                .collect::<std::result::Result<Vec<_>, _>>()?;
            assert!(left.is_empty(), "scratch left behind: {left:?}");
        }
        Ok(())
    }

    fn prepare(&self, input: &str, limits: FetchLimits) -> Result<sources::PreparedSource> {
        sources::prepare_github_with_limits(input, &self.state, &ImportControl::default(), limits)
    }
}

/// `kill -0` sends no signal; it only asks whether the recorded process is
/// still there.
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
    with_fake_git_env(name, &[], setup, body)
}

/// `with_fake_git` with more environment for the child; `{root}` in a value
/// stands for the fixture's root folder.
fn with_fake_git_env(
    name: &str,
    environment: &[(&str, &str)],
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
    let mut child = Command::new(std::env::current_exe()?);
    for (key, value) in environment {
        child.env(key, value.replace("{root}", &temp.0.to_string_lossy()));
    }
    let output = child
        .args(["--exact", name, "--nocapture", "--test-threads=1"])
        .env("PATH", path)
        .env("KINANA_FAKE_TEST", name)
        .env("KINANA_FAKE_ROOT", &temp.0)
        .env("KINANA_FAKE_REAL_GIT", real_git()?)
        .stdin(Stdio::null())
        .output()?;
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success() && stdout.contains("1 passed"),
        "child {name} failed:\n{stdout}\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
    Ok(())
}

fn expect_error(result: Result<sources::PreparedSource>, code: &str) -> Error {
    match result {
        Ok(prepared) => panic!("expected {code}, prepared {}", prepared.root.display()),
        Err(error) => {
            assert_eq!(error.code, code, "{error}");
            error
        }
    }
}

const KIB: u64 = 1024;

// ---------------------------------------------------------------------------
// Item 1: limits, one error code each, and cancellation.
// ---------------------------------------------------------------------------

#[test]
fn fetch_limits_default_to_the_zip_numbers() {
    assert_eq!(
        FetchLimits::default(),
        FetchLimits {
            download_bytes: 128 * 1024 * 1024,
            checkout_bytes: 256 * 1024 * 1024,
            files: 10_000,
            time: Duration::from_secs(120),
        }
    );
}

#[test]
fn download_limit_stops_a_growing_clone_and_removes_its_scratch() -> Result<()> {
    with_fake_git(
        "download_limit_stops_a_growing_clone_and_removes_its_scratch",
        |root| repository(root, &[]).map(drop),
        |f| {
            f.mode("grow")?;
            let limits = FetchLimits {
                download_bytes: 64 * KIB,
                ..FetchLimits::default()
            };
            let started = Instant::now();
            expect_error(f.prepare(URL, limits), "SOURCE_DOWNLOAD_TOO_LARGE");
            assert!(started.elapsed() < Duration::from_secs(10));
            let pid = f.recorded_pid().ok_or_else(|| other("git never started"))?;
            assert!(!alive(&pid)?, "the clone {pid} still runs");
            f.assert_no_scratch()
        },
    )
}

#[test]
fn download_limit_uses_the_owner_number_without_a_control() -> Result<()> {
    with_fake_git(
        "download_limit_uses_the_owner_number_without_a_control",
        |root| repository(root, &[]).map(drop),
        |f| {
            // The CLI path (`kinana add <link>`) has no import control.
            f.mode("grow-big")?;
            let started = Instant::now();
            expect_error(sources::prepare(URL, &f.state), "SOURCE_DOWNLOAD_TOO_LARGE");
            assert!(started.elapsed() < Duration::from_secs(25));
            let pid = f.recorded_pid().ok_or_else(|| other("git never started"))?;
            assert!(!alive(&pid)?, "the clone {pid} still runs");
            f.assert_no_scratch()
        },
    )
}

#[test]
fn download_limit_applies_to_a_finished_clone_and_a_commit_fetch() -> Result<()> {
    with_fake_git(
        "download_limit_applies_to_a_finished_clone_and_a_commit_fetch",
        |root| repository(root, &[("skills/demo/noise.bin", &noise(256 * 1024))]).map(drop),
        |f| {
            let commit = git(&f.root.join("repo"), &["rev-parse", "HEAD"])?;
            let limits = FetchLimits {
                download_bytes: 64 * KIB,
                ..FetchLimits::default()
            };
            for input in [URL.to_string(), format!("{URL}/tree/{commit}/skills/demo")] {
                expect_error(f.prepare(&input, limits), "SOURCE_DOWNLOAD_TOO_LARGE");
                f.assert_no_scratch()?;
            }
            // The same repository within the limit is prepared.
            let prepared = f.prepare(URL, FetchLimits::default())?;
            assert!(prepared.root.join("skills/demo/noise.bin").is_file());
            drop(prepared);
            f.assert_no_scratch()
        },
    )
}

#[test]
fn checkout_size_is_refused_before_files_are_written() -> Result<()> {
    with_fake_git(
        "checkout_size_is_refused_before_files_are_written",
        |root| repository(root, &[("skills/demo/zeros.bin", &vec![0; 1024 * 1024])]).map(drop),
        |f| {
            // A megabyte of zeros downloads as a few bytes.
            let limits = FetchLimits {
                download_bytes: 256 * KIB,
                checkout_bytes: 512 * KIB,
                ..FetchLimits::default()
            };
            expect_error(f.prepare(URL, limits), "SOURCE_CHECKOUT_TOO_LARGE");
            f.assert_no_scratch()?;
            let prepared = f.prepare(
                URL,
                FetchLimits {
                    checkout_bytes: 2 * 1024 * KIB,
                    ..limits
                },
            )?;
            assert_eq!(
                fs::metadata(prepared.root.join("skills/demo/zeros.bin"))?.len(),
                1024 * 1024
            );
            Ok(())
        },
    )
}

/// sec1-2 (0.11 review): the repository's own `.gitattributes` no longer
/// change what is written. Kinana writes `.git/info/attributes` before the
/// checkout, so the files are the blobs `check_tree` measured. Before the
/// fix this CRLF checkout was 400 KiB and was refused after checkout.
#[test]
fn line_ending_attributes_do_not_change_the_checked_out_bytes() -> Result<()> {
    with_fake_git(
        "line_ending_attributes_do_not_change_the_checked_out_bytes",
        |root| {
            repository(
                root,
                &[
                    (".gitattributes", b"*.txt text eol=crlf\n"),
                    ("skills/demo/lines.txt", &vec![b'\n'; 200 * 1024]),
                ],
            )
            .map(drop)
        },
        |f| {
            // The blob is 200 KiB; checked out with CRLF it would be 400 KiB.
            let limits = FetchLimits {
                checkout_bytes: 300 * KIB,
                ..FetchLimits::default()
            };
            let prepared = f.prepare(URL, limits)?;
            assert_eq!(
                fs::read(prepared.root.join("skills/demo/lines.txt"))?,
                vec![b'\n'; 200 * 1024]
            );
            drop(prepared);
            f.assert_no_scratch()
        },
    )
}

/// The size check after the checkout stays: a checkout that writes more than
/// its blobs (the wrapper adds 400 KiB after git's own checkout) is refused.
#[test]
fn checkout_growth_is_still_caught_after_checkout() -> Result<()> {
    with_fake_git(
        "checkout_growth_is_still_caught_after_checkout",
        |root| repository(root, &[]).map(drop),
        |f| {
            f.mode("grow-checkout")?;
            let limits = FetchLimits {
                checkout_bytes: 300 * KIB,
                ..FetchLimits::default()
            };
            expect_error(f.prepare(URL, limits), "SOURCE_CHECKOUT_TOO_LARGE");
            f.assert_no_scratch()
        },
    )
}

#[test]
fn file_count_limit_has_its_own_code() -> Result<()> {
    with_fake_git(
        "file_count_limit_has_its_own_code",
        |root| {
            let names = (0..24)
                .map(|n| format!("skills/demo/references/{n}.md"))
                .collect::<Vec<_>>();
            let files = names
                .iter()
                .map(|name| (name.as_str(), b"reference\n".as_slice()))
                .collect::<Vec<_>>();
            repository(root, &files).map(drop)
        },
        |f| {
            // 28 entries (sec1-3, 0.11: folders count as a ZIP's directory
            // members do): the folders skills, skills/demo and
            // skills/demo/references, SKILL.md and 24 references.
            let limits = FetchLimits {
                files: 27,
                ..FetchLimits::default()
            };
            expect_error(f.prepare(URL, limits), "SOURCE_TOO_MANY_FILES");
            f.assert_no_scratch()?;
            let prepared = f.prepare(
                URL,
                FetchLimits {
                    files: 28,
                    ..limits
                },
            )?;
            assert!(prepared.root.join("skills/demo/references/23.md").is_file());
            Ok(())
        },
    )
}

#[test]
fn fetch_time_limit_stops_a_stalled_clone() -> Result<()> {
    with_fake_git(
        "fetch_time_limit_stops_a_stalled_clone",
        |root| repository(root, &[]).map(drop),
        |f| {
            f.mode("sleep")?;
            let limits = FetchLimits {
                time: Duration::from_secs(1),
                ..FetchLimits::default()
            };
            let started = Instant::now();
            expect_error(f.prepare(URL, limits), "SOURCE_FETCH_TIMEOUT");
            assert!(started.elapsed() < Duration::from_secs(10));
            let pid = f.recorded_pid().ok_or_else(|| other("git never started"))?;
            assert!(!alive(&pid)?, "the clone {pid} still runs");
            f.assert_no_scratch()
        },
    )
}

#[test]
fn cancel_during_clone_stops_git_and_removes_the_scratch() -> Result<()> {
    with_fake_git(
        "cancel_during_clone_stops_git_and_removes_the_scratch",
        |root| repository(root, &[]).map(drop),
        |f| {
            f.mode("sleep")?;
            let control = std::sync::Arc::new(ImportControl::default());
            let canceller = control.clone();
            let pid_file = f.root.join("pid");
            let state = f.state.clone();
            let cancel = std::thread::spawn(move || {
                let started = Instant::now();
                // Cancel once git runs and the scratch exists.
                while !(pid_file.exists() && state.exists())
                    && started.elapsed() < Duration::from_secs(20)
                {
                    std::thread::sleep(Duration::from_millis(20));
                }
                let scratch = fs::read_dir(&state)
                    .map(|entries| entries.count())
                    .unwrap_or(0);
                canceller.cancel();
                scratch
            });
            let started = Instant::now();
            let result = sources::prepare_github_with_limits(
                URL,
                &f.state,
                &control,
                FetchLimits::default(),
            );
            let scratch_while_running = cancel.join().map_err(|_| other("cancel thread"))?;
            expect_error(result, "CANCELLED");
            assert_eq!(scratch_while_running, 1, "the clone had its scratch");
            assert!(started.elapsed() < Duration::from_secs(15));
            let pid = f.recorded_pid().ok_or_else(|| other("git never started"))?;
            assert!(!alive(&pid)?, "the clone {pid} still runs");
            f.assert_no_scratch()?;
            assert_eq!(f.operations()?, "clone\n");
            Ok(())
        },
    )
}

// ---------------------------------------------------------------------------
// Item 3: link forms. Accepted: the repository, tree/<ref>/<path>,
// tree/<sha>, `.git` at the end, blob/<ref>/<path>/SKILL.md (the skill
// folder). Refused: a ref with `/`. GitHub only.
// ---------------------------------------------------------------------------

const SHA: &str = "0123456789abcdef0123456789abcdef01234567";

/// X7 (0.11 review): `validate_input` is given no folder, so the folders it
/// could write to without being told are watched: HOME, TMPDIR and the
/// working folder of the process, all one empty folder. It runs in the
/// wrapper's child, so any Git call (the network) would be recorded.
#[test]
fn accepted_link_forms_validate_without_network_or_writes() -> Result<()> {
    with_fake_git_env(
        "accepted_link_forms_validate_without_network_or_writes",
        &[("HOME", "{root}/watched"), ("TMPDIR", "{root}/watched/")],
        |root| Ok(fs::create_dir(root.join("watched"))?),
        |f| {
            let watched = f.root.join("watched");
            assert_eq!(std::env::temp_dir(), watched.join(""));
            std::env::set_current_dir(&watched)?;
            validate_accepted_link_forms()?;
            let written: Vec<_> = fs::read_dir(&watched)?
                .map(|entry| entry.map(|entry| entry.file_name()))
                .collect::<std::result::Result<_, _>>()?;
            assert!(written.is_empty(), "validation wrote {written:?}");
            assert!(
                !f.root.join("environment").exists(),
                "validation ran git:\n{}",
                fs::read_to_string(f.root.join("environment"))?
            );
            assert!(!f.state.exists());
            Ok(())
        },
    )
}

fn validate_accepted_link_forms() -> Result<()> {
    for input in [
        "https://github.com/acme/skills".to_string(),
        "https://github.com/acme/skills/".to_string(),
        "https://github.com/acme/skills.git".to_string(),
        "https://github.com/acme/skills/tree/main".to_string(),
        "https://github.com/acme/skills/tree/main/skills/demo".to_string(),
        "https://github.com/acme/skills.git/tree/main/skills/demo".to_string(),
        format!("https://github.com/acme/skills/tree/{SHA}"),
        format!("https://github.com/acme/skills/tree/{SHA}/skills/demo"),
        "https://github.com/acme/skills/blob/main/skills/demo/SKILL.md".to_string(),
        "https://github.com/acme/skills/blob/main/SKILL.md".to_string(),
        format!("https://github.com/acme/skills/blob/{SHA}/skills/demo/SKILL.md"),
    ] {
        sources::validate_input(&input).map_err(|error| other(format!("{input}: {error}")))?;
    }
    Ok(())
}

#[test]
fn a_ref_with_a_slash_is_refused_with_its_own_code_before_any_scratch() -> Result<()> {
    let temp = Temp::new()?;
    let state = temp.0.join("not-created");
    for input in [
        "https://github.com/acme/skills/tree/feature%2Fbranch/skill",
        "https://github.com/acme/skills/tree/feature%2fbranch",
        "https://github.com/acme/skills/blob/feature%2Fbranch/skill/SKILL.md",
    ] {
        let error = sources::prepare(input, &state).expect_err(input);
        assert_eq!(error.code, "SOURCE_REF_HAS_SLASH", "{input}: {error}");
        assert!(error.message.contains("commit SHA"), "{error}");
        assert_eq!(
            sources::validate_input(input).expect_err(input).code,
            "SOURCE_REF_HAS_SLASH"
        );
    }
    assert!(!state.exists());
    Ok(())
}

#[test]
fn other_blob_links_and_other_hosts_stay_refused() -> Result<()> {
    let temp = Temp::new()?;
    let state = temp.0.join("not-created");
    for input in [
        "https://github.com/acme/skills/blob/main/skills/demo/README.md",
        "https://github.com/acme/skills/blob/main/skills/demo/skill.md",
        "https://github.com/acme/skills/blob/main/skills/demo",
        "https://github.com/acme/skills/blob/main",
        "https://github.com/acme/skills/blob",
        "https://github.com/acme/skills/blob/main/../SKILL.md",
        "https://github.com/acme/skills/raw/main/skills/demo/SKILL.md",
        "https://github.com/acme/skills/commit/0123456789abcdef0123456789abcdef01234567",
        "https://github.com/acme/skills/tree/main%2e%2e/skill",
        "https://www.github.com/acme/skills",
        "https://gitlab.com/acme/skills",
        "https://raw.githubusercontent.com/acme/skills/main/skills/demo/SKILL.md",
    ] {
        let error = sources::prepare(input, &state).expect_err(input);
        assert_eq!(error.code, "INVALID_SOURCE_URL", "{input}: {error}");
    }
    assert!(!state.exists());
    Ok(())
}

#[test]
fn each_accepted_link_form_prepares_what_the_table_says() -> Result<()> {
    with_fake_git(
        "each_accepted_link_form_prepares_what_the_table_says",
        |root| {
            repository(
                root,
                &[(
                    "SKILL.md",
                    b"---\nname: top\ndescription: Top level fixture\n---\n",
                )],
            )?;
            git(&root.join("repo"), &["tag", "v1"])?;
            Ok(())
        },
        |f| {
            let commit = git(&f.root.join("repo"), &["rev-parse", "HEAD"])?;
            // (link, subpath, tracking_ref, tracking_kind)
            let cases: Vec<(String, Option<&str>, &str, &str)> = vec![
                (URL.into(), None, "HEAD", "default"),
                (format!("{URL}.git"), None, "HEAD", "default"),
                (format!("{URL}/"), None, "HEAD", "default"),
                (format!("{URL}/tree/main"), None, "main", "branch"),
                (
                    format!("{URL}/tree/main/skills/demo"),
                    Some("skills/demo"),
                    "main",
                    "branch",
                ),
                (
                    format!("{URL}.git/tree/main/skills/demo"),
                    Some("skills/demo"),
                    "main",
                    "branch",
                ),
                (
                    format!("{URL}/tree/v1/skills/demo"),
                    Some("skills/demo"),
                    "v1",
                    "tag",
                ),
                (format!("{URL}/tree/{commit}"), None, &commit, "commit"),
                (
                    format!("{URL}/tree/{commit}/skills/demo"),
                    Some("skills/demo"),
                    &commit,
                    "commit",
                ),
                (
                    format!("{URL}/blob/main/skills/demo/SKILL.md"),
                    Some("skills/demo"),
                    "main",
                    "branch",
                ),
                (format!("{URL}/blob/main/SKILL.md"), None, "main", "branch"),
                (
                    format!("{URL}/blob/{commit}/skills/demo/SKILL.md"),
                    Some("skills/demo"),
                    &commit,
                    "commit",
                ),
            ];
            for (input, subpath, reference, kind) in cases {
                let prepared = sources::prepare(&input, &f.state)
                    .map_err(|error| other(format!("{input}: {error}")))?;
                let source = &prepared.provenance;
                assert_eq!(source.kind, "github", "{input}");
                assert_eq!(source.url.as_deref(), Some(URL), "{input}");
                assert_eq!(source.subpath.as_deref(), subpath, "{input}");
                assert_eq!(source.commit.as_deref(), Some(commit.as_str()), "{input}");
                assert_eq!(source.tracking_ref.as_deref(), Some(reference), "{input}");
                assert_eq!(source.tracking_kind.as_deref(), Some(kind), "{input}");
                assert!(prepared.root.join("SKILL.md").is_file(), "{input}");
                assert_eq!(
                    prepared.root.ends_with("skills/demo"),
                    subpath.is_some(),
                    "{input}: {}",
                    prepared.root.display()
                );
                drop(prepared);
                f.assert_no_scratch()?;
            }
            Ok(())
        },
    )
}

/// «قراءة المنفّذ، تنتظر المالك»: in tree/<a>/<b>/… the first segment is the
/// ref. When it is not a branch or tag of the repository (as with a ref
/// named `feature/x`), the error has its own code and suggests the SHA.
#[test]
fn a_first_segment_that_is_not_a_ref_suggests_the_commit_sha() -> Result<()> {
    with_fake_git(
        "a_first_segment_that_is_not_a_ref_suggests_the_commit_sha",
        |root| {
            repository(root, &[])?;
            git(&root.join("repo"), &["branch", "feature/x"])?;
            Ok(())
        },
        |f| {
            let commit = git(&f.root.join("repo"), &["rev-parse", "feature/x"])?;
            let error = expect_error(
                sources::prepare(&format!("{URL}/tree/feature/x/skills/demo"), &f.state),
                "SOURCE_REF_NOT_FOUND",
            );
            assert!(error.message.contains("'feature'"), "{error}");
            assert!(error.message.contains("commit SHA"), "{error}");
            assert!(
                error
                    .message
                    .contains(&format!("{URL}/tree/<commit-sha>/<path>")),
                "{error}"
            );
            f.assert_no_scratch()?;
            // The SHA of that branch, as the message suggests, works.
            let prepared = sources::prepare(&format!("{URL}/tree/{commit}/skills/demo"), &f.state)?;
            assert!(prepared.root.join("SKILL.md").is_file());
            Ok(())
        },
    )
}

// ---------------------------------------------------------------------------
// Item 2: symbolic links in the repository get the folder import's treatment.
// ---------------------------------------------------------------------------

fn manifest(name: &str) -> String {
    format!(
        "---\nname: {name}\ndescription: Fixture skill {name}\n---\n# {name}\nRead the fixture.\n"
    )
}

#[cfg(unix)]
fn link(target: impl AsRef<Path>, at: &Path) -> Result<()> {
    fs::create_dir_all(at.parent().ok_or_else(|| other("no parent"))?)?;
    Ok(std::os::unix::fs::symlink(target, at)?)
}

/// `<root>/outside` is outside the repository; `<root>/repo` has one skill per
/// case: a link to a file outside (relative and absolute), to a folder
/// outside, a link inside the skill, a link inside the repository but outside
/// the skill, SKILL.md itself as a link, and a linked skill folder.
fn symlink_repository(root: &Path) -> Result<()> {
    let outside = root.join("outside");
    fs::create_dir_all(outside.join("dir"))?;
    fs::create_dir_all(outside.join("skill"))?;
    fs::write(outside.join("secret.txt"), "OUTSIDE SECRET\n")?;
    fs::write(outside.join("dir/notes.md"), "OUTSIDE NOTES\n")?;
    fs::write(outside.join("skill/SKILL.md"), manifest("outside-skill"))?;
    let skills = [
        "plain",
        "file-out",
        "file-out-absolute",
        "dir-out",
        "internal",
        "repo-internal",
    ];
    let manifests = skills
        .iter()
        .map(|name| (format!("skills/{name}/SKILL.md"), manifest(name)))
        .collect::<Vec<_>>();
    let mut files = manifests
        .iter()
        .map(|(path, text)| (path.as_str(), text.as_bytes()))
        .collect::<Vec<_>>();
    files.push(("shared/common.md", b"Shared inside the repository\n"));
    repository(root, &files)?;
    let repo = root.join("repo");
    let skills = repo.join("skills");
    link(
        "../../../outside/secret.txt",
        &skills.join("file-out/secret.txt"),
    )?;
    link(
        outside.join("secret.txt"),
        &skills.join("file-out-absolute/secret.txt"),
    )?;
    link("../../../outside/dir", &skills.join("dir-out/notes"))?;
    link("SKILL.md", &skills.join("internal/alias.md"))?;
    link(
        "../../shared/common.md",
        &skills.join("repo-internal/shared.md"),
    )?;
    fs::create_dir_all(skills.join("manifest-link"))?;
    link(
        "../../../outside/skill/SKILL.md",
        &skills.join("manifest-link/SKILL.md"),
    )?;
    link("../../outside/skill", &skills.join("linked"))?;
    commit(&repo, "Symbolic links")?;
    // Every link is a link in Git, not a copy of its target.
    let listed = git(&repo, &["ls-files", "-s"])?;
    assert_eq!(
        listed
            .lines()
            .filter(|line| line.starts_with("120000"))
            .count(),
        7,
        "{listed}"
    );
    Ok(())
}

/// (relative path, status, error code, audit level, audit findings)
type Row = (String, String, Option<String>, String, Vec<String>);

fn rows(report: &kinana_core::ImportReport, root: &Path) -> Result<Vec<Row>> {
    let mut rows = report
        .items
        .iter()
        .map(|item| {
            let relative = item
                .path
                .strip_prefix(root)
                .map_err(|error| other(format!("{}: {error}", item.path.display())))?;
            Ok((
                relative.to_string_lossy().into_owned(),
                serde_json::to_value(item.status)
                    .map_err(|error| other(error.to_string()))?
                    .as_str()
                    .unwrap_or_default()
                    .to_string(),
                item.error
                    .as_ref()
                    .map(|error| error.split(':').next().unwrap_or_default().to_string()),
                item.audit.level.clone(),
                item.audit.findings.clone(),
            ))
        })
        .collect::<Result<Vec<_>>>()?;
    rows.sort();
    Ok(rows)
}

#[test]
fn repository_symlinks_get_the_folder_import_treatment() -> Result<()> {
    use kinana_core::{ImportOptions, import, vault::Vault};
    with_fake_git(
        "repository_symlinks_get_the_folder_import_treatment",
        symlink_repository,
        |f| {
            let repo = f.root.join("repo");
            let vault = Vault::new(f.root.join("vault"), f.root.join("index.db"));
            vault.init(false)?;
            let preview = ImportOptions {
                dry_run: true,
                ..Default::default()
            };
            let prepared = sources::prepare(URL, &f.state)?;
            let github = rows(
                &import::add_prepared(&vault, URL, &prepared, &preview, None)?,
                &prepared.root,
            )?;
            let folder = rows(
                &import::add(&vault, &repo.to_string_lossy(), &f.state, &preview)?,
                &repo,
            )?;
            for row in &github {
                eprintln!("github: {row:?}");
            }
            assert_eq!(github, folder, "the two import paths differ");
            let by_path = |path: &str| {
                github
                    .iter()
                    .find(|row| row.0 == path)
                    .unwrap_or_else(|| panic!("{path} missing from {github:?}"))
                    .clone()
            };
            for path in ["skills/demo", "skills/plain"] {
                let row = by_path(path);
                assert_eq!((row.1.as_str(), row.2.as_deref()), ("new", None), "{row:?}");
            }
            // Outside the repository: refused, and the audit calls it risky.
            for path in [
                "skills/file-out",
                "skills/file-out-absolute",
                "skills/dir-out",
                "skills/manifest-link",
            ] {
                let row = by_path(path);
                assert_eq!(row.1, "broken", "{row:?}");
                assert_eq!(row.2.as_deref(), Some("SYMLINK_REJECTED"), "{row:?}");
                assert_eq!(row.3, "risky", "{row:?}");
            }
            // Inside the repository but outside the skill: the same, risky.
            let row = by_path("skills/repo-internal");
            assert_eq!(
                (row.1.as_str(), row.2.as_deref(), row.3.as_str()),
                ("broken", Some("SYMLINK_REJECTED"), "risky"),
                "{row:?}"
            );
            // Inside the skill: refused as a folder import refuses it.
            let row = by_path("skills/internal");
            assert_eq!(
                (row.1.as_str(), row.2.as_deref()),
                ("broken", Some("SYMLINK_REJECTED")),
                "{row:?}"
            );
            assert_ne!(row.3, "risky", "{row:?}");
            // A linked skill folder is not followed by either path.
            assert!(github.iter().all(|row| row.0 != "skills/linked"));
            // A link given as the subpath itself is refused by both before
            // any skill is read, with the same code: the path the user chose
            // is a link (SYMLINK_PATH, "choose the real source folder"). X8,
            // 0.11 review: the GitHub path gave SYMLINK_REJECTED before.
            let commit = git(&repo, &["rev-parse", "HEAD"])?;
            for input in [
                format!("{URL}/tree/main/skills/linked"),
                format!("{URL}/tree/{commit}/skills/linked"),
                format!("{URL}/tree/main/skills/linked/SKILL.md"),
                format!("{URL}/blob/main/skills/linked/SKILL.md"),
                format!("{URL}/blob/{commit}/skills/linked/SKILL.md"),
            ] {
                let error = sources::prepare(&input, &f.state).expect_err(&input);
                assert_eq!(error.code, "SYMLINK_PATH", "{input}: {error}");
                assert!(error.message.contains("skills/linked"), "{error}");
            }
            let folder_link = import::add(
                &vault,
                &repo.join("skills/linked").to_string_lossy(),
                &f.state,
                &preview,
            )
            .expect_err("folder through a link");
            assert_eq!(folder_link.code, "SYMLINK_PATH", "{folder_link}");
            drop(prepared);
            f.assert_no_scratch()?;
            // Nothing outside the repository was read into the vault.
            assert!(fs::read_dir(vault.root.join("skills"))?.next().is_none());
            Ok(())
        },
    )
}

// ---------------------------------------------------------------------------
// Item 6: Git LFS files that arrive as a text pointer get a preview notice.
// ---------------------------------------------------------------------------

const LFS_POINTER: &[u8] = b"version https://git-lfs.github.com/spec/v1\noid sha256:4d7a214614ab2935c943f9e0ff69d22eadbb8f32b1258daaa5e2ca24d17e2393\nsize 12345\n";

#[test]
fn lfs_pointers_are_named_in_the_preview() -> Result<()> {
    use kinana_core::{ImportOptions, diagnostics, import, vault::Vault};
    with_fake_git(
        "lfs_pointers_are_named_in_the_preview",
        |root| {
            let other_manifest = manifest("other");
            repository(
                root,
                &[
                    // sec1-2: before the attribute guard, `eol=crlf` turned
                    // the `.pt` pointer's newlines into CRLF and hid it.
                    (
                        ".gitattributes",
                        b"*.bin filter=lfs diff=lfs merge=lfs -text\n*.pt filter=lfs text eol=crlf\n",
                    ),
                    ("skills/demo/model.bin", LFS_POINTER),
                    ("skills/demo/eol.pt", LFS_POINTER),
                    ("skills/demo/data/weights.bin", LFS_POINTER),
                    // Text that only starts like a pointer is not one.
                    (
                        "skills/demo/notes.md",
                        b"version https://git-lfs.github.com/spec/v1 is the pointer format\n",
                    ),
                    ("skills/other/SKILL.md", other_manifest.as_bytes()),
                ],
            )
            .map(drop)
        },
        |f| {
            let vault = Vault::new(f.root.join("vault"), f.root.join("index.db"));
            vault.init(false)?;
            let prepared = sources::prepare(URL, &f.state)?;
            // The clone sets the LFS filters empty: the pointer is checked out.
            assert_eq!(
                fs::read(prepared.root.join("skills/demo/model.bin"))?,
                LFS_POINTER
            );
            let preview = ImportOptions {
                dry_run: true,
                ..Default::default()
            };
            let report = import::add_prepared(&vault, URL, &prepared, &preview, None)?;
            let desktop = diagnostics::import(&report)?;
            let demo = report
                .items
                .iter()
                .position(|item| item.path.ends_with("skills/demo"))
                .ok_or_else(|| other("demo missing"))?;
            let other_skill = report
                .items
                .iter()
                .position(|item| item.path.ends_with("skills/other"))
                .ok_or_else(|| other("other missing"))?;
            // How it shows (0.11 item 6: «تحقق أول كيف تظهر اليوم»).
            eprintln!(
                "LFS preview: status={:?} audit={} findings={:?} warnings={:?} diagnostic_codes={}",
                report.items[demo].status,
                report.items[demo].audit.level,
                report.items[demo].audit.findings,
                report.warnings,
                desktop["diagnostic_codes"]
            );
            assert_eq!(
                desktop["items"][demo]["lfs_pointers"],
                serde_json::json!(["data/weights.bin", "eol.pt", "model.bin"]),
                "{desktop}"
            );
            assert!(desktop["items"][other_skill].get("lfs_pointers").is_none());
            let codes = desktop["diagnostic_codes"]
                .as_array()
                .ok_or_else(|| other("no codes"))?;
            assert!(codes.contains(&"SOURCE_LFS_POINTER".into()), "{codes:?}");
            // The CLI reads the same notice in its warnings; its JSON shape is
            // unchanged (no new field).
            assert!(
                report
                    .warnings
                    .iter()
                    .any(|warning| warning.contains("Git LFS")
                        && warning.contains("data/weights.bin, eol.pt, model.bin")),
                "{:?}",
                report.warnings
            );
            let cli = serde_json::to_value(&report).map_err(|error| other(error.to_string()))?;
            assert!(cli["items"][demo].get("lfs_pointers").is_none(), "{cli}");
            // A pointer is a preview notice, not a refusal or an audit finding.
            assert_eq!(
                serde_json::to_value(report.items[demo].status)
                    .map_err(|error| other(error.to_string()))?,
                "new"
            );
            Ok(())
        },
    )
}

// ---------------------------------------------------------------------------
// Item 7: «لا سوق، ولا قوائم ترتيب، ولا submodules.» A gitlink is never
// fetched, through a branch link or a commit link.
// ---------------------------------------------------------------------------

#[test]
fn submodules_are_never_fetched() -> Result<()> {
    use kinana_core::{ImportOptions, import, vault::Vault};
    with_fake_git(
        "submodules_are_never_fetched",
        |root| {
            // The submodule's own repository holds a skill; were it fetched,
            // the preview would list it.
            let sub = root.join("sub");
            fs::create_dir_all(sub.join("hidden"))?;
            git(
                &sub,
                &["init", "--quiet", "--initial-branch=main", "--template="],
            )?;
            fs::write(sub.join("hidden/SKILL.md"), manifest("submodule-skill"))?;
            let sub_commit = commit(&sub, "Submodule")?;
            repository(
                root,
                &[(
                    ".gitmodules",
                    format!(
                        "[submodule \"vendor/sub\"]\n\tpath = vendor/sub\n\turl = file://{}\n",
                        sub.display()
                    )
                    .as_bytes(),
                )],
            )?;
            let repo = root.join("repo");
            git(
                &repo,
                &[
                    "update-index",
                    "--add",
                    "--cacheinfo",
                    &format!("160000,{sub_commit},vendor/sub"),
                ],
            )?;
            git(&repo, &["commit", "--quiet", "-m", "Gitlink"])?;
            let tree = git(&repo, &["ls-tree", "-r", "HEAD"])?;
            assert!(tree.contains("160000 commit"), "{tree}");
            Ok(())
        },
        |f| {
            let repo = f.root.join("repo");
            let commit = git(&repo, &["rev-parse", "HEAD"])?;
            let vault = Vault::new(f.root.join("vault"), f.root.join("index.db"));
            vault.init(false)?;
            let preview = ImportOptions {
                dry_run: true,
                ..Default::default()
            };
            for input in [URL.to_string(), format!("{URL}/tree/{commit}")] {
                let before = f.operations()?.lines().count();
                let prepared = sources::prepare(&input, &f.state)?;
                // One clone or fetch for the repository, none for the gitlink.
                assert_eq!(f.operations()?.lines().count(), before + 1, "{input}");
                let gitlink = prepared.root.join("vendor/sub");
                assert!(
                    !gitlink.exists() || fs::read_dir(&gitlink)?.next().is_none(),
                    "{input}: the submodule was checked out"
                );
                assert!(!prepared.root.join(".git/modules").exists(), "{input}");
                let report = import::add_prepared(&vault, &input, &prepared, &preview, None)?;
                let names = report
                    .items
                    .iter()
                    .filter_map(|item| item.name.clone())
                    .collect::<Vec<_>>();
                assert_eq!(names, ["demo"], "{input}");
                drop(prepared);
                f.assert_no_scratch()?;
            }
            Ok(())
        },
    )
}

// ---------------------------------------------------------------------------
// Review xr1 of 0.11. Fails on 6e457b7; see docs/0.11-review-xr1.md, X2.
// ---------------------------------------------------------------------------

/// Finding X2: the app tells the user that «معاينة» copies the repository
/// into a temporary folder in ~/.kinana/imports (the state directory the
/// bridge passes), and every cleanup check of this file looks there
/// (`assert_no_scratch`). A `tree/<sha>` or `blob/<sha>/…` link is fetched by
/// `fetch_github_ref`, whose scratch is in the system temp directory, so
/// those checks pass for a commit link whatever happens to its scratch.
#[test]
fn xr1_a_commit_link_keeps_its_scratch_under_the_state_directory() -> Result<()> {
    with_fake_git(
        "xr1_a_commit_link_keeps_its_scratch_under_the_state_directory",
        |root| repository(root, &[]).map(drop),
        |f| {
            let commit = git(&f.root.join("repo"), &["rev-parse", "HEAD"])?;
            for input in [
                format!("{URL}/tree/{commit}/skills/demo"),
                format!("{URL}/blob/{commit}/skills/demo/SKILL.md"),
            ] {
                let prepared = sources::prepare(&input, &f.state)?;
                assert!(
                    prepared.root.starts_with(&f.state),
                    "{input}: prepared at {}, outside the state directory {}",
                    prepared.root.display(),
                    f.state.display()
                );
            }
            Ok(())
        },
    )
}

/// sec1-5 and X6 (0.11 reviews). Kinana runs with a HOME that holds a
/// `.netrc` and a `.gitconfig`, `LANGUAGE=de` and `LC_ALL=de_DE.UTF-8`.
/// Every source Git command (branch link: clone; commit link: fetch) gets a
/// private, empty HOME instead, no `LANGUAGE`, `LC_ALL=C`, and `gc.auto=0`
/// with `maintenance.auto=false`.
#[test]
fn source_git_has_a_private_empty_home_no_housekeeping_and_untranslated_messages() -> Result<()> {
    let name = "source_git_has_a_private_empty_home_no_housekeeping_and_untranslated_messages";
    with_fake_git_env(
        name,
        &[
            ("HOME", "{root}/user-home"),
            ("LANGUAGE", "de"),
            ("LC_ALL", "de_DE.UTF-8"),
        ],
        |root| {
            let commit = repository(root, &[])?;
            fs::write(root.join("commit"), commit.trim())?;
            let home = root.join("user-home");
            fs::create_dir(&home)?;
            fs::write(
                home.join(".netrc"),
                "machine github.com login user password secret\n",
            )?;
            fs::write(home.join(".gitconfig"), "[user]\n\tname = User\n")?;
            Ok(())
        },
        |f| {
            // Read, not asked of git: the fixture's git here is the wrapper.
            let commit = fs::read_to_string(f.root.join("commit"))?;
            sources::prepare(URL, &f.state)?;
            sources::prepare(&format!("{URL}/tree/{commit}/skills/demo"), &f.state)?;
            let environment = fs::read_to_string(f.root.join("environment"))?;
            let records: Vec<&str> = environment
                .split("--\n")
                .filter(|record| !record.trim().is_empty())
                .collect();
            assert!(
                records.iter().any(|r| r.contains(" clone "))
                    && records.iter().any(|r| r.contains(" fetch ")),
                "{environment}"
            );
            let user_home = f.root.join("user-home");
            // Every problem of every command, so one run shows them all.
            let mut problems = BTreeSet::new();
            for record in records {
                let field = |key: &str| {
                    record
                        .lines()
                        .find_map(|line| line.strip_prefix(&format!("{key}=")))
                        .unwrap_or("missing")
                        .to_string()
                };
                let home = field("home");
                if home == "unset" || Path::new(&home).starts_with(&user_home) {
                    problems.insert("the user's HOME reached Git".to_string());
                }
                if !Path::new(&home).starts_with(&f.state) {
                    problems.insert("Git's HOME is not a private folder in the state".into());
                }
                if !field("home_entries").is_empty() {
                    problems.insert(format!("Git's HOME holds {}", field("home_entries")));
                }
                if field("language") != "unset" {
                    problems.insert(format!("LANGUAGE={}", field("language")));
                }
                if field("lc_all") != "C" {
                    problems.insert(format!("LC_ALL={}", field("lc_all")));
                }
                let args = field("args");
                for setting in ["-c gc.auto=0", "-c maintenance.auto=false"] {
                    if !args.contains(setting) {
                        problems.insert(format!("no {setting}"));
                    }
                }
            }
            assert!(problems.is_empty(), "{problems:#?}");
            Ok(())
        },
    )
}
