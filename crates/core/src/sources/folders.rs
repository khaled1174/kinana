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
        // Too large as well. Two answers may be larger than one, so this does
        // not prove that the whole download is.
        // This error stays the reason when no time is left to find out.
        Err(error) if error.code == "SOURCE_DOWNLOAD_TOO_LARGE" => match run(whole) {
            Err(late) if late.code == "SOURCE_FETCH_TIMEOUT" => Err(error),
            finished => finished,
        },
        Err(error) if error.code != "CANCELLED" => run(whole),
        finished => finished,
    }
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

/// One spelling for the names a disk that ignores case takes as the same.
/// Lower case comes first for `ẞ`, which has no other upper case: it becomes
/// `ß`, and that `ss`, as on APFS.
fn folded(name: &str) -> String {
    name.to_lowercase().to_uppercase().to_lowercase()
}

/// Whether a disk may take `name` for an ASCII one that is not written like
/// it: a letter outside ASCII stays one, but signs such as U+037E (`;`) or
/// U+1FEF (`` ` ``) are other spellings, and some are ignored.
fn doubtful(name: &str) -> bool {
    let name = folded(name);
    !name.is_ascii() && !name.chars().any(|c| !c.is_ascii() && c.is_alphabetic())
}

/// The names of the chosen folders and their parents, by the folder they are
/// in (`""` for the top).
#[derive(Default)]
struct Names<'a> {
    exact: HashSet<&'a str>,
    folded: HashMap<String, usize>,
}

fn names(folders: &BTreeSet<String>) -> HashMap<&str, Names<'_>> {
    let mut levels = HashMap::<&str, Names<'_>>::new();
    for folder in folders {
        let mut start = 0;
        for end in folder
            .match_indices('/')
            .map(|(end, _)| end)
            .chain([folder.len()])
        {
            let level = levels.entry(&folder[..start.max(1) - 1]).or_default();
            let name = &folder[start..end];
            if level.exact.insert(name) {
                *level.folded.entry(folded(name)).or_default() += 1;
            }
            start = end + 1;
        }
    }
    levels
}

/// Whether a disk may write `entry` where a chosen folder or a parent of one
/// goes, under another spelling or as something else than a folder. The disk
/// then keeps the name, or the content, of the one written first.
fn clashes(levels: &HashMap<&str, Names<'_>>, entry: &Entry<'_>) -> bool {
    let mut start = 0;
    while let Some(level) = levels.get(&entry.path[..start.max(1) - 1]) {
        let end = entry.path[start..]
            .find('/')
            .map_or(entry.path.len(), |length| start + length);
        let name = &entry.path[start..end];
        if !level.exact.contains(name) {
            return doubtful(name) || level.folded.contains_key(&folded(name));
        }
        if level.folded[&folded(name)] > 1 {
            return true;
        }
        if end == entry.path.len() {
            return entry.kind != "tree";
        }
        start = end + 1;
    }
    false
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
    let levels = names(&folders);
    let mut written = HashSet::new();
    if folders.is_empty()
        || !folders
            .iter()
            .all(|folder| folder.is_ascii() && trees.contains(folder.as_str()))
        || entries.iter().any(|entry| {
            clashes(&levels, entry)
                || (within(&folders, entry.path) && !written.insert(folded(entry.path)))
        })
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
                commit,
            ]),
            fetch,
            Watch::Nothing,
            fetch
                .limits
                .files
                .saturating_mul(MAX_MEMBER_PATH_BYTES + LISTED_FIELDS)
                .max(OUTPUT_LIMIT),
        )?,
        "Could not list source files",
    )?;
    let text = |bytes| std::str::from_utf8(bytes).map_err(|_| unsuitable());
    let entries = listed(&listing.stdout)
        .map(|entry| {
            let entry = entry?;
            Ok(Entry {
                kind: text(entry.kind)?,
                object: text(entry.object)?,
                path: text(entry.path)?,
            })
        })
        .collect::<Result<Vec<_>>>()?;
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

    #[test]
    fn another_spelling_of_a_chosen_folder_is_a_clash() {
        let folders = ["skills/class", "skills/a;b`c", "skills/deep/x/y"]
            .map(String::from)
            .into();
        let levels = names(&folders);
        let clash = |kind, path| {
            let object = "";
            clashes(&levels, &Entry { kind, object, path })
        };
        for path in [
            "Skills",
            "Skills/readme.md",
            "skills/CLASS/extra.md",
            "skills/cla\u{df}/extra.md",
            "skills/cla\u{1e9e}/extra.md",
            "s\u{212a}ills/extra.md",
            "\u{17f}kills/extra.md",
            "skills/a\u{37e}b`c/extra.md",
            "skills/a;b\u{1fef}c/extra.md",
            "skills/cl\u{200d}ass/extra.md",
            "skills/deep/X",
        ] {
            assert!(clash("tree", path), "{path}");
        }
        for path in ["skills", "skills/class", "skills/deep"] {
            assert!(!clash("tree", path), "{path}");
            assert!(clash("blob", path), "{path}");
            assert!(clash("commit", path), "{path}");
        }
        for path in [
            "docs/Skills/class",
            "skills/other/CLASS",
            "skills/class/CLASS",
            "skills/\u{645}\u{647}\u{627}\u{631}\u{629}/SKILL.md",
            "skills/clas\u{e9}",
        ] {
            assert!(!clash("blob", path), "{path}");
        }
        // Two chosen folders the disk may take as one.
        let folders = ["skills/demo", "skills/Demo"].map(String::from).into();
        let (kind, object) = ("tree", "");
        let path = "skills/demo";
        assert!(clashes(&names(&folders), &Entry { kind, object, path }));
    }

    #[test]
    fn too_large_stays_the_reason_when_the_time_is_up() {
        let control = crate::import::ImportControl::default();
        let large = "SOURCE_DOWNLOAD_TOO_LARGE";
        for (last, expected) in [
            ("SOURCE_FETCH_TIMEOUT", large),
            ("SOURCE_PATH_TOO_DEEP", "SOURCE_PATH_TOO_DEEP"),
        ] {
            let runs = Cell::new(0);
            let needed = Needed::Skills;
            let result = download(&control, FetchLimits::default(), "", needed, &|_| {
                runs.set(runs.get() + 1);
                Err(Error::new(if runs.get() < 3 { large } else { last }, ""))
            });
            assert_eq!(result.err().unwrap().code, expected);
            assert_eq!(runs.get(), 3);
        }
    }

    /// Each attempt ends by the time the first would have.
    #[test]
    fn all_attempts_share_one_time_limit() {
        let control = crate::import::ImportControl::default();
        let limits = FetchLimits {
            time: Duration::from_secs(60),
            ..FetchLimits::default()
        };
        let ends = std::cell::RefCell::new(Vec::new());
        let codes = Cell::new(["SOURCE_DOWNLOAD_TOO_LARGE", "SOURCE_GIT_ERROR", "LAST"].iter());
        let result = download(&control, limits, "", Needed::Skills, &|fetch| {
            ends.borrow_mut().push(fetch.deadline.get());
            std::thread::sleep(Duration::from_millis(300));
            let mut left = codes.take();
            let code = left.next().unwrap();
            codes.set(left);
            Err(Error::new(code, ""))
        });
        assert_eq!(result.err().unwrap().code, "LAST");
        let ends = ends.into_inner();
        assert_eq!(ends.len(), 3);
        // Less than the shortest wait between two attempts.
        let latest = ends[0] + Duration::from_millis(200);
        assert!(ends.iter().all(|end| *end <= latest), "{ends:?}");
    }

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
