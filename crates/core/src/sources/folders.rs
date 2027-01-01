//! A large repository that holds a few small skills: download the folders of
//! those skills instead of every file of the commit.
//!
//! The usual download always starts first, so a small repository makes the
//! same requests as before. Only when it is large, or slow after its first
//! part, is it stopped and the commit fetched without its files
//! (`--filter=blob:none`), then the files of the needed folders. Whatever is
//! not exactly as expected gives up on that and downloads everything, with the
//! usual checks and errors.
use super::*;
use std::cell::Cell;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::time::{Duration, Instant};

/// The usual download is never left for the folders below this size.
const WHOLE_LEAST: u64 = 1024 * 1024;
/// From there on it may still finish, if it needs neither more than this in
/// all nor more time than `WHOLE_LONGER`. Asking again costs about ten round
/// trips, in which a fast link brings the rest of a medium repository.
const WHOLE_MOST: u64 = 4 * 1024 * 1024;
const WHOLE_LONGER: Duration = Duration::from_secs(2);
/// Files asked for by name, so the command line stays far from its limit.
const MOST_FILES: usize = 5_000;

pub(super) enum Needed {
    /// Each folder that holds a SKILL.md.
    Skills,
    Folder(String),
}

/// Makes a `Fetch` leave out the files its folders do not need.
pub(super) struct Folders {
    needed: Needed,
    url: String,
}

/// When the usual download passed `WHOLE_LEAST`.
#[derive(Default)]
pub(super) struct First(Cell<Option<Instant>>);

/// Run `run`, the whole download of `url`, or its variant for `needed`. All
/// attempts together have `limits.time`.
pub(super) fn download(
    control: &crate::import::ImportControl,
    limits: FetchLimits,
    url: &str,
    needed: Needed,
    run: &dyn Fn(Fetch<'_>) -> Result<PreparedSource>,
) -> Result<PreparedSource> {
    let started = Instant::now();
    let whole = Fetch::new(control, limits);
    if limits.download_bytes <= WHOLE_LEAST {
        return run(whole);
    }
    let mut first = Fetch::new(control, limits);
    first.first = Some(First::default());
    match run(first) {
        Err(error) if error.code == "SOURCE_DOWNLOAD_TOO_LARGE" => {}
        finished => return finished,
    }
    let mut partial = Fetch::new(
        control,
        FetchLimits {
            time: limits.time.saturating_sub(started.elapsed()),
            ..limits
        },
    );
    partial.folders = Some(Folders {
        needed,
        url: url.into(),
    });
    match run(partial) {
        Err(error)
            if !matches!(
                error.code.as_str(),
                "CANCELLED" | "SOURCE_DOWNLOAD_TOO_LARGE"
            ) =>
        {
            run(whole)
        }
        finished => finished,
    }
}

/// `git_command` for a step that must not use the network. In a partial
/// repository Git downloads a missing file by itself when a command reads it;
/// `GIT_NO_LAZY_FETCH` stops that, and a Git too old to know it (before 2.45)
/// finds no transport it may use.
fn offline(executable: &Path, checkout: &Path) -> Command {
    let mut command = git_command(executable, checkout);
    command
        .env("GIT_NO_LAZY_FETCH", "1")
        .args(["-c", "protocol.https.allow=never"]);
    command
}

/// Ends the partial attempt; `download` never shows it.
fn unsuitable() -> Error {
    Error::new("SOURCE_GIT_ERROR", "The source needs a whole download")
}

struct Entry<'a> {
    kind: &'a str,
    object: &'a str,
    path: &'a str,
}

/// Whether `path` is one of `folders` or inside one.
fn within(folders: &BTreeSet<String>, path: &str) -> bool {
    folders.contains(path)
        || path
            .match_indices('/')
            .any(|(end, _)| folders.contains(&path[..end]))
}

/// One spelling for the names a disk that ignores case may take as the same.
fn folded(path: &str) -> String {
    path.to_uppercase().to_lowercase()
}

/// The needed folders, when a checkout of them alone writes what a whole
/// checkout writes there.
fn needed_folders(entries: &[Entry<'_>], needed: &Needed) -> Result<BTreeSet<String>> {
    let folders = match needed {
        Needed::Folder(folder) => BTreeSet::from([folder.clone()]),
        // A SKILL.md at the top has no folder to choose: everything is needed.
        Needed::Skills => entries
            .iter()
            .filter(|entry| entry.kind == "blob")
            .filter(|entry| entry.path.rsplit('/').next() == Some("SKILL.md"))
            .map(|entry| entry.path.strip_suffix("/SKILL.md").map(str::to_string))
            .collect::<Option<_>>()
            .ok_or_else(unsuitable)?,
    };
    let trees = entries
        .iter()
        .filter(|entry| entry.kind == "tree")
        .map(|entry| entry.path)
        .collect::<HashSet<_>>();
    let spelled = folders
        .iter()
        .map(|folder| folded(folder))
        .collect::<BTreeSet<_>>();
    let parents = spelled
        .iter()
        .flat_map(|folder| folder.match_indices('/').map(|(end, _)| &folder[..end]))
        .collect::<HashSet<_>>();
    let clash = |entry: &Entry<'_>| {
        let path = folded(entry.path);
        (within(&spelled, &path) && !within(&folders, entry.path))
            || (entry.kind != "tree" && parents.contains(path.as_str()))
    };
    if folders.is_empty()
        || spelled.len() != folders.len()
        || !folders
            .iter()
            .all(|folder| folder.is_ascii() && trees.contains(folder.as_str()))
        || entries.iter().any(clash)
    {
        return Err(unsuitable());
    }
    Ok(folders)
}

/// The objects already downloaded, with their sizes.
fn downloaded(
    executable: &Path,
    checkout: &Path,
    fetch: &Fetch<'_>,
) -> Result<HashMap<String, u64>> {
    let output = successful(
        controlled_output_bounded(
            offline(executable, checkout).args([
                "cat-file",
                "--batch-all-objects",
                "--unordered",
                "--batch-check=%(objectname) %(objectsize)",
            ]),
            fetch,
            Watch::Nothing,
            fetch.limits.files.saturating_mul(96).max(OUTPUT_LIMIT),
        )?,
        "Could not list downloaded source objects",
    )?;
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .map(|line| {
            let (object, size) = line.split_once(' ')?;
            Some((object.to_string(), size.parse().ok()?))
        })
        .collect::<Option<_>>()
        .ok_or_else(unsuitable)
}

/// Download and check out the needed folders of `commit`. `false`: this is no
/// partial download, or the server sent every file all the same, so the usual
/// checkout goes on.
pub(super) fn checkout(
    executable: &Path,
    checkout: &Path,
    commit: &str,
    fetch: &Fetch<'_>,
) -> Result<bool> {
    let Some(folders) = &fetch.folders else {
        return Ok(false);
    };
    let listing = successful(
        controlled_output_bounded(
            offline(executable, checkout).args([
                "ls-tree",
                "-r",
                "-t",
                "-z",
                "--full-tree",
                "--format=%(objecttype) %(objectname) %(path)",
                commit,
            ]),
            fetch,
            Watch::Nothing,
            fetch
                .limits
                .files
                .saturating_mul(MAX_MEMBER_PATH_BYTES)
                .max(OUTPUT_LIMIT),
        )?,
        "Could not list source files",
    )?;
    let listing = String::from_utf8(listing.stdout).map_err(|_| unsuitable())?;
    let entries = listing
        .split_terminator('\0')
        .map(|entry| {
            let mut fields = entry.splitn(3, ' ');
            Some(Entry {
                kind: fields.next()?,
                object: fields.next()?,
                path: fields.next()?,
            })
        })
        .collect::<Option<Vec<_>>>()
        .ok_or_else(unsuitable)?;
    let mut known = downloaded(executable, checkout, fetch)?;
    let files = |entry: &&Entry<'_>| entry.kind == "blob";
    if entries
        .iter()
        .filter(files)
        .all(|entry| known.contains_key(entry.object))
    {
        return Ok(false);
    }
    // `check_tree`'s limits on the whole commit; the whole download then
    // refuses it with the usual error.
    if entries.len() > fetch.limits.files
        || entries.iter().any(|entry| {
            entry.path.len() > MAX_MEMBER_PATH_BYTES
                || entry.path.split('/').count() > MAX_MEMBER_DEPTH
        })
    {
        return Err(unsuitable());
    }
    let chosen = needed_folders(&entries, &folders.needed)?;
    // Git checks every path of the commit here, as a whole checkout does
    // (`.git` in any spelling, for one). It reads no file.
    successful(
        controlled_output(
            offline(executable, checkout).args(["read-tree", commit]),
            fetch,
            Watch::Nothing,
        )?,
        "Could not read source files",
    )?;
    let files = entries
        .iter()
        .filter(files)
        .filter(|entry| within(&chosen, entry.path))
        .map(|entry| entry.object)
        .collect::<Vec<_>>();
    let missing = files
        .iter()
        .copied()
        .filter(|object| !known.contains_key(*object))
        .collect::<BTreeSet<_>>();
    if missing.len() > MOST_FILES {
        return Err(unsuitable());
    }
    if !missing.is_empty() {
        let mut download = git_command(executable, checkout);
        download
            .args(["-c", "fetch.negotiationAlgorithm=noop", "fetch", "--quiet"])
            .args(["--no-tags", "--no-recurse-submodules"])
            .args(["--no-write-fetch-head", FILTER, "--"])
            .arg(format!("{}.git", folders.url))
            .args(&missing);
        // The scratch, as for the commit: its limit covers both downloads.
        let scratch = checkout.parent().ok_or_else(unsuitable)?;
        let watch = fetch.download_watch(&mut download, scratch);
        successful(
            controlled_output(&mut download, fetch, watch)?,
            "Could not fetch source files",
        )?;
        known = downloaded(executable, checkout, fetch)?;
    }
    let mut bytes = 0_u64;
    for object in files {
        bytes = bytes.saturating_add(*known.get(object).ok_or_else(unsuitable)?);
    }
    if bytes > fetch.limits.checkout_bytes {
        return Err(unsuitable());
    }
    let list = checkout.join(".git/kinana-folders");
    fs::write(&list, chosen.into_iter().collect::<Vec<_>>().join("\0"))?;
    successful(
        controlled_output(
            offline(executable, checkout)
                .args(["--literal-pathspecs", "checkout", "--quiet", "--force"])
                .arg("--pathspec-file-nul")
                .arg(format!("--pathspec-from-file={}", list.display())),
            fetch,
            Watch::Checkout(checkout),
        )?,
        "Could not prepare source files",
    )?;
    fetch.watch(Watch::Checkout(checkout), true)?;
    Ok(true)
}

const FILTER: &str = "--filter=blob:none";

impl Fetch<'_> {
    pub(super) fn filter(&self) -> Option<&'static str> {
        self.folders.as_ref().map(|_| FILTER)
    }

    /// How to watch `command`, a download into `scratch`. One that leaves
    /// files out must also keep something arriving: a server that stalls on a
    /// request an ordinary download never makes has to leave time for the
    /// latter. Time alone would also stop a slow link that is still receiving.
    pub(super) fn download_watch<'w>(&self, command: &mut Command, scratch: &'w Path) -> Watch<'w> {
        if self.folders.is_none() {
            return Watch::Download(scratch);
        }
        // Git writes a large file only once all of it is here; the log shows
        // that it is arriving.
        let heard = scratch.join("heard");
        command
            .env("GIT_TRACE_CURL", &heard)
            .env("GIT_TRACE_CURL_NO_DATA", "1")
            .env("GIT_TRACE_PACKET", &heard);
        self.grew.set(None);
        Watch::Question(scratch, QUESTION_SILENCE.min(self.limits.time / 4))
    }

    /// Stop the usual download once the folders alone are likely faster. Only
    /// while it runs: one that has finished is used, whatever its size.
    pub(super) fn leave_whole(&self, watch: Watch<'_>) -> Result<()> {
        let (Some(First(passed)), Watch::Download(_), Some((bytes, _))) =
            (&self.first, watch, self.grew.get())
        else {
            return Ok(());
        };
        if bytes <= WHOLE_LEAST {
            return Ok(());
        }
        let since = passed.get().unwrap_or_else(Instant::now);
        passed.set(Some(since));
        if bytes > WHOLE_MOST || since.elapsed() >= WHOLE_LONGER {
            return Err(self.download_too_large());
        }
        Ok(())
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    /// Git reads a missing file by downloading it; an offline step must not,
    /// with a Git that knows `GIT_NO_LAZY_FETCH` or one that does not.
    #[test]
    fn an_offline_step_never_downloads_a_missing_file() {
        let root = std::env::temp_dir()
            .canonicalize()
            .unwrap()
            .join(format!("kinana-offline-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let executable = git_executable(None).unwrap();
        let run = |mut command: Command| {
            let output = command.output().unwrap();
            let text = String::from_utf8_lossy(&output.stderr).into_owned();
            (output.status.success(), text)
        };
        let git = |folder: &str, arguments: &[&str]| {
            let mut command = git_command(&executable, &root.join(folder));
            command
                .args(["-c", "user.name=Test", "-c", "user.email=test@test.invalid"])
                .args(["-c", "protocol.file.allow=always"])
                .args(arguments);
            let (done, text) = run(command);
            assert!(done, "{arguments:?}: {text}");
        };
        git("", &["init", "--quiet", "--template=", "repo"]);
        fs::write(root.join("repo/file"), "content").unwrap();
        git("repo", &["add", "file"]);
        git("repo", &["commit", "--quiet", "-m", "file"]);
        git("repo", &["config", "uploadpack.allowFilter", "true"]);
        let url = format!("file://{}/repo", root.display());
        for name in ["new", "old"] {
            let clone = ["clone", "--quiet", "--no-checkout", FILTER, &url, name];
            git("", &clone);
        }
        let read = ["cat-file", "blob", "HEAD:file"];
        let step = |name: &str| {
            let mut command = offline(&executable, &root.join(name));
            // The transport this test needs, as https is for GitHub.
            command.args(["-c", "protocol.file.allow=always"]);
            command
        };
        let mut current = step("new");
        current.args(read);
        assert!(!run(current).0);
        // An older Git: only the transport stands in the way.
        let mut old = offline(&executable, &root.join("old"));
        old.env_remove("GIT_NO_LAZY_FETCH").args(read);
        let (done, text) = run(old);
        assert!(!done && text.contains("not allowed"), "{text}");
        // Without either, this very read does download it.
        git("old", &read);
        fs::remove_dir_all(&root).unwrap();
    }
}
