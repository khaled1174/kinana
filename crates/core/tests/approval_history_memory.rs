//! KIN-27 item 5: the window asks for the vault's automatic approvals at every
//! search, filter and click. The answer is kept in memory while nothing inside
//! `.git` changes; these tests compare it with a fresh reading after each way
//! the history can change, and count the Git processes.
#![cfg(unix)]
mod support;
use kinana_core::{
    ImportOptions, catalog,
    gitlog::{self, AUTOMATIC_APPROVAL_SUBJECT},
    import,
    vault::Vault,
};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    os::unix::{
        fs::{PermissionsExt, symlink},
        net::UnixListener,
    },
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, Instant},
};

type Answer = Result<BTreeMap<String, BTreeSet<String>>, String>;

const IDS: [&str; 2] = ["reader", "writer"];

/// Runs the test `name` in a process of its own, where the only Git records
/// each start (the memory and PATH belong to the process). True inside it.
fn in_child(name: &str) -> bool {
    if std::env::var_os("KINANA_GIT_LOG").is_some() {
        return true;
    }
    let root = support::temp_dir().unwrap();
    let bin = root.join("bin");
    fs::create_dir(&bin).unwrap();
    let git = bin.join("git");
    fs::write(
        &git,
        "#!/bin/sh\nprintf '%s\\n' \"$*\" >> \"$KINANA_GIT_LOG\"\n\
         \"$KINANA_REAL_GIT\" \"$@\" || exit\n\
         case \"$*\" in *' log '*) if [ -f \"$KINANA_AFTER_LOG\" ]; then\n\
         /bin/sh \"$KINANA_AFTER_LOG\"; fi;; esac\n",
    )
    .unwrap();
    fs::set_permissions(&git, fs::Permissions::from_mode(0o755)).unwrap();
    let mut child = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", name, "--nocapture"])
        .env("PATH", &bin)
        .env("KINANA_REAL_GIT", real_git())
        .env("KINANA_GIT_LOG", root.join("git.log"))
        .env("KINANA_AFTER_LOG", root.join("after-log"))
        .env("KINANA_ROOT", &root)
        .stdin(Stdio::null())
        .spawn()
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(180);
    let status = loop {
        if let Some(status) = child.try_wait().unwrap() {
            break Some(status);
        }
        if Instant::now() > deadline {
            let _ = child.kill();
            let _ = child.wait();
            break None;
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    let _ = fs::remove_dir_all(&root);
    assert!(status.expect("the test took too long").success());
    false
}

fn real_git() -> PathBuf {
    if let Some(git) = std::env::var_os("KINANA_REAL_GIT") {
        return git.into();
    }
    kinana_core::executables::git(&[]).unwrap()
}

fn root() -> PathBuf {
    std::env::var_os("KINANA_ROOT").unwrap().into()
}

/// The Git processes `ask` started, and its answer.
fn counted<T>(ask: impl FnOnce() -> T) -> (T, usize) {
    let log = std::env::var_os("KINANA_GIT_LOG").unwrap();
    fs::write(&log, "").unwrap();
    let answer = ask();
    (answer, fs::read_to_string(&log).unwrap().lines().count())
}

fn vault(name: &str) -> Vault {
    let vault = Vault::new(root().join(name), root().join(format!("{name}.db")));
    vault.init(false).unwrap();
    for id in IDS {
        let source = root().join(format!("{name}-{id}"));
        fs::create_dir(&source).unwrap();
        fs::write(
            source.join("SKILL.md"),
            format!("---\nname: {id}\ndescription: Read {id} data\n---\n# Read\n"),
        )
        .unwrap();
        import::add(
            &vault,
            source.to_str().unwrap(),
            &root().join("scratch"),
            &ImportOptions::default(),
        )
        .unwrap();
    }
    approve(&vault, "reader", "2026-12-01T10:00:00Z");
    vault
}

/// An automatic approval of `id` at `at`, committed as Kinana commits it.
fn approve(vault: &Vault, id: &str, at: &str) {
    let path = vault.root.join(format!("meta/{id}.toml"));
    let mut value: toml::Table = fs::read_to_string(&path).unwrap().parse().unwrap();
    let description = value["description"].as_table_mut().unwrap();
    description.insert("active".into(), "improved".into());
    description.insert("improved".into(), "Read the data".into());
    description.insert("approved_at".into(), at.into());
    fs::write(path, toml::to_string(&value).unwrap()).unwrap();
    let message = format!("{AUTOMATIC_APPROVAL_SUBJECT}1 skill that is not risky: {id}");
    gitlog::commit(&vault.root, &message).unwrap();
}

fn git(vault: &Vault, args: &[&str]) -> String {
    let output = Command::new(real_git())
        .args(["-c", "user.name=Test", "-c", "user.email=test@localhost"])
        .args(["-c", "commit.gpgsign=false", "-c", "gc.auto=0"])
        .args(["-c", "maintenance.auto=false"])
        .arg("-C")
        .arg(&vault.root)
        .args(args)
        .output()
        .unwrap();
    assert!(output.status.success(), "{args:?}: {output:?}");
    String::from_utf8(output.stdout).unwrap().trim().to_owned()
}

fn ask(vault: &Vault) -> Answer {
    gitlog::automatic_approval_times(&vault.root).map_err(|error| error.code)
}

/// The answer read from Git: any change inside `.git` makes it ask again.
fn fresh(vault: &Vault) -> Answer {
    let marker = vault.root.join(".git/asked-again");
    fs::write(&marker, "").unwrap();
    let (answer, started) = counted(|| ask(vault));
    fs::remove_file(marker).unwrap();
    assert!(started > 0);
    answer
}

/// The answer now equals a fresh one, and is then given again without Git.
fn check(vault: &Vault, step: &str) -> BTreeMap<String, BTreeSet<String>> {
    let now = ask(vault);
    assert_eq!(now, fresh(vault), "{step}");
    assert_eq!(ask(vault), now, "{step}");
    assert_eq!(counted(|| ask(vault)), (now.clone(), 0), "{step}");
    now.unwrap()
}

#[test]
fn asking_again_starts_no_git() {
    if !in_child("asking_again_starts_no_git") {
        return;
    }
    let vault = vault("vault");
    let list = || catalog::list(&vault, &Default::default()).unwrap();
    let (first, started) = counted(list);
    assert_eq!(started, 4);
    let marked = |list: &catalog::CatalogReport| {
        let marked = list.items.iter().filter(|i| i.auto_approved_unreviewed);
        marked.map(|i| i.skill.id.clone()).collect::<Vec<_>>()
    };
    assert_eq!(marked(&first), ["reader"]);
    for _ in 0..3 {
        let (again, started) = counted(list);
        assert_eq!((marked(&again), started), (marked(&first), 0));
    }
    let click = || kinana_core::review::auto_approved_unreviewed(&vault, "reader").unwrap();
    assert_eq!(counted(click), (true, 0));
}

#[test]
fn every_way_the_history_moves_is_seen() {
    if !in_child("every_way_the_history_moves_is_seen") {
        return;
    }
    let vault = vault("vault");
    let count = |step: &str| {
        check(&vault, step)
            .values()
            .map(BTreeSet::len)
            .sum::<usize>()
    };
    assert_eq!(count("start"), 1);
    let start = git(&vault, &["rev-parse", "HEAD"]);
    let main = git(&vault, &["branch", "--show-current"]);
    approve(&vault, "writer", "2026-12-02T10:00:00Z");
    assert_eq!(count("an approval"), 2);
    vault.undo(false).unwrap();
    // The approval stays in the history an undo adds to.
    assert_eq!(count("undo"), 2);
    git(&vault, &["pack-refs", "--all"]);
    assert_eq!(count("packed refs"), 2);
    git(&vault, &["repack", "-adq"]);
    assert_eq!(count("packed objects"), 2);
    approve(&vault, "writer", "2026-12-03T10:00:00Z");
    assert_eq!(count("an approval over packed refs"), 3);
    git(&vault, &["reset", "-q", "--hard", &start]);
    assert_eq!(count("reset"), 1);
    git(&vault, &["checkout", "-q", "-b", "side"]);
    approve(&vault, "writer", "2026-12-04T10:00:00Z");
    assert_eq!(count("a branch"), 2);
    git(&vault, &["checkout", "-q", &main]);
    assert_eq!(count("back"), 1);
    git(&vault, &["merge", "-q", "--no-ff", "-m", "Merge", "side"]);
    assert_eq!(count("merge"), 2);
    git(&vault, &["checkout", "-q", "--detach", &start]);
    assert_eq!(count("detached"), 1);
    // The branch moves with no commit written and HEAD's own file unchanged.
    git(&vault, &["checkout", "-q", &main]);
    assert_eq!(count("main again"), 2);
    git(
        &vault,
        &["update-ref", &format!("refs/heads/{main}"), &start],
    );
    assert_eq!(count("a moved branch file"), 1);
}

#[test]
fn a_known_answer_is_refused_whenever_a_fresh_one_would_be() {
    if !in_child("a_known_answer_is_refused_whenever_a_fresh_one_would_be") {
        return;
    }
    let vault = vault("vault");
    let dir = vault.root.join(".git");
    let known = check(&vault, "start");
    // `break_it` runs on a warm memory; `mend` puts back what it changed.
    let refused = |what: &str, code: &str, break_it: &dyn Fn(), mend: &dyn Fn()| {
        assert_eq!(ask(&vault), Ok(known.clone()), "before {what}");
        assert_eq!(counted(|| ask(&vault)).1, 0, "before {what}");
        break_it();
        assert_eq!(ask(&vault), Err(code.to_owned()), "{what}");
        assert_eq!(ask(&vault), Err(code.to_owned()), "{what}, again");
        mend();
        assert_eq!(ask(&vault), Ok(known.clone()), "after {what}");
    };
    fs::create_dir_all(dir.join("objects/info")).unwrap();
    fs::create_dir_all(dir.join("info")).unwrap();
    for (name, code) in [
        ("MERGE_HEAD", "GIT_BUSY"),
        ("CHERRY_PICK_HEAD", "GIT_BUSY"),
        ("REVERT_HEAD", "GIT_BUSY"),
        ("rebase-apply", "GIT_BUSY"),
        ("rebase-merge", "GIT_BUSY"),
        ("sequencer", "GIT_BUSY"),
        ("index.lock", "GIT_BUSY"),
        ("HEAD.lock", "GIT_BUSY"),
        ("commondir", "GIT_UNSAFE_REPOSITORY"),
        ("config.worktree", "GIT_UNSAFE_REPOSITORY"),
        ("objects/info/alternates", "GIT_UNSAFE_REPOSITORY"),
        ("objects/info/http-alternates", "GIT_UNSAFE_REPOSITORY"),
    ] {
        let path = dir.join(name);
        refused(
            name,
            code,
            &|| fs::write(&path, "/elsewhere\n").unwrap(),
            &|| fs::remove_file(&path).unwrap(),
        );
    }
    for deep in ["planted", "objects/planted", "refs/heads/planted"] {
        let path = dir.join(deep);
        refused(
            deep,
            "GIT_UNSAFE_REPOSITORY",
            &|| symlink("/elsewhere", &path).unwrap(),
            &|| fs::remove_file(&path).unwrap(),
        );
    }
    let socket = dir.join("socket");
    refused(
        "a socket",
        "GIT_UNSAFE_REPOSITORY",
        &|| drop(UnixListener::bind(&socket).unwrap()),
        &|| fs::remove_file(&socket).unwrap(),
    );
    // A file whose content is replaced keeps its name and its length.
    let head = git(&vault, &["rev-parse", "HEAD"]);
    let object = dir.join("objects").join(&head[..2]).join(&head[2..]);
    for (what, path, code) in [
        ("config", dir.join("config"), "GIT_ERROR"),
        ("a damaged object", object.clone(), "GIT_ERROR"),
        ("HEAD", dir.join("HEAD"), "GIT_ERROR"),
    ] {
        let kept = fs::read(&path).unwrap();
        let put = |bytes: &[u8]| {
            fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();
            fs::write(&path, bytes).unwrap();
        };
        refused(what, code, &|| put(&vec![b'['; kept.len()]), &|| put(&kept));
    }
    let away = root().join("away");
    for (what, path, code) in [
        ("a missing object", &object, "GIT_ERROR"),
        ("missing objects", &dir.join("objects"), "GIT_ERROR"),
        ("missing refs", &dir.join("refs"), "GIT_ERROR"),
    ] {
        refused(what, code, &|| fs::rename(path, &away).unwrap(), &|| {
            fs::rename(&away, path).unwrap()
        });
    }
    refused(
        "a linked .git",
        "GIT_UNSAFE_REPOSITORY",
        &|| {
            fs::rename(&dir, &away).unwrap();
            symlink(&away, &dir).unwrap();
        },
        &|| {
            fs::remove_file(&dir).unwrap();
            fs::rename(&away, &dir).unwrap();
        },
    );
    refused(
        "a .git file naming another repository",
        "GIT_UNSAFE_REPOSITORY",
        &|| {
            fs::rename(&dir, &away).unwrap();
            fs::write(&dir, format!("gitdir: {}\n", away.display())).unwrap();
        },
        &|| {
            fs::remove_file(&dir).unwrap();
            fs::rename(&away, &dir).unwrap();
        },
    );
    let program = root().join("bin/git");
    refused(
        "a broken Git",
        "GIT_ERROR",
        &|| {
            fs::rename(&program, &away).unwrap();
            fs::write(&program, "#!/bin/sh\nexit 1\n").unwrap();
            fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).unwrap();
        },
        &|| fs::rename(&away, &program).unwrap(),
    );
}

#[test]
fn a_vault_put_in_place_of_another_and_two_vaults_keep_their_own_answers() {
    if !in_child("a_vault_put_in_place_of_another_and_two_vaults_keep_their_own_answers") {
        return;
    }
    let (one, two) = (vault("one"), vault("two"));
    approve(&two, "writer", "2026-12-02T10:00:00Z");
    let (first, second) = (check(&one, "one"), check(&two, "two"));
    assert_ne!(first, second);
    for _ in 0..2 {
        assert_eq!(ask(&one), Ok(first.clone()));
        assert_eq!(ask(&two), Ok(second.clone()));
    }
    let away = root().join("away");
    assert_eq!(ask(&one), Ok(first.clone()));
    fs::rename(&one.root, &away).unwrap();
    assert!(ask(&one).is_err());
    fs::rename(&two.root, &one.root).unwrap();
    assert_eq!(check(&one, "replaced"), second);
    fs::remove_dir_all(&one.root).unwrap();
    fs::rename(&away, &one.root).unwrap();
    assert_eq!(check(&one, "put back"), first);
}

/// A commit that lands after Git listed the history: the answer given is the
/// older one, as before, and the next question must not get it again.
#[test]
fn a_commit_during_the_reading_is_seen_by_the_next_question() {
    if !in_child("a_commit_during_the_reading_is_seen_by_the_next_question") {
        return;
    }
    let vault = vault("vault");
    let old = check(&vault, "start");
    git(&vault, &["checkout", "-q", "-b", "side"]);
    approve(&vault, "writer", "2026-12-02T10:00:00Z");
    let new = check(&vault, "one more");
    let commit = git(&vault, &["rev-parse", "HEAD"]);
    git(&vault, &["reset", "-q", "--hard", "HEAD~1"]);
    let script = PathBuf::from(std::env::var_os("KINANA_AFTER_LOG").unwrap());
    let quoted = |path: &Path| format!("'{}'", path.display());
    fs::write(
        &script,
        format!(
            "{} -C {} update-ref refs/heads/side {commit}\n",
            quoted(&real_git()),
            quoted(&vault.root)
        ),
    )
    .unwrap();
    assert_eq!(ask(&vault), Ok(old));
    fs::remove_file(script).unwrap();
    assert_eq!(counted(|| ask(&vault)), (Ok(new), 4));
}
