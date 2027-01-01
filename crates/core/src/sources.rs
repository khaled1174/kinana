//! Prepare untrusted import sources without running any of their files.
use crate::{Error, Result, SourceInfo};
use std::collections::HashMap;
use std::fs::{self, File, Metadata, OpenOptions};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

mod folders;

static NEXT_SCRATCH: AtomicU64 = AtomicU64::new(0);

/// A local, read-only source, or an owned temporary checkout/extraction.
/// Keeping this value alive keeps its temporary source available to callers.
#[derive(Debug)]
pub struct PreparedSource {
    pub root: PathBuf,
    pub provenance: SourceInfo,
    pub label: String,
    _scratch: Option<Scratch>,
}

#[derive(Debug)]
struct Scratch {
    root: PathBuf,
    identity: Metadata,
    /// The watcher of a GitHub fetch (sec1-1); `None` for a ZIP extraction.
    guard: Option<(std::process::Child, GuardLink)>,
}

/// sec1-1 (0.11 review): Git must not outlive Kinana. Each GitHub scratch has
/// a watcher: a `/bin/sh` in its own process group that reads lines from a
/// pipe only this process writes. `g<pgid>` names the Git group now running,
/// `e` says it ended, `d` says the scratch was handled and the watcher may
/// leave. When the pipe closes without `d` (Ctrl-C, the app quitting,
/// SIGKILL: the kernel closes the pipe whenever this process ends), the
/// watcher stops that one group (STOP, so nothing more is written), removes
/// the scratch, kills the group (KILL), waits for it at most 5 s and removes
/// the scratch again. It removes only a real `source-*` folder whose parent
/// still resolves to the folder this process named, and signals only the
/// group this process created and named.
#[cfg(unix)]
const GUARD_SCRIPT: &str = r#"parent=$1
name=$2
group=
while IFS= read -r line; do
  case $line in
    g*) group=${line#g} ;;
    e) group= ;;
    d) exit 0 ;;
  esac
done
case $group in ''|0*|1|*[!0-9]*) group= ;; esac
remove() {
  case $name in source-*) ;; *) return ;; esac
  case $name in */*|.|..) return ;; esac
  cd -P -- "$parent" 2>/dev/null || return
  [ "$(pwd -P)" = "$parent" ] || return
  if [ -d "$name" ] && [ ! -L "$name" ]; then /bin/rm -rf -- "$name" 2>/dev/null; fi
  cd /
}
if [ -n "$group" ]; then kill -s STOP -- "-$group" 2>/dev/null; fi
remove
if [ -n "$group" ]; then
  kill -s KILL -- "-$group" 2>/dev/null
  waited=0
  while [ "$waited" -lt 100 ] && kill -0 -- "-$group" 2>/dev/null; do
    /bin/sleep 0.05
    waited=$((waited + 1))
  done
fi
remove
"#;

/// The gate a guarded Git command starts behind: it waits until the watcher
/// knows its process group, so no Git process ever runs unwatched.
#[cfg(unix)]
const GATE_SCRIPT: &str = r#"IFS= read -r line || exit 125
[ "$line" = go ] || exit 125
exec "$@" </dev/null
"#;

/// The write end of a watcher's pipe.
#[derive(Clone, Debug)]
struct GuardLink(std::sync::Arc<std::sync::Mutex<Option<std::process::ChildStdin>>>);

impl GuardLink {
    fn send(&self, line: &str) -> Result<()> {
        use std::io::Write;
        let mut input = self.0.lock().unwrap_or_else(|error| error.into_inner());
        let Some(pipe) = input.as_mut() else {
            return Err(Error::new("IO_ERROR", "The source watcher is closed"));
        };
        pipe.write_all(line.as_bytes())
            .and_then(|()| pipe.flush())
            .map_err(|error| Error::new("IO_ERROR", format!("The source watcher stopped: {error}")))
    }

    fn close(&self) {
        self.0
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .take();
    }
}

/// Remove the scratch folders of Kinana processes that ended without
/// removing them (sec1-1: a watcher that was itself killed, or a power
/// loss). Only `source-<pid>-<n>-<n>` real folders directly under `parent`
/// whose process is gone; never this process's own, never pid 0 (test
/// builds with fixed names), never a symlink.
pub fn remove_stale_scratch(parent: &Path) {
    let Ok(entries) = fs::read_dir(parent) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(name) = name.to_str() else {
            continue;
        };
        let Some(pid) = stale_scratch_pid(name) else {
            continue;
        };
        if pid == 0 || pid == std::process::id() || process_alive(pid) {
            continue;
        }
        let path = entry.path();
        if fs::symlink_metadata(&path).is_ok_and(|metadata| metadata.is_dir()) {
            let _cleanup = fs::remove_dir_all(&path);
        }
    }
}

fn stale_scratch_pid(name: &str) -> Option<u32> {
    let mut parts = name.strip_prefix("source-")?.split('-');
    let pid = parts.next()?;
    let numeric = |part: &str| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit());
    let rest: Vec<&str> = parts.collect();
    if !numeric(pid) || rest.len() != 2 || !rest.iter().all(|part| numeric(part)) {
        return None;
    }
    pid.parse().ok()
}

/// Whether a process of this user with `pid` may be running. Anything other
/// than a clear "no such process" counts as running.
fn process_alive(pid: u32) -> bool {
    #[cfg(unix)]
    {
        match Command::new("/bin/kill")
            .args(["-0", &pid.to_string()])
            .env_clear()
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .output()
        {
            Ok(output) => {
                output.status.success()
                    || !String::from_utf8_lossy(&output.stderr).contains("No such process")
            }
            Err(_) => true,
        }
    }
    #[cfg(not(unix))]
    {
        let _ = pid;
        true
    }
}

impl Scratch {
    /// The watcher of this scratch, started on first use (sec1-1).
    fn guard(&mut self) -> Result<Option<GuardLink>> {
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            if let Some((_, link)) = &self.guard {
                return Ok(Some(link.clone()));
            }
            let parent = self
                .root
                .parent()
                .ok_or_else(|| Error::new("IO_ERROR", "Source scratch has no parent"))?
                .canonicalize()?;
            let name = self
                .root
                .file_name()
                .ok_or_else(|| Error::new("IO_ERROR", "Source scratch has no name"))?;
            let mut child = spawn(
                Command::new("/bin/sh")
                    .arg("-c")
                    .arg(GUARD_SCRIPT)
                    .arg("kinana-source-guard")
                    .arg(parent)
                    .arg(name)
                    .env_clear()
                    .env("PATH", "/usr/bin:/bin")
                    .current_dir("/")
                    .stdin(Stdio::piped())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .process_group(0),
            )?;
            let input = child
                .stdin
                .take()
                .ok_or_else(|| Error::new("IO_ERROR", "Missing source watcher input"))?;
            let link = GuardLink(std::sync::Arc::new(std::sync::Mutex::new(Some(input))));
            self.guard = Some((child, link.clone()));
            Ok(Some(link))
        }
        #[cfg(not(unix))]
        {
            Ok(None)
        }
    }

    fn new(state_dir: &Path) -> Result<Self> {
        let state_dir = crate::index::validate_path(state_dir)?;
        fs::create_dir_all(&state_dir)?;
        crate::hash::checked_absolute_path(&state_dir)?;
        if !fs::symlink_metadata(&state_dir)?.is_dir() {
            return Err(Error::new(
                "INVALID_SOURCE",
                "Source scratch parent is not a directory",
            ));
        }
        remove_stale_scratch(&state_dir);
        let timestamp = crate::scratch::clock_tag(
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_err(|error| Error::new("IO_ERROR", error.to_string()))?
                .as_nanos(),
        );
        for _ in 0..128 {
            let sequence = NEXT_SCRATCH.fetch_add(1, Ordering::Relaxed);
            let root = state_dir.join(format!(
                "source-{}-{timestamp}-{sequence}",
                crate::scratch::process_tag()
            ));
            let mut builder = fs::DirBuilder::new();
            #[cfg(unix)]
            {
                use std::os::unix::fs::DirBuilderExt;
                builder.mode(0o700);
            }
            match builder.create(&root) {
                Ok(()) => {
                    let identity = fs::symlink_metadata(&root)?;
                    return Ok(Self {
                        root,
                        identity,
                        guard: None,
                    });
                }
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                // Another fetch removed the empty parent meanwhile (the
                // `updates` folder of `outdated` and `update`).
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                    fs::create_dir_all(&state_dir)?;
                    crate::hash::checked_absolute_path(&state_dir)?;
                    continue;
                }
                Err(error) => return Err(error.into()),
            }
        }
        Err(Error::new(
            "IO_ERROR",
            "Could not exclusively create source scratch directory",
        ))
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        self.remove();
        // The scratch was handled here: the watcher leaves without touching it.
        if let Some((mut child, link)) = self.guard.take() {
            let _ = link.send("d\n");
            link.close();
            let _ = child.wait();
        }
    }
}

impl Scratch {
    fn remove(&self) {
        // Never follow a substituted parent or delete a replacement directory.
        if crate::hash::checked_absolute_path(&self.root).is_err() {
            return;
        }
        let Ok(current) = fs::symlink_metadata(&self.root) else {
            return;
        };
        if !current.is_dir() || !same_directory(&self.identity, &current) {
            return;
        }
        // remove_dir_all removes contained symlinks themselves, not their targets.
        let _cleanup = fs::remove_dir_all(&self.root);
    }
}

#[cfg(unix)]
fn same_directory(first: &Metadata, second: &Metadata) -> bool {
    use std::os::unix::fs::MetadataExt;
    first.dev() == second.dev() && first.ino() == second.ino()
}

#[cfg(not(unix))]
fn same_directory(first: &Metadata, second: &Metadata) -> bool {
    match (first.created(), second.created()) {
        (Ok(first), Ok(second)) => first == second,
        _ => false,
    }
}

/// Identify URL-shaped input, including unsupported URL schemes and hosts.
/// Callers must still use `prepare` to validate a remote source.
pub fn is_remote(input: &str) -> bool {
    input.contains("://") || input.starts_with("git@")
}

/// Validate import syntax and local source/archive metadata without writes or
/// network access. ZIP payloads are not decompressed during this preflight.
pub fn validate_input(input: &str) -> Result<()> {
    if input.trim().is_empty() {
        return Err(Error::new(
            "INVALID_SOURCE",
            "Import source must not be empty",
        ));
    }
    if is_remote(input) {
        GithubSource::parse(input)?;
        return Ok(());
    }
    let path = crate::index::validate_path(Path::new(input))?;
    let metadata = crate::hash::checked_metadata(&path)?;
    if metadata.is_dir() {
        return Ok(());
    }
    if metadata.is_file() {
        open_archive(&path)?;
        return Ok(());
    }
    Err(Error::new(
        "INVALID_SOURCE",
        "Import source must be a local directory or ZIP archive",
    ))
}

pub fn prepare(input: &str, state_dir: &Path) -> Result<PreparedSource> {
    if input.trim().is_empty() {
        return Err(Error::new(
            "INVALID_SOURCE",
            "Import source must not be empty",
        ));
    }
    if is_remote(input) {
        return github(
            GithubSource::parse(input)?,
            state_dir,
            None,
            FetchLimits::default(),
        );
    }
    let root = crate::index::validate_path(Path::new(input))?;
    let metadata = crate::hash::checked_metadata(&root)?;
    if metadata.is_file() {
        return archive_source(&root, state_dir);
    }
    if !metadata.is_dir() {
        return Err(Error::new(
            "INVALID_SOURCE",
            "Import source must be a local directory or a supported archive",
        ));
    }
    let mut provenance = local_git_hint(&root);
    provenance.kind = "local".into();
    provenance.found_in = vec![root.clone()];
    let label = root
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "local".into());
    Ok(PreparedSource {
        root,
        provenance,
        label,
        _scratch: None,
    })
}

pub fn prepare_controlled(
    input: &str,
    state_dir: &Path,
    control: &crate::import::ImportControl,
) -> Result<PreparedSource> {
    control.stage("preparing")?;
    validate_input(input)?;
    let source = if is_remote(input) {
        github(
            GithubSource::parse(input)?,
            state_dir,
            Some(control),
            FetchLimits::default(),
        )?
    } else {
        prepare(input, state_dir)?
    };
    control.check()?;
    Ok(source)
}

/// How long a remote may stay silent when asked for a reference's commit. The
/// longest wait is about three round trips, 1 second at 300 ms and 9 at 3000;
/// the rest is margin. The download keeps `FetchLimits::time`.
const QUESTION_SILENCE: std::time::Duration = std::time::Duration::from_secs(30);

/// Limits for one GitHub fetch (owner, 0.11 item 1: the ZIP numbers). Only
/// tests lower them; the application always uses `FetchLimits::default()`.
#[doc(hidden)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FetchLimits {
    /// Bytes the clone or fetch may write (the downloaded pack and metadata).
    pub download_bytes: u64,
    /// Bytes of the checked-out files, without `.git`.
    pub checkout_bytes: u64,
    /// Checked-out files, without `.git`.
    pub files: usize,
    /// The whole fetch: clone or fetch, inspection and checkout.
    pub time: std::time::Duration,
}

impl Default for FetchLimits {
    fn default() -> Self {
        Self {
            download_bytes: MAX_ARCHIVE_BYTES,
            checkout_bytes: MAX_EXTRACTED_BYTES,
            files: MAX_ARCHIVE_MEMBERS,
            time: std::time::Duration::from_secs(120),
        }
    }
}

/// `prepare_controlled` for a GitHub link with explicit limits, for tests.
#[doc(hidden)]
pub fn prepare_github_with_limits(
    input: &str,
    state_dir: &Path,
    control: &crate::import::ImportControl,
    limits: FetchLimits,
) -> Result<PreparedSource> {
    github(
        GithubSource::parse(input)?,
        state_dir,
        Some(control),
        limits,
    )
}

/// One GitHub fetch: its cancellation, its limits and its deadline. A fetch
/// without the caller's control (the CLI) owns a control nobody cancels, so
/// the limits and the deadline still hold.
struct Fetch<'a> {
    control: &'a crate::import::ImportControl,
    limits: FetchLimits,
    deadline: std::cell::Cell<std::time::Instant>,
    /// The watcher of the scratch the Git commands write to (sec1-1).
    guard: std::cell::RefCell<Option<GuardLink>>,
    /// Git's private, empty HOME inside that scratch (sec1-5).
    home: std::cell::RefCell<Option<PathBuf>>,
    /// The size the scratch was last seen at, and when it reached it.
    grew: std::cell::Cell<Option<(u64, std::time::Instant)>>,
    /// Set for a whole download that may be left for the folders alone.
    first: Option<folders::First>,
    /// Download only these folders' files.
    folders: Option<folders::Folders>,
}

impl<'a> Fetch<'a> {
    fn new(control: &'a crate::import::ImportControl, limits: FetchLimits) -> Self {
        Self {
            control,
            limits,
            deadline: std::cell::Cell::new(std::time::Instant::now() + limits.time),
            guard: std::cell::RefCell::new(None),
            home: std::cell::RefCell::new(None),
            grew: std::cell::Cell::new(None),
            first: None,
            folders: None,
        }
    }

    /// Give the following Git commands the whole time again.
    fn restart_clock(&self) {
        self.deadline
            .set(std::time::Instant::now() + self.limits.time);
    }

    /// Whether data was still arriving, or being written, shortly before now:
    /// a slow link, not a silent host.
    fn receiving(&self) -> bool {
        self.grew
            .get()
            .is_some_and(|(_, since)| since.elapsed() < self.limits.time / 12)
    }

    /// Run the following Git commands under the watcher of `scratch`, with
    /// an empty HOME of their own in it: the user's `~/.netrc` and other
    /// files under HOME stay out of reach (sec1-5, 0.11 review).
    fn attach(&self, scratch: &mut Scratch) -> Result<()> {
        *self.guard.borrow_mut() = scratch.guard()?;
        let home = scratch.root.join("home");
        let mut builder = fs::DirBuilder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        builder.create(&home)?;
        *self.home.borrow_mut() = Some(home);
        Ok(())
    }

    fn check(&self) -> Result<()> {
        self.control.check()?;
        if std::time::Instant::now() >= self.deadline.get() {
            return Err(Error::new(
                "SOURCE_FETCH_TIMEOUT",
                format!(
                    "Fetching the GitHub source took longer than {} seconds; Git was stopped and its temporary folder removed",
                    self.limits.time.as_secs()
                ),
            ));
        }
        Ok(())
    }

    fn download_too_large(&self) -> Error {
        Error::new(
            "SOURCE_DOWNLOAD_TOO_LARGE",
            format!(
                "The GitHub download exceeded {}; Git was stopped and its temporary folder removed",
                size_text(self.limits.download_bytes)
            ),
        )
    }

    fn checkout_too_large(&self) -> Error {
        Error::new(
            "SOURCE_CHECKOUT_TOO_LARGE",
            format!(
                "The GitHub source's files exceed {} after checkout; nothing was imported",
                size_text(self.limits.checkout_bytes)
            ),
        )
    }

    fn too_many_files(&self) -> Error {
        Error::new(
            "SOURCE_TOO_MANY_FILES",
            format!(
                "The GitHub source has more than {} files and folders after checkout; nothing was imported",
                self.limits.files
            ),
        )
    }

    /// sec1-3 (0.11 review): the ZIP's depth and path-length limits.
    fn path_too_deep(&self, path: &str) -> Error {
        Error::new(
            "SOURCE_PATH_TOO_DEEP",
            format!(
                "A path in the GitHub source is deeper than {MAX_MEMBER_DEPTH} parts or longer than {MAX_MEMBER_PATH_BYTES} bytes; nothing was imported: {}",
                crate::names::visible(&path.chars().take(160).collect::<String>())
            ),
        )
    }

    /// Compare what Git has written so far with the limits. While Git runs
    /// files appear and are renamed, so a vanished entry is skipped; the final
    /// check after checkout is `strict`.
    fn watch(&self, watch: Watch<'_>, strict: bool) -> Result<()> {
        match watch {
            Watch::Nothing => Ok(()),
            Watch::Download(root) => {
                // Every entry counts toward the download, however many.
                let (bytes, _) = measure(
                    root,
                    false,
                    strict,
                    (usize::MAX, self.limits.download_bytes),
                )?;
                if bytes > self.limits.download_bytes {
                    return Err(self.download_too_large());
                }
                self.saw(bytes);
                Ok(())
            }
            Watch::Question(root, silence) => {
                self.watch(Watch::Download(root), strict)?;
                if self
                    .grew
                    .get()
                    .is_some_and(|(_, since)| since.elapsed() >= silence)
                {
                    return Err(Error::new(
                        "SOURCE_FETCH_TIMEOUT",
                        format!(
                            "The GitHub source sent nothing for {} seconds; Git was stopped and its temporary folder removed",
                            silence.as_secs()
                        ),
                    ));
                }
                Ok(())
            }
            Watch::Checkout(root) => {
                // Files and folders: a ZIP pays one member for each (sec1-3).
                let (bytes, files) = measure(
                    root,
                    true,
                    strict,
                    (self.limits.files, self.limits.checkout_bytes),
                )?;
                if files > self.limits.files {
                    return Err(self.too_many_files());
                }
                if bytes > self.limits.checkout_bytes {
                    return Err(self.checkout_too_large());
                }
                self.saw(bytes);
                Ok(())
            }
        }
    }

    fn saw(&self, bytes: u64) {
        if self.grew.get().is_none_or(|(seen, _)| seen != bytes) {
            self.grew.set(Some((bytes, std::time::Instant::now())));
        }
    }
}

#[derive(Clone, Copy)]
enum Watch<'a> {
    Nothing,
    /// Everything under the scratch: the clone or fetch writes only `.git`.
    Download(&'a Path),
    /// As `Download`, and something must arrive at least this often. Git logs
    /// what it receives to a file there.
    Question(&'a Path, std::time::Duration),
    /// The working tree, without the top-level `.git`.
    Checkout(&'a Path),
}

fn size_text(bytes: u64) -> String {
    const MIB: u64 = 1024 * 1024;
    if bytes.is_multiple_of(MIB) {
        format!("{} MiB", bytes / MIB)
    } else {
        format!("{bytes} bytes")
    }
}

/// Bytes, and entries (files, links and folders) under `root`, never
/// following a link. Counting stops as soon as either passes its limit in
/// `stop`.
fn measure(root: &Path, skip_git: bool, strict: bool, stop: (usize, u64)) -> Result<(u64, usize)> {
    let mut bytes = 0_u64;
    let mut count = 0_usize;
    let walker = walkdir::WalkDir::new(root)
        .min_depth(1)
        .follow_links(false)
        .into_iter()
        .filter_entry(|entry| !(skip_git && entry.depth() == 1 && entry.file_name() == ".git"));
    for entry in walker {
        let entry = match entry {
            Ok(entry) => entry,
            Err(_) if !strict => continue,
            Err(error) => return Err(Error::new("IO_ERROR", error.to_string())),
        };
        if entry.file_type().is_dir() {
            count += 1;
            if count > stop.0 {
                break;
            }
            continue;
        }
        let length = match entry.metadata() {
            Ok(metadata) => metadata.len(),
            Err(_) if !strict => continue,
            Err(error) => return Err(Error::new("IO_ERROR", error.to_string())),
        };
        bytes = bytes.saturating_add(length);
        count += 1;
        if count > stop.0 || bytes > stop.1 {
            break;
        }
    }
    Ok((bytes, count))
}

struct ControlledChild {
    child: std::process::Child,
    finished: bool,
    /// The watcher that knows this group; told when the group is done.
    guard: Option<GuardLink>,
}
impl ControlledChild {
    fn stop(&mut self) {
        #[cfg(unix)]
        {
            let _ = Command::new("/bin/kill")
                .args(["-KILL", "--", &format!("-{}", self.child.id())])
                .env_clear()
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
impl Drop for ControlledChild {
    fn drop(&mut self) {
        if !self.finished {
            self.stop();
        }
        if let Some(guard) = self.guard.take() {
            let _ = guard.send("e\n");
        }
    }
}

/// `command` behind the gate: `/bin/sh` waits for `go` on its input, then
/// execs the command with the same arguments, environment and folder.
#[cfg(unix)]
fn gated(command: &Command) -> Command {
    let mut gated = Command::new("/bin/sh");
    gated
        .arg("-c")
        .arg(GATE_SCRIPT)
        .arg("kinana-git")
        .arg(command.get_program())
        .args(command.get_args());
    for (key, value) in command.get_envs() {
        match value {
            Some(value) => gated.env(key, value),
            None => gated.env_remove(key),
        };
    }
    if let Some(directory) = command.get_current_dir() {
        gated.current_dir(directory);
    }
    gated.stdin(Stdio::piped());
    gated
}

const OUTPUT_LIMIT: usize = 4 * 1024 * 1024;
const WATCH_INTERVAL: std::time::Duration = std::time::Duration::from_millis(100);

/// Held while a child process starts, so fetches running at the same time
/// start theirs one by one. macOS cannot create a pipe that is closed on exec
/// in one step: a Git started at the same moment could inherit another one's
/// pipe and hold it open, and a finished fetch would wait for a silent one.
pub(crate) fn starting() -> std::sync::MutexGuard<'static, ()> {
    static STARTING: std::sync::Mutex<()> = std::sync::Mutex::new(());
    STARTING.lock().unwrap_or_else(|error| error.into_inner())
}

pub(crate) fn spawn(command: &mut Command) -> std::io::Result<std::process::Child> {
    let _starting = starting();
    command.spawn()
}

/// Run one Git command of a fetch in its own process group. Cancellation, the
/// deadline and the watched limit stop the whole group; the caller's scratch
/// is then dropped, which removes it.
fn controlled_output(command: &mut Command, fetch: &Fetch<'_>, watch: Watch<'_>) -> Result<Output> {
    controlled_output_bounded(command, fetch, watch, OUTPUT_LIMIT)
}

/// `controlled_output` with its own bound on each of stdout and stderr.
fn controlled_output_bounded(
    command: &mut Command,
    fetch: &Fetch<'_>,
    watch: Watch<'_>,
    output_limit: usize,
) -> Result<Output> {
    fetch.check()?;
    if let Some(home) = fetch.home.borrow().as_ref() {
        command.env("HOME", home);
    }
    let guard = fetch.guard.borrow().clone();
    #[cfg(unix)]
    let mut gate;
    #[cfg(unix)]
    let command = if guard.is_some() {
        gate = gated(command);
        &mut gate
    } else {
        command
    };
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    let mut owned = ControlledChild {
        child: spawn(command.stdout(Stdio::piped()).stderr(Stdio::piped()))?,
        finished: false,
        guard: None,
    };
    if let Some(guard) = guard {
        // The watcher learns the group before Git may start (sec1-1).
        guard.send(&format!("g{}\n", owned.child.id()))?;
        owned.guard = Some(guard);
        let mut gate = owned
            .child
            .stdin
            .take()
            .ok_or_else(|| Error::new("IO_ERROR", "Missing source gate input"))?;
        std::io::Write::write_all(&mut gate, b"go\n")?;
    }
    let stdout = owned
        .child
        .stdout
        .take()
        .ok_or_else(|| Error::new("IO_ERROR", "Missing source stdout"))?;
    let stderr = owned
        .child
        .stderr
        .take()
        .ok_or_else(|| Error::new("IO_ERROR", "Missing source stderr"))?;
    let (tx, rx) = std::sync::mpsc::channel();
    let mut readers = Vec::new();
    for (index, mut pipe) in [
        (0, Box::new(stdout) as Box<dyn Read + Send>),
        (1, Box::new(stderr) as Box<dyn Read + Send>),
    ] {
        let tx = tx.clone();
        readers.push(std::thread::spawn(move || {
            let mut v = Vec::new();
            let r = pipe
                .by_ref()
                .take(output_limit as u64 + 1)
                .read_to_end(&mut v)
                .map(|_| v);
            let _ = tx.send((index, r));
        }));
    }
    drop(tx);
    let mut output: [Option<Vec<u8>>; 2] = [None, None];
    let mut status = None;
    let mut watched = std::time::Instant::now();
    loop {
        fetch.check()?;
        if watched.elapsed() >= WATCH_INTERVAL {
            fetch.watch(watch, false)?;
            fetch.leave_whole(watch)?;
            watched = std::time::Instant::now();
        }
        if status.is_none() {
            status = owned.child.try_wait()?;
        }
        if status.is_some() && output.iter().all(Option::is_some) {
            break;
        }
        match rx.recv_timeout(std::time::Duration::from_millis(25)) {
            Ok((index, result)) => {
                let bytes = result?;
                if bytes.len() > output_limit {
                    return Err(Error::new(
                        "SOURCE_OUTPUT_LIMIT",
                        "Git source output exceeded its bounded limit",
                    ));
                }
                output[index] = Some(bytes);
            }
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected)
                if output.iter().all(Option::is_some) =>
            {
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            Err(_) => return Err(Error::new("IO_ERROR", "Source output worker disconnected")),
        }
    }
    for reader in readers {
        reader
            .join()
            .map_err(|_| Error::new("IO_ERROR", "Source output worker failed"))?;
    }
    owned.finished = true;
    fetch.check()?;
    // A command that finished between two looks is measured once more.
    fetch.watch(watch, false)?;
    Ok(Output {
        status: status.ok_or_else(|| Error::new("IO_ERROR", "Source exit status missing"))?,
        stdout: output[0].take().unwrap_or_default(),
        stderr: output[1].take().unwrap_or_default(),
    })
}

/// The listing of `check_tree` passed its bound: either the tree names more
/// entries than the limit, or a path is longer than the ZIP allows. Each limit
/// keeps its own code (owner, 0.11 item 1: «رمز خطأ واضح لكل حد»; sec2-1), so
/// the entries are counted once more without their paths. With no more
/// entries than the limit and every path within 1024 bytes the listing would
/// have fit, so a path is too long.
fn listing_too_long(executable: &Path, checkout: &Path, commit: &str, fetch: &Fetch<'_>) -> Error {
    let count_limit = fetch
        .limits
        .files
        .saturating_add(1)
        .saturating_mul(8)
        .max(OUTPUT_LIMIT);
    let output = controlled_output_bounded(
        offline(executable, checkout).args([
            "ls-tree",
            "-r",
            "-t",
            "-z",
            "--full-tree",
            "--format=%(objecttype)",
            commit,
        ]),
        fetch,
        Watch::Nothing,
        count_limit,
    );
    let output = match output {
        Ok(output) => output,
        Err(error) if error.code == "SOURCE_OUTPUT_LIMIT" => return fetch.too_many_files(),
        Err(error) => return error,
    };
    let output = match successful(output, "Could not list source files") {
        Ok(output) => output,
        Err(error) => return error,
    };
    let entries = output
        .stdout
        .split(|byte| *byte == 0)
        .filter(|entry| !entry.is_empty())
        .count();
    if entries > fetch.limits.files {
        fetch.too_many_files()
    } else {
        fetch.path_too_deep(&format!(
            "(a path longer than {MAX_MEMBER_PATH_BYTES} bytes)"
        ))
    }
}

/// Before checkout: the entries and bytes the commit would write, read from
/// Git's object database without writing anything (owner, 0.11 item 1:
/// «بعد الـ checkout: 256 MiB بالكثير، و10,000 ملف بالكثير»; «نفس أرقام
/// الـ ZIP»). As in a ZIP, folders count toward the entry limit, and so do
/// gitlinks (submodules), which Git checks out as empty folders; a path may
/// have at most 64 parts and 1024 bytes (sec1-3, 0.11 review; «قراءة
/// المنفّذ، تنتظر المالك»).
fn check_tree(executable: &Path, checkout: &Path, commit: &str, fetch: &Fetch<'_>) -> Result<()> {
    // An entry takes at most its path and `LISTED_FIELDS`, so a listing longer
    // than this names more entries than the limit or a path longer than the
    // ZIP allows.
    let listing_limit = fetch
        .limits
        .files
        .saturating_add(1)
        .saturating_mul(MAX_MEMBER_PATH_BYTES + LISTED_FIELDS)
        .max(OUTPUT_LIMIT);
    let output = controlled_output_bounded(
        offline(executable, checkout).args([
            "ls-tree",
            "-r",
            "-t",
            "-z",
            "--full-tree",
            "-l",
            commit,
        ]),
        fetch,
        Watch::Nothing,
        listing_limit,
    )
    .map_err(|error| {
        if error.code == "SOURCE_OUTPUT_LIMIT" {
            listing_too_long(executable, checkout, commit, fetch)
        } else {
            error
        }
    })?;
    let output = successful(output, "Could not list source files")?;
    let mut entries = 0_usize;
    let mut bytes = 0_u64;
    for entry in listed(&output.stdout) {
        let Listed {
            kind, size, path, ..
        } = entry?;
        // The depth and length of the path's bytes, as a ZIP member's name.
        if path.len() > MAX_MEMBER_PATH_BYTES
            || path.split(|byte| *byte == b'/').count() > MAX_MEMBER_DEPTH
        {
            return Err(fetch.path_too_deep(&String::from_utf8_lossy(path)));
        }
        entries += 1;
        if entries > fetch.limits.files {
            return Err(fetch.too_many_files());
        }
        if kind != b"blob" {
            continue;
        }
        let size = std::str::from_utf8(size)
            .ok()
            .and_then(|size| size.parse::<u64>().ok())
            .ok_or_else(|| Error::new("SOURCE_GIT_ERROR", "Git listed an unreadable size"))?;
        bytes = bytes.saturating_add(size);
        if bytes > fetch.limits.checkout_bytes {
            return Err(fetch.checkout_too_large());
        }
    }
    Ok(())
}

/// sec1-2 (0.11 review): written to `.git/info/attributes` before every
/// checkout. That file outranks the repository's own `.gitattributes`, so no
/// end-of-line, `ident`, filter or encoding conversion runs, and the written
/// files are exactly the blobs `check_tree` measured (the vault does the same
/// with `gitlog.rs`'s `ATTRIBUTE_GUARD`).
const CHECKOUT_ATTRIBUTES: &[u8] = b"* -text -ident -filter !eol !working-tree-encoding\n";

fn guard_checkout_attributes(checkout: &Path) -> Result<()> {
    let git = crate::hash::checked_absolute_path(&checkout.join(".git"))?;
    if !fs::symlink_metadata(&git)?.is_dir() {
        return Err(Error::new(
            "SOURCE_GIT_ERROR",
            "The source checkout has no Git directory",
        ));
    }
    let info = git.join("info");
    match fs::create_dir(&info) {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
        Err(error) => return Err(error.into()),
    }
    if !crate::hash::checked_metadata(&info)?.is_dir() {
        return Err(Error::new(
            "SOURCE_GIT_ERROR",
            "The source checkout's .git/info is not a directory",
        ));
    }
    let attributes = info.join("attributes");
    match fs::symlink_metadata(&attributes) {
        Ok(metadata) if !metadata.is_file() => {
            return Err(Error::new(
                "SOURCE_GIT_ERROR",
                "The source checkout's .git/info/attributes is not a file",
            ));
        }
        Ok(_) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(error.into()),
    }
    fs::write(&attributes, CHECKOUT_ATTRIBUTES)?;
    Ok(())
}

/// Neutralise the repository's attributes, check the tree, check it out
/// while watching its size, then measure the written files once more.
fn checkout_commit(
    executable: &Path,
    checkout: &Path,
    commit: &str,
    fetch: &Fetch<'_>,
    failure: &str,
) -> Result<()> {
    guard_checkout_attributes(checkout)?;
    if folders::checkout(executable, checkout, commit, fetch)? {
        return Ok(());
    }
    check_tree(executable, checkout, commit, fetch)?;
    successful(
        controlled_output(
            offline(executable, checkout)
                .args(["checkout", "--quiet", "--force", "--detach", commit, "--"]),
            fetch,
            Watch::Checkout(checkout),
        )?,
        failure,
    )?;
    fetch.watch(Watch::Checkout(checkout), true)
}

#[cfg(all(test, unix))]
mod controlled_tests {
    use super::*;
    #[test]
    fn cancellation_terminates_owned_git_process_group_and_pipe_holders() {
        let control = std::sync::Arc::new(crate::import::ImportControl::default());
        let c = control.clone();
        let cancel = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(100));
            c.cancel();
        });
        let start = std::time::Instant::now();
        let result = controlled_output(
            Command::new("/bin/sh").args(["-c", "/bin/sleep 30 & wait"]),
            &Fetch::new(&control, FetchLimits::default()),
            Watch::Nothing,
        );
        cancel.join().unwrap();
        assert_eq!(result.unwrap_err().code, "CANCELLED");
        assert!(start.elapsed() < std::time::Duration::from_secs(5));
    }

    #[test]
    fn the_deadline_stops_a_process_that_keeps_its_pipes_open() {
        let control = crate::import::ImportControl::default();
        let limits = FetchLimits {
            time: std::time::Duration::from_millis(300),
            ..FetchLimits::default()
        };
        let start = std::time::Instant::now();
        let result = controlled_output(
            Command::new("/bin/sh").args(["-c", "/bin/sleep 30 &"]),
            &Fetch::new(&control, limits),
            Watch::Nothing,
        );
        assert_eq!(result.unwrap_err().code, "SOURCE_FETCH_TIMEOUT");
        assert!(start.elapsed() < std::time::Duration::from_secs(5));
    }

    /// `outdated` repeats a timed-out download alone only when the link was
    /// slow, never when the host was silent.
    #[test]
    fn a_timeout_tells_a_slow_download_from_a_silent_one() {
        let control = crate::import::ImportControl::default();
        let limits = FetchLimits {
            time: std::time::Duration::from_secs(6),
            ..FetchLimits::default()
        };
        for (script, slow) in [
            ("while :; do echo data >> pack; /bin/sleep 0.05; done", true),
            ("echo data >> pack; exec /bin/sleep 30", false),
        ] {
            let root = parent(if slow { "slow" } else { "silent" });
            let fetch = Fetch::new(&control, limits);
            let result = controlled_output(
                Command::new("/bin/sh")
                    .args(["-c", script])
                    .current_dir(&root),
                &fetch,
                Watch::Download(&root),
            );
            assert_eq!(result.unwrap_err().code, "SOURCE_FETCH_TIMEOUT");
            assert_eq!(fetch.receiving(), slow, "{script}");
            fs::remove_dir_all(&root).unwrap();
        }
    }

    /// A question ends early when nothing arrives, however long an answer
    /// that keeps arriving takes.
    #[test]
    fn a_question_ends_when_the_remote_is_silent_not_when_it_is_slow() {
        let silence = std::time::Duration::from_secs(1);
        let control = crate::import::ImportControl::default();
        for (script, answered) in [
            (
                "for i in 1 2 3 4 5 6; do echo data >> question; /bin/sleep 0.4; done",
                true,
            ),
            ("echo data >> question; exec /bin/sleep 30", false),
        ] {
            let root = parent(if answered { "answers" } else { "quiet" });
            let fetch = Fetch::new(&control, FetchLimits::default());
            let started = std::time::Instant::now();
            let result = controlled_output(
                Command::new("/bin/sh")
                    .args(["-c", script])
                    .current_dir(&root),
                &fetch,
                Watch::Question(&root, silence),
            );
            assert!(started.elapsed() < std::time::Duration::from_secs(10));
            match result {
                Ok(_) => assert!(answered),
                Err(error) => {
                    assert!(!answered, "{error:?}");
                    assert_eq!(error.code, "SOURCE_FETCH_TIMEOUT");
                }
            }
            fs::remove_dir_all(&root).unwrap();
        }
    }

    /// A fresh folder under the system temporary folder, for one test.
    fn parent(name: &str) -> PathBuf {
        let parent = std::env::temp_dir()
            .canonicalize()
            .unwrap()
            .join(format!("kinana-guard-{name}-{}", std::process::id()));
        fs::create_dir_all(&parent).unwrap();
        parent
    }

    fn wait_until(done: impl Fn() -> bool) -> bool {
        let started = std::time::Instant::now();
        while !done() && started.elapsed() < std::time::Duration::from_secs(5) {
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        done()
    }

    /// sec1-1: the pipe closes without `d` when Kinana ends. The watcher then
    /// kills the group it was told about and removes the scratch.
    #[test]
    fn the_watcher_stops_the_named_group_and_removes_the_scratch_when_kinana_ends() {
        use std::os::unix::process::{CommandExt, ExitStatusExt};
        let parent = parent("ends");
        let mut scratch = Scratch::new(&parent).unwrap();
        fs::create_dir(scratch.root.join("checkout")).unwrap();
        fs::write(scratch.root.join("checkout/file"), "x").unwrap();
        let link = scratch.guard().unwrap().unwrap();
        let mut git = Command::new("/bin/sleep")
            .arg("30")
            .process_group(0)
            .spawn()
            .unwrap();
        link.send(&format!("g{}\n", git.id())).unwrap();
        let started = std::time::Instant::now();
        link.close();
        let status = git.wait().unwrap();
        assert_eq!(status.signal(), Some(9), "{status:?}");
        assert!(started.elapsed() < std::time::Duration::from_secs(5));
        let root = scratch.root.clone();
        assert!(wait_until(|| !root.exists()), "scratch left: {root:?}");
        drop(scratch);
        fs::remove_dir(&parent).unwrap();
    }

    /// The normal end: `d` first, so the watcher leaves the scratch to the
    /// code that owns it, and a group that already ended is not signalled.
    #[test]
    fn the_watcher_leaves_a_handled_scratch_alone() {
        let parent = parent("handled");
        let mut scratch = Scratch::new(&parent).unwrap();
        let link = scratch.guard().unwrap().unwrap();
        link.send("g999999\n").unwrap();
        link.send("e\n").unwrap();
        link.send("d\n").unwrap();
        link.close();
        let (watcher, _) = scratch.guard.as_mut().unwrap();
        assert!(watcher.wait().unwrap().success());
        assert!(scratch.root.is_dir());
        let root = scratch.root.clone();
        drop(scratch);
        assert!(!root.exists());
        fs::remove_dir(&parent).unwrap();
    }

    /// sec1-1: a later fetch removes the scratch folders of Kinana processes
    /// that are gone, and nothing else.
    #[test]
    fn stale_scratch_of_ended_processes_is_removed_and_nothing_else() {
        let parent = parent("stale");
        let mut ended = Command::new("/usr/bin/true").spawn().unwrap();
        let gone = ended.id();
        ended.wait().unwrap();
        let own = std::process::id();
        let keep = [
            format!("source-{own}-1-2"),
            "source-0-1-2".to_string(),
            format!("source-{gone}-1"),
            format!("source-{gone}-1-2-3"),
            format!("other-{gone}-1-2"),
        ];
        for name in &keep {
            fs::create_dir(parent.join(name)).unwrap();
        }
        let target = parent.join("target");
        fs::create_dir(&target).unwrap();
        std::os::unix::fs::symlink(&target, parent.join(format!("source-{gone}-5-6"))).unwrap();
        fs::create_dir_all(parent.join(format!("source-{gone}-1-2/checkout/a"))).unwrap();
        remove_stale_scratch(&parent);
        assert!(!parent.join(format!("source-{gone}-1-2")).exists());
        for name in &keep {
            assert!(parent.join(name).is_dir(), "{name} was removed");
        }
        assert!(target.is_dir());
        assert!(fs::symlink_metadata(parent.join(format!("source-{gone}-5-6"))).is_ok());
        fs::remove_dir_all(&parent).unwrap();
    }

    #[test]
    fn sizes_are_written_in_mebibytes_when_whole() {
        assert_eq!(size_text(128 * 1024 * 1024), "128 MiB");
        assert_eq!(size_text(65_536), "65536 bytes");
    }
}

const MAX_ARCHIVE_BYTES: u64 = 128 * 1024 * 1024;
const MAX_MEMBER_BYTES: u64 = 32 * 1024 * 1024;
const MAX_EXTRACTED_BYTES: u64 = 256 * 1024 * 1024;
const MAX_ARCHIVE_MEMBERS: usize = 10_000;
const MAX_CENTRAL_BYTES: u64 = 16 * 1024 * 1024;
const MAX_MEMBER_PATH_BYTES: usize = 1024;
const MAX_MEMBER_DEPTH: usize = 64;

struct ArchiveMember {
    index: usize,
    relative: PathBuf,
    is_directory: bool,
    size: u64,
    mode: Option<u32>,
}

fn archive_error(message: impl Into<String>) -> Error {
    Error::new("INVALID_ARCHIVE", message)
}

fn zip_error(error: zip::result::ZipError) -> Error {
    archive_error(error.to_string())
}

fn le16(bytes: &[u8], offset: usize) -> u16 {
    u16::from_le_bytes([bytes[offset], bytes[offset + 1]])
}

fn le32(bytes: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes([
        bytes[offset],
        bytes[offset + 1],
        bytes[offset + 2],
        bytes[offset + 3],
    ])
}

/// Bound metadata allocations and count every central record before the ZIP
/// library places entries in its map (where duplicate names would be hidden).
fn preflight_directory(file: &mut File) -> Result<(usize, u64)> {
    let length = file.metadata()?.len();
    if !(22..=MAX_ARCHIVE_BYTES).contains(&length) {
        return Err(archive_error(
            "ZIP archive must be between 22 bytes and 128 MiB",
        ));
    }
    let tail_length = length.min(65_557) as usize;
    file.seek(SeekFrom::End(-(tail_length as i64)))?;
    let mut tail = vec![0; tail_length];
    file.read_exact(&mut tail)?;
    let end = (0..=tail_length - 22)
        .rev()
        .find(|offset| {
            tail[*offset..].starts_with(b"PK\x05\x06")
                && *offset + 22 + usize::from(le16(&tail, *offset + 20)) == tail_length
        })
        .ok_or_else(|| archive_error("ZIP end-of-directory record is missing"))?;
    let end_offset = length - tail_length as u64 + end as u64;
    let end = &tail[end..];
    let count = usize::from(le16(end, 10));
    let central_size = u64::from(le32(end, 12));
    let central_start = u64::from(le32(end, 16));
    if le16(end, 4) != 0 || le16(end, 6) != 0 || le16(end, 8) != le16(end, 10) {
        return Err(archive_error("Multi-disk ZIP archives are unsupported"));
    }
    if count == usize::from(u16::MAX)
        || central_size == u64::from(u32::MAX)
        || central_start == u64::from(u32::MAX)
    {
        return Err(archive_error("ZIP64 archives are unsupported"));
    }
    if count > MAX_ARCHIVE_MEMBERS || central_size > MAX_CENTRAL_BYTES {
        return Err(archive_error(
            "ZIP archive exceeds the entry or metadata limit",
        ));
    }
    if central_start.checked_add(central_size) != Some(end_offset) {
        return Err(archive_error(
            "ZIP central-directory bounds are inconsistent; ZIP64 and appended records are unsupported",
        ));
    }
    let mut cursor = central_start;
    for _ in 0..count {
        if cursor.checked_add(46).is_none_or(|end| end > end_offset) {
            return Err(archive_error("Truncated ZIP central-directory header"));
        }
        file.seek(SeekFrom::Start(cursor))?;
        let mut header = [0; 46];
        file.read_exact(&mut header)?;
        if !header.starts_with(b"PK\x01\x02") {
            return Err(archive_error("Invalid ZIP central-directory header"));
        }
        if le16(&header, 8) & 0x2041 != 0 {
            return Err(archive_error("Encrypted ZIP members are unsupported"));
        }
        if !matches!(le16(&header, 10), 0 | 8) {
            return Err(archive_error(
                "Only stored and deflated ZIP members are supported",
            ));
        }
        // Honor link/special-file type bits even for an unusual creator OS,
        // rather than relying only on the ZIP reader's Unix-mode mapping.
        let kind = (le32(&header, 38) >> 16) & 0o170000;
        if !matches!(kind, 0 | 0o040000 | 0o100000) {
            return Err(archive_error(
                "ZIP symlinks and special files are forbidden",
            ));
        }
        if le32(&header, 20) == u32::MAX
            || le32(&header, 24) == u32::MAX
            || le32(&header, 42) == u32::MAX
            || le16(&header, 34) != 0
        {
            return Err(archive_error(
                "ZIP64 and multi-disk members are unsupported",
            ));
        }
        let variable_size = u64::from(le16(&header, 28))
            + u64::from(le16(&header, 30))
            + u64::from(le16(&header, 32));
        cursor = cursor
            .checked_add(46 + variable_size)
            .filter(|cursor| *cursor <= end_offset)
            .ok_or_else(|| archive_error("ZIP member metadata escapes the central directory"))?;
    }
    if cursor != end_offset {
        return Err(archive_error(
            "ZIP entry count does not cover its central directory",
        ));
    }
    Ok((count, central_start))
}

fn member_path(name: &str, is_directory: bool) -> Result<PathBuf> {
    if name.is_empty()
        || name.len() > MAX_MEMBER_PATH_BYTES
        || name.starts_with('/')
        || name.contains(['\\', ':'])
        || name.chars().any(char::is_control)
    {
        return Err(archive_error(format!("Unsafe ZIP member path: {name:?}")));
    }
    let name = if is_directory {
        name.strip_suffix('/')
            .ok_or_else(|| archive_error("ZIP directory name must end in /"))?
    } else {
        name
    };
    let parts = name.split('/').collect::<Vec<_>>();
    if parts.len() > MAX_MEMBER_DEPTH
        || parts.iter().any(|part| {
            part.is_empty()
                || *part == "."
                || *part == ".."
                || part.ends_with(['.', ' '])
                || windows_reserved_name(part)
        })
    {
        return Err(archive_error(format!("Unsafe ZIP member path: {name:?}")));
    }
    Ok(parts.iter().collect())
}

fn windows_reserved_name(part: &str) -> bool {
    let base = part.split('.').next().unwrap_or(part).to_ascii_uppercase();
    matches!(
        base.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$" | "CLOCK$"
    ) || base
        .strip_prefix("COM")
        .or_else(|| base.strip_prefix("LPT"))
        .is_some_and(|suffix| {
            matches!(
                suffix,
                "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
            )
        })
}

struct ArchiveNode {
    spelling: String,
    is_directory: bool,
    explicit: bool,
}

fn record_member(nodes: &mut HashMap<String, ArchiveNode>, member: &ArchiveMember) -> Result<()> {
    let mut spelling = String::new();
    let parts = member.relative.iter().collect::<Vec<_>>();
    for (index, part) in parts.iter().enumerate() {
        if !spelling.is_empty() {
            spelling.push('/');
        }
        spelling.push_str(&part.to_string_lossy());
        let explicit = index + 1 == parts.len();
        let is_directory = !explicit || member.is_directory;
        let key = spelling.to_lowercase();
        if let Some(previous) = nodes.get_mut(&key) {
            if previous.spelling != spelling
                || !previous.is_directory
                || !is_directory
                || (explicit && previous.explicit)
            {
                return Err(archive_error(format!(
                    "Duplicate or colliding ZIP path: {spelling}"
                )));
            }
            previous.explicit |= explicit;
        } else {
            nodes.insert(
                key,
                ArchiveNode {
                    spelling: spelling.clone(),
                    is_directory,
                    explicit,
                },
            );
        }
    }
    Ok(())
}

fn open_archive(path: &Path) -> Result<(zip::ZipArchive<File>, Vec<ArchiveMember>)> {
    let before = crate::hash::checked_metadata(path)?;
    if !before.is_file() {
        return Err(archive_error("ZIP source must be a regular file"));
    }
    let mut file = File::open(path)?;
    if !same_directory(&before, &file.metadata()?) {
        return Err(archive_error("ZIP source changed while opening it"));
    }
    let (count, central_start) = preflight_directory(&mut file)?;
    let mut archive = zip::ZipArchive::new(file).map_err(zip_error)?;
    if archive.len() != count || archive.central_directory_start() != central_start {
        return Err(archive_error(
            "ZIP archive contains duplicate names or inconsistent central metadata",
        ));
    }
    let mut members = Vec::with_capacity(count);
    let mut nodes = HashMap::new();
    let mut total_size = 0u64;
    let mut total_compressed = 0u64;
    for index in 0..count {
        let file = archive.by_index_raw(index).map_err(zip_error)?;
        if file.encrypted() {
            return Err(archive_error("Encrypted ZIP members are unsupported"));
        }
        if !matches!(
            file.compression(),
            zip::CompressionMethod::Stored | zip::CompressionMethod::Deflated
        ) {
            return Err(archive_error(
                "Only stored and deflated ZIP members are supported",
            ));
        }
        let name = std::str::from_utf8(file.name_raw())
            .map_err(|_| archive_error("ZIP member names must be valid UTF-8"))?;
        if name != file.name() {
            return Err(archive_error(
                "ZIP member has inconsistent or unsupported filename encodings",
            ));
        }
        let is_directory = file.is_dir();
        let relative = member_path(name, is_directory)?;
        let mode = file.unix_mode();
        let kind = mode.unwrap_or(0) & 0o170000;
        if (kind != 0 && kind != if is_directory { 0o040000 } else { 0o100000 })
            || (is_directory && file.size() != 0)
        {
            return Err(archive_error(format!(
                "ZIP symlinks and special files are forbidden: {name}"
            )));
        }
        if file.size() > MAX_MEMBER_BYTES || file.compressed_size() > MAX_ARCHIVE_BYTES {
            return Err(archive_error(
                "ZIP member exceeds the 32 MiB uncompressed limit",
            ));
        }
        total_size = total_size
            .checked_add(file.size())
            .filter(|size| *size <= MAX_EXTRACTED_BYTES)
            .ok_or_else(|| archive_error("ZIP archive exceeds the 256 MiB uncompressed limit"))?;
        total_compressed = total_compressed
            .checked_add(file.compressed_size())
            .filter(|size| *size <= MAX_ARCHIVE_BYTES)
            .ok_or_else(|| {
                archive_error("ZIP archive exceeds the 128 MiB compressed-work limit")
            })?;
        if file
            .data_start()
            .checked_add(file.compressed_size())
            .is_none_or(|end| end > central_start)
        {
            return Err(archive_error("ZIP member data escapes the archive payload"));
        }
        let member = ArchiveMember {
            index,
            relative,
            is_directory,
            size: file.size(),
            mode,
        };
        record_member(&mut nodes, &member)?;
        members.push(member);
    }
    // Run only after every range has passed checked addition and archive bounds,
    // so malformed large sizes cannot overflow the ZIP reader's range check.
    if archive.has_overlapping_files().map_err(zip_error)? {
        return Err(archive_error(
            "ZIP members overlap or reuse compressed payload data",
        ));
    }
    Ok((archive, members))
}

fn archive_directory(
    root: &Path,
    relative: &Path,
    directories: &mut HashMap<PathBuf, Metadata>,
) -> Result<()> {
    let mut logical = PathBuf::new();
    let expected = directories
        .get(&logical)
        .ok_or_else(|| archive_error("ZIP extraction root has no ownership identity"))?;
    check_archive_directory(root, expected)?;
    for component in relative.components() {
        if !matches!(component, std::path::Component::Normal(_)) {
            return Err(archive_error(
                "ZIP directory has a non-local path component",
            ));
        }
        logical.push(component.as_os_str());
        let absolute = root.join(&logical);
        if let Some(expected) = directories.get(&logical) {
            check_archive_directory(&absolute, expected)?;
            continue;
        }
        // Do not reuse a directory discovered only through the filesystem. On
        // APFS, distinct Unicode spellings can name the same existing directory.
        // Only exact logical paths previously created by this extraction may be
        // reused, with their identity checked above.
        crate::index::validate_path(&absolute)?;
        let mut builder = fs::DirBuilder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        match builder.create(&absolute) {
            Ok(()) => {
                let identity = crate::hash::checked_metadata(&absolute)?;
                if !identity.is_dir() {
                    return Err(Error::new(
                        "ZIP_PATH_COLLISION",
                        "ZIP directory changed while creating it",
                    ));
                }
                directories.insert(logical.clone(), identity);
            }
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                return Err(Error::new(
                    "ZIP_PATH_COLLISION",
                    format!(
                        "ZIP directory aliases an existing path: {}",
                        absolute.display()
                    ),
                ));
            }
            Err(error) => return Err(error.into()),
        }
    }
    Ok(())
}

fn check_archive_directory(path: &Path, expected: &Metadata) -> Result<()> {
    crate::hash::checked_absolute_path(path)?;
    let current = crate::hash::checked_metadata(path)?;
    if !current.is_dir() || !same_directory(expected, &current) {
        return Err(Error::new(
            "ZIP_PATH_COLLISION",
            format!("ZIP directory ownership changed: {}", path.display()),
        ));
    }
    Ok(())
}

fn archive_source(path: &Path, state_dir: &Path) -> Result<PreparedSource> {
    // Complete member preflight before creating any temporary directory.
    let (mut archive, members) = open_archive(path)?;
    let scratch = Scratch::new(state_dir)?;
    let root = scratch.root.join("contents");
    fs::create_dir(&root)?;
    let mut directories = HashMap::new();
    directories.insert(PathBuf::new(), crate::hash::checked_metadata(&root)?);
    for member in members {
        let destination = root.join(&member.relative);
        crate::index::validate_path(&destination)?;
        if member.is_directory {
            archive_directory(&root, &member.relative, &mut directories)?;
            continue;
        }
        let parent = member
            .relative
            .parent()
            .ok_or_else(|| archive_error("ZIP member has no parent directory"))?;
        archive_directory(&root, parent, &mut directories)?;
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut output = options.open(&destination).map_err(|error| {
            if error.kind() == std::io::ErrorKind::AlreadyExists {
                Error::new(
                    "ZIP_PATH_COLLISION",
                    format!(
                        "ZIP file aliases an existing path: {}",
                        destination.display()
                    ),
                )
            } else {
                error.into()
            }
        })?;
        let file = archive.by_index(member.index).map_err(zip_error)?;
        let mut bounded = file.take(member.size + 1);
        let copied = std::io::copy(&mut bounded, &mut output)
            .map_err(|error| archive_error(format!("Could not read ZIP payload: {error}")))?;
        if copied != member.size {
            return Err(archive_error(
                "ZIP member's actual size differs from its declared size",
            ));
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            // Preserve executable intent for auditing, while retaining owner
            // access and stripping setuid/setgid and group/other write access.
            let permissions = 0o600 | (member.mode.unwrap_or(0) & 0o111);
            output.set_permissions(fs::Permissions::from_mode(permissions))?;
        }
    }
    let label = path
        .file_stem()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "archive".into());
    Ok(PreparedSource {
        root,
        provenance: SourceInfo {
            kind: "local".into(),
            found_in: vec![path.to_path_buf()],
            ..SourceInfo::default()
        },
        label,
        _scratch: Some(scratch),
    })
}

#[derive(Clone, Debug)]
struct GithubSource {
    url: String,
    label: String,
    branch: Option<String>,
    subpath: Option<String>,
}

impl GithubSource {
    /// The link forms of SPEC §5.2 (owner, 0.11 item 3): the repository with
    /// an optional `.git`, `tree/<ref or commit SHA>[/<path>]`, and
    /// `blob/<ref or commit SHA>[/<path>]/SKILL.md`, which becomes the skill
    /// folder. A ref containing `/` cannot be written in a link.
    fn parse(input: &str) -> Result<Self> {
        let invalid = || {
            Error::new(
                "INVALID_SOURCE_URL",
                "Use https://github.com/owner/repo (an optional .git at the end), /tree/<ref or commit SHA>/<path>, or /blob/<ref or commit SHA>/<path>/SKILL.md; credentials, query strings, fragments, encoded paths and traversal are not supported",
            )
        };
        let path = input
            .strip_prefix("https://github.com/")
            .ok_or_else(invalid)?;
        if path
            .chars()
            .any(|character| character.is_control() || character.is_whitespace())
            || path.contains(['?', '#', '@', '\\', ':'])
        {
            return Err(invalid());
        }
        let path = path.strip_suffix('/').unwrap_or(path);
        let pieces = path.split('/').collect::<Vec<_>>();
        if pieces.len() < 2
            || pieces
                .iter()
                .any(|piece| piece.is_empty() || *piece == "." || *piece == "..")
        {
            return Err(invalid());
        }
        let owner = pieces[0];
        let repo = pieces[1].strip_suffix(".git").unwrap_or(pieces[1]);
        if !valid_name(owner, false) || !valid_name(repo, true) {
            return Err(invalid());
        }
        let url = format!("https://github.com/{owner}/{repo}");
        if pieces.len() >= 4
            && matches!(pieces[2], "tree" | "blob")
            && (pieces[3].contains("%2F") || pieces[3].contains("%2f"))
        {
            return Err(Error::new(
                "SOURCE_REF_HAS_SLASH",
                format!(
                    "A ref containing '/' cannot be written in a GitHub link. Use the full commit SHA instead: {url}/tree/<commit-sha>/<path>"
                ),
            ));
        }
        if path.contains('%') {
            return Err(invalid());
        }
        let (branch, subpath) = if pieces.len() == 2 {
            (None, None)
        } else {
            if pieces.len() < 4 || !valid_ref(pieces[3]) {
                return Err(invalid());
            }
            let folder = match (pieces[2], pieces[4..].split_last()) {
                ("tree", _) => &pieces[4..],
                ("blob", Some((&"SKILL.md", folder))) => folder,
                _ => return Err(invalid()),
            };
            for part in folder {
                if !valid_name(part, true) || part.eq_ignore_ascii_case(".git") {
                    return Err(invalid());
                }
            }
            let subpath = (!folder.is_empty()).then(|| folder.join("/"));
            (Some(pieces[3].to_string()), subpath)
        };
        Ok(Self {
            url,
            label: owner.to_string(),
            branch,
            subpath,
        })
    }
}

fn valid_name(name: &str, allow_dot: bool) -> bool {
    !name.is_empty()
        && name != "."
        && name != ".."
        && !name.starts_with('-')
        && name.bytes().all(|byte| {
            byte.is_ascii_alphanumeric()
                || byte == b'-'
                || byte == b'_'
                || (allow_dot && byte == b'.')
        })
}

fn valid_ref(reference: &str) -> bool {
    valid_name(reference, true)
        && !reference.starts_with('.')
        && !reference.ends_with('.')
        && !reference.ends_with(".lock")
        && !reference.contains("..")
}

fn git_executable(source_root: Option<&Path>) -> Result<PathBuf> {
    let excluded: Vec<PathBuf> = source_root.map(Path::to_path_buf).into_iter().collect();
    crate::executables::git(&excluded).map_err(|error| {
        if error.code == "GIT_TOOLS_MISSING" {
            error
        } else {
            Error::new(
                "SOURCE_GIT_ERROR",
                format!(
                    "Git is not available outside the import source. {}",
                    error.message
                ),
            )
        }
    })
}

fn git_command(executable: &Path, directory: &Path) -> Command {
    let mut command = Command::new(executable);
    // Clear every injected Git scope/config/transport setting, including numbered
    // GIT_CONFIG_KEY_n / VALUE_n and GIT_CONFIG_PARAMETERS variables.
    for (key, _) in std::env::vars_os() {
        if key.to_string_lossy().starts_with("GIT_") {
            command.env_remove(key);
        }
    }
    // Git's transport helpers also inherit PATH; never search the checkout via
    // `.` or another relative entry, even when launching an absolute git binary.
    let directories = crate::executables::path_directories()
        .into_iter()
        .filter(|path| {
            path.canonicalize()
                .is_ok_and(|path| !path.starts_with(directory))
        });
    match std::env::join_paths(directories) {
        Ok(path) => {
            command.env("PATH", path);
        }
        Err(_) => {
            command.env("PATH", "/usr/bin:/bin");
        }
    }
    crate::executables::set_child_locale(&mut command);
    // X6 (0.11 review): Git's messages stay untranslated, so the English
    // ones Kinana reads (for example "not found in upstream") are found.
    command.env_remove("LANGUAGE").env("LC_ALL", "C");
    // sec1-5 (0.11 review): no configuration or credentials from the user's
    // folders. HOME itself is a private empty folder, set per fetch.
    command
        .env_remove("XDG_CONFIG_HOME")
        .env_remove("CURL_HOME");
    command
        .current_dir(directory)
        .stdin(Stdio::null())
        .env_remove("SSH_ASKPASS")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_SYSTEM", "/dev/null")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_ASKPASS", "/bin/false")
        .env("GIT_ATTR_NOSYSTEM", "1")
        .env("GIT_NO_REPLACE_OBJECTS", "1")
        .env("GIT_CEILING_DIRECTORIES", directory)
        .args([
            "-c",
            "core.hooksPath=/dev/null",
            "-c",
            "core.fsmonitor=false",
            "-c",
            "core.attributesFile=/dev/null",
            "-c",
            "credential.helper=",
            "-c",
            "protocol.allow=never",
            "-c",
            "protocol.https.allow=always",
            "-c",
            "protocol.ext.allow=never",
            "-c",
            "protocol.file.allow=never",
            "-c",
            "http.followRedirects=false",
            "-c",
            "filter.lfs.smudge=",
            "-c",
            "filter.lfs.process=",
            "-c",
            "filter.lfs.required=false",
            // sec1-5: no background housekeeping that could outlive the
            // group kill (as the vault side, gitlog.rs).
            "-c",
            "gc.auto=0",
            "-c",
            "maintenance.auto=false",
        ]);
    command
}

/// `git_command` for a step that must not use the network: everything but the
/// downloads, which are watched. After a download that left files out, Git
/// fetches a missing object by itself when a command needs it.
/// `GIT_NO_LAZY_FETCH` stops that, and a Git too old to know it (before 2.45)
/// finds no transport it may use: `protocol.allow` is `never` and this undoes
/// the exception for https. Unlike `GIT_ALLOW_PROTOCOL`, that leaves no
/// protocol name a remote could have. The repository's own configuration
/// could name one, but Git and Kinana alone write it here.
fn offline(executable: &Path, checkout: &Path) -> Command {
    let mut command = git_command(executable, checkout);
    command
        .env("GIT_NO_LAZY_FETCH", "1")
        .args(["-c", "protocol.https.allow=never"]);
    command
}

/// The room one entry of `git ls-tree -z -l` takes beside its path.
const LISTED_FIELDS: usize = 128;

/// An entry of `git ls-tree -z`, with `-l` or not. Its `--format` would quote
/// unusual names even with `-z`; this form gives the bytes of the path.
struct Listed<'a> {
    kind: &'a [u8],
    object: &'a [u8],
    /// `-` for all but files, and empty without `-l`.
    size: &'a [u8],
    path: &'a [u8],
}

fn listed(output: &[u8]) -> impl Iterator<Item = Result<Listed<'_>>> {
    output
        .split(|byte| *byte == 0)
        .filter(|entry| !entry.is_empty())
        .map(|entry| {
            let unreadable = || Error::new("SOURCE_GIT_ERROR", "Git listed an unreadable entry");
            let tab = entry.iter().position(|byte| *byte == b'\t');
            let (fields, path) = entry.split_at(tab.ok_or_else(unreadable)?);
            let mut fields = fields
                .split(|byte| *byte == b' ')
                .filter(|field| !field.is_empty())
                .skip(1);
            Ok(Listed {
                kind: fields.next().ok_or_else(unreadable)?,
                object: fields.next().ok_or_else(unreadable)?,
                size: fields.next().unwrap_or_default(),
                path: &path[1..],
            })
        })
}

fn successful(output: Output, operation: &str) -> Result<Output> {
    if output.status.success() {
        return Ok(output);
    }
    Err(Error::new(
        "SOURCE_GIT_ERROR",
        format!(
            "{operation}: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ),
    ))
}

fn github(
    source: GithubSource,
    state_dir: &Path,
    control: Option<&crate::import::ImportControl>,
    limits: FetchLimits,
) -> Result<PreparedSource> {
    let uncontrolled = crate::import::ImportControl::default();
    let needed = source
        .subpath
        .clone()
        .map_or(folders::Needed::Skills, folders::Needed::Folder);
    folders::download(
        control.unwrap_or(&uncontrolled),
        limits,
        &source.url,
        needed,
        &|fetch| download_github(source.clone(), state_dir, fetch),
    )
}

fn download_github(
    source: GithubSource,
    state_dir: &Path,
    fetch: Fetch<'_>,
) -> Result<PreparedSource> {
    if source.branch.as_deref().is_some_and(valid_commit) {
        let mut prepared = fetch_github_ref(
            &fetch,
            state_dir,
            &source.url,
            source.branch.as_deref().unwrap(),
            "commit",
            None,
        )?;
        if let Some(subpath) = &source.subpath {
            prepared.root = subpath_root(&prepared.root, Some(subpath))?;
        }
        prepared.provenance.subpath = source.subpath;
        return Ok(prepared);
    }
    let executable = git_executable(None)?;
    let mut scratch = Scratch::new(state_dir)?;
    fetch.attach(&mut scratch)?;
    let checkout = scratch.root.join("checkout");
    let mut clone = git_command(&executable, &scratch.root);
    clone.args([
        "clone",
        "--quiet",
        "--depth",
        "1",
        "--no-checkout",
        "--no-recurse-submodules",
        "--template=",
    ]);
    if let Some(branch) = &source.branch {
        clone.args(["--branch", branch]);
    }
    clone
        .args(fetch.filter())
        .arg("--")
        .arg(format!("{}.git", source.url))
        .arg(&checkout);
    let watch = fetch.download_watch(&mut clone, &scratch.root);
    let cloned = controlled_output(&mut clone, &fetch, watch)?;
    // «قراءة المنفّذ، تنتظر المالك» (0.11 item 3): the first segment after
    // tree/ or blob/ is the ref. A ref named `feature/x` reads as the ref
    // `feature`; when no such branch or tag exists, suggest the commit SHA.
    if let Some(branch) = &source.branch
        && !cloned.status.success()
        && String::from_utf8_lossy(&cloned.stderr).contains("not found in upstream")
    {
        return Err(Error::new(
            "SOURCE_REF_NOT_FOUND",
            format!(
                "'{branch}' is not a branch or tag of {url}. If the ref's name contains '/', use the full commit SHA instead: {url}/tree/<commit-sha>/<path>",
                url = source.url
            ),
        ));
    }
    successful(
        cloned,
        "Could not clone GitHub source (for a ref containing '/', use the commit SHA)",
    )?;
    crate::hash::checked_absolute_path(&checkout)?;
    let output = successful(
        controlled_output(
            offline(&executable, &checkout).args(["rev-parse", "--verify", "HEAD"]),
            &fetch,
            Watch::Nothing,
        )?,
        "Could not read source commit",
    )?;
    let commit = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if !valid_commit(&commit) {
        return Err(Error::new(
            "SOURCE_GIT_ERROR",
            "Git returned an invalid source commit",
        ));
    }
    let tracking_kind = if source.branch.is_none() {
        "default"
    } else if controlled_output(
        offline(&executable, &checkout).args(["symbolic-ref", "-q", "HEAD"]),
        &fetch,
        Watch::Nothing,
    )?
    .status
    .success()
    {
        "branch"
    } else {
        "tag"
    };
    // clone does not copy the source repository's config. With an empty template,
    // no system/global configuration and no injected GIT_* settings, source
    // attributes cannot name a configured executable filter. Hooks are disabled.
    checkout_commit(
        &executable,
        &checkout,
        &commit,
        &fetch,
        "Could not prepare source files",
    )?;
    let root = subpath_root(&checkout, source.subpath.as_deref())?;
    Ok(PreparedSource {
        root,
        provenance: SourceInfo {
            kind: "github".into(),
            tracking_ref: Some(source.branch.clone().unwrap_or_else(|| "HEAD".into())),
            tracking_kind: Some(tracking_kind.into()),
            url: Some(source.url),
            subpath: source.subpath,
            commit: Some(commit),
            found_in: vec![],
        },
        label: source.label,
        _scratch: Some(scratch),
    })
}

/// The folder a GitHub link names inside its checkout. A symbolic link
/// anywhere on the chosen path is refused with `SYMLINK_PATH`, the code a
/// local folder chosen through a link gets (X8, 0.11 review; it was
/// `SYMLINK_REJECTED`). Nothing is followed and no skill is read.
fn subpath_root(checkout: &Path, subpath: Option<&str>) -> Result<PathBuf> {
    let mut root = checkout.to_path_buf();
    let mut chosen = Vec::new();
    for part in subpath.into_iter().flat_map(|subpath| subpath.split('/')) {
        if part.is_empty() {
            continue;
        }
        root.push(part);
        chosen.push(part);
        if fs::symlink_metadata(&root).is_ok_and(|metadata| metadata.file_type().is_symlink()) {
            return Err(Error::new(
                "SYMLINK_PATH",
                format!(
                    "The chosen source path is a symbolic link in the repository and was not followed; choose the real source folder: {}",
                    crate::names::visible(&chosen.join("/"))
                ),
            ));
        }
    }
    let root = crate::hash::checked_absolute_path(&root)?;
    if !fs::symlink_metadata(&root)?.is_dir() {
        return Err(Error::new(
            "INVALID_SOURCE",
            "GitHub source subpath must be a directory",
        ));
    }
    Ok(root)
}

/// One network fetch for one repository/ref group. Fetch a pinned preview commit
/// on confirmation; never resolve a moving branch instead of the reviewed tree.
pub(crate) fn canonical_github_repository(url: &str) -> Result<String> {
    let source = GithubSource::parse(url)?;
    if source.branch.is_some() || source.subpath.is_some() {
        return Err(Error::new(
            "INVALID_SOURCE_URL",
            "Expected a canonical GitHub repository URL",
        ));
    }
    Ok(source.url.to_ascii_lowercase())
}

/// The scratch goes under `state_dir`, the caller's state folder, never the
/// system temporary folder (sec1-4 and X3, 0.11 reviews).
pub(crate) fn checkout_github_ref(
    url: &str,
    reference: &str,
    kind: &str,
    pinned: Option<&str>,
    control: Option<&crate::import::ImportControl>,
    state_dir: &Path,
) -> Result<PreparedSource> {
    let uncontrolled = crate::import::ImportControl::default();
    let fetch = Fetch::new(control.unwrap_or(&uncontrolled), FetchLimits::default());
    fetch_github_ref(&fetch, state_dir, url, reference, kind, pinned)
}

/// What `check_github_ref` found.
pub(crate) enum CheckedRef {
    /// The reference names this commit and the caller already holds it.
    Current(String),
    Fetched(Box<PreparedSource>),
    /// The deadline passed while data was still arriving. Alone on the link
    /// the same fetch may finish in time.
    Slow(Error),
}

/// `checkout_github_ref`, asking the remote first which commit the reference
/// names. Nothing is downloaded when `current`, given that commit and the
/// empty checkout, says the caller holds it. The question and the download
/// share one scratch, one watcher and the same limits; each has the whole
/// time, and the question also ends when the remote stays silent. A pinned
/// commit is always fetched: a remote lists references, not commits.
pub(crate) fn check_github_ref(
    url: &str,
    reference: &str,
    kind: &str,
    current: &dyn Fn(&str, &Path) -> bool,
    control: Option<&crate::import::ImportControl>,
    state_dir: &Path,
) -> Result<CheckedRef> {
    let uncontrolled = crate::import::ImportControl::default();
    let fetch = Fetch::new(control.unwrap_or(&uncontrolled), FetchLimits::default());
    let opened = open_github_ref(&fetch, state_dir, url, reference, kind, None)?;
    let checked = (|| {
        if kind != "commit" {
            if let Some(commit) = listed_commit(&fetch, &opened, kind, QUESTION_SILENCE)?
                && current(&commit, &opened.checkout)
            {
                return Ok(CheckedRef::Current(commit));
            }
            fetch.restart_clock();
        }
        download_github_ref(&fetch, opened, reference, kind, None)
            .map(|prepared| CheckedRef::Fetched(Box::new(prepared)))
    })();
    match checked {
        Err(error) if error.code == "SOURCE_FETCH_TIMEOUT" && fetch.receiving() => {
            Ok(CheckedRef::Slow(error))
        }
        checked => checked,
    }
}

/// `checkout_github_ref` for one skill, whose folder may be all that is
/// downloaded.
pub(crate) fn checkout_github_skill(
    url: &str,
    reference: &str,
    kind: &str,
    pinned: Option<&str>,
    folder: Option<&str>,
    control: Option<&crate::import::ImportControl>,
    state_dir: &Path,
) -> Result<PreparedSource> {
    let Some(folder) = folder else {
        return checkout_github_ref(url, reference, kind, pinned, control, state_dir);
    };
    let uncontrolled = crate::import::ImportControl::default();
    folders::download(
        control.unwrap_or(&uncontrolled),
        FetchLimits::default(),
        url,
        folders::Needed::Folder(folder.into()),
        &|fetch| fetch_github_ref(&fetch, state_dir, url, reference, kind, pinned),
    )
}

fn fetch_github_ref(
    fetch: &Fetch<'_>,
    state_dir: &Path,
    url: &str,
    reference: &str,
    kind: &str,
    pinned: Option<&str>,
) -> Result<PreparedSource> {
    let opened = open_github_ref(fetch, state_dir, url, reference, kind, pinned)?;
    download_github_ref(fetch, opened, reference, kind, pinned)
}

/// A checked repository and reference, with an empty Git repository to fetch
/// it into.
struct OpenedRef {
    source: GithubSource,
    executable: PathBuf,
    scratch: Scratch,
    checkout: PathBuf,
    requested: String,
}

fn open_github_ref(
    fetch: &Fetch<'_>,
    state_dir: &Path,
    url: &str,
    reference: &str,
    kind: &str,
    pinned: Option<&str>,
) -> Result<OpenedRef> {
    let source = GithubSource::parse(url)?;
    if source.branch.is_some() || source.subpath.is_some() {
        return Err(Error::new(
            "INVALID_SOURCE_URL",
            "Expected a canonical GitHub repository URL",
        ));
    }
    let valid = !reference.is_empty()
        && !reference.starts_with(['-', '/', '.'])
        && !reference.ends_with(['/', '.'])
        && !reference.contains("..")
        && !reference.ends_with(".lock")
        && !reference.contains("@{")
        && reference
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"-_./".contains(&c));
    if !valid
        || !matches!(kind, "default" | "branch" | "tag" | "commit")
        || (kind == "commit" && !valid_commit(reference))
        || pinned.is_some_and(|commit| !valid_commit(commit))
    {
        return Err(Error::new(
            "INVALID_SOURCE_REF",
            "Invalid source tracking reference or commit",
        ));
    }
    let executable = git_executable(None)?;
    let mut scratch = Scratch::new(state_dir)?;
    fetch.attach(&mut scratch)?;
    let checkout = scratch.root.join("checkout");
    successful(
        controlled_output(
            git_command(&executable, &scratch.root)
                .args(["init", "--quiet", "--template="])
                .arg(&checkout),
            fetch,
            Watch::Nothing,
        )?,
        "Could not initialize source scratch",
    )?;
    let requested = pinned.map(str::to_string).unwrap_or_else(|| match kind {
        "default" => "HEAD".into(),
        "branch" => format!("refs/heads/{reference}"),
        "tag" => format!("refs/tags/{reference}"),
        _ => reference.into(),
    });
    Ok(OpenedRef {
        source,
        executable,
        scratch,
        checkout,
        requested,
    })
}

/// The commit the remote lists for the reference (what an annotated tag
/// points at), or `None` when it lists none: the fetch then says why. It runs
/// in the empty repository as the fetch does, so Git never looks for one, and
/// its configuration, in the folders above.
///
/// Git filters by name only after the remote has listed everything. `--heads`
/// and `--tags` make the remote itself leave out the rest, such as one
/// reference or two for every pull request. Git has no such option for the
/// default branch.
fn listed_commit(
    fetch: &Fetch<'_>,
    opened: &OpenedRef,
    kind: &str,
    silence: std::time::Duration,
) -> Result<Option<String>> {
    let peeled = format!("{}^{{}}", opened.requested);
    // The connection's progress and each line of the listing.
    let heard = opened.scratch.root.join("question");
    let output = successful(
        controlled_output(
            git_command(&opened.executable, &opened.checkout)
                .env("GIT_TRACE_CURL", &heard)
                .env("GIT_TRACE_CURL_NO_DATA", "1")
                .env("GIT_TRACE_PACKET", &heard)
                .args(["ls-remote", "--quiet"])
                .args(match kind {
                    "branch" => Some("--heads"),
                    "tag" => Some("--tags"),
                    _ => None,
                })
                .arg("--")
                .arg(format!("{}.git", opened.source.url))
                .args([&opened.requested, &peeled]),
            fetch,
            Watch::Question(&opened.scratch.root, silence),
        )?,
        "Could not fetch source reference",
    )?;
    let listing = String::from_utf8_lossy(&output.stdout);
    // The patterns also match longer names that end the same way.
    let named = |name: &str| {
        listing
            .lines()
            .filter_map(|line| line.split_once('\t'))
            .find_map(|(commit, listed)| (listed == name).then_some(commit))
    };
    Ok(named(&peeled)
        .or_else(|| named(&opened.requested))
        .filter(|commit| valid_commit(commit))
        .map(str::to_string))
}

fn download_github_ref(
    fetch: &Fetch<'_>,
    opened: OpenedRef,
    reference: &str,
    kind: &str,
    pinned: Option<&str>,
) -> Result<PreparedSource> {
    let OpenedRef {
        source,
        executable,
        scratch,
        checkout,
        requested,
    } = opened;
    let mut download = git_command(&executable, &checkout);
    download
        .args([
            "fetch",
            "--quiet",
            "--depth=1",
            "--no-tags",
            "--no-recurse-submodules",
        ])
        .args(fetch.filter())
        .arg("--")
        .arg(format!("{}.git", source.url))
        .arg(&requested);
    let watch = fetch.download_watch(&mut download, &scratch.root);
    successful(
        controlled_output(&mut download, fetch, watch)?,
        "Could not fetch source reference",
    )?;
    let output = successful(
        controlled_output(
            offline(&executable, &checkout).args(["rev-parse", "--verify", "FETCH_HEAD^{commit}"]),
            fetch,
            Watch::Nothing,
        )?,
        "Could not resolve source commit",
    )?;
    let commit = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if !valid_commit(&commit) || pinned.is_some_and(|pinned| !pinned.eq_ignore_ascii_case(&commit))
    {
        return Err(Error::new(
            "SOURCE_COMMIT_MISMATCH",
            "Fetched commit differs from the pinned preview",
        ));
    }
    checkout_commit(
        &executable,
        &checkout,
        &commit,
        fetch,
        "Could not materialize source commit",
    )?;
    Ok(PreparedSource {
        root: checkout,
        label: source.label,
        provenance: SourceInfo {
            kind: "github".into(),
            url: Some(source.url),
            commit: Some(commit),
            tracking_ref: Some(reference.into()),
            tracking_kind: Some(kind.into()),
            ..Default::default()
        },
        _scratch: Some(scratch),
    })
}

fn valid_commit(commit: &str) -> bool {
    matches!(commit.len(), 40 | 64) && commit.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn local_git_hint(root: &Path) -> SourceInfo {
    let mut source = SourceInfo::default();
    for ancestor in root.ancestors() {
        let git = ancestor.join(".git");
        let Ok(metadata) = fs::symlink_metadata(&git) else {
            continue;
        };
        // Worktree indirections and links are not followed just for a hint.
        if !metadata.is_dir() || metadata.file_type().is_symlink() {
            return source;
        }
        // A commondir file redirects reference/config reads to another location.
        if fs::symlink_metadata(git.join("commondir")).is_ok() {
            return source;
        }
        let Ok(executable) = git_executable(Some(ancestor)) else {
            return source;
        };
        for name in ["config", "HEAD", "refs", "packed-refs"] {
            let path = git.join(name);
            if fs::symlink_metadata(&path).is_err() {
                continue;
            }
            for entry in walkdir::WalkDir::new(path).follow_links(false) {
                let Ok(entry) = entry else {
                    return source;
                };
                if entry.file_type().is_symlink()
                    || (!entry.file_type().is_file() && !entry.file_type().is_dir())
                {
                    return source;
                }
            }
        }
        let Some(trusted_directory) = executable.parent() else {
            return source;
        };
        // Treat the config as a data file, without activating the source repo.
        let mut command = git_command(&executable, trusted_directory);
        let Ok(output) = command
            .args(["config", "--file"])
            .arg(git.join("config"))
            .args([
                "--no-includes",
                "--null",
                "--get-regexp",
                r"^remote\..*\.url$",
            ])
            .output()
        else {
            return source;
        };
        if !output.status.success() {
            return source;
        }
        let text = String::from_utf8_lossy(&output.stdout);
        let mut remotes = text
            .split('\0')
            .filter_map(|entry| entry.split_once('\n'))
            .filter(|(_, url)| !url.trim().is_empty())
            .collect::<Vec<_>>();
        remotes.sort_by_key(|(name, _)| (*name != "remote.origin.url", *name));
        let Some((_, url)) = remotes.first() else {
            return source;
        };
        source.url = crate::gitlog::public_remote(url);
        source.commit = local_head(&git);
        if let Ok(subpath) = root.strip_prefix(ancestor)
            && !subpath.as_os_str().is_empty()
        {
            source.subpath = Some(subpath.to_string_lossy().replace('\\', "/"));
        }
        return source;
    }
    source
}

fn local_head(git: &Path) -> Option<String> {
    let mut path = git.join("HEAD");
    for _ in 0..8 {
        crate::hash::checked_absolute_path(&path).ok()?;
        if !crate::hash::checked_metadata(&path).ok()?.is_file() {
            return None;
        }
        let value = fs::read_to_string(&path).ok()?;
        let value = value.trim();
        if valid_commit(value) {
            return Some(value.to_string());
        }
        let reference = value.strip_prefix("ref: ")?;
        // Ref names must remain beneath the checked metadata directory on every
        // platform. Symbolic ref loops are bounded by the iteration limit.
        if !reference.starts_with("refs/")
            || reference.contains(['\\', ':'])
            || reference
                .split('/')
                .any(|part| part.is_empty() || part == "." || part == "..")
        {
            return None;
        }
        path = git.join(reference);
        match fs::symlink_metadata(&path) {
            Ok(_) => continue,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                let packed = git.join("packed-refs");
                crate::hash::checked_absolute_path(&packed).ok()?;
                if !crate::hash::checked_metadata(&packed).ok()?.is_file() {
                    return None;
                }
                for line in fs::read_to_string(packed).ok()?.lines() {
                    if let Some((commit, name)) = line.split_once(' ')
                        && name == reference
                        && valid_commit(commit)
                    {
                        return Some(commit.to_string());
                    }
                }
                return None;
            }
            Err(_) => return None,
        }
    }
    None
}
