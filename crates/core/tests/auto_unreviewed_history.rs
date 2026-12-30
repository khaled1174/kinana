//! KIN-27 item 5: whether one skill's active description was approved
//! automatically and not reviewed since, and how many Git processes that
//! answer takes. The window asks it on every skill the user opens.
#![cfg(unix)]
mod support;
use kinana_core::{ImportOptions, edit, gitlog, import, review, vault::Vault};
use std::{
    fs,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::Command,
};

const AUTOMATIC: &str = "2026-12-01T10:00:00Z";
const BY_HAND: &str = "2026-12-02T10:00:00Z";
const IDS: [&str; 6] = [
    "automatic",
    "kept",
    "manual",
    "original",
    "returned",
    "undated",
];

struct Fixture {
    root: PathBuf,
    vault: Vault,
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

impl Fixture {
    fn new() -> Self {
        let root = support::temp_dir().unwrap();
        let vault = Vault::new(root.join("vault"), root.join("index.db"));
        vault.init(false).unwrap();
        for id in IDS {
            let source = root.join(id);
            fs::create_dir(&source).unwrap();
            fs::write(
                source.join("SKILL.md"),
                format!("---\nname: {id}\ndescription: Read {id} data\n---\n# Read\n"),
            )
            .unwrap();
            import::add(
                &vault,
                source.to_str().unwrap(),
                &root.join("scratch"),
                &ImportOptions::default(),
            )
            .unwrap();
        }
        let f = Self { root, vault };
        // One automatic approval of several skills, then decisions by hand.
        for id in ["automatic", "kept", "returned", "undated"] {
            f.describe(id, "improved", Some(AUTOMATIC));
        }
        f.commit(&format!(
            "{}4 skills that are not risky: automatic, kept, returned, undated",
            gitlog::AUTOMATIC_APPROVAL_SUBJECT
        ));
        f.describe("kept", "improved", Some(BY_HAND));
        // The time an automatic approval gave to other skills, never to it.
        f.describe("manual", "improved", Some(AUTOMATIC));
        f.describe("returned", "original", Some(AUTOMATIC));
        f.describe("undated", "improved", None);
        f.commit("Review descriptions");
        f
    }

    fn describe(&self, id: &str, active: &str, approved_at: Option<&str>) {
        let path = self.vault.root.join(format!("meta/{id}.toml"));
        let mut value: toml::Table = fs::read_to_string(&path).unwrap().parse().unwrap();
        let description = value["description"].as_table_mut().unwrap();
        description.insert("active".into(), active.into());
        description.insert("improved".into(), "Read the data".into());
        match approved_at {
            Some(at) => description.insert("approved_at".into(), at.into()),
            None => description.remove("approved_at"),
        };
        fs::write(path, toml::to_string(&value).unwrap()).unwrap();
    }

    fn commit(&self, message: &str) {
        gitlog::commit(&self.vault.root, message).unwrap();
    }

    /// The answer as it was computed before the history became optional and
    /// limited to one skill: every automatic approval of the whole vault.
    fn whole_history_answer(&self, id: &str) -> bool {
        let metadata = edit::read_metadata(&self.vault, id).unwrap();
        let times = gitlog::automatic_approval_times(&self.vault.root).unwrap();
        review::is_auto_unreviewed(&metadata.description, times.get(id))
    }

    /// Asks about `id` in a child process whose only Git records each start
    /// and then runs `script`. Returns the answer and the Git subcommands.
    fn ask(&self, id: &str, script: &str) -> (String, Vec<String>) {
        let bin = self.root.join("bin");
        let _ = fs::create_dir(&bin);
        let git = bin.join("git");
        fs::write(
            &git,
            format!("#!/bin/sh\nprintf '%s\\n' \"$*\" >> \"$KINANA_GIT_LOG\"\n{script}\n"),
        )
        .unwrap();
        fs::set_permissions(&git, fs::Permissions::from_mode(0o755)).unwrap();
        let (log, answer) = (self.root.join("git.log"), self.root.join("answer"));
        fs::write(&log, "").unwrap();
        let output = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "ask_child", "--nocapture"])
            .env("PATH", &bin)
            .env("KINANA_REAL_GIT", real_git())
            .env("KINANA_GIT_LOG", &log)
            .env("KINANA_ASK_ROOT", &self.vault.root)
            .env("KINANA_ASK_INDEX", &self.vault.index_path)
            .env("KINANA_ASK_ID", id)
            .env("KINANA_ASK_ANSWER", &answer)
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
        let started = fs::read_to_string(&log)
            .unwrap()
            .lines()
            .map(|line| {
                ["config --file", "rev-parse", "log --fixed", "cat-file"]
                    .into_iter()
                    .find(|name| line.contains(name))
                    .unwrap_or(line)
                    .to_owned()
            })
            .collect();
        (fs::read_to_string(answer).unwrap(), started)
    }
}

fn real_git() -> PathBuf {
    std::env::split_paths(&std::env::var_os("PATH").unwrap())
        .map(|path| path.join("git"))
        .find(|path| path.is_file())
        .unwrap()
}

const REAL: &str = "exec \"$KINANA_REAL_GIT\" \"$@\"";

// Run by `Fixture::ask` with a child-only PATH; inactive in the ordinary run.
#[test]
fn ask_child() {
    let Some(root) = std::env::var_os("KINANA_ASK_ROOT") else {
        return;
    };
    let index = std::env::var_os("KINANA_ASK_INDEX").unwrap();
    let vault = Vault::new(root.into(), index.into());
    let id = std::env::var("KINANA_ASK_ID").unwrap();
    let answer = match review::auto_approved_unreviewed(&vault, &id) {
        Ok(answer) => answer.to_string(),
        Err(error) => error.code,
    };
    fs::write(std::env::var_os("KINANA_ASK_ANSWER").unwrap(), answer).unwrap();
}

#[test]
fn one_skill_gets_the_answer_of_the_whole_history() {
    let f = Fixture::new();
    for id in IDS {
        let answer = review::auto_approved_unreviewed(&f.vault, id).unwrap();
        assert_eq!(answer, f.whole_history_answer(id), "{id}");
        assert_eq!(answer, id == "automatic", "{id}");
    }
    // Automatic again after a decision by hand, and an older approval time
    // that came back: both are in the history.
    f.describe("kept", "improved", Some("2026-12-03T10:00:00Z"));
    f.commit(&format!(
        "{}1 skill that is not risky: kept",
        gitlog::AUTOMATIC_APPROVAL_SUBJECT
    ));
    assert!(review::auto_approved_unreviewed(&f.vault, "kept").unwrap());
    f.describe("kept", "improved", Some(AUTOMATIC));
    for id in IDS {
        assert_eq!(
            review::auto_approved_unreviewed(&f.vault, id).unwrap(),
            f.whole_history_answer(id),
            "{id}"
        );
    }
}

/// A merge that keeps the other side's metadata: the automatic approval is
/// only on the merged branch. Limiting Git's walk to the skill's own file
/// would drop that branch and lose the approval.
#[test]
fn an_approval_on_a_merged_branch_is_found_as_in_the_whole_history() {
    let f = Fixture::new();
    let git = |args: &[&str]| run_git(&f.vault.root, args);
    let main = git(&["branch", "--show-current"]);
    git(&["checkout", "-q", "-b", "side"]);
    f.describe("manual", "improved", Some("2026-12-04T10:00:00Z"));
    f.describe("original", "improved", Some("2026-12-04T10:00:00Z"));
    f.commit(&format!(
        "{}2 skills that are not risky: manual, original",
        gitlog::AUTOMATIC_APPROVAL_SUBJECT
    ));
    git(&["checkout", "-q", &main]);
    f.describe("kept", "improved", Some("2026-12-05T10:00:00Z"));
    f.commit("Review descriptions");
    git(&["merge", "-q", "--no-commit", "--no-ff", "side"]);
    git(&["checkout", "-q", "HEAD", "--", "meta/manual.toml"]);
    git(&["commit", "-q", "-m", "Merge"]);
    f.describe("manual", "improved", Some("2026-12-04T10:00:00Z"));
    assert!(f.whole_history_answer("manual"));
    for id in IDS {
        assert_eq!(
            review::auto_approved_unreviewed(&f.vault, id).unwrap(),
            f.whole_history_answer(id),
            "{id}"
        );
    }
}

fn run_git(root: &Path, args: &[&str]) -> String {
    let output = Command::new(real_git())
        .args(["-c", "user.name=Test", "-c", "user.email=test@localhost"])
        .args([
            "-c",
            "commit.gpgsign=false",
            "-c",
            "core.hooksPath=/dev/null",
        ])
        .arg("-C")
        .arg(root)
        .args(args)
        .output()
        .unwrap();
    assert!(output.status.success(), "{args:?}: {output:?}");
    String::from_utf8(output.stdout).unwrap().trim().to_owned()
}

#[test]
fn git_starts_only_when_the_history_can_change_the_answer() {
    let f = Fixture::new();
    let opened = ["config --file", "rev-parse", "log --fixed"];
    for id in ["original", "returned", "undated"] {
        assert_eq!(f.ask(id, REAL), ("false".into(), vec![]), "{id}");
    }
    let (answer, started) = f.ask("automatic", REAL);
    assert_eq!(answer, "true");
    assert_eq!(started, [&opened[..], &["cat-file"]].concat());
    // `manual` has no automatic approval, so no object is read for it.
    let (answer, started) = f.ask("manual", REAL);
    assert_eq!(answer, "false");
    assert_eq!(started, opened);
}

#[test]
fn a_git_failure_is_returned_only_for_a_skill_that_needs_the_history() {
    let f = Fixture::new();
    let broken = "echo broken >&2; exit 1";
    assert_eq!(f.ask("original", broken), ("false".into(), vec![]));
    assert_eq!(f.ask("automatic", broken).0, "GIT_ERROR");
    fs::write(
        f.vault.root.join(".git/HEAD"),
        "ref: refs/heads/no-such-branch\n",
    )
    .unwrap();
    assert_eq!(f.ask("original", REAL).0, "false");
    assert_eq!(f.ask("automatic", REAL).0, "GIT_ERROR");
    // A refused repository is refused before Git's history is read.
    fs::write(f.vault.root.join(".git/commondir"), "/elsewhere\n").unwrap();
    assert_eq!(f.ask("original", REAL).0, "false");
    assert_eq!(f.ask("automatic", REAL).0, "GIT_UNSAFE_REPOSITORY");
    // The metadata itself is still read and checked first.
    fs::write(f.vault.root.join("meta/original.toml"), "not toml = = ").unwrap();
    assert_eq!(
        review::auto_approved_unreviewed(&f.vault, "original")
            .unwrap_err()
            .code,
        edit::read_metadata(&f.vault, "original").unwrap_err().code
    );
    assert!(review::auto_approved_unreviewed(&f.vault, "../meta/automatic").is_err());
}
