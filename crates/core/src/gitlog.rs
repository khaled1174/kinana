use crate::git_process::{Running, Unanswered};
use crate::{Error, Result, SkillMetadata, SourceInfo, UndoReport};
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, OpenOptions};
use std::io::{BufRead, Read, Write};
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc;
use std::time::Duration;

// info/attributes has higher priority than imported .gitattributes. In
// particular, disabling a configured filter by name would miss new drivers
// introduced through a skill's own attribute rules.
const ATTRIBUTE_GUARD: &[u8] = b"# Managed by Skills Box: preserve imported files as exact bytes.\n* -text -filter -ident -working-tree-encoding -eol -merge -diff\n";
const MANAGED: [&str; 5] = ["box.toml", ".gitignore", "skills", "meta", "bundles"];
const INVENTORY: [&str; 4] = [
    ".DS_Store",
    "skills/.DS_Store",
    "meta/.DS_Store",
    "bundles/.DS_Store",
];

fn null_device() -> &'static str {
    if cfg!(windows) { "NUL" } else { "/dev/null" }
}

/// The Git for vault work, with its real error code (GIT_TOOLS_MISSING or
/// GIT_ERROR naming the searched locations) when there is none.
fn git_for(root: &Path) -> Result<PathBuf> {
    crate::executables::git(&[root.canonicalize()?])
}

/// Preflight a new file-backed operation against known original skill roots.
/// This checks the exact candidate used by vault Git operations, without
/// mutating PATH or invoking a process from an untrusted source.
pub(crate) fn reject_source_executable(root: &Path, source_roots: &[PathBuf]) -> Result<()> {
    let selected = git_for(root)?;
    for source in source_roots {
        if source
            .canonicalize()
            .is_ok_and(|path| selected.starts_with(path))
        {
            return Err(Error::new(
                "UNSAFE_GIT_EXECUTABLE",
                "Git on PATH belongs to an original skill source; choose Git outside skill sources",
            ));
        }
    }
    Ok(())
}

/// The one protocol Git may use, and none has this name. Git would start
/// `git remote-<name>` for it, so the name must fit no program: with its
/// prefix it is longer than a file name can be, and `_` cannot be in the name
/// of an alias (`help.autocorrect=0` keeps Git from taking a similar one).
/// An ordinary word or an empty list could be defined by the vault. Git 2.54
/// and later accept any alias name in a second form; there
/// `GIT_NO_LAZY_FETCH` is what stops the fetch.
fn no_protocol() -> String {
    "_".repeat(255)
}

fn command_with(git: &Path, root: &Path) -> Command {
    // A relative PATH entry such as '.' could otherwise execute an imported
    // file named git merely because the caller's cwd is inside a skill. An
    // absolute PATH entry (or symlink) into the vault is equally untrusted:
    // `git` was looked up with those roots excluded.
    let mut command = Command::new(git);
    // Git accepts configuration, alternate object stores, indexes and worktree
    // paths from many environment variables. None are inherited by vault work.
    for (key, _) in std::env::vars_os() {
        if key.to_string_lossy().starts_with("GIT_") {
            command.env_remove(key);
        }
    }
    command
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_SYSTEM", null_device())
        .env("GIT_CONFIG_GLOBAL", null_device())
        .env("GIT_ATTR_NOSYSTEM", "1")
        .env("GIT_OPTIONAL_LOCKS", "0")
        .env("GIT_NO_REPLACE_OBJECTS", "1")
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_PAGER", "cat")
        .env("GIT_EDITOR", "true")
        // A partial clone would ask its own remote for what it lacks, through
        // the programs its configuration names, and write it into the vault.
        // Git before 2.45 knows only the second one.
        .env("GIT_NO_LAZY_FETCH", "1")
        .env("GIT_ALLOW_PROTOCOL", no_protocol())
        .stdin(Stdio::null());
    crate::executables::set_child_locale(&mut command);
    for setting in [
        format!("core.hooksPath={}", null_device()),
        format!("core.attributesFile={}", null_device()),
        format!("core.excludesFile={}", null_device()),
        "core.fsmonitor=false".into(),
        "core.autocrlf=false".into(),
        "core.safecrlf=false".into(),
        "core.ignoreStat=false".into(),
        "core.sparseCheckout=false".into(),
        "core.splitIndex=false".into(),
        "core.pager=cat".into(),
        "commit.gpgSign=false".into(),
        "tag.gpgSign=false".into(),
        // `git log` would start the configured signature program.
        "log.showSignature=false".into(),
        "help.autocorrect=0".into(),
        "gc.auto=0".into(),
        "maintenance.auto=false".into(),
        "submodule.recurse=false".into(),
        "rerere.enabled=false".into(),
        "rerere.autoupdate=false".into(),
    ] {
        command.args(["-c", &setting]);
    }
    command.arg("-C").arg(root);
    command
}

fn checked(output: Output) -> Result<Output> {
    if output.status.success() {
        return Ok(output);
    }
    Err(Error::new(
        "GIT_ERROR",
        String::from_utf8_lossy(&output.stderr).trim().to_string(),
    ))
}

fn unsafe_repository(message: impl Into<String>) -> Error {
    Error::decision("GIT_UNSAFE_REPOSITORY", message)
}

fn dirty() -> Error {
    Error::decision(
        "GIT_DIRTY_VAULT",
        "Vault has staged, modified, or untracked files; commit or move them before continuing",
    )
}

fn is_inventory(path: &str) -> bool {
    INVENTORY.contains(&path)
}

fn is_managed(path: &str) -> bool {
    !is_inventory(path)
        && (matches!(path, "box.toml" | ".gitignore")
            || ["skills/", "meta/", "bundles/"]
                .iter()
                .any(|prefix| path.starts_with(prefix)))
}

/// Untracked files that leave the vault clean: generated `dist/`, and
/// Finder's `.DS_Store` by name at any depth (owner decision 2026-11-17).
/// Only the name counts; no other hidden file is treated this way. Every
/// operation commits exact paths, so such a file is never staged; a
/// `.DS_Store` that arrived with an imported skill is tracked payload and
/// stays under the usual rules.
fn untracked_allowed(path: &str) -> bool {
    path.starts_with("dist/") || is_inventory(path) || path.rsplit('/').next() == Some(".DS_Store")
}

fn nul_paths(bytes: &[u8]) -> Result<Vec<&str>> {
    bytes
        .split(|byte| *byte == 0)
        .filter(|path| !path.is_empty())
        .map(|path| {
            std::str::from_utf8(path)
                .map_err(|_| unsafe_repository("Vault Git paths must be valid Unicode"))
        })
        .collect()
}

fn check_git_metadata(git: &Path) -> Result<()> {
    let metadata = fs::symlink_metadata(git)?;
    if !metadata.is_dir() || metadata.file_type().is_symlink() {
        return Err(unsafe_repository(
            "Vault .git must be a local directory, not a symlink or worktree indirection",
        ));
    }
    for entry in walkdir::WalkDir::new(git).follow_links(false) {
        let entry = entry.map_err(|error| unsafe_repository(error.to_string()))?;
        if !entry.file_type().is_dir() && !entry.file_type().is_file() {
            return Err(unsafe_repository(format!(
                "Refusing non-regular Git metadata: {}",
                entry.path().display()
            )));
        }
    }
    Ok(())
}

struct TrackedFile {
    path: String,
    oid: String,
    executable: bool,
}

struct Repository {
    root: PathBuf,
    /// Looked up once per operation (owner decision, 2026-11-18).
    git: PathBuf,
    name: String,
    email: String,
    /// Hooks the vault's own configuration defines; Git runs these even with
    /// `core.hooksPath` turned off.
    hooks: BTreeSet<String>,
}

impl Repository {
    fn open(root: &Path) -> Result<Self> {
        Self::open_checked(root, false, None)
    }

    /// [`Self::open`]; `walked` when the caller has just walked all of `.git`
    /// and found only files and directories. With `silence`, a Git that says
    /// nothing for that long is ended ([`answered`]).
    fn open_checked(root: &Path, walked: bool, silence: Option<Duration>) -> Result<Self> {
        let started = |command: &mut Command| match silence {
            Some(silence) => answered(command, None, silence),
            None => started(command),
        };
        let git_executable = git_for(root)?;
        let root = crate::index::validate_path(root)?;
        if !fs::symlink_metadata(&root)?.is_dir() {
            return Err(unsafe_repository("Vault must be a directory"));
        }
        let git = root.join(".git");
        if !walked {
            check_git_metadata(&git)?;
        }
        for name in [
            "commondir",
            "config.worktree",
            "objects/info/alternates",
            "objects/info/http-alternates",
        ] {
            if git.join(name).exists() {
                return Err(unsafe_repository(format!(
                    "Vault Git metadata cannot redirect to external configuration or objects: {name}"
                )));
            }
        }
        let attributes = git.join("info/attributes");
        if attributes.exists() && fs::read(&attributes)? != ATTRIBUTE_GUARD {
            return Err(unsafe_repository(
                "Vault .git/info/attributes contains rules not owned by Kinana",
            ));
        }
        let config = checked(started(
            command_with(&git_executable, &root)
                .arg("config")
                .arg("--file")
                .arg(git.join("config"))
                .args(["--no-includes", "--null", "--list"]),
        )?)?;
        let mut name = "Kinana".to_string();
        let mut email = "kinana@localhost".to_string();
        let mut hooks = BTreeSet::new();
        for entry in config.stdout.split(|byte| *byte == 0) {
            let entry = std::str::from_utf8(entry)
                .map_err(|_| unsafe_repository("Vault Git configuration must be valid Unicode"))?;
            let (key, value) = entry.split_once('\n').unwrap_or((entry, ""));
            // `hook.<name>.<setting>`: the name keeps its case and may have dots.
            if let Some((hook, _)) = key
                .strip_prefix("hook.")
                .and_then(|rest| rest.rsplit_once('.'))
            {
                hooks.insert(hook.to_string());
            }
            let key = key.to_ascii_lowercase();
            if key == "include.path"
                || key.starts_with("includeif.")
                || key == "core.worktree"
                || key == "extensions.worktreeconfig"
                || (key == "core.bare" && !matches!(value, "false" | "no" | "off" | "0"))
            {
                return Err(unsafe_repository(format!(
                    "Unsupported vault Git configuration: {key}"
                )));
            }
            if key == "user.name" && !value.trim().is_empty() {
                name = value.to_string();
            }
            if key == "user.email" && !value.trim().is_empty() {
                email = value.to_string();
            }
        }
        for name in [
            "MERGE_HEAD",
            "CHERRY_PICK_HEAD",
            "REVERT_HEAD",
            "rebase-apply",
            "rebase-merge",
            "sequencer",
            "index.lock",
            "HEAD.lock",
        ] {
            if git.join(name).exists() {
                return Err(Error::decision(
                    "GIT_BUSY",
                    format!("Finish the existing Git operation before continuing: {name}"),
                ));
            }
        }
        let repository = Self {
            root,
            git: git_executable,
            name,
            email,
            hooks,
        };
        checked(started(
            repository
                .command()
                .args(["rev-parse", "--is-inside-work-tree"]),
        )?)?;
        Ok(repository)
    }

    fn command(&self) -> Command {
        self.command_in(&self.root)
    }

    /// Git on the vault's repository with `worktree` as its files.
    fn command_in(&self, worktree: &Path) -> Command {
        let mut command = command_with(&self.git, worktree);
        // Each configured hook is turned off by its name: Git before 2.55 has
        // no wider switch. Not with `-c`, which ends the key at the first `=`.
        command.env("GIT_CONFIG_COUNT", self.hooks.len().to_string());
        for (index, hook) in self.hooks.iter().enumerate() {
            command
                .env(
                    format!("GIT_CONFIG_KEY_{index}"),
                    format!("hook.{hook}.enabled"),
                )
                .env(format!("GIT_CONFIG_VALUE_{index}"), "false");
        }
        // Pin both paths; a vault operation must not discover an enclosing repo.
        command
            .arg("--git-dir")
            .arg(self.root.join(".git"))
            .arg("--work-tree")
            .arg(worktree);
        command
    }

    fn identity_command(&self) -> Command {
        let mut command = self.command();
        command
            .arg("-c")
            .arg(format!("user.name={}", self.name))
            .arg("-c")
            .arg(format!("user.email={}", self.email));
        command
    }

    fn head(&self) -> Result<String> {
        let output = checked(
            self.command()
                .args(["rev-parse", "--verify", "HEAD^{commit}"])
                .output()?,
        )?;
        let head = String::from_utf8_lossy(&output.stdout).trim().to_string();
        if !matches!(head.len(), 40 | 64) || !head.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return Err(unsafe_repository("Vault HEAD is not a commit object"));
        }
        Ok(head)
    }

    fn install_attribute_guard(&self) -> Result<()> {
        let info = self.root.join(".git/info");
        crate::index::validate_path(&info)?;
        if !info.exists() {
            fs::create_dir(&info)?;
        }
        let path = info.join("attributes");
        crate::index::validate_path(&path)?;
        match fs::symlink_metadata(&path) {
            Ok(metadata) if metadata.is_file() && fs::read(&path)? == ATTRIBUTE_GUARD => Ok(()),
            Ok(_) => Err(unsafe_repository(
                "Vault .git/info/attributes contains rules not owned by Kinana",
            )),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                let mut file = OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .open(&path)?;
                if let Err(error) = file.write_all(ATTRIBUTE_GUARD) {
                    let _ = fs::remove_file(&path);
                    return Err(error.into());
                }
                Ok(())
            }
            Err(error) => Err(error.into()),
        }
    }

    fn staged_paths(&self) -> Result<Vec<String>> {
        let output = checked(
            self.command()
                .args([
                    "diff",
                    "--cached",
                    "--name-only",
                    "--no-renames",
                    "--no-ext-diff",
                    "--no-textconv",
                    "-z",
                    "--",
                ])
                .output()?,
        )?;
        Ok(nul_paths(&output.stdout)?
            .into_iter()
            .map(str::to_string)
            .collect())
    }

    fn tracked(&self) -> Result<Vec<TrackedFile>> {
        let flags = checked(self.command().args(["ls-files", "-v", "-z"]).output()?)?;
        for entry in flags.stdout.split(|byte| *byte == 0) {
            if entry
                .first()
                .is_some_and(|flag| flag.is_ascii_lowercase() || *flag == b'S')
            {
                return Err(unsafe_repository(
                    "Vault index cannot contain assume-unchanged or skip-worktree entries",
                ));
            }
        }
        let output = checked(
            self.command()
                .args(["ls-files", "--stage", "-z"])
                .output()?,
        )?;
        let mut files = Vec::new();
        for entry in nul_paths(&output.stdout)? {
            let (fields, path) = entry
                .split_once('\t')
                .ok_or_else(|| unsafe_repository("Invalid vault index entry"))?;
            let fields: Vec<_> = fields.split(' ').collect();
            if fields.len() != 3 || fields[2] != "0" {
                return Err(dirty());
            }
            if !matches!(fields[0], "100644" | "100755") {
                return Err(unsafe_repository(
                    "Vault index cannot contain symlinks or submodules",
                ));
            }
            files.push(TrackedFile {
                path: path.to_string(),
                oid: fields[1].to_string(),
                executable: fields[0] == "100755",
            });
        }
        Ok(files)
    }

    fn files_unchanged(&self, files: &[&TrackedFile]) -> Result<()> {
        for files in files.chunks(64) {
            for file in files {
                let path = crate::index::validate_path(&self.root.join(&file.path))?;
                let metadata = match fs::symlink_metadata(path) {
                    Ok(metadata) => metadata,
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                        return Err(dirty());
                    }
                    Err(error) => return Err(error.into()),
                };
                if !metadata.is_file() {
                    return Err(dirty());
                }
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    if (metadata.permissions().mode() & 0o111 != 0) != file.executable {
                        return Err(dirty());
                    }
                }
            }
            // --no-filters is essential here: even dry-run must never execute
            // a clean filter, and cleanliness means actual bytes, not transformed data.
            let output = checked(
                self.command()
                    .args(["hash-object", "--no-filters", "--"])
                    .args(files.iter().map(|file| &file.path))
                    .output()?,
            )?;
            let hashes: Vec<_> = std::str::from_utf8(&output.stdout)
                .map_err(|_| unsafe_repository("Git returned invalid object hashes"))?
                .lines()
                .collect();
            if hashes.len() != files.len()
                || hashes
                    .iter()
                    .zip(files.iter())
                    .any(|(hash, file)| *hash != file.oid)
            {
                return Err(dirty());
            }
        }
        Ok(())
    }

    fn untracked(&self) -> Result<Vec<String>> {
        // Inspect ignored files too. Only dist and the documented Finder
        // inventory files may be untracked in a clean vault.
        let output = checked(
            self.command()
                .args(["ls-files", "--others", "-z"])
                .output()?,
        )?;
        Ok(nul_paths(&output.stdout)?
            .into_iter()
            .map(str::to_string)
            .collect())
    }

    fn ensure_clean(&self) -> Result<()> {
        self.head()?;
        if !self.staged_paths()?.is_empty() {
            return Err(dirty());
        }
        let files = self.tracked()?;
        self.files_unchanged(&files.iter().collect::<Vec<_>>())?;
        if self
            .untracked()?
            .iter()
            .any(|path| !untracked_allowed(path))
        {
            return Err(dirty());
        }
        Ok(())
    }

    fn ensure_no_foreign_changes(&self) -> Result<Vec<TrackedFile>> {
        if self.staged_paths()?.iter().any(|path| !is_managed(path)) {
            return Err(dirty());
        }
        let files = self.tracked()?;
        self.files_unchanged(
            &files
                .iter()
                .filter(|file| !is_managed(&file.path))
                .collect::<Vec<_>>(),
        )?;
        if self
            .untracked()?
            .iter()
            .any(|path| !is_managed(path) && !untracked_allowed(path))
        {
            return Err(dirty());
        }
        Ok(files)
    }

    fn managed_pathspecs(&self, files: &[TrackedFile]) -> Vec<String> {
        let mut paths: Vec<_> = MANAGED
            .iter()
            .filter(|path| {
                self.root.join(path).exists()
                    || files.iter().any(|file| {
                        file.path == **path || file.path.starts_with(&format!("{path}/"))
                    })
            })
            .map(|path| (*path).to_string())
            .collect();
        for path in &INVENTORY[1..] {
            paths.push(format!(":(top,exclude,literal){path}"));
        }
        paths
    }

    fn exact_file_paths(&self, paths: &[PathBuf]) -> Result<std::collections::BTreeSet<String>> {
        let invalid = || {
            Error::new(
                "INVALID_GIT_PATH",
                "Expected an exact normalized managed relative file path",
            )
        };
        let mut normalized = std::collections::BTreeSet::new();
        for path in paths {
            let text = path.to_str().ok_or_else(invalid)?;
            if text.is_empty()
                || text.contains('\0')
                || path
                    .components()
                    .any(|part| !matches!(part, Component::Normal(_)))
                || text
                    .split(|ch| ch == '/' || (cfg!(windows) && ch == '\\'))
                    .any(|part| matches!(part, "" | "." | ".."))
            {
                return Err(invalid());
            }
            let relative = path
                .components()
                .map(|part| part.as_os_str().to_str().ok_or_else(invalid))
                .collect::<Result<Vec<_>>>()?
                .join("/");
            if !is_managed(&relative) {
                return Err(invalid());
            }
            let absolute = match crate::index::validate_path(&self.root.join(path)) {
                Ok(absolute) => absolute,
                // A source update may turn a directory holding tracked files
                // into a file. Keep those old exact paths in the allowlist so
                // Git may remove their index entries.
                Err(error)
                    if error.code == "INVALID_PATH"
                        && self.under_regular_file(path)
                        && self.tracked()?.iter().any(|file| file.path == relative) =>
                {
                    normalized.insert(relative);
                    continue;
                }
                Err(error) => return Err(error),
            };
            match fs::symlink_metadata(&absolute) {
                Ok(metadata) if metadata.is_file() => {}
                // A source update may turn a tracked file into a directory.
                // Keep its old exact path in the staging allowlist so Git may
                // remove that index entry while adding the listed new files.
                Ok(metadata)
                    if metadata.is_dir()
                        && self.tracked()?.iter().any(|file| file.path == relative) => {}
                Ok(_) => return Err(invalid()),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => return Err(error.into()),
            }
            normalized.insert(relative);
        }
        // A missing directory could still expand to every tracked descendant.
        // Check both index and HEAD because a rollback may have removed files
        // from either the worktree or the index already.
        for args in [
            vec!["ls-files", "-z"],
            vec!["ls-tree", "-r", "--name-only", "--full-tree", "-z", "HEAD"],
        ] {
            let output = checked(self.command().args(args).output()?)?;
            for known in nul_paths(&output.stdout)? {
                // A listed descendant is the one expansion that adds nothing.
                if !normalized.contains(known)
                    && known
                        .match_indices('/')
                        .any(|(index, _)| normalized.contains(&known[..index]))
                {
                    return Err(invalid());
                }
            }
        }
        Ok(normalized)
    }

    /// Whether an ancestor of the relative `path`, below the vault root, is a
    /// regular file (not a link), so `path` itself cannot exist.
    fn under_regular_file(&self, path: &Path) -> bool {
        path.ancestors()
            .skip(1)
            .take_while(|ancestor| !ancestor.as_os_str().is_empty())
            .any(|ancestor| {
                fs::symlink_metadata(self.root.join(ancestor)).is_ok_and(|meta| meta.is_file())
            })
    }

    fn prune_removed_skills(&self, changed: &[&str]) -> Result<()> {
        let remaining = self.tracked()?;
        let ids: std::collections::BTreeSet<_> = changed
            .iter()
            .filter_map(|path| path.strip_prefix("skills/"))
            .filter_map(|path| path.split_once('/').map(|(id, _)| id))
            .collect();
        for id in ids {
            let prefix = format!("skills/{id}/");
            if remaining.iter().any(|file| file.path.starts_with(&prefix)) {
                continue;
            }
            let root = crate::index::validate_path(&self.root.join("skills").join(id))?;
            if !root.exists() {
                continue;
            }
            // Imported empty directories are part of the source hash but not
            // Git's tree. Remove only empty directories in a skill whose last
            // tracked file was removed by this revert. Never remove a file,
            // follow a symlink, or prune an unrelated skill directory.
            for entry in walkdir::WalkDir::new(&root)
                .follow_links(false)
                .contents_first(true)
            {
                let entry = entry.map_err(|error| Error::new("IO_ERROR", error.to_string()))?;
                if !entry.file_type().is_dir() {
                    continue;
                }
                match fs::remove_dir(entry.path()) {
                    Ok(()) => {}
                    Err(error)
                        if matches!(
                            error.kind(),
                            std::io::ErrorKind::DirectoryNotEmpty | std::io::ErrorKind::NotFound
                        ) => {}
                    Err(error) => return Err(error.into()),
                }
            }
        }
        Ok(())
    }
}

/// Validate the local repository without running hooks, filters, or changing files.
pub fn verify_repository(root: &Path) -> Result<()> {
    Repository::open(root).map(|_| ())
}

pub fn head(root: &Path) -> Result<String> {
    Repository::open(root)?.head()
}

/// Check that a vault can start a write, including previews of that write.
pub fn ensure_clean(root: &Path) -> Result<()> {
    let root = crate::index::validate_path(root)?;
    // SMB can present ordinary files as executable even when their bytes
    // match Git. Reject an unsupported vault volume before comparing modes.
    crate::volumes::refuse_network(&root)?;
    Repository::open(&root)?.ensure_clean()
}

pub fn init(root: &Path) -> Result<()> {
    let git = git_for(root)?;
    let root = crate::index::validate_path(root)?;
    match fs::symlink_metadata(root.join(".git")) {
        Ok(_) => check_git_metadata(&root.join(".git"))?,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(error.into()),
    }
    checked(
        command_with(&git, &root)
            .args(["init", "--quiet", "--template="])
            .output()?,
    )?;
    Ok(())
}

pub fn commit(root: &Path, message: &str) -> Result<()> {
    let repository = Repository::open(root)?;
    let files = repository.ensure_no_foreign_changes()?;
    repository.install_attribute_guard()?;
    checked(
        repository
            .command()
            .args(["add", "--all", "--force", "--"])
            .args(repository.managed_pathspecs(&files))
            .output()?,
    )?;
    let paths = repository.staged_paths()?;
    if paths.iter().any(|path| !is_managed(path)) {
        return Err(dirty());
    }
    if paths.is_empty() {
        return Ok(());
    }
    checked(
        repository
            .identity_command()
            .args(["commit", "--quiet", "--no-verify", "-m", message])
            .output()?,
    )?;
    Ok(())
}

/// Commit only the listed managed files; unrelated changes are never staged.
pub fn commit_paths(root: &Path, message: &str, paths: &[PathBuf]) -> Result<()> {
    if paths.is_empty() {
        return Ok(());
    }
    let repository = Repository::open(root)?;
    let paths = repository.exact_file_paths(paths)?;
    if repository
        .staged_paths()?
        .iter()
        .any(|path| !paths.contains(path))
    {
        return Err(dirty());
    }
    let tracked = repository.tracked()?;
    repository.files_unchanged(
        &tracked
            .iter()
            .filter(|file| !paths.contains(&file.path))
            .collect::<Vec<_>>(),
    )?;
    if repository
        .untracked()?
        .iter()
        .any(|path| !paths.contains(path) && !untracked_allowed(path))
    {
        return Err(dirty());
    }
    repository.install_attribute_guard()?;
    let pathspecs: Vec<_> = paths
        .iter()
        .filter(|path| {
            repository.root.join(path).exists() || tracked.iter().any(|file| &file.path == *path)
        })
        .map(|path| format!(":(top,literal){path}"))
        .collect();
    for paths in pathspecs.chunks(64) {
        checked(
            repository
                .command()
                .args(["add", "--all", "--force", "--"])
                .args(paths)
                .output()?,
        )?;
    }
    let staged = repository.staged_paths()?;
    if staged.iter().any(|path| !paths.contains(path)) {
        return Err(dirty());
    }
    if !staged.is_empty() {
        checked(
            repository
                .identity_command()
                .args(["commit", "--quiet", "--no-verify", "-m", message])
                .output()?,
        )?;
    }
    Ok(())
}

/// Restore only the listed managed index files, preserving every other entry.
pub fn unstage_paths(root: &Path, paths: &[PathBuf]) -> Result<()> {
    if paths.is_empty() {
        return Ok(());
    }
    let repository = Repository::open(root)?;
    let paths = repository.exact_file_paths(paths)?;
    repository.install_attribute_guard()?;
    for paths in paths.into_iter().collect::<Vec<_>>().chunks(64) {
        checked(
            repository
                .command()
                .args(["reset", "--no-refresh", "--quiet", "HEAD", "--"])
                .args(paths.iter().map(|path| format!(":(top,literal){path}")))
                .output()?,
        )?;
    }
    Ok(())
}

/// Restore only managed index entries after a failed import. Never changes files.
pub fn unstage_managed(root: &Path) -> Result<()> {
    let repository = Repository::open(root)?;
    repository.head()?;
    // Even a path-scoped index reset can consult conversion filters. This is a
    // real mutation, so install the same owned guard used by commit and revert.
    repository.install_attribute_guard()?;
    checked(
        repository
            .command()
            .args(["reset", "--no-refresh", "--quiet", "HEAD", "--"])
            .args(MANAGED)
            .args(
                INVENTORY[1..]
                    .iter()
                    .map(|path| format!(":(top,exclude,literal){path}")),
            )
            .output()?,
    )?;
    Ok(())
}

/// Revert the latest vault commit, retaining the complete Git history.
pub fn undo(root: &Path, dry_run: bool) -> Result<UndoReport> {
    undo_expecting(root, dry_run, None)
}

/// The refusal of an undo bound to a commit that is no longer the latest.
pub(crate) fn not_latest() -> Error {
    Error::decision(
        "AUTO_APPROVAL_NOT_LATEST",
        "The vault changed after the automatic approval; undo it from the vault history instead",
    )
}

/// Like [`undo`]; with `expected`, the commit reverted must be that one: a
/// newer commit at HEAD is refused, never reverted in its place.
pub fn undo_expecting(root: &Path, dry_run: bool, expected: Option<&str>) -> Result<UndoReport> {
    let repository = Repository::open(root)?;
    repository.ensure_clean()?;
    let reverted_commit = repository.head()?;
    if expected.is_some_and(|commit| commit != reverted_commit) {
        return Err(not_latest());
    }
    let parents = checked(
        repository
            .command()
            .args(["rev-list", "--parents", "-n", "1", &reverted_commit])
            .output()?,
    )?;
    let parent_count = String::from_utf8_lossy(&parents.stdout)
        .split_whitespace()
        .count()
        .saturating_sub(1);
    if parent_count == 0 {
        return Err(Error::decision(
            "UNDO_INITIAL_COMMIT",
            "The initial vault commit cannot be undone; choose a later vault change",
        ));
    }
    if parent_count != 1 {
        return Err(Error::decision(
            "UNDO_MERGE_COMMIT",
            "Undoing a merge requires choosing a parent; resolve it with Git before continuing",
        ));
    }
    let changed = checked(
        repository
            .command()
            .args([
                "diff-tree",
                "--no-commit-id",
                "--raw",
                "--no-abbrev",
                "--no-renames",
                "-r",
                "-z",
                &reverted_commit,
                "--",
            ])
            .output()?,
    )?;
    let changes = raw_changes(&changed.stdout)?;
    let changed_paths: Vec<_> = changes.iter().map(|(_, path)| *path).collect();
    if changed_paths.iter().any(|path| !is_managed(path)) {
        return Err(Error::decision(
            "UNDO_UNMANAGED_COMMIT",
            "The latest commit changes files outside Kinana's managed paths",
        ));
    }
    // Git changes files, or even commits the revert, before it finds that a
    // version is not in the vault, as in a partial clone.
    let versions = changes
        .iter()
        .flat_map(|(change, _)| {
            // The old and the new mode, then the old and the new blob.
            let fields: Vec<_> = change.split(' ').collect();
            [(0, 2), (1, 3)].map(|(mode, blob)| Some((*fields.get(mode)?, *fields.get(blob)?)))
        })
        .flatten()
        .filter(|(mode, _)| !matches!(*mode, "000000" | "160000"))
        .map(|(_, blob)| format!("{blob}\n"))
        .collect::<String>();
    let present = checked(output_unless(
        repository.command().args(["cat-file", "--batch-check"]),
        versions,
        &|| Ok(()),
    )?)?;
    if String::from_utf8_lossy(&present.stdout)
        .lines()
        .any(|line| line.ends_with(" missing"))
    {
        return Err(unsafe_repository("The vault's Git history is incomplete"));
    }
    let resulting_commit = if dry_run {
        None
    } else {
        repository.install_attribute_guard()?;
        checked(
            repository
                .identity_command()
                .args(["revert", "--no-edit", &reverted_commit])
                .output()?,
        )?;
        repository.prune_removed_skills(&changed_paths)?;
        // Git does not track empty directories and removes these when the last
        // imported source/metadata file is reverted. They remain part of the
        // initialized vault structure.
        for name in ["skills", "meta", "bundles"] {
            let path = crate::index::validate_path(&repository.root.join(name))?;
            if !path.exists() {
                fs::create_dir(path)?;
            }
        }
        Some(repository.head()?)
    };
    Ok(UndoReport {
        vault: root.to_path_buf(),
        reverted_commit,
        resulting_commit,
        dry_run,
        finder_files_removed: Vec::new(),
    })
}

/// Read provenance hints without executing skill content or making a network call.
/// IDs of the skills the latest commit introduced: reverting it deletes them.
/// A skill exists through its `SKILL.md` and its metadata file.
/// What differs from the last commit, for diagnosis only. `None` when the
/// vault is clean.
pub(crate) struct Uncommitted {
    /// Paths the last commit has whose index entry or file differs from it
    /// (staged, missing, replaced, or changed in place): restoring each from
    /// the last commit puts it back.
    pub restore: Vec<String>,
    /// Staged paths the last commit does not have: unstaging leaves the file.
    pub unstage: Vec<String>,
    /// Untracked files other than `dist/` and Finder's `.DS_Store`.
    pub untracked: Vec<String>,
    /// Paths the last commit has that cannot be restored without deleting
    /// something on disk: the path is now a directory, a link or another
    /// kind of node, or one of its parents is no longer a real directory.
    /// They are named, never restored by a printed command.
    pub blocked: Vec<String>,
}

/// Whether restoring `relative` as a file would remove what is on disk now:
/// the path is something other than a regular file, or a parent of it exists
/// and is not a real directory (a file, or a link that must not be followed).
pub(crate) fn blocked_on_disk(root: &Path, relative: &str) -> bool {
    let mut path = root.to_path_buf();
    let parts = relative.split('/').collect::<Vec<_>>();
    for (n, part) in parts.iter().enumerate() {
        path.push(part);
        match fs::symlink_metadata(&path) {
            Ok(metadata) if n + 1 == parts.len() => return !metadata.is_file(),
            Ok(metadata) if !metadata.is_dir() => return true,
            Ok(_) => {}
            Err(_) => return false,
        }
    }
    false
}

impl Uncommitted {
    pub fn all(&self) -> Vec<String> {
        let mut all = self
            .restore
            .iter()
            .chain(&self.unstage)
            .chain(&self.untracked)
            .chain(&self.blocked)
            .cloned()
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect::<Vec<_>>();
        all.sort();
        all
    }
}

pub(crate) fn uncommitted(root: &Path) -> Result<Option<Uncommitted>> {
    let repository = Repository::open(root)?;
    if repository.ensure_clean().is_ok() {
        return Ok(None);
    }
    let committed = checked(
        repository
            .command()
            .args(["ls-tree", "-r", "-z", "--name-only", "HEAD"])
            .output()?,
    )?;
    let committed = nul_paths(&committed.stdout)?
        .into_iter()
        .map(str::to_string)
        .collect::<BTreeSet<_>>();
    let mut differing = repository
        .staged_paths()?
        .into_iter()
        .collect::<BTreeSet<_>>();
    let tracked = repository.tracked()?;
    for files in tracked.chunks(64) {
        let mut present = Vec::new();
        for file in files {
            // A link, or a file where a directory was, anywhere on the way:
            // named, never followed.
            if blocked_on_disk(&repository.root, &file.path) {
                differing.insert(file.path.clone());
                continue;
            }
            let path = crate::index::validate_path(&repository.root.join(&file.path))?;
            match fs::symlink_metadata(path) {
                Ok(metadata) if metadata.is_file() => {
                    #[cfg(unix)]
                    {
                        use std::os::unix::fs::PermissionsExt;
                        if (metadata.permissions().mode() & 0o111 != 0) != file.executable {
                            differing.insert(file.path.clone());
                            continue;
                        }
                    }
                    present.push(file);
                }
                Ok(_) => {
                    differing.insert(file.path.clone());
                }
                Err(error)
                    if matches!(
                        error.kind(),
                        std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory
                    ) =>
                {
                    differing.insert(file.path.clone());
                }
                Err(error) => return Err(error.into()),
            }
        }
        if present.is_empty() {
            continue;
        }
        // --no-filters: actual bytes, and no clean filter ever runs.
        let output = checked(
            repository
                .command()
                .args(["hash-object", "--no-filters", "--"])
                .args(present.iter().map(|file| &file.path))
                .output()?,
        )?;
        let hashes = std::str::from_utf8(&output.stdout)
            .map_err(|_| unsafe_repository("Git returned invalid object hashes"))?
            .lines()
            .collect::<Vec<_>>();
        if hashes.len() != present.len() {
            return Err(unsafe_repository("Git returned invalid object hashes"));
        }
        for (hash, file) in hashes.into_iter().zip(present) {
            if hash != file.oid {
                differing.insert(file.path.clone());
            }
        }
    }
    let (in_head, unstage) = differing
        .into_iter()
        .partition::<Vec<_>, _>(|path| committed.contains(path));
    let (blocked, restore) = in_head
        .into_iter()
        .partition::<Vec<_>, _>(|path| blocked_on_disk(&repository.root, path));
    let untracked = repository
        .untracked()?
        .into_iter()
        .filter(|path| !untracked_allowed(path))
        .collect();
    Ok(Some(Uncommitted {
        restore,
        unstage,
        untracked,
        blocked,
    }))
}

/// The commit `HEAD` names, for `doctor --repair`'s preview token.
pub(crate) fn head_commit(root: &Path) -> Result<String> {
    Repository::open(root)?.head()
}

/// Materialize literal, NUL-delimited paths into a private worktree and index.
pub(crate) fn prepare_repair(
    root: &Path,
    worktree: &Path,
    index: &Path,
    commit: &str,
    paths: &[String],
    restore_files: bool,
) -> Result<()> {
    if paths.is_empty() {
        return Ok(());
    }
    let repository = Repository::open(root)?;
    repository.install_attribute_guard()?;
    let mut command = repository.command_in(worktree);
    command
        .env("GIT_INDEX_FILE", index)
        .arg("--literal-pathspecs")
        .arg("restore")
        .arg(format!("--source={commit}"))
        .arg("--staged");
    if restore_files {
        command.arg("--worktree");
    }
    command
        .args(["--pathspec-from-file=-", "--pathspec-file-nul"])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    let mut child = command.spawn()?;
    let mut input = Vec::new();
    for path in paths {
        input.extend_from_slice(path.as_bytes());
        input.push(0);
    }
    child
        .stdin
        .take()
        .ok_or_else(|| Error::new("GIT_ERROR", "Git did not accept the path list"))?
        .write_all(&input)?;
    checked(child.wait_with_output()?).map(|_| ())
}

/// Whether any committed version of a metadata file records a local
/// location (`source.found_in`), or any committed `box.toml` names scan
/// roots (`scan_paths`), including versions no longer at `HEAD`.
/// Reads objects only: no checkout, filter or conversion runs.
pub(crate) fn history_records_locations(root: &Path) -> Result<bool> {
    let repository = Repository::open(root)?;
    let log = checked(
        repository
            .command()
            .args([
                "log",
                "--format=",
                "--raw",
                "--no-abbrev",
                "--no-renames",
                "--root",
                "HEAD",
                "--",
                "meta",
                "box.toml",
            ])
            .output()?,
    )?;
    // Raw lines are ":<mode> <mode> <old blob> <new blob> <status>\t<path>".
    let blobs = String::from_utf8_lossy(&log.stdout)
        .lines()
        .filter_map(|line| line.strip_prefix(':')?.split_whitespace().nth(3))
        .filter(|blob| blob.bytes().any(|byte| byte != b'0'))
        .map(str::to_string)
        .collect::<BTreeSet<_>>();
    if blobs.is_empty() {
        return Ok(false);
    }
    let mut child = repository
        .command()
        .args(["cat-file", "--batch"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let mut stdin = child
        .stdin
        .take()
        .ok_or_else(|| Error::new("GIT_ERROR", "Git did not accept the object list"))?;
    let input = blobs
        .iter()
        .map(|blob| format!("{blob}\n"))
        .collect::<String>();
    // Write from another thread: Git answers while it still reads the list.
    let writer = std::thread::spawn(move || stdin.write_all(input.as_bytes()));
    let output = checked(child.wait_with_output()?)?;
    writer
        .join()
        .map_err(|_| Error::new("GIT_ERROR", "Git object list writer failed"))??;
    let mut rest = output.stdout.as_slice();
    while let Some(end) = rest.iter().position(|byte| *byte == b'\n') {
        let header = String::from_utf8_lossy(&rest[..end]).to_string();
        rest = &rest[end + 1..];
        let size = match header.split(' ').collect::<Vec<_>>()[..] {
            [_, "blob", size] => size
                .parse::<usize>()
                .map_err(|_| Error::new("GIT_ERROR", "Invalid Git object size"))?,
            // A version that is not in the vault may have recorded one.
            [_, "missing"] => return Ok(true),
            _ => continue,
        };
        let bytes = rest
            .get(..size)
            .ok_or_else(|| Error::new("GIT_ERROR", "Truncated Git object"))?;
        rest = rest.get(size + 1..).unwrap_or_default();
        let text = String::from_utf8_lossy(bytes);
        let listed = |value: Option<&toml::Value>| {
            value
                .and_then(toml::Value::as_array)
                .is_some_and(|paths| !paths.is_empty())
        };
        let recorded = match toml::from_str::<toml::Value>(&text) {
            Ok(value) => {
                listed(
                    value
                        .get("source")
                        .and_then(|source| source.get("found_in")),
                ) || listed(value.get("scan_paths"))
            }
            // A version Kinana cannot read is counted when it names a field.
            Err(_) => text.contains("found_in") || text.contains("scan_paths"),
        };
        if recorded {
            return Ok(true);
        }
    }
    Ok(false)
}

/// The subject every automatic approval commit starts with, r5 (0.3) and
/// later: "... for N clean skill(s): ..." then "... for N skill(s) that
/// is/are not risky: ...".
pub const AUTOMATIC_APPROVAL_SUBJECT: &str = "Approve descriptions automatically for ";

/// KIN-27 (owner, 2026-12-04): for each skill ID, every `approved_at` value
/// an automatic approval commit wrote to `meta/<id>.toml`, from every commit
/// reachable from HEAD whose subject starts with
/// [`AUTOMATIC_APPROVAL_SUBJECT`]. Reads Git objects only: no checkout,
/// filter or conversion runs.
///
/// The window asks again at every search, filter and click, so the last
/// answer is kept while nothing inside `.git` changes ([`git_state`]).
pub fn automatic_approval_times(root: &Path) -> Result<ApprovalTimes> {
    approval_times(root, None)
}

/// [`automatic_approval_times`] of one skill; empty when it has none.
pub(crate) fn automatic_approval_times_of(root: &Path, id: &str) -> Result<BTreeSet<String>> {
    Ok(approval_times(root, Some(id))?
        .remove(id)
        .unwrap_or_default())
}

/// With `only`, a known answer serves; if there is none, the same commits are
/// walked but just that skill's metadata is read from them, and nothing is
/// kept. The skill is not put in the pathspec: Git simplifies merges by the
/// pathspec, so a narrower one could walk other commits.
fn approval_times(root: &Path, only: Option<&str>) -> Result<ApprovalTimes> {
    approval_times_within(root, only, HISTORY_SILENCE)
}

/// How long each Git that reads the approval history may write nothing.
#[derive(Clone, Copy)]
struct HistorySilence {
    /// `config`, `rev-parse` and `cat-file`, which answer at once.
    answer: Duration,
    /// `log`, which is silent between two automatic approvals, and all the
    /// way when there is none.
    walk: Duration,
}

/// Measured on an M4 Mac with four times more runnable processes than cores:
/// an answer took at most 0.21 s, and a `log` with nothing to show was silent
/// for 3.3 s in 200,000 packed commits, both on the efficiency cores. But a
/// vault is never repacked (`gc.auto=0`): where opening a file takes 5 ms,
/// 2,000 loose commits were silent for 75 s. 600 s allow about 16,000.
const HISTORY_SILENCE: HistorySilence = HistorySilence {
    answer: Duration::from_secs(30),
    walk: Duration::from_secs(600),
};

/// The output of a Git that is ended after `silence` without a sign of life.
/// That is a `GIT_ERROR`, as for a Git that fails: a part of the history is
/// never taken for all of it.
fn answered(command: &mut Command, input: Option<String>, silence: Duration) -> Result<Output> {
    Running::default()
        .output(command.stderr(Stdio::piped()), input, silence)
        .map_err(|unanswered| match unanswered {
            Unanswered::Failed(error) => error.into(),
            Unanswered::Silent | Unanswered::Stopped => Error::new(
                "GIT_ERROR",
                format!(
                    "Git did not respond for {} seconds and was stopped; the approval history was not read",
                    silence.as_secs()
                ),
            ),
        })
}

fn approval_times_within(
    root: &Path,
    only: Option<&str>,
    silence: HistorySilence,
) -> Result<ApprovalTimes> {
    // The same lookup as every Git run, so a missing or unsafe Git is still
    // refused when the answer is known.
    let git = git_for(root)?;
    // Taken before Git reads: a change meanwhile makes the next state differ.
    let state = git_state(root, &git);
    if let Some(state) = state
        && let Some((known, times)) = &*last_approval_times()
        && *known == state
    {
        return Ok(times.clone());
    }
    let repository = Repository::open_checked(root, state.is_some(), Some(silence.answer))?;
    let times = read_approval_times(repository, only, silence)?;
    if let (Some(state), None) = (state, only) {
        *last_approval_times() = small_enough(&times).then(|| (state, times.clone()));
    }
    Ok(times)
}

type ApprovalTimes = BTreeMap<String, BTreeSet<String>>;

/// One answer is kept, for the vault asked about last, and only up to this
/// size; a larger history is read every time.
const KEPT_BYTES: usize = 16 * 1024 * 1024;

fn small_enough(times: &ApprovalTimes) -> bool {
    // Each text is counted with room for its allocation and its place in the map.
    let size = |text: &String| text.len() + 96;
    let all = times
        .iter()
        .map(|(id, at)| size(id) + at.iter().map(size).sum::<usize>());
    all.sum::<usize>() <= KEPT_BYTES
}

fn last_approval_times() -> std::sync::MutexGuard<'static, Option<(blake3::Hash, ApprovalTimes)>> {
    static LAST: std::sync::Mutex<Option<(blake3::Hash, ApprovalTimes)>> =
        std::sync::Mutex::new(None);
    LAST.lock().unwrap_or_else(|error| error.into_inner())
}

/// A digest of the Git in use and of every entry in the vault's `.git`: path,
/// kind, identity, size and times. While it is the same, HEAD, the history and
/// everything [`Repository::open`] refuses a vault for are the same. `None`
/// when `.git` is not a directory of files and directories or cannot be read:
/// then the repository is walked again, and refused with its own error.
#[cfg(unix)]
fn git_state(root: &Path, git: &Path) -> Option<blake3::Hash> {
    use std::os::unix::{ffi::OsStrExt, fs::MetadataExt};
    let root = crate::index::validate_path(root).ok()?;
    let mut digest = blake3::Hasher::new();
    let mut add = |path: &Path, found: &fs::Metadata| {
        let path = path.as_os_str().as_bytes();
        digest.update(&(path.len() as u64).to_le_bytes());
        digest.update(path);
        for value in [
            u64::from(found.mode()),
            found.dev(),
            found.ino(),
            found.size(),
            found.mtime() as u64,
            found.mtime_nsec() as u64,
            found.ctime() as u64,
            found.ctime_nsec() as u64,
        ] {
            digest.update(&value.to_le_bytes());
        }
    };
    add(git, &fs::metadata(git).ok()?);
    for entry in walkdir::WalkDir::new(root.join(".git"))
        .follow_links(false)
        .follow_root_links(false)
        .sort_by_file_name()
    {
        let entry = entry.ok()?;
        let found = entry.metadata().ok()?;
        // `.git` itself as a file would send Git to another repository.
        if !found.is_dir() && (entry.depth() == 0 || !found.is_file()) {
            return None;
        }
        add(entry.path(), &found);
    }
    Some(digest.finalize())
}

/// Without file identities and change times nothing is remembered.
#[cfg(not(unix))]
fn git_state(_: &Path, _: &Path) -> Option<blake3::Hash> {
    None
}

fn read_approval_times(
    repository: Repository,
    only: Option<&str>,
    silence: HistorySilence,
) -> Result<ApprovalTimes> {
    let log = checked(answered(
        repository.command().args([
            "log",
            // Only the approval commits get a diff: the subject is
            // checked again below, --grep merely skips the others.
            // --grep matches the message line by line, so a commit whose
            // subject ran over two lines with the prefix split between
            // them would be skipped. Kinana writes this subject as one
            // line (the `format!` of the automatic approval message in
            // review.rs), so its own commits are all found (round 3, R3-3).
            "--fixed-strings",
            "--grep",
            AUTOMATIC_APPROVAL_SUBJECT,
            "--format=%x00%s",
            "--raw",
            "--no-abbrev",
            "--no-renames",
            "HEAD",
            "--",
            "meta",
        ]),
        None,
        silence.walk,
    )?)?;
    // Each commit: "\0<subject>", then raw lines
    // ":<mode> <mode> <old blob> <new blob> <status>\t<path>".
    let mut blobs: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut automatic = false;
    for line in String::from_utf8_lossy(&log.stdout).lines() {
        if let Some(subject) = line.strip_prefix('\0') {
            automatic = subject.starts_with(AUTOMATIC_APPROVAL_SUBJECT);
            continue;
        }
        if !automatic {
            continue;
        }
        let Some((fields, path)) = line.strip_prefix(':').and_then(|l| l.split_once('\t')) else {
            continue;
        };
        let Some(id) = path
            .strip_prefix("meta/")
            .and_then(|name| name.strip_suffix(".toml"))
            .filter(|id| crate::vault::validate_id(id).is_ok())
            .filter(|id| only.is_none_or(|only| only == *id))
        else {
            continue;
        };
        if let Some(blob) = fields
            .split_whitespace()
            .nth(3)
            .filter(|blob| blob.bytes().any(|byte| byte != b'0'))
        {
            blobs
                .entry(blob.to_string())
                .or_default()
                .insert(id.to_string());
        }
    }
    let mut times: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    if blobs.is_empty() {
        return Ok(times);
    }
    let input = blobs
        .keys()
        .map(|blob| format!("{blob}\n"))
        .collect::<String>();
    let output = checked(answered(
        repository.command().args(["cat-file", "--batch"]),
        Some(input),
        silence.answer,
    )?)?;
    let mut rest = output.stdout.as_slice();
    while let Some(end) = rest.iter().position(|byte| *byte == b'\n') {
        let header = String::from_utf8_lossy(&rest[..end]).to_string();
        rest = &rest[end + 1..];
        let (blob, size) = match header.split(' ').collect::<Vec<_>>()[..] {
            [blob, "blob", size] => (
                blob.to_string(),
                size.parse::<usize>()
                    .map_err(|_| Error::new("GIT_ERROR", "Invalid Git object size"))?,
            ),
            // Without it an automatic approval would pass for a manual one.
            [_, "missing"] => {
                return Err(unsafe_repository("The vault's Git history is incomplete"));
            }
            _ => continue,
        };
        let bytes = rest
            .get(..size)
            .ok_or_else(|| Error::new("GIT_ERROR", "Truncated Git object"))?;
        rest = rest.get(size + 1..).unwrap_or_default();
        let Ok(value) = toml::from_str::<toml::Value>(&String::from_utf8_lossy(bytes)) else {
            continue;
        };
        let Some(approved_at) = value
            .get("description")
            .and_then(|description| description.get("approved_at"))
            .and_then(toml::Value::as_str)
            .filter(|at| !at.trim().is_empty())
        else {
            continue;
        };
        for id in blobs.get(&blob).into_iter().flatten() {
            times
                .entry(id.clone())
                .or_default()
                .insert(approved_at.to_string());
        }
    }
    Ok(times)
}

/// Reads files one after another from the last commit, or from a saved copy of
/// Git's index, with the repository opened once for the whole list and not
/// once a file. Raw object bytes: no filter, conversion or checkout runs.
pub(crate) struct StoredFiles<'a> {
    root: &'a Path,
    saved_index: Option<&'a Path>,
    reader: Option<StoredReader>,
}

/// One `git cat-file --batch`, stopped when dropped.
struct StoredReader {
    child: std::process::Child,
    names: std::process::ChildStdin,
    objects: std::io::BufReader<std::process::ChildStdout>,
}

impl<'a> StoredFiles<'a> {
    /// The files of the last commit.
    pub(crate) fn head(root: &'a Path) -> Self {
        Self {
            root,
            saved_index: None,
            reader: None,
        }
    }

    /// The files `saved_index` holds at stage 0.
    pub(crate) fn index(root: &'a Path, saved_index: &'a Path) -> Self {
        Self {
            root,
            saved_index: Some(saved_index),
            reader: None,
        }
    }

    /// The bytes of `path`, or `None` when it has none.
    pub(crate) fn read(&mut self, path: &str) -> Result<Option<Vec<u8>>> {
        if self.reader.is_none() {
            self.reader = Some(StoredReader::start(self.command()?)?);
        }
        let name = self.name(path);
        // Names are sent one a line, and Git drops a CR before the line end.
        if !name.contains(['\n', '\r'])
            && let Some(reader) = &mut self.reader
        {
            if let Ok(answer) = reader.read(&name) {
                return Ok(answer);
            }
            // Git stops at an object it cannot read. This file is asked for
            // alone, and the next one starts another reader.
            self.reader = None;
        }
        let output = self.command()?.args(["cat-file", "blob", &name]).output()?;
        Ok(output.status.success().then_some(output.stdout))
    }

    /// Refuses a repository that became unsafe or busy while it was read.
    pub(crate) fn finish(self) -> Result<()> {
        if self.reader.is_some() {
            Repository::open(self.root)?;
        }
        Ok(())
    }

    fn name(&self, path: &str) -> String {
        match self.saved_index {
            Some(_) => format!(":0:{path}"),
            None => format!("HEAD:{path}"),
        }
    }

    fn command(&self) -> Result<Command> {
        let mut command = Repository::open(self.root)?.command();
        if let Some(index) = self.saved_index {
            command.env("GIT_INDEX_FILE", index);
        }
        Ok(command)
    }
}

impl StoredReader {
    fn start(mut command: Command) -> Result<Self> {
        let mut child = command
            .args(["cat-file", "--batch"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        match (child.stdin.take(), child.stdout.take()) {
            (Some(names), Some(objects)) => Ok(Self {
                child,
                names,
                objects: std::io::BufReader::new(objects),
            }),
            _ => Err(Error::new("GIT_ERROR", "Git did not accept the file list")),
        }
    }

    /// An error is anything but a whole answer to this name.
    fn read(&mut self, name: &str) -> std::io::Result<Option<Vec<u8>>> {
        self.names.write_all(format!("{name}\n").as_bytes())?;
        let mut header = Vec::new();
        self.objects.read_until(b'\n', &mut header)?;
        // "<name> missing", or "<object> <type> <size>" and then the bytes.
        if header == format!("{name} missing\n").as_bytes() {
            return Ok(None);
        }
        let header = String::from_utf8_lossy(&header);
        let fields = header.trim_end().split(' ').collect::<Vec<_>>();
        let (kind, size) = match fields[..] {
            [_, kind, size] => (kind, size.parse::<u64>().ok()),
            _ => ("", None),
        };
        let size = size.ok_or(std::io::ErrorKind::InvalidData)?;
        let mut bytes = Vec::new();
        (&mut self.objects).take(size).read_to_end(&mut bytes)?;
        let mut end = [0];
        self.objects.read_exact(&mut end)?;
        if bytes.len() as u64 != size || end != *b"\n" {
            return Err(std::io::ErrorKind::InvalidData.into());
        }
        Ok((kind == "blob").then_some(bytes))
    }
}

impl Drop for StoredReader {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// One commit as a history list shows it.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct LogEntry {
    pub commit: String,
    pub subject: String,
    /// The committer time, ISO 8601 with its offset.
    pub time: String,
}

/// The commits reachable from HEAD, newest first, that changed `path` (a
/// file, or a directory and everything under it), after `since` when given
/// (`since..HEAD`). Reads history only.
pub(crate) fn commits_touching(
    root: &Path,
    since: Option<&str>,
    path: &str,
) -> Result<Vec<LogEntry>> {
    let repository = Repository::open(root)?;
    let range = since.map_or_else(|| "HEAD".to_owned(), |since| format!("{since}..HEAD"));
    let output = checked(
        repository
            .command()
            .args([
                "log",
                "--no-renames",
                "--format=%H%x00%s%x00%cI",
                &range,
                "--",
                &format!(":(top,literal){path}"),
            ])
            .output()?,
    )?;
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .map(|line| {
            let mut parts = line.splitn(3, '\0');
            match (parts.next(), parts.next(), parts.next()) {
                (Some(commit), Some(subject), Some(time)) => Ok(LogEntry {
                    commit: commit.to_owned(),
                    subject: subject.to_owned(),
                    time: time.to_owned(),
                }),
                _ => Err(unsafe_repository("Git returned an invalid history line")),
            }
        })
        .collect()
}

/// The bytes of `path` in `revision` (a commit, `<commit>^` for its
/// parent), or `None` when it has no such file. Reads the object only.
pub(crate) fn file_at(root: &Path, revision: &str, path: &str) -> Result<Option<Vec<u8>>> {
    let repository = Repository::open(root)?;
    let output = repository
        .command()
        .args(["cat-file", "blob", &format!("{revision}:{path}")])
        .output()?;
    Ok(output.status.success().then_some(output.stdout))
}

/// The files under `paths` whose bytes, mode or presence differ between
/// commit `from` and HEAD, vault-relative and sorted. Compares trees only.
pub(crate) fn changed_since(root: &Path, from: &str, paths: &[String]) -> Result<Vec<String>> {
    let repository = Repository::open(root)?;
    let output = checked(
        repository
            .command()
            .args([
                "diff-tree",
                "-r",
                "-z",
                "--name-only",
                "--no-renames",
                from,
                "HEAD",
                "--",
            ])
            .args(paths.iter().map(|path| format!(":(top,literal){path}")))
            .output()?,
    )?;
    let mut changed = nul_paths(&output.stdout)?
        .into_iter()
        .map(str::to_owned)
        .collect::<Vec<_>>();
    changed.sort();
    Ok(changed)
}

/// What the vault's own history proves about its GitHub skills.
#[derive(Default)]
pub(crate) struct Imported {
    /// Whether each file under `skills/` is executable. A file that any
    /// commit gave another permission is left out: the last change may be the
    /// user's own, not the source's.
    pub executable: BTreeMap<String, bool>,
    /// The metadata each skill had when Kinana itself imported or updated it.
    pub written: BTreeMap<String, Vec<SkillMetadata>>,
}

/// Read `Imported`, stopping when `check` fails. Refuses a history cut short,
/// which cannot tell, and fails when an object is not in the vault.
pub(crate) fn imported(root: &Path, check: &dyn Fn() -> Result<()>) -> Result<Imported> {
    let repository = Repository::open(root)?;
    if repository.root.join(".git/shallow").exists() {
        return Err(unsafe_repository("The vault's Git history is incomplete"));
    }
    let git = |args: &[&str], input: String| {
        checked(output_unless(
            repository.command().args(args),
            input,
            check,
        )?)
    };
    let tree = git(
        &["ls-tree", "-r", "-z", "--full-tree", "HEAD", "--", "skills"],
        String::new(),
    )?;
    let mut executable = BTreeMap::new();
    for entry in nul_paths(&tree.stdout)? {
        if let Some((fields, path)) = entry.split_once('\t') {
            executable.insert(path.to_owned(), fields.starts_with("100755 "));
        }
    }
    let log = [
        "log",
        "--raw",
        "-z",
        "--format=",
        "--no-abbrev",
        "--no-renames",
        "--root",
        // The vault's attributes make every file binary, which `-G` skips.
        "--text",
        // `-G` would search what a configured converter makes of a file.
        "--no-textconv",
    ];
    let mut every = log.to_vec();
    every.extend(["-m", "HEAD", "--", ":(top,literal)skills"]);
    for (change, path) in raw_changes(&git(&every, String::new())?.stdout)? {
        // The old and the new mode; an absent file has none.
        for mode in change.split(' ').take(2) {
            if mode != "000000"
                && executable
                    .get(path)
                    .is_some_and(|is_executable| *is_executable != (mode == "100755"))
            {
                executable.remove(path);
            }
        }
    }

    // The commits `add` and `update` make, where they recorded the source.
    // They also touch metadata they only add a location to.
    let mut recorded = log.to_vec();
    recorded.extend([
        "--extended-regexp",
        "--grep=^Import [0-9]+ skill\\(s\\); record discovered locations$",
        "--grep=^Update source ",
        "-G^[[:space:]]*(content_hash|commit) = ",
        "HEAD",
        "--",
        ":(top,literal)meta",
    ]);
    let mut ids: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for (change, path) in raw_changes(&git(&recorded, String::new())?.stdout)? {
        let id = path
            .strip_prefix("meta/")
            .and_then(|name| name.strip_suffix(".toml"));
        if let (Some(id), Some(blob)) = (id, change.split(' ').nth(3))
            && blob.bytes().any(|byte| byte != b'0')
        {
            ids.entry(blob.into()).or_default().insert(id.into());
        }
    }
    let mut written: BTreeMap<String, Vec<SkillMetadata>> = BTreeMap::new();
    let blobs = ids.keys().map(|blob| format!("{blob}\n")).collect();
    let objects = git(&["cat-file", "--batch"], blobs)?;
    let mut rest = objects.stdout.as_slice();
    // `<blob> blob <size>`, the bytes and a line end.
    while let Some(end) = rest.iter().position(|byte| *byte == b'\n') {
        let header = String::from_utf8_lossy(&rest[..end]).to_string();
        rest = &rest[end + 1..];
        let [blob, "blob", size] = header.split(' ').collect::<Vec<_>>()[..] else {
            continue;
        };
        let bytes = size
            .parse::<usize>()
            .ok()
            .and_then(|size| rest.split_at_checked(size))
            .ok_or_else(|| Error::new("GIT_ERROR", "Truncated Git object"))?;
        rest = bytes.1.get(1..).unwrap_or_default();
        if let Ok(meta) = toml::from_str::<SkillMetadata>(&String::from_utf8_lossy(bytes.0)) {
            for id in ids.get(blob).into_iter().flatten() {
                written.entry(id.clone()).or_default().push(meta.clone());
            }
        }
    }
    Ok(Imported {
        executable,
        written,
    })
}

/// `log --raw -z --format=`: `<old mode> <new mode> <old id> <new id> <kind>`
/// and the path of each change.
fn raw_changes(bytes: &[u8]) -> Result<Vec<(&str, &str)>> {
    let mut fields = nul_paths(bytes)?.into_iter();
    let mut changes = Vec::new();
    while let (Some(change), Some(path)) = (fields.next(), fields.next()) {
        changes.push((change.trim_start_matches(['\n', ':']), path));
    }
    Ok(changes)
}

/// `Command::output`, starting in turn with the processes of running fetches.
fn started(command: &mut Command) -> Result<Output> {
    let child = crate::sources::spawn(command.stdout(Stdio::piped()).stderr(Stdio::piped()))?;
    Ok(child.wait_with_output()?)
}

/// `started` with `input`, for work beside running fetches: it is
/// stopped when `check` fails.
fn output_unless(
    command: &mut Command,
    input: String,
    check: &dyn Fn() -> Result<()>,
) -> Result<Output> {
    check()?;
    let mut child = crate::sources::spawn(
        command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped()),
    )?;
    let missing = || Error::new("GIT_ERROR", "Git started without its pipes");
    let mut stdin = child.stdin.take().ok_or_else(missing)?;
    let mut stdout = child.stdout.take().ok_or_else(missing)?;
    let mut stderr = child.stderr.take().ok_or_else(missing)?;
    std::thread::scope(|scope| {
        // Git answers while it still reads its input. A write or read that
        // fails belongs to a Git that ended, and its status says so.
        scope.spawn(move || stdin.write_all(input.as_bytes()));
        let errors = scope.spawn(move || {
            let mut bytes = Vec::new();
            stderr.read_to_end(&mut bytes).map(|_| bytes)
        });
        let output = scope.spawn(move || {
            let mut bytes = Vec::new();
            stdout.read_to_end(&mut bytes).map(|_| bytes)
        });
        let mut pause = std::time::Duration::from_millis(1);
        while !(output.is_finished() && errors.is_finished()) {
            if let Err(stopped) = check() {
                let _ = child.kill();
                let _ = child.wait();
                return Err(stopped);
            }
            std::thread::sleep(pause);
            pause = (pause * 2).min(std::time::Duration::from_millis(25));
        }
        let failed = || Error::new("GIT_ERROR", "Git output worker failed");
        Ok(Output {
            status: child.wait()?,
            stdout: output.join().map_err(|_| failed())??,
            stderr: errors.join().map_err(|_| failed())??,
        })
    })
}

/// Paths Git tracks under `prefix`, relative to the vault root. Read from the
/// index; callers have already required it to match `HEAD` and the files.
pub(crate) fn tracked_under(root: &Path, prefix: &str) -> Result<BTreeSet<String>> {
    let repository = Repository::open(root)?;
    let output = checked(
        repository
            .command()
            .args(["ls-files", "-z", "--", prefix])
            .output()?,
    )?;
    Ok(nul_paths(&output.stdout)?
        .into_iter()
        .map(str::to_string)
        .collect())
}

/// Finder's inventory files: untracked by design and never user content.
pub(crate) fn is_inventory_name(name: &std::ffi::OsStr) -> bool {
    name == ".DS_Store"
}

/// Untracked `.DS_Store` files under `skills/`, ignored ones included, as
/// vault-relative paths.
pub(crate) fn untracked_finder_files(root: &Path) -> Result<Vec<String>> {
    let repository = Repository::open(root)?;
    let output = checked(
        repository
            .command()
            .args(["ls-files", "--others", "-z", "--", "skills"])
            .output()?,
    )?;
    Ok(nul_paths(&output.stdout)?
        .into_iter()
        .filter(|path| path.rsplit('/').next() == Some(".DS_Store"))
        .map(str::to_owned)
        .collect())
}

pub(crate) fn skills_added_by_head(root: &Path) -> Result<Vec<String>> {
    let repository = Repository::open(root)?;
    let added = checked(
        repository
            .command()
            .args([
                "diff-tree",
                "--no-commit-id",
                "--name-only",
                "--no-renames",
                "--diff-filter=A",
                "-r",
                "-z",
                "HEAD",
                "--",
                "skills",
                "meta",
            ])
            .output()?,
    )?;
    let mut ids = nul_paths(&added.stdout)?
        .into_iter()
        .filter_map(|path| {
            path.strip_prefix("meta/")
                .and_then(|name| name.strip_suffix(".toml"))
                .or_else(|| {
                    path.strip_prefix("skills/")
                        .and_then(|rest| rest.strip_suffix("/SKILL.md"))
                })
                .filter(|id| !id.contains('/'))
                .map(str::to_owned)
        })
        .collect::<Vec<_>>();
    ids.sort();
    ids.dedup();
    Ok(ids)
}

/// The folder holding the nearest `.git` above (or at) `path`, when that
/// `.git` is a real directory.
fn containing_repository(path: &Path) -> Option<PathBuf> {
    let absolute = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir().ok()?.join(path)
    };
    for parent in absolute.ancestors() {
        let Ok(metadata) = fs::symlink_metadata(parent.join(".git")) else {
            continue;
        };
        // A worktree indirection or symlink is not followed merely to obtain a hint.
        if !metadata.is_dir() || metadata.file_type().is_symlink() {
            return None;
        }
        return Some(parent.to_path_buf());
    }
    None
}

fn git_metadata_has_links(repository: &Path) -> bool {
    let git = repository.join(".git");
    ["config", "HEAD", "packed-refs", "refs"]
        .iter()
        .map(|name| git.join(name))
        .filter(|target| target.exists())
        .flat_map(|target| walkdir::WalkDir::new(target).follow_links(false))
        .any(|entry| entry.map_or(true, |entry| entry.file_type().is_symlink()))
}

/// Persist only hierarchical network origins. Local paths and ambiguous Git
/// transport syntax have no reliably separable public portion.
pub(crate) fn public_remote(raw: &str) -> Option<String> {
    let mut url = url::Url::parse(raw.trim()).ok()?;
    if !matches!(url.scheme(), "https" | "http" | "git" | "ssh") || url.host().is_none() {
        return None;
    }
    url.set_password(None).ok()?;
    url.set_username("").ok()?;
    url.set_query(None);
    url.set_fragment(None);
    Some(url.into())
}

pub fn remote_hint(path: &Path) -> SourceInfo {
    containing_repository(path)
        .and_then(|repository| {
            let running = Running::default();
            Provenance::read(path, &repository, &[], 1, &running, HINT_SILENCE)
        })
        .map_or_else(SourceInfo::default, |provenance| provenance.hint(path))
}

/// How long a Git asked for a source hint may write nothing. These commands
/// took at most 0.21 s on the efficiency cores of a busy M4 Mac; a hint is not
/// worth a longer wait.
const HINT_SILENCE: Duration = Duration::from_secs(10);

/// What Git says about the repository it finds from a folder.
struct Provenance {
    url: Option<String>,
    commit: Option<String>,
    root: Option<String>,
}

impl Provenance {
    /// Runs Git in `directory`, whose nearest `.git` is in `repository`. A
    /// failed command is run up to `attempts` times; after one that was silent
    /// for `silence` nothing more is asked, and there is no answer.
    fn read(
        directory: &Path,
        repository: &Path,
        excluded_roots: &[PathBuf],
        attempts: usize,
        running: &Running,
        silence: Duration,
    ) -> Option<Self> {
        if git_metadata_has_links(repository) {
            return None;
        }
        let excluded_roots: Vec<_> = std::iter::once(repository.to_path_buf())
            .chain(excluded_roots.iter().cloned())
            .collect();
        // The command runs inside the selected repository, but no executable
        // from it or from another selected scan root may be launched.
        let git = crate::executables::git(&excluded_roots).ok()?;
        // The outer `None` ends the reading, the inner one is no answer.
        let answer = |arguments: &[&str]| {
            for _ in 0..attempts {
                let mut command = command_with(&git, directory);
                command.args(arguments).stderr(Stdio::null());
                match running.output(&mut command, None, silence) {
                    Ok(output) if output.status.success() => {
                        return Some(Some(String::from_utf8_lossy(&output.stdout).into_owned()));
                    }
                    // `git config` found no remote: an answer, not a failure.
                    Ok(output) if output.status.code() == Some(1) => return Some(None),
                    Ok(_) | Err(Unanswered::Failed(_)) => {}
                    Err(Unanswered::Silent | Unanswered::Stopped) => return None,
                }
            }
            Some(None)
        };
        let text = answer(&[
            "config",
            "--local",
            "--no-includes",
            "--null",
            "--get-regexp",
            r"^remote\..*\.url$",
        ])??;
        let mut remotes = text
            .split('\0')
            .filter_map(|entry| entry.split_once('\n'))
            .filter(|(_, url)| !url.trim().is_empty())
            .collect::<Vec<_>>();
        remotes.sort_by_key(|(name, _)| (*name != "remote.origin.url", *name));
        let (_, url) = remotes.first()?;
        Some(Self {
            url: public_remote(url),
            commit: answer(&["rev-parse", "HEAD"])?
                .map(|commit| commit.trim().to_owned())
                .filter(|commit| !commit.is_empty()),
            root: answer(&["rev-parse", "--show-toplevel"])?.map(|root| root.trim().to_owned()),
        })
    }

    fn hint(&self, path: &Path) -> SourceInfo {
        SourceInfo {
            kind: "scan".into(),
            url: self.url.clone(),
            commit: self.commit.clone(),
            subpath: self
                .root
                .as_ref()
                .and_then(|root| path.strip_prefix(root).ok())
                .map(|subpath| subpath.to_string_lossy().replace('\\', "/")),
            ..SourceInfo::default()
        }
    }
}

#[cfg(unix)]
fn device(path: &Path) -> Option<u64> {
    use std::os::unix::fs::MetadataExt;
    Some(fs::symlink_metadata(path).ok()?.dev())
}
#[cfg(not(unix))]
fn device(_: &Path) -> Option<u64> {
    None
}

/// Whether Git started in `path` must give the answers it gives in
/// `repository`. Git does not simply take the nearest `.git`: on its way up it
/// also accepts a bare repository (a folder with its own `HEAD`) and stops at
/// a mount point, and `rev-parse HEAD` reads a file named `HEAD` where it
/// runs. Anything not provably absent means the folder is asked on its own.
fn answers_like_repository(path: &Path, repository: &Path) -> bool {
    let absent = |path: PathBuf| {
        fs::symlink_metadata(path).is_err_and(|error| error.kind() == std::io::ErrorKind::NotFound)
    };
    let Some(repository_device) = device(repository) else {
        return false;
    };
    path.starts_with(repository)
        && absent(repository.join("HEAD"))
        && path
            .ancestors()
            .take_while(|folder| *folder != repository)
            .all(|folder| {
                absent(folder.join(".git"))
                    && absent(folder.join("HEAD"))
                    && device(folder) == Some(repository_device)
            })
}

/// Repositories asked at once. Each worker mostly waits for a Git process.
const HINT_WORKERS: usize = 8;

/// The hint of each absolute folder in `paths`, in that order. Git is asked
/// once per repository, never outside one, and nothing is kept between calls.
/// `check` runs on the calling thread only; when it fails, no further
/// repository is started and the Git processes still running are ended.
pub(crate) fn remote_hints_excluding(
    paths: &[PathBuf],
    excluded_roots: &[PathBuf],
    check: &dyn Fn() -> Result<()>,
) -> Result<Vec<SourceInfo>> {
    remote_hints_within(paths, excluded_roots, check, HINT_SILENCE)
}

/// [`remote_hints_excluding`]. A repository whose Git is silent for `silence`
/// gives no hint and is not asked again; the others keep theirs.
fn remote_hints_within(
    paths: &[PathBuf],
    excluded_roots: &[PathBuf],
    check: &dyn Fn() -> Result<()>,
    silence: Duration,
) -> Result<Vec<SourceInfo>> {
    struct Question {
        directory: PathBuf,
        repository: PathBuf,
        folders: Vec<usize>,
    }
    let mut questions = Vec::<Question>::new();
    let mut shared = BTreeMap::<PathBuf, usize>::new();
    for (index, path) in paths.iter().enumerate() {
        check()?;
        let Some(repository) = containing_repository(path) else {
            continue;
        };
        let directory = if answers_like_repository(path, &repository) {
            if let Some(&question) = shared.get(&repository) {
                questions[question].folders.push(index);
                continue;
            }
            shared.insert(repository.clone(), questions.len());
            repository.clone()
        } else {
            path.clone()
        };
        questions.push(Question {
            directory,
            repository,
            folders: vec![index],
        });
    }

    let mut hints = vec![SourceInfo::default(); paths.len()];
    let workers = std::thread::available_parallelism()
        .map_or(1, usize::from)
        .min(HINT_WORKERS)
        .min(questions.len());
    let next = AtomicUsize::new(0);
    let running = (0..workers).map(|_| Running::default()).collect::<Vec<_>>();
    std::thread::scope(|scope| {
        let (sender, answers) = mpsc::channel();
        for running in &running {
            let sender = sender.clone();
            let (questions, next) = (&questions, &next);
            scope.spawn(move || {
                while !running.stopped()
                    && let Some(question) = questions.get(next.fetch_add(1, Ordering::Relaxed))
                {
                    // One passing failure must not cost every folder its hint.
                    let attempts = if question.folders.len() > 1 { 2 } else { 1 };
                    let answer = Provenance::read(
                        &question.directory,
                        &question.repository,
                        excluded_roots,
                        attempts,
                        running,
                        silence,
                    );
                    if sender.send((question, answer)).is_err() {
                        break;
                    }
                }
            });
        }
        drop(sender);
        loop {
            match answers.recv_timeout(Duration::from_millis(50)) {
                Ok((question, Some(provenance))) => {
                    for &index in &question.folders {
                        hints[index] = provenance.hint(&paths[index]);
                    }
                }
                Ok((_, None)) | Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => return Ok(()),
            }
            if let Err(error) = check() {
                running.iter().for_each(Running::stop);
                return Err(error);
            }
        }
    })?;
    Ok(hints)
}

/// Local configuration only: never fetch, push or start a remote helper.
pub fn configured_remote(root: &Path) -> Result<Option<String>> {
    Ok(remote_for_settings(root)?.0)
}

pub(crate) fn remote_for_settings(root: &Path) -> Result<(Option<String>, bool)> {
    // The Git that opened and checked the repository runs the command.
    let repository = Repository::open(root)?;
    let output = repository
        .command()
        .args([
            "config",
            "--local",
            "--null",
            "--get-all",
            "remote.origin.url",
        ])
        .output()?;
    if output.status.code() == Some(1) {
        return Ok((None, false));
    }
    let output = checked(output)?;
    let value = String::from_utf8_lossy(&output.stdout);
    let mut visible = None;
    for address in value.split_terminator('\0') {
        if crate::settings::remote_contains_credentials(address) {
            return Ok((None, true));
        }
        visible = Some(address.trim().to_owned());
    }
    Ok((visible, false))
}
pub(crate) fn configure_remote(root: &Path, url: &str) -> Result<()> {
    let repository = Repository::open(root)?;
    repository.ensure_clean()?;
    checked(
        repository
            .command()
            .args([
                "config",
                "--local",
                "--replace-all",
                "remote.origin.url",
                url,
            ])
            .output()?,
    )?;
    Ok(())
}

#[cfg(all(test, unix))]
mod settings_tests;

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::cell::Cell;

    static NEXT: AtomicUsize = AtomicUsize::new(0);
    struct Scratch(PathBuf);
    impl Scratch {
        fn new() -> Self {
            let path = std::env::temp_dir().canonicalize().unwrap().join(format!(
                "kinana-hints-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir(&path).unwrap();
            Self(path)
        }
        fn folder(&self, relative: &str) -> PathBuf {
            let path = self.0.join(relative);
            fs::create_dir_all(&path).unwrap();
            path
        }
        /// A repository with one commit and, unless empty, this `origin`.
        fn repository(&self, relative: &str, origin: &str) -> PathBuf {
            let root = self.folder(relative);
            git(&root, &["init", "--quiet", "--template="]);
            commit(&root);
            if !origin.is_empty() {
                git(&root, &["remote", "add", "origin", origin]);
            }
            root
        }
    }
    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn git(root: &Path, arguments: &[&str]) {
        let output = command_with(&crate::executables::git(&[]).unwrap(), root)
            .args(["-c", "user.name=Test", "-c", "user.email=test@example.com"])
            .env("GIT_ALLOW_PROTOCOL", "file")
            .args(arguments)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "git {arguments:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
    fn commit(root: &Path) {
        git(root, &["commit", "--quiet", "--allow-empty", "-m", "one"]);
    }

    /// The per-folder reader used before hints were asked per repository.
    fn one_by_one(path: &Path, excluded_roots: &[PathBuf]) -> SourceInfo {
        let mut source = SourceInfo::default();
        let Some(repository) =
            containing_repository(path).filter(|repository| !git_metadata_has_links(repository))
        else {
            return source;
        };
        let excluded_roots: Vec<_> = std::iter::once(repository)
            .chain(excluded_roots.iter().cloned())
            .collect();
        let Ok(git) = crate::executables::git(&excluded_roots) else {
            return source;
        };
        let run = |arguments: &[&str]| command_with(&git, path).args(arguments).output().unwrap();
        let output = run(&[
            "config",
            "--local",
            "--no-includes",
            "--null",
            "--get-regexp",
            r"^remote\..*\.url$",
        ]);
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
        source.kind = "scan".into();
        source.url = public_remote(url);
        let output = run(&["rev-parse", "HEAD"]);
        if output.status.success() {
            let commit = String::from_utf8_lossy(&output.stdout).trim().to_string();
            if !commit.is_empty() {
                source.commit = Some(commit);
            }
        }
        let output = run(&["rev-parse", "--show-toplevel"]);
        if output.status.success() {
            let root = String::from_utf8_lossy(&output.stdout).trim().to_string();
            if let Ok(subpath) = path.strip_prefix(root) {
                source.subpath = Some(subpath.to_string_lossy().replace('\\', "/"));
            }
        }
        source
    }

    /// Every way the owner of a folder can differ from the nearest `.git`, or
    /// an answer can differ between folders of one repository.
    fn layouts(temp: &Scratch) -> Vec<PathBuf> {
        let mut paths = Vec::new();
        let mut add = |relative: &str| {
            for name in ["a", "b"] {
                paths.push(temp.folder(&format!("{relative}/.claude/skills/{name}")));
            }
        };

        // An ordinary repository that also contains all the cases below it.
        let outer = temp.repository("outer", "https://user:secret@example.com/outer.git?x=1");
        add("outer");
        add("outer/deep/er");
        // Its own repository; one Git rejects, so the outer one owns it; and
        // a bare one, which Git accepts without any `.git`.
        temp.repository("outer/nested", "https://example.com/nested.git");
        add("outer/nested");
        temp.folder("outer/broken/.git");
        add("outer/broken");
        let bare = temp.folder("outer/bare.git");
        git(&bare, &["init", "--quiet", "--bare", "--template="]);
        git(
            &bare,
            &["remote", "add", "origin", "https://example.com/bare.git"],
        );
        add("outer/bare.git/tools");
        // `.git` as a file: a linked worktree and a submodule.
        git(&outer, &["worktree", "add", "--quiet", "--detach", "tree"]);
        add("outer/tree");
        let library = temp.repository("library", "https://example.com/library.git");
        git(
            &outer,
            &[
                "submodule",
                "--quiet",
                "add",
                library.to_str().unwrap(),
                "module",
            ],
        );
        add("outer/module");

        // Before the first commit, `rev-parse HEAD` reads a file of that name.
        let unborn = temp.folder("unborn");
        git(&unborn, &["init", "--quiet", "--template="]);
        git(
            &unborn,
            &["remote", "add", "origin", "https://example.com/unborn.git"],
        );
        for name in ["a-file", "plain", "z-file"] {
            add(&format!("unborn/{name}"));
        }
        for name in ["a-file", "z-file"] {
            let skill = temp.0.join(format!("unborn/{name}/.claude/skills/a"));
            fs::write(skill.join("HEAD"), "text\n").unwrap();
        }

        temp.repository("no-remote", "");
        add("no-remote");
        temp.repository("local-remote", "/some/private/folder");
        add("local-remote");
        let upstream = temp.repository("upstream", "");
        for (name, url) in [
            ("z", "https://example.com/z"),
            ("m", "https://example.com/m"),
        ] {
            git(&upstream, &["remote", "add", name, url]);
        }
        add("upstream");
        temp.repository("spaced ", "https://example.com/spaced.git");
        add("spaced ");
        temp.repository("مهارات e\u{301}", "https://example.com/unicode.git");
        add("مهارات e\u{301}");
        for (name, key, value) in [
            ("elsewhere", "core.worktree", "../../library"),
            ("inside", "core.worktree", "../.claude"),
            ("no-tree", "core.bare", "true"),
        ] {
            let root = temp.repository(name, "https://example.com/configured.git");
            git(&root, &["config", key, value]);
            add(name);
        }
        let corrupt = temp.repository("corrupt", "https://example.com/corrupt.git");
        fs::write(corrupt.join(".git/config"), "[remote \"origin\"\nurl =").unwrap();
        add("corrupt");

        let linked = temp.repository("linked-ref", "https://example.com/linked.git");
        std::os::unix::fs::symlink("main", linked.join(".git/refs/heads/link")).unwrap();
        add("linked-ref");
        temp.folder("linked-git");
        std::os::unix::fs::symlink("../library/.git", temp.0.join("linked-git/.git")).unwrap();
        add("linked-git");
        add("outside");

        // A folder that is itself the root of a repository, with one below it.
        paths.push(temp.repository("own", "https://example.com/own.git"));
        paths.push(temp.folder("own/child"));
        // Inside Git's own metadata.
        paths.push(temp.folder("library/.git/.claude/skills/a"));
        paths
    }

    fn json(hints: &[SourceInfo]) -> Vec<String> {
        hints
            .iter()
            .map(|hint| serde_json::to_string(hint).unwrap())
            .collect()
    }

    #[test]
    fn hints_asked_per_repository_equal_hints_asked_per_folder() {
        let temp = Scratch::new();
        let mut paths = layouts(&temp);
        let excluded = [temp.0.clone()];
        for _ in 0..2 {
            let expected = paths
                .iter()
                .map(|path| one_by_one(path, &excluded))
                .collect::<Vec<_>>();
            let hints = remote_hints_excluding(&paths, &excluded, &|| Ok(())).unwrap();
            for ((path, hint), expected) in paths.iter().zip(json(&hints)).zip(json(&expected)) {
                assert_eq!(hint, expected, "{}", path.display());
            }
            // Whichever folder of a repository comes first, nothing changes.
            paths.reverse();
        }
        let hint = |relative: &str| remote_hint(&temp.0.join(relative));
        assert_eq!(
            hint("outer/bare.git/tools/.claude/skills/a").url.as_deref(),
            Some("https://example.com/bare.git")
        );
        assert_eq!(
            hint("outer/broken/.claude/skills/a").url.as_deref(),
            Some("https://example.com/outer.git")
        );
        assert_eq!(
            hint("unborn/a-file/.claude/skills/a").commit.as_deref(),
            Some("HEAD")
        );
        assert_eq!(hint("unborn/plain/.claude/skills/a").commit, None);
        assert_eq!(hint("own").subpath.as_deref(), Some(""));
        for none in ["outer/tree", "outer/module", "linked-git", "linked-ref"] {
            assert_eq!(hint(&format!("{none}/.claude/skills/a")).kind, "unknown");
        }
    }

    /// Opening a FIFO nobody writes to blocks, so Git hangs on this `config`.
    #[test]
    fn cancelling_ends_a_git_process_that_hangs() {
        let temp = Scratch::new();
        let paths = ["hangs/a", "hangs/b", "fine/a"].map(|path| temp.folder(path));
        for name in ["hangs", "fine"] {
            temp.repository(name, "https://example.com/r.git");
        }
        let config = temp.0.join("hangs/.git/config");
        fs::remove_file(&config).unwrap();
        assert!(
            Command::new("/usr/bin/mkfifo")
                .arg(&config)
                .status()
                .unwrap()
                .success()
        );
        // Cancelled well after Git has started and the other answer is in.
        let checks = Cell::new(0);
        let error = remote_hints_excluding(&paths, &[], &|| {
            checks.set(checks.get() + 1);
            if checks.get() > paths.len() + 10 {
                return Err(Error::new("CANCELLED", "stop"));
            }
            Ok(())
        })
        .unwrap_err();
        assert_eq!(error.code, "CANCELLED");
    }

    #[test]
    fn hints_stop_when_the_scan_is_cancelled() {
        let temp = Scratch::new();
        let paths = (0..4)
            .map(|index| {
                temp.repository(&format!("r{index}"), "https://example.com/r.git");
                temp.folder(&format!("r{index}/skill"))
            })
            .collect::<Vec<_>>();
        // The first checks precede each folder; the next one follows an answer.
        for allowed in [0, paths.len()] {
            let checks = Cell::new(0);
            let error = remote_hints_excluding(&paths, &[], &|| {
                checks.set(checks.get() + 1);
                if checks.get() > allowed {
                    return Err(Error::new("CANCELLED", "stop"));
                }
                Ok(())
            })
            .unwrap_err();
            assert_eq!(error.code, "CANCELLED");
            assert_eq!(checks.get(), allowed + 1);
        }
    }
}

#[cfg(test)]
mod approval_memory_tests {
    use super::{ApprovalTimes, KEPT_BYTES, small_enough};

    #[test]
    fn an_approval_history_over_the_bound_is_not_kept() {
        let of = |text: usize| {
            ApprovalTimes::from([("skill".into(), [" ".repeat(text)].into_iter().collect())])
        };
        assert!(small_enough(&of(20)));
        assert!(!small_enough(&of(KEPT_BYTES)));
        let many = (0..100_000)
            .map(|n| (format!("skill-{n}"), ["2026-12-01T10:00:00Z".into()].into()))
            .collect();
        assert!(!small_enough(&many));
    }
}

#[cfg(test)]
mod stored_files_tests {
    use super::*;

    // How each file was read before one reader served the list.

    /// The bytes Git's index holds for `path` (stage 0), or `None` when it has no
    /// entry. Raw object bytes: no filter or conversion runs.
    fn index_file(root: &Path, path: &str, saved_index: &Path) -> Result<Option<Vec<u8>>> {
        let repository = Repository::open(root)?;
        let output = repository
            .command()
            .env("GIT_INDEX_FILE", saved_index)
            .args(["cat-file", "blob", &format!(":0:{path}")])
            .output()?;
        Ok(output.status.success().then_some(output.stdout))
    }

    /// The bytes of `path` in the last commit, or `None` when it has none.
    /// Reads the object only: no filter, conversion or checkout runs.
    fn head_file(root: &Path, path: &str) -> Result<Option<Vec<u8>>> {
        let repository = Repository::open(root)?;
        let output = repository
            .command()
            .args(["cat-file", "blob", &format!("HEAD:{path}")])
            .output()?;
        Ok(output.status.success().then_some(output.stdout))
    }

    /// A vault with awkward names, and the names to ask for.
    fn vault(name: &str) -> (PathBuf, Vec<String>) {
        let root = std::env::temp_dir()
            .canonicalize()
            .unwrap()
            .join(format!("kinana-stored-files-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        crate::vault::Vault::new(root.join("vault"), root.join("index.db"))
            .init(false)
            .unwrap();
        let root = root.join("vault");
        let mut names = Vec::new();
        for (name, bytes) in [
            ("skills/a/SKILL.md", &b"# A\n"[..]),
            ("skills/a/empty", b""),
            ("skills/a/no line end", b"x"),
            ("skills/a/binary", b"\0\n\xff missing\n"),
            ("skills/a/line\nbreak", b"line"),
            ("skills/a/return\r", b"return"),
            ("skills/a/ends missing", b"missing"),
            ("skills/a/\u{645}\u{647}\u{627}\u{631}\u{629}", b"name"),
            ("skills/a/z", b"last"),
        ] {
            fs::create_dir_all(root.join("skills/a")).unwrap();
            fs::write(root.join(name), bytes).unwrap();
            names.push(name.to_owned());
        }
        fs::write(root.join("skills/a/large"), vec![b'l'; 3_000_000]).unwrap();
        names.push("skills/a/large".into());
        commit(&root, "Files").unwrap();
        // A folder, no such file, and a line break in a name that is not there.
        for name in ["skills/a", "skills/none", "skills/no\nne"] {
            names.insert(3, name.to_owned());
        }
        (root, names)
    }

    fn git(root: &Path, args: &[&str]) -> String {
        let output = Repository::open(root)
            .unwrap()
            .identity_command()
            .args(args)
            .output()
            .unwrap();
        assert!(output.status.success(), "{args:?}: {output:?}");
        String::from_utf8(output.stdout).unwrap().trim().to_owned()
    }

    fn remove(root: &Path) {
        fs::remove_dir_all(root.parent().unwrap()).unwrap();
    }

    /// Every file from one reader and as before, from the commit and an index.
    fn same(root: &Path, names: &[String]) -> usize {
        let saved = root.parent().unwrap().join("saved-index");
        fs::copy(root.join(".git/index"), &saved).unwrap();
        let mut head = StoredFiles::head(root);
        let mut index = StoredFiles::index(root, &saved);
        let mut found = 0;
        for name in names {
            let now = head.read(name).unwrap();
            assert!(now == head_file(root, name).unwrap(), "{name:?}");
            let staged = index.read(name).unwrap();
            assert!(
                staged == index_file(root, name, &saved).unwrap(),
                "{name:?}"
            );
            found += usize::from(now.is_some());
        }
        head.finish().unwrap();
        index.finish().unwrap();
        found
    }

    #[test]
    fn one_reader_gives_the_bytes_each_file_had_alone() {
        let (root, names) = vault("same");
        assert_eq!(same(&root, &names), 10);
        // The index holds other bytes, and a file the commit does not have.
        fs::write(root.join("skills/a/z"), "staged").unwrap();
        fs::write(root.join("skills/a/new"), "new").unwrap();
        git(&root, &["add", "--", "skills/a/z", "skills/a/new"]);
        assert_eq!(
            same(&root, &[names, vec!["skills/a/new".into()]].concat()),
            10
        );
        remove(&root);
    }

    #[test]
    fn a_missing_or_damaged_object_costs_only_its_own_file() {
        let (root, _) = vault("damaged");
        let names = ["SKILL.md", "z", "large", "empty"].map(|name| format!("skills/a/{name}"));
        for name in &names[..3] {
            let id = git(&root, &["rev-parse", &format!("HEAD:{name}")]);
            let object = root.join(".git/objects").join(&id[..2]).join(&id[2..]);
            let kept = fs::read(&object).unwrap();
            fs::remove_file(&object).unwrap();
            assert_eq!(same(&root, &names), 3, "{name} missing");
            let mut cut = kept.clone();
            cut.truncate(kept.len() / 2);
            for bytes in [cut, Vec::new()] {
                fs::write(&object, bytes).unwrap();
                assert_eq!(same(&root, &names), 3, "{name} damaged");
            }
            fs::write(&object, kept).unwrap();
            assert_eq!(same(&root, &names), 4);
        }
        remove(&root);
    }

    #[test]
    fn a_repository_changed_while_the_list_is_read() {
        let (root, _) = vault("changed");
        let mut files = StoredFiles::head(&root);
        assert_eq!(files.read("skills/a/z").unwrap().unwrap(), b"last");
        // A new last commit is seen at once, as when each file was read alone.
        fs::write(root.join("skills/a/z"), "newer").unwrap();
        commit(&root, "Newer").unwrap();
        assert_eq!(files.read("skills/a/z").unwrap().unwrap(), b"newer");
        git(&root, &["repack", "-adq"]);
        assert_eq!(files.read("skills/a/SKILL.md").unwrap().unwrap(), b"# A\n");
        // A reader that stopped is replaced.
        files.reader.as_mut().unwrap().child.kill().unwrap();
        files.reader.as_mut().unwrap().child.wait().unwrap();
        assert_eq!(files.read("skills/a/z").unwrap().unwrap(), b"newer");
        assert_eq!(files.read("skills/a/empty").unwrap().unwrap(), b"");
        // An operation or a redirection that began meanwhile is refused.
        for (name, code) in [
            ("MERGE_HEAD", "GIT_BUSY"),
            ("commondir", "GIT_UNSAFE_REPOSITORY"),
        ] {
            let mut files = StoredFiles::head(&root);
            files.read("skills/a/z").unwrap();
            fs::write(root.join(".git").join(name), "/elsewhere\n").unwrap();
            assert_eq!(files.finish().unwrap_err().code, code);
            let mut late = StoredFiles::head(&root);
            assert_eq!(late.read("skills/a/z").unwrap_err().code, code);
            fs::remove_file(root.join(".git").join(name)).unwrap();
        }
        remove(&root);
    }
}

/// A fake `git` that hangs. Each test runs in a process of its own, where that
/// Git is the only one on PATH and which is ended after a fixed time.
#[cfg(all(test, unix))]
mod silent_git_tests {
    use super::*;
    use std::cell::Cell;
    use std::os::unix::fs::PermissionsExt;
    use std::time::Instant;

    const SILENCE: Duration = Duration::from_secs(3);
    const HISTORY: HistorySilence = HistorySilence {
        answer: SILENCE,
        walk: SILENCE,
    };
    /// Far under the real limits, so a test cannot pass by waiting for them.
    const SOON: Duration = Duration::from_secs(8);
    const TEST_LIMIT: Duration = Duration::from_secs(120);

    /// The ways to hang; `sleep` writes its process ID first.
    const HANGS: [(&str, &str); 6] = [
        ("before output", "exec_sleep"),
        ("mid-output", "printf 'half an ans'; exec_sleep"),
        ("after closing its output", "exec >&- 2>&-; exec_sleep"),
        ("in a child it waits for", "sleep_below; wait"),
        ("in a grandchild", "(sleep_below; wait) & wait"),
        ("in a child it left behind", "sleep_below; exit 0"),
    ];
    const HELPERS: &str = "exec_sleep() { echo $$ >> \"$KINANA_FAKE/pids\"; exec /bin/sleep 300; }\n\
         sleep_below() { /bin/sleep 300 & echo $! >> \"$KINANA_FAKE/pids\"; }\n";

    fn fake() -> PathBuf {
        std::env::var_os("KINANA_FAKE").unwrap().into()
    }

    fn write_git(script: &str) {
        let git = fake().join("bin/git");
        let next = fake().join("bin/next");
        let log = "printf '%s\\n' \"$*\" >> \"$KINANA_FAKE/log\"\n";
        fs::write(&next, format!("#!/bin/sh\n{HELPERS}{log}{script}\n")).unwrap();
        fs::set_permissions(&next, fs::Permissions::from_mode(0o755)).unwrap();
        fs::rename(next, git).unwrap();
        let _ = fs::remove_file(fake().join("log"));
        let _ = fs::remove_file(fake().join("pids"));
    }

    /// Hangs with `hang` when its arguments match `pattern`, else runs Git.
    fn hang_on(pattern: &str, hang: &str) {
        write_git(&format!(
            "case \"$*\" in {pattern}) {hang};; *) exec \"$KINANA_REAL_GIT\" \"$@\";; esac"
        ));
    }

    fn asked() -> Vec<String> {
        let log = fs::read_to_string(fake().join("log")).unwrap_or_default();
        log.lines().map(str::to_owned).collect()
    }

    fn alive(pid: &str) -> bool {
        let mut ps = Command::new("/bin/ps");
        let output = ps.args(["-o", "stat=", "-p", pid]).output().unwrap();
        // A zombie of ours would be listed too: it was not waited for.
        !output.stdout.is_empty()
    }

    /// Every process that hung is gone; one left behind by a parent that had
    /// ended cannot be found, and the test ends it.
    fn none_left(hang: &str) {
        let pids = fs::read_to_string(fake().join("pids")).unwrap();
        assert!(!pids.is_empty());
        for pid in pids.lines() {
            if hang.ends_with("exit 0") {
                Command::new("/bin/kill").arg(pid).status().unwrap();
                continue;
            }
            // One below Git is waited for by the system, a moment later.
            let start = Instant::now();
            while alive(pid) && start.elapsed() < Duration::from_secs(5) {
                std::thread::sleep(Duration::from_millis(20));
            }
            assert!(!alive(pid), "{hang}: {pid} still runs");
        }
        let own = std::process::id().to_string();
        let mut ps = Command::new("/bin/ps");
        let table = ps.args(["-A", "-o", "ppid=,stat="]).output().unwrap();
        let table = String::from_utf8(table.stdout).unwrap();
        let zombies = table.lines().filter(|line| {
            let mut fields = line.split_whitespace();
            fields.next() == Some(&own) && fields.next().is_some_and(|stat| stat.starts_with('Z'))
        });
        assert_eq!(zombies.count(), 0, "{hang}: not waited for");
    }

    /// True inside the process where the test runs.
    fn in_child(name: &str) -> bool {
        if std::env::var_os("KINANA_FAKE").is_some() {
            return true;
        }
        let folder = std::env::temp_dir()
            .canonicalize()
            .unwrap()
            .join(format!("kinana-silent-{name}-{}", std::process::id()));
        fs::create_dir_all(folder.join("bin")).unwrap();
        let mut child = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", &format!("gitlog::silent_git_tests::{name}")])
            .arg("--nocapture")
            .env("KINANA_FAKE", &folder)
            .env("KINANA_REAL_GIT", crate::executables::git(&[]).unwrap())
            .env("PATH", folder.join("bin"))
            .spawn()
            .unwrap();
        let start = Instant::now();
        let status = loop {
            if let Some(status) = child.try_wait().unwrap() {
                break Some(status);
            }
            if start.elapsed() > TEST_LIMIT {
                let _ = child.kill();
                let _ = child.wait();
                break None;
            }
            std::thread::sleep(Duration::from_millis(20));
        };
        // Whatever a failed test left.
        for pid in fs::read_to_string(folder.join("pids"))
            .unwrap_or_default()
            .lines()
        {
            if status.is_none_or(|status| !status.success()) {
                let _ = Command::new("/bin/kill").args(["-KILL", pid]).status();
            }
        }
        let _ = fs::remove_dir_all(&folder);
        assert!(status.expect("the test took too long").success());
        false
    }

    fn git(root: &Path, arguments: &[&str]) {
        let output = command_with(
            Path::new(&std::env::var_os("KINANA_REAL_GIT").unwrap()),
            root,
        )
        .args(["-c", "user.name=Test", "-c", "user.email=test@example.com"])
        .args(arguments)
        .output()
        .unwrap();
        assert!(output.status.success(), "{arguments:?}: {output:?}");
    }

    /// A repository with an `origin` and one automatic approval.
    fn repository(name: &str) -> PathBuf {
        let root = fake().join(name);
        fs::create_dir_all(root.join("meta")).unwrap();
        git(&root, &["init", "--quiet", "--template="]);
        let origin = format!("https://example.com/{name}.git");
        git(&root, &["remote", "add", "origin", &origin]);
        fs::write(
            root.join("meta/skill.toml"),
            "[description]\napproved_at = \"2026-12-01T10:00:00Z\"\n",
        )
        .unwrap();
        git(&root, &["add", "meta"]);
        let subject = format!("{AUTOMATIC_APPROVAL_SUBJECT}1 clean skill: skill");
        git(&root, &["commit", "--quiet", "-m", &subject]);
        root
    }

    fn timed<T>(work: impl FnOnce() -> T) -> (T, Duration) {
        let start = Instant::now();
        (work(), start.elapsed())
    }

    #[test]
    fn a_silent_git_makes_the_approval_history_an_error_that_is_not_kept() {
        if !in_child("a_silent_git_makes_the_approval_history_an_error_that_is_not_kept") {
            return;
        }
        let root = repository("vault");
        let ask = |only| approval_times_within(&root, only, HISTORY);
        // Each command of the path, in the order it starts them.
        let commands = [
            ("*' config '*", &HANGS[..1]),
            ("*--is-inside-work-tree*", &HANGS[..1]),
            ("*' log '*", &HANGS[..]),
            ("*' cat-file '*", &HANGS[..]),
        ];
        for (index, (command, hangs)) in commands.iter().enumerate() {
            for (when, hang) in *hangs {
                hang_on(command, hang);
                let only = (index % 2 == 0).then_some("skill");
                let (answer, took) = timed(|| ask(only));
                let error = answer.expect_err(when);
                assert_eq!(error.code, "GIT_ERROR", "{command} {when}");
                assert!(error.message.contains("did not respond"), "{error}");
                assert!(took >= SILENCE && took < SOON, "{when}: {took:?}");
                assert_eq!(asked().len(), index + 1, "no retry");
                none_left(hang);
                assert!(last_approval_times().is_none(), "{command} {when}");
            }
        }
        hang_on("nothing", "");
        let known = ask(None).unwrap();
        assert_eq!(known["skill"].len(), 1);
        assert!(last_approval_times().is_some());
        // A known answer needs no Git, but another Git is another state.
        hang_on("*", "exec_sleep");
        assert_eq!(ask(None).unwrap_err().code, "GIT_ERROR");
    }

    #[test]
    fn a_git_that_goes_on_writing_is_not_cut_off() {
        if !in_child("a_git_that_goes_on_writing_is_not_cut_off") {
            return;
        }
        let root = repository("vault");
        hang_on(
            "*' log '*",
            "for n in 1 2 3 4 5 6 7 8 9 10 11 12 13; do printf '\\000Other\\n'; /bin/sleep 0.5; done; \
             exec \"$KINANA_REAL_GIT\" \"$@\"",
        );
        let (times, took) = timed(|| approval_times_within(&root, None, HISTORY));
        assert_eq!(times.unwrap()["skill"].len(), 1);
        assert!(took > SILENCE * 2 - Duration::from_millis(100), "{took:?}");
    }

    /// The object list is longer than a pipe holds, and Git never reads it.
    #[test]
    fn a_git_that_does_not_read_its_input_is_ended() {
        if !in_child("a_git_that_does_not_read_its_input_is_ended") {
            return;
        }
        write_git("exec_sleep");
        let mut command = Command::new(fake().join("bin/git"));
        let input = "x".repeat(4 * 1024 * 1024);
        let (answer, took) = timed(|| answered(&mut command, Some(input), SILENCE));
        assert_eq!(answer.unwrap_err().code, "GIT_ERROR");
        assert!(took < SOON, "{took:?}");
        none_left("");
    }

    /// Git suspends Kinana for longer than the limit, as a computer that
    /// sleeps does, and answers a moment after it goes on.
    #[test]
    fn time_spent_suspended_is_not_silence() {
        if !in_child("time_spent_suspended_is_not_silence") {
            return;
        }
        write_git(
            "/bin/kill -STOP $PPID; /bin/sleep 4; /bin/kill -CONT $PPID; \
             /bin/sleep 0.3; echo answer",
        );
        let mut command = Command::new(fake().join("bin/git"));
        let (answer, took) = timed(|| answered(&mut command, None, SILENCE));
        assert_eq!(answer.unwrap().stdout, b"answer\n");
        assert!(took > SILENCE + Duration::from_millis(500), "{took:?}");
    }

    /// Children started while the others are looked up would be left behind
    /// by a Git that was not suspended first.
    #[test]
    fn a_git_that_goes_on_starting_children_leaves_none() {
        if !in_child("a_git_that_goes_on_starting_children_leaves_none") {
            return;
        }
        for _ in 0..3 {
            write_git("n=0; while [ $n -lt 600 ]; do sleep_below; n=$((n + 1)); done; wait");
            let mut command = Command::new(fake().join("bin/git"));
            let running = Running::default();
            std::thread::scope(|scope| {
                let answer = scope.spawn(|| running.output(&mut command, None, SOON));
                let started = || fs::read_to_string(fake().join("pids")).unwrap_or_default();
                while started().lines().count() < 20 && !answer.is_finished() {
                    std::thread::sleep(Duration::from_millis(1));
                }
                running.stop();
                assert!(matches!(answer.join().unwrap(), Err(Unanswered::Stopped)));
            });
            none_left("");
        }
    }

    #[test]
    fn a_silent_repository_gives_no_hint_and_the_others_keep_theirs() {
        if !in_child("a_silent_repository_gives_no_hint_and_the_others_keep_theirs") {
            return;
        }
        // Two folders in one repository: a failed Git would be run again.
        let names = ["silent", "fine", "good"];
        let paths = names
            .iter()
            .flat_map(|name| {
                let root = repository(name);
                ["a", "b"].map(|skill| {
                    let path = root.join(skill);
                    fs::create_dir(&path).unwrap();
                    path
                })
            })
            .collect::<Vec<_>>();
        let commands = [
            ("config", &HANGS[..]),
            ("rev-parse HEAD", &HANGS[..1]),
            ("--show-toplevel", &HANGS[..1]),
        ];
        for (index, (command, hangs)) in commands.iter().enumerate() {
            for (when, hang) in *hangs {
                hang_on(&format!("*/silent*'{command}'*"), hang);
                let (hints, took) =
                    timed(|| remote_hints_within(&paths, &[], &|| Ok(()), SILENCE).unwrap());
                assert!(took < SOON, "{command} {when}: {took:?}");
                for (path, hint) in paths.iter().zip(&hints) {
                    let silent = path.starts_with(fake().join("silent"));
                    assert_eq!(hint.url.is_none(), silent, "{command} {when} {path:?}");
                    assert_eq!(hint.commit.is_none(), silent, "{command} {when} {path:?}");
                }
                let asked = asked();
                let of_silent = asked.iter().filter(|asked| asked.contains("/silent"));
                assert_eq!(of_silent.count(), index + 1, "no retry: {asked:?}");
                none_left(hang);
            }
        }
    }

    #[test]
    fn many_silent_repositories_are_ended_side_by_side() {
        if !in_child("many_silent_repositories_are_ended_side_by_side") {
            return;
        }
        let paths = (0..HINT_WORKERS * 2)
            .map(|index| repository(&format!("r{index}")))
            .collect::<Vec<_>>();
        hang_on("*", "exec_sleep");
        let (hints, took) =
            timed(|| remote_hints_within(&paths, &[], &|| Ok(()), SILENCE).unwrap());
        assert!(hints.iter().all(|hint| hint.url.is_none()));
        assert_eq!(asked().len(), paths.len());
        let workers = std::thread::available_parallelism().map_or(1, usize::from);
        let rounds = paths.len().div_ceil(workers.min(HINT_WORKERS)) as u32;
        assert!(took < SILENCE * rounds + SOON, "{took:?}");
        none_left("");
    }

    /// With the real limit: only the cancelling can end these in time.
    #[test]
    fn cancelling_ends_a_silent_git_at_once() {
        if !in_child("cancelling_ends_a_silent_git_at_once") {
            return;
        }
        let paths = [repository("one"), repository("two")];
        for (when, hang) in HANGS {
            hang_on("*", hang);
            let cancelled = Cell::new(None);
            let error = remote_hints_excluding(&paths, &[], &|| {
                let pids = fs::read_to_string(fake().join("pids")).unwrap_or_default();
                if pids.lines().count() < paths.len() {
                    return Ok(());
                }
                // Long enough for the output to be closed too.
                std::thread::sleep(Duration::from_millis(200));
                cancelled.set(Some(Instant::now()));
                Err(Error::new("CANCELLED", "stop"))
            })
            .unwrap_err();
            assert_eq!(error.code, "CANCELLED", "{when}");
            let took = cancelled.get().unwrap().elapsed();
            assert!(took < HINT_SILENCE / 3, "{when}: {took:?}");
            none_left(hang);
        }
    }
}
