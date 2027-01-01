//! A skill folder of a large GitHub repository is downloaded without the rest
//! of it, and anything unexpected ends in the whole download. Every fetch goes
//! to a synthetic local repository through a `git` wrapper first on PATH; no
//! test reaches the network. Each test runs in a child copy of this binary so
//! that PATH is changed for that process only.
#![cfg(unix)]

use kinana_core::import::{self, ImportControl};
use kinana_core::source_updates::{self, UpdateOptions};
use kinana_core::sources::{self, FetchLimits, PreparedSource};
use kinana_core::{Error, ImportOptions, Result, vault::Vault};
use std::collections::BTreeMap;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

static NEXT: AtomicU64 = AtomicU64::new(0);
const URL: &str = "https://github.com/acme/skills";

/// The wrapper points the GitHub URL at `<root>/repo` and records each
/// download: `whole`, `partial` (without files) or `files` (files by name).
/// The `mode` file makes the server or the connection misbehave.
const WRAPPER: &str = r#"#!/bin/sh
set -eu
root="$KINANA_FAKE_ROOT"
mode=
if [ -f "$root/mode" ]; then mode=$(cat "$root/mode"); fi
operation=
for argument do
  case "$argument" in
    clone|fetch) operation=whole ;;
    ls-remote) operation=question ;;
    --filter=*) if [ "$operation" != files ]; then operation=partial; fi ;;
    --no-write-fetch-head) operation=files ;;
  esac
done
if [ -z "$operation" ]; then
  # In a repository with files left out, only the downloads may use the
  # network, whether or not Git knows GIT_NO_LAZY_FETCH.
  if grep -qs promisor .git/config; then
    case "${GIT_NO_LAZY_FETCH-} $*" in
      "1 "*protocol.https.allow=always*protocol.https.allow=never*) ;;
      *) echo "online $*" >> "$root/operations" ;;
    esac
  fi
  exec "$KINANA_FAKE_REAL_GIT" "$@"
fi
if [ "$operation" != question ]; then echo "$operation" >> "$root/operations"; fi
last=
count=$#
for argument do
  shift
  case "$argument" in
    https://github.com/acme/skills.git) argument="file://$root/repo" ;;
    clone|fetch|ls-remote) set -- "$@" -c protocol.file.allow=always ;;
    --filter=*)
      if [ "$mode" = ignores-filter ]; then continue; fi
      if [ "$mode" = sends-everything ]; then argument=--filter=blob:limit=1g; fi ;;
  esac
  set -- "$@" "$argument"
done
case "$operation-$mode" in
  whole-trickles)
    # The first download brings 2 MiB, then nothing more.
    if [ "$(wc -l < "$root/operations")" -eq 1 ]; then
      head -c 2097152 /dev/zero > arrived; exec /bin/sleep 60
    fi ;;
  partial-sends-tag)
    # The annotated tag that was asked for, and nothing it points at.
    "$KINANA_FAKE_REAL_GIT" "$@"
    tag=$("$KINANA_FAKE_REAL_GIT" rev-parse FETCH_HEAD)
    "$KINANA_FAKE_REAL_GIT" cat-file tag "$tag" > "$root/tag"
    rm -rf .git/objects/pack/*
    "$KINANA_FAKE_REAL_GIT" hash-object -t tag -w "$root/tag" > /dev/null
    exit 0 ;;
  partial-stalls-early) exec /bin/sleep 60 ;;
  partial-moves|files-moves)
    # The branch moves before each of the two requests.
    "$KINANA_FAKE_REAL_GIT" -C "$root/repo" update-ref refs/heads/main "refs/heads/$operation" ;;
  partial-refuses-filter) echo "fatal: filter refused" >&2; exit 128 ;;
  files-sends-nothing) exit 0 ;;
  files-drops)
    echo partial > .git/objects/pack/tmp_pack_dropped
    echo "fatal: early EOF" >&2; exit 128 ;;
  files-sends-some)
    # Every file but the last one asked for.
    count=$#
    for argument do
      shift; count=$((count - 1))
      if [ "$count" -gt 0 ]; then set -- "$@" "$argument"; fi
    done ;;
  files-stalls) echo $$ > "$root/pid.tmp"; mv "$root/pid.tmp" "$root/pid"; exec /bin/sleep 60 ;;
esac
if [ "$operation" = whole ]; then
  "$KINANA_FAKE_REAL_GIT" "$@" || exit $?
  # The first download of a large repository runs until it is stopped, so
  # that it is seen running however busy the machine is.
  if [ "$mode" != outdated ] && [ "$(wc -l < "$root/operations")" -eq 1 ] &&
    [ "$(du -sk . | cut -f1)" -gt 4096 ]; then exec /bin/sleep 60; fi
  exit 0
fi
exec "$KINANA_FAKE_REAL_GIT" "$@"
"#;

fn other(message: impl Into<String>) -> Error {
    std::io::Error::other(message.into()).into()
}

fn real_git() -> Result<PathBuf> {
    let path = std::env::var_os("PATH").ok_or_else(|| other("PATH is missing"))?;
    std::env::split_paths(&path)
        .map(|directory| directory.join("git"))
        .find(|git| git.is_file())
        .ok_or_else(|| other("git executable is missing"))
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
        .stdin(Stdio::null())
        .args(["-c", "user.name=Source Test"])
        .args(["-c", "user.email=source@test.invalid", "-C"])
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

fn manifest(name: &str) -> String {
    format!("---\nname: {name}\ndescription: Review source fixtures\n---\nRead the fixture.\n")
}

fn write(repo: &Path, path: &str, bytes: impl AsRef<[u8]>) -> Result<()> {
    let path = repo.join(path);
    fs::create_dir_all(path.parent().ok_or_else(|| other("no parent"))?)?;
    Ok(fs::write(path, bytes)?)
}

/// `size` bytes that do not compress.
fn noise(size: usize) -> Vec<u8> {
    let mut state = 0x2545_f491_4f6c_dd1d_u64;
    (0..size)
        .map(|_| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state as u8
        })
        .collect()
}

fn commit(repo: &Path) -> Result<String> {
    git(repo, &["commit", "--quiet", "-m", "Source fixture"])?;
    git(repo, &["rev-parse", "HEAD"])
}

/// `<root>/repo` with two skills, everything Git could treat specially inside
/// one of them, and `extra` bytes outside both.
fn repository(root: &Path, extra: usize) -> Result<()> {
    let repo = root.join("repo");
    fs::create_dir(&repo)?;
    git(&repo, &["init", "--quiet", "-b", "main", "--template="])?;
    git(&repo, &["config", "uploadpack.allowFilter", "true"])?;
    write(&repo, "docs/large.bin", noise(extra))?;
    write(&repo, "skills/demo/SKILL.md", manifest("demo"))?;
    write(&repo, "skills/demo/scripts/run.sh", "#!/bin/sh\nexit 0\n")?;
    fs::set_permissions(
        repo.join("skills/demo/scripts/run.sh"),
        fs::Permissions::from_mode(0o755),
    )?;
    write(&repo, "skills/demo/ident.txt", "$Id$\nsecond line\n")?;
    write(
        &repo,
        "skills/demo/model.bin",
        format!(
            "version https://git-lfs.github.com/spec/v1\noid sha256:{}\nsize 12345\n",
            "a".repeat(64)
        ),
    )?;
    write(&repo, "skills/second [a]*/SKILL.md", manifest("second"))?;
    git(&repo, &["add", "--all"])?;
    // Outside the skill, and would change every file inside it.
    write(
        &repo,
        ".gitattributes",
        "* text eol=crlf ident\n*.bin filter=lfs\n",
    )?;
    let attributes = git(
        &repo,
        &["hash-object", "-w", "--no-filters", ".gitattributes"],
    )?;
    git(
        &repo,
        &[
            "update-index",
            "--add",
            "--cacheinfo",
            &format!("100644,{attributes},.gitattributes"),
        ],
    )?;
    commit(&repo).map(drop)
}

/// The same, and a submodule and two links inside the skill.
fn odd_repository(root: &Path) -> Result<()> {
    repository(root, LARGE)?;
    let repo = root.join("repo");
    let head = git(&repo, &["rev-parse", "HEAD"])?;
    let mut entries = vec![format!("160000,{head},skills/demo/submodule")];
    for (name, target) in [("inside", "SKILL.md"), ("outside", "../../../../secret")] {
        write(root, "target", target)?;
        let target = root.join("target");
        let object = git(&repo, &["hash-object", "-w", &target.to_string_lossy()])?;
        entries.push(format!("120000,{object},skills/demo/{name}"));
    }
    for entry in entries {
        git(&repo, &["update-index", "--add", "--cacheinfo", &entry])?;
    }
    commit(&repo).map(drop)
}

const MEDIUM: usize = 2 * 1024 * 1024;
const LARGE: usize = 5 * 1024 * 1024;

struct Fixture {
    root: PathBuf,
    state: PathBuf,
}

impl Fixture {
    fn mode(&self, mode: &str) -> Result<()> {
        Ok(fs::write(self.root.join("mode"), mode)?)
    }

    /// The downloads since the last call.
    fn operations(&self) -> Result<Vec<String>> {
        let path = self.root.join("operations");
        let operations = fs::read_to_string(&path).unwrap_or_default();
        fs::write(&path, "")?;
        Ok(operations.lines().map(str::to_string).collect())
    }

    fn prepare(&self, input: &str, limits: FetchLimits) -> Result<PreparedSource> {
        sources::prepare_github_with_limits(input, &self.state, &ImportControl::default(), limits)
    }

    /// What `input` gives from a server that never leaves a file out.
    fn whole(&self, input: &str) -> Result<PreparedSource> {
        self.mode("ignores-filter")?;
        let prepared = self.prepare(input, FetchLimits::default());
        self.mode("")?;
        self.operations()?;
        prepared
    }

    fn assert_no_scratch(&self) -> Result<()> {
        let left = fs::read_dir(&self.state)?.count();
        assert_eq!(left, 0, "scratch left behind");
        Ok(())
    }
}

/// Every entry under `root` but `.git`: its mode, and its bytes or target.
fn tree(root: &Path) -> Result<BTreeMap<PathBuf, (u32, Vec<u8>)>> {
    let mut entries = BTreeMap::new();
    let mut folders = vec![root.to_path_buf()];
    while let Some(folder) = folders.pop() {
        for entry in fs::read_dir(folder)? {
            let path = entry?.path();
            if path == root.join(".git") {
                continue;
            }
            let metadata = fs::symlink_metadata(&path)?;
            let bytes = if metadata.is_symlink() {
                fs::read_link(&path)?.into_os_string().into_encoded_bytes()
            } else if metadata.is_dir() {
                folders.push(path.clone());
                Vec::new()
            } else {
                fs::read(&path)?
            };
            let relative = path.strip_prefix(root).unwrap_or(&path).to_path_buf();
            entries.insert(relative, (metadata.permissions().mode(), bytes));
        }
    }
    Ok(entries)
}

/// Runs `setup` here, then `body` in a child copy of this test binary whose
/// PATH starts with the wrapper.
fn with_fake_git(
    name: &str,
    setup: impl FnOnce(&Path) -> Result<()>,
    body: impl FnOnce(&Fixture) -> Result<()>,
) -> Result<()> {
    if let Some(root) = std::env::var_os("KINANA_FAKE_ROOT") {
        let root = PathBuf::from(root);
        return body(&Fixture {
            state: root.join("state"),
            root,
        });
    }
    let root = std::env::temp_dir().canonicalize()?.join(format!(
        "kinana-folders-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    fs::create_dir(&root)?;
    struct Remove(PathBuf);
    impl Drop for Remove {
        fn drop(&mut self) {
            let _cleanup = fs::remove_dir_all(&self.0);
        }
    }
    let _remove = Remove(root.clone());
    setup(&root)?;
    write(&root, "bin/git", WRAPPER)?;
    fs::set_permissions(root.join("bin/git"), fs::Permissions::from_mode(0o700))?;
    let inherited = std::env::var_os("PATH").ok_or_else(|| other("PATH is missing"))?;
    let path = std::env::join_paths(
        std::iter::once(root.join("bin")).chain(std::env::split_paths(&inherited)),
    )
    .map_err(|error| other(error.to_string()))?;
    let output = Command::new(std::env::current_exe()?)
        .args(["--exact", name, "--nocapture", "--test-threads=1"])
        .env("PATH", path)
        .env("KINANA_FAKE_ROOT", &root)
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

fn vault_of(f: &Fixture) -> Vault {
    Vault::new(f.root.join("vault"), f.root.join("index.db"))
}

fn code(result: Result<PreparedSource>) -> String {
    result.map_or_else(|error| error.code, |_| "prepared".into())
}

#[test]
fn a_small_repository_is_downloaded_once_and_whole() -> Result<()> {
    once_and_whole("a_small_repository_is_downloaded_once_and_whole", 1024)
}

/// Asking again would take longer than the rest of it.
#[test]
fn a_medium_repository_on_a_fast_link_is_downloaded_once_and_whole() -> Result<()> {
    once_and_whole(
        "a_medium_repository_on_a_fast_link_is_downloaded_once_and_whole",
        MEDIUM,
    )
}

fn once_and_whole(name: &str, extra: usize) -> Result<()> {
    with_fake_git(
        name,
        |root| repository(root, extra),
        |f| {
            let commit = git(&f.root.join("repo"), &["rev-parse", "HEAD"])?;
            for input in [
                URL.to_string(),
                format!("{URL}/tree/main/skills/demo"),
                format!("{URL}/tree/{commit}/skills/demo"),
            ] {
                f.prepare(&input, FetchLimits::default())?;
                assert_eq!(f.operations()?, ["whole"], "{input}");
            }
            f.assert_no_scratch()
        },
    )
}

#[test]
fn a_large_repository_gives_the_same_skill_folder_without_the_rest() -> Result<()> {
    with_fake_git(
        "a_large_repository_gives_the_same_skill_folder_without_the_rest",
        odd_repository,
        |f| {
            let commit = git(&f.root.join("repo"), &["rev-parse", "HEAD"])?;
            for (input, folder) in [
                (format!("{URL}/tree/main/skills/demo"), ""),
                (format!("{URL}/tree/{commit}/skills/demo"), ""),
                (format!("{URL}/blob/main/skills/demo/SKILL.md"), ""),
                (format!("{URL}/tree/main/skills"), ""),
                (URL.to_string(), "skills"),
            ] {
                let whole = f.whole(&input)?;
                let prepared = f.prepare(&input, FetchLimits::default())?;
                assert_eq!(f.operations()?, ["whole", "partial", "files"], "{input}");
                let written = tree(&prepared.root.join(folder))?;
                assert_eq!(written, tree(&whole.root.join(folder))?, "{input}");
                assert!(written.len() > 3, "{input}");
                let source = |prepared: &PreparedSource| format!("{:?}", prepared.provenance);
                assert_eq!(source(&prepared), source(&whole), "{input}");
                assert_eq!(prepared.label, whole.label);
                let checkout = prepared
                    .root
                    .ancestors()
                    .find(|folder| folder.join(".git").exists())
                    .ok_or_else(|| other("no checkout"))?;
                assert!(!checkout.join("docs").exists(), "{input}");
            }
            f.assert_no_scratch()
        },
    )
}

#[test]
fn an_unexpected_answer_ends_in_the_whole_download() -> Result<()> {
    with_fake_git(
        "an_unexpected_answer_ends_in_the_whole_download",
        |root| repository(root, LARGE),
        |f| {
            let input = format!("{URL}/tree/main/skills/demo");
            let expected = tree(&f.whole(&input)?.root)?;
            let again = ["whole", "partial", "files", "whole"];
            for (mode, operations) in [
                // Everything has arrived: no third download.
                ("ignores-filter", &["whole", "partial"][..]),
                ("sends-everything", &["whole", "partial"]),
                ("refuses-filter", &["whole", "partial", "whole"]),
                ("sends-nothing", &again),
                ("sends-some", &again),
                ("drops", &again),
            ] {
                f.mode(mode)?;
                let prepared = f.prepare(&input, FetchLimits::default())?;
                assert_eq!(f.operations()?, operations, "{mode}");
                assert_eq!(tree(&prepared.root)?, expected, "{mode}");
                drop(prepared);
                f.assert_no_scratch()?;
            }
            // A stall there must not use up the time of the whole download.
            f.mode("stalls")?;
            let limits = FetchLimits {
                time: Duration::from_secs(20),
                ..FetchLimits::default()
            };
            let prepared = f.prepare(&input, limits)?;
            assert_eq!(f.operations()?, again);
            assert_eq!(tree(&prepared.root)?, expected);
            f.mode("stalls-early")?;
            let prepared = f.prepare(&input, limits)?;
            assert_eq!(f.operations()?, ["whole", "partial", "whole"]);
            assert_eq!(tree(&prepared.root)?, expected);
            Ok(())
        },
    )
}

/// A medium repository on a slow link: the folder is there long before.
#[test]
fn a_slow_download_is_left_for_the_folder() -> Result<()> {
    with_fake_git(
        "a_slow_download_is_left_for_the_folder",
        |root| repository(root, MEDIUM),
        |f| {
            for input in [
                format!("{URL}/tree/main/skills/demo"),
                format!(
                    "{URL}/tree/{}/skills/demo",
                    git(&f.root.join("repo"), &["rev-parse", "HEAD"])?
                ),
            ] {
                let expected = tree(&f.whole(&input)?.root)?;
                f.mode("trickles")?;
                let prepared = f.prepare(&input, FetchLimits::default())?;
                assert_eq!(f.operations()?, ["whole", "partial", "files"], "{input}");
                assert_eq!(tree(&prepared.root)?, expected, "{input}");
            }
            f.assert_no_scratch()
        },
    )
}

/// The commit named in the result is the one its files come from.
#[test]
fn a_branch_that_moves_between_the_requests_gives_one_commit() -> Result<()> {
    with_fake_git(
        "a_branch_that_moves_between_the_requests_gives_one_commit",
        |root| {
            repository(root, LARGE)?;
            let repo = root.join("repo");
            for branch in ["partial", "files"] {
                git(&repo, &["checkout", "--quiet", "-f", "-b", branch, "main"])?;
                write(&repo, "skills/demo/version.txt", branch)?;
                git(&repo, &["add", "skills/demo/version.txt"])?;
                commit(&repo)?;
            }
            git(&repo, &["checkout", "--quiet", "-f", "main"])?;
            Ok(())
        },
        |f| {
            f.mode("moves")?;
            let prepared = f.prepare(
                &format!("{URL}/tree/main/skills/demo"),
                FetchLimits::default(),
            )?;
            assert_eq!(f.operations()?, ["whole", "partial", "files"]);
            let moved = git(&f.root.join("repo"), &["rev-parse", "refs/heads/partial"])?;
            assert_eq!(prepared.provenance.commit, Some(moved));
            let version = fs::read_to_string(prepared.root.join("version.txt"))?;
            assert_eq!(version, "partial");
            Ok(())
        },
    )
}

/// The download limit counts what arrives: a repository above it is accepted
/// when its needed folder fits, and refused when the server sends the rest
/// anyway or the folder itself is too large.
#[test]
fn the_download_limit_counts_what_is_downloaded() -> Result<()> {
    with_fake_git(
        "the_download_limit_counts_what_is_downloaded",
        |root| {
            repository(root, LARGE)?;
            let repo = root.join("repo");
            write(&repo, "skills/big/SKILL.md", manifest("big"))?;
            write(&repo, "skills/big/data.txt", noise(LARGE - 1))?;
            git(&repo, &["add", "skills/big"])?;
            commit(&repo).map(drop)
        },
        |f| {
            let limits = FetchLimits {
                download_bytes: 3 * 1024 * 1024,
                ..FetchLimits::default()
            };
            let demo = format!("{URL}/tree/main/skills/demo");
            f.prepare(&demo, limits)?;
            assert_eq!(f.operations()?, ["whole", "partial", "files"]);
            let big = format!("{URL}/tree/main/skills/big");
            assert_eq!(code(f.prepare(&big, limits)), "SOURCE_DOWNLOAD_TOO_LARGE");
            assert_eq!(f.operations()?, ["whole", "partial", "files", "whole"]);
            f.mode("ignores-filter")?;
            assert_eq!(code(f.prepare(&demo, limits)), "SOURCE_DOWNLOAD_TOO_LARGE");
            assert_eq!(f.operations()?, ["whole", "partial", "whole"]);
            f.assert_no_scratch()
        },
    )
}

#[test]
fn cancel_while_the_files_download_stops_git_and_starts_nothing_else() -> Result<()> {
    with_fake_git(
        "cancel_while_the_files_download_stops_git_and_starts_nothing_else",
        |root| repository(root, LARGE),
        |f| {
            f.mode("stalls")?;
            let control = Arc::new(ImportControl::default());
            let canceller = control.clone();
            let pid = f.root.join("pid");
            let started = Instant::now();
            let cancel = std::thread::spawn(move || {
                while !pid.exists() && started.elapsed() < Duration::from_secs(30) {
                    std::thread::sleep(Duration::from_millis(20));
                }
                canceller.cancel();
            });
            let result = sources::prepare_github_with_limits(
                URL,
                &f.state,
                &control,
                FetchLimits::default(),
            );
            cancel.join().map_err(|_| other("cancel thread"))?;
            assert_eq!(code(result), "CANCELLED");
            assert!(started.elapsed() < Duration::from_secs(45));
            assert_eq!(f.operations()?, ["whole", "partial", "files"]);
            let pid = fs::read_to_string(f.root.join("pid"))?;
            let alive = Command::new("/bin/kill")
                .args(["-0", pid.trim()])
                .stderr(Stdio::null())
                .status()?;
            assert!(!alive.success(), "git still runs");
            f.assert_no_scratch()
        },
    )
}

/// The odd names and limits: the result, or the error, of a whole download.
#[test]
fn what_a_whole_download_refuses_is_still_refused() -> Result<()> {
    with_fake_git(
        "what_a_whole_download_refuses_is_still_refused",
        |root| {
            repository(root, LARGE)?;
            let repo = root.join("repo");
            let file = git(&repo, &["rev-parse", "HEAD:skills/demo/SKILL.md"])?;
            for (branch, mode, path) in [
                ("dotgit", "100644", ".GIT/info/attributes"),
                ("top", "100644", "SKILL.md"),
                ("case", "100644", "Skills/Demo/extra.md"),
                ("alias", "120000", "alias"),
                ("caselink", "120000", "Skills"),
                ("topcase", "100644", "Skills/readme.md"),
                ("inner", "100644", "skills/demo/IDENT.txt"),
                ("deep", "100644", &format!("{}f", "d/".repeat(70))),
                (
                    "long",
                    "100644",
                    &format!("{}f", format!("{}/", "d".repeat(200)).repeat(6)),
                ),
            ] {
                git(&repo, &["read-tree", "main"])?;
                if branch == "dotgit" {
                    // The index refuses this name, so the trees are written
                    // by hand: `.GIT` beside the entries of `main`.
                    let trees = root.join("trees");
                    let entry = |line: &str| -> Result<String> {
                        fs::write(&trees, line)?;
                        let output = Command::new(real_git()?)
                            .current_dir(&repo)
                            .arg("mktree")
                            .stdin(fs::File::open(&trees)?)
                            .output()?;
                        Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
                    };
                    let info = entry(&format!("100644 blob {file}\tattributes\n"))?;
                    let dot = entry(&format!("040000 tree {info}\tinfo\n"))?;
                    let listing = git(&repo, &["ls-tree", "main"])?;
                    let top = entry(&format!("{listing}\n040000 tree {dot}\t.GIT\n"))?;
                    let commit = git(&repo, &["commit-tree", &top, "-m", branch])?;
                    git(&repo, &["branch", branch, &commit])?;
                    continue;
                }
                git(
                    &repo,
                    &[
                        "update-index",
                        "--add",
                        "--cacheinfo",
                        &format!("{mode},{file},{path}"),
                    ],
                )?;
                let top = git(&repo, &["write-tree"])?;
                let commit = git(&repo, &["commit-tree", &top, "-m", branch])?;
                git(&repo, &["branch", branch, &commit])?;
            }
            Ok(())
        },
        |f| {
            for link in [
                "dotgit/skills/demo",
                "top",
                "case/skills/demo",
                "alias/alias",
                "caselink/skills/demo",
                "topcase",
                "topcase/skills/demo",
                "inner/skills/demo",
                "deep/skills/demo",
                "long/skills/demo",
                "main/skills/missing",
                "main/docs/large.bin",
                "main/Skills/demo",
                "nowhere/skills/demo",
            ] {
                let input = format!("{URL}/tree/{link}");
                let whole = f.whole(&input);
                let prepared = f.prepare(&input, FetchLimits::default());
                let operations = f.operations()?;
                if link != "nowhere/skills/demo" {
                    assert_eq!(operations, ["whole", "partial", "whole"], "{link}");
                }
                match (whole, prepared) {
                    (Ok(whole), Ok(prepared)) => {
                        assert_eq!(tree(&prepared.root)?, tree(&whole.root)?, "{link}");
                    }
                    (whole, prepared) => assert_eq!(code(prepared), code(whole), "{link}"),
                }
            }
            let input = format!("{URL}/tree/dotgit/skills/demo");
            assert_ne!(code(f.prepare(&input, FetchLimits::default())), "prepared");
            // The entries of the whole commit count, not the folder's.
            let limits = FetchLimits {
                files: 8,
                ..FetchLimits::default()
            };
            let input = format!("{URL}/tree/main/skills/demo");
            assert_eq!(code(f.prepare(&input, limits)), "SOURCE_TOO_MANY_FILES");
            f.assert_no_scratch()
        },
    )
}

#[test]
fn an_import_and_an_update_leave_no_partial_repository_in_the_vault() -> Result<()> {
    with_fake_git(
        "an_import_and_an_update_leave_no_partial_repository_in_the_vault",
        |root| repository(root, LARGE),
        |f| {
            let vault = vault_of(f);
            vault.init(false)?;
            let prepared = f.prepare(URL, FetchLimits::default())?;
            assert_eq!(f.operations()?, ["whole", "partial", "files"]);
            let options = ImportOptions {
                all: true,
                ..Default::default()
            };
            let report = import::add_prepared(&vault, URL, &prepared, &options, None)?;
            assert_eq!(report.items.len(), 2);
            let vault = f.root.join("vault");
            assert!(vault.join("skills/demo/ident.txt").is_file());
            for path in tree(&vault)?.into_keys() {
                assert!(
                    path.components().all(|part| part.as_os_str() != ".git"),
                    "{path:?}"
                );
            }
            // The vault's own repository: complete, and no remote to ask.
            let config = git(&vault, &["config", "--local", "--list"])?.to_lowercase();
            assert!(!config.contains("promisor") && !config.contains("partialclone"));
            git(&vault, &["fsck", "--full", "--strict"])?;

            // A preview and its confirmation download the folder alone too.
            let repo = f.root.join("repo");
            write(&repo, "skills/demo/new.md", "New.\n")?;
            git(&repo, &["add", "skills/demo/new.md"])?;
            commit(&repo)?;
            let update = |confirm| {
                let options = UpdateOptions {
                    id: "demo".into(),
                    confirm,
                    ..Default::default()
                };
                source_updates::update(&vault_of(f), &options, None)
            };
            let preview = update(None)?;
            assert_eq!(f.operations()?, ["whole", "partial", "files"]);
            assert_eq!(preview.files.len(), 1);
            assert!(update(Some(preview.preview_token))?.committed);
            assert_eq!(f.operations()?, ["whole", "partial", "files"]);
            assert!(vault.join("skills/demo/new.md").is_file());
            // `outdated` downloads everything or nothing, never folders.
            f.mode("outdated")?;
            assert!(source_updates::outdated(&vault_of(f), None)?.complete);
            f.mode("")?;
            assert!(f.operations()?.iter().all(|download| download == "whole"));

            // A folder the source no longer has: the error of a whole download.
            git(&repo, &["rm", "-r", "--quiet", "skills/demo"])?;
            commit(&repo)?;
            f.mode("ignores-filter")?;
            let whole = update(None).map_or_else(|error| error.code, |_| "updated".into());
            f.mode("")?;
            f.operations()?;
            let folder = update(None).map_or_else(|error| error.code, |_| "updated".into());
            assert_eq!(f.operations()?, ["whole", "partial", "whole"]);
            assert_ne!(whole, "updated");
            assert_eq!(folder, whole);
            Ok(())
        },
    )
}

/// Names Git would quote: the skills and files a whole download gives.
#[test]
fn unusual_names_give_what_a_whole_download_gives() -> Result<()> {
    const NAMES: [(&str, &str); 5] = [
        ("arabic", "مهارة"),
        ("quote", "a\"b"),
        ("backslash", "a\\b"),
        ("newline", "a\nb"),
        ("glob", "*"),
    ];
    with_fake_git(
        "unusual_names_give_what_a_whole_download_gives",
        |root| {
            repository(root, LARGE)?;
            let repo = root.join("repo");
            let file = git(&repo, &["rev-parse", "HEAD:skills/demo/SKILL.md"])?;
            let large = git(&repo, &["rev-parse", "HEAD:docs/large.bin"])?;
            write(root, "other", "Another file\n")?;
            let other = root.join("other");
            let other = git(&repo, &["hash-object", "-w", &other.to_string_lossy()])?;
            for (branch, name) in NAMES {
                git(&repo, &["read-tree", "main"])?;
                for entry in [
                    format!("100644,{file},skills/{name}/SKILL.md"),
                    // A file with such a name in a folder with a plain one.
                    format!("100644,{other},skills/demo/{name}.md"),
                    // No skill, and not downloaded; the pattern `*` takes it.
                    format!("100644,{large},skills/x/data.md"),
                ] {
                    git(&repo, &["update-index", "--add", "--cacheinfo", &entry])?;
                }
                let top = git(&repo, &["write-tree"])?;
                let commit = git(&repo, &["commit-tree", &top, "-m", branch])?;
                git(&repo, &["branch", branch, &commit])?;
            }
            Ok(())
        },
        |f| {
            for (branch, name) in NAMES {
                let part = ["whole", "partial", "files"];
                let input = format!("{URL}/tree/{branch}");
                let whole = f.whole(&input)?;
                let prepared = f.prepare(&input, FetchLimits::default())?;
                // Only ASCII folders are chosen; any other needs everything.
                let everything = ["whole", "partial", "whole"];
                let expected = if name.is_ascii() { part } else { everything };
                assert_eq!(f.operations()?, expected, "{branch}");
                let file = Path::new("skills").join(name).join("SKILL.md");
                assert!(prepared.root.join(file).is_file(), "{branch}");
                for folder in [name, "demo", "second [a]*"] {
                    let folder = Path::new("skills").join(folder);
                    assert_eq!(
                        tree(&prepared.root.join(&folder))?,
                        tree(&whole.root.join(&folder))?,
                        "{branch}"
                    );
                }
                let input = format!("{input}/skills/demo");
                let whole = f.whole(&input)?;
                let prepared = f.prepare(&input, FetchLimits::default())?;
                assert_eq!(f.operations()?, part, "{branch}");
                let written = tree(&prepared.root)?;
                assert_eq!(written, tree(&whole.root)?, "{branch}");
                assert!(written.contains_key(Path::new(&format!("{name}.md"))));
            }
            f.assert_no_scratch()
        },
    )
}

/// Git would download the commit by itself, without a limit.
#[test]
fn a_tag_without_its_commit_ends_in_the_whole_download() -> Result<()> {
    with_fake_git(
        "a_tag_without_its_commit_ends_in_the_whole_download",
        |root| {
            repository(root, LARGE)?;
            let repo = root.join("repo");
            git(&repo, &["tag", "-a", "v1", "-m", "v1", "main"]).map(drop)
        },
        |f| {
            f.mode("sends-tag")?;
            let tag = git(&f.root.join("repo"), &["rev-parse", "refs/tags/v1"])?;
            let input = format!("{URL}/tree/{tag}/skills/demo");
            let prepared = f.prepare(&input, FetchLimits::default())?;
            assert_eq!(f.operations()?, ["whole", "partial", "whole"]);
            let whole = f.whole(&input)?;
            assert_eq!(tree(&prepared.root)?, tree(&whole.root)?);
            Ok(())
        },
    )
}

#[test]
fn more_files_than_a_command_line_holds_need_the_whole_download() -> Result<()> {
    with_fake_git(
        "more_files_than_a_command_line_holds_need_the_whole_download",
        |root| {
            repository(root, LARGE)?;
            let repo = root.join("repo");
            for file in 0..5_001 {
                write(&repo, &format!("skills/demo/many/{file}"), file.to_string())?;
            }
            git(&repo, &["add", "skills/demo/many"])?;
            commit(&repo).map(drop)
        },
        |f| {
            let input = format!("{URL}/tree/main/skills/demo");
            let prepared = f.prepare(&input, FetchLimits::default())?;
            assert_eq!(f.operations()?, ["whole", "partial", "whole"]);
            assert!(prepared.root.join("many/5000").is_file());
            Ok(())
        },
    )
}
