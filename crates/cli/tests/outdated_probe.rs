//! `kinana outdated` asks each repository for its reference's commit and
//! downloads only what may differ. Every scenario runs twice: as it is, and
//! with a remote that lists nothing, so every group is downloaded and
//! compared as before the question existed. Both reports must be the same.
#![cfg(unix)]
#[allow(dead_code)]
mod support;
use kinana_core::{gitlog, hash, import::ImportControl, source_updates, vault::Vault};
use serde_json::Value;
use std::{
    fs,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::Command,
};
use support::Sandbox;

/// Serves `https://github.com/fixture/<name>.git` from `<root>/upstreams` and
/// logs the start and end of each network operation. Real git may open no
/// network at all, so whatever this misses fails. `<root>/behaviour/<name>`
/// makes a repository misbehave.
const FAKE_GIT: &str = r#"#!/usr/bin/python3
import json,os,subprocess,sys,time
args=sys.argv[1:]
root=os.environ['PROBE_FIXTURE']
os.environ['GIT_ALLOW_PROTOCOL']='file'
prefix='https://github.com/fixture/'
names=[x[len(prefix):-4] for x in args if x.startswith(prefix)]
if not names:
 if 'log' in args and os.path.exists(root+'/behaviour/history'):
  with open(root+'/history.pid','w') as out:out.write(str(os.getpid()))
  os.execv('/bin/sleep',['sleep','300'])
 os.execv('/usr/bin/git',['git']+args)
name=names[0]
operation=[x for x in args if x in ('clone','fetch','ls-remote')][0]
def log(event):
 with open(root+'/network.jsonl','a') as out:out.write(json.dumps({'event':event,'operation':operation,'repository':name,'pid':os.getpid()})+'\n')
log('start')
if operation=='ls-remote':os.environ['GIT_TRACE_PACKET']=root+'/packets'
def behaviour(name):
 try:return open(root+'/behaviour/'+name).read()
 except OSError:return ''
mode=behaviour(name)
if mode=='hang':time.sleep(600)
if mode=='auth':
 log('end');sys.exit("fatal: could not read Username for 'https://github.com': terminal prompts disabled")
if mode=='drop' and operation=='fetch':
 log('end');sys.exit('fatal: early EOF')
if behaviour('every')=='wait':time.sleep(0.4)
if mode=='late' and operation=='ls-remote':
 while not os.path.exists(root+'/history.pid'):time.sleep(0.02)
if operation=='ls-remote' and os.environ.get('PROBE_LISTS_NOTHING'):
 log('end');sys.exit(0)
args=[root+'/upstreams/'+name if x.startswith(prefix) else x for x in args]
status=subprocess.run(['/usr/bin/git']+args).returncode
log('end')
sys.exit(status)
"#;

struct Fixture {
    s: Sandbox,
}

impl Fixture {
    fn new(repositories: &[&str]) -> Self {
        let s = Sandbox::new();
        s.initialize();
        for folder in ["upstreams", "behaviour", "bin"] {
            fs::create_dir(s.root.join(folder)).unwrap();
        }
        let fake = s.root.join("bin/git");
        fs::write(&fake, FAKE_GIT).unwrap();
        chmod(&fake, 0o700);
        let f = Self { s };
        for name in repositories {
            let repo = f.repo(name);
            fs::create_dir(&repo).unwrap();
            git(&repo, &["init", "-q", "--template=", "-b", "main"]);
            for part in ["a", "b", "c"] {
                let id = format!("{name}-{part}");
                let skill = repo.join("skills").join(&id);
                fs::create_dir_all(skill.join("assets")).unwrap();
                fs::write(
                    skill.join("SKILL.md"),
                    format!("---\nname: {id}\ndescription: The {id} skill\n---\nRead this.\n"),
                )
                .unwrap();
                fs::write(skill.join("assets/run.sh"), "echo run\n").unwrap();
                chmod(&skill.join("assets/run.sh"), 0o755);
            }
            f.commit(name, "first");
            git(&repo, &["tag", "light"]);
            git(&repo, &["tag", "-a", "-m", "annotated", "annotated"]);
            f.kinana(
                &[
                    "add",
                    &format!("https://github.com/fixture/{name}/tree/main/skills"),
                    "--all",
                ],
                &[],
                0,
            );
        }
        f.forget_operations();
        f
    }

    fn repo(&self, name: &str) -> PathBuf {
        self.s.root.join("upstreams").join(name)
    }

    fn commit(&self, name: &str, message: &str) {
        git(&self.repo(name), &["add", "--all"]);
        git(&self.repo(name), &["commit", "-qm", message]);
    }

    /// A commit that changes the first skill of the repository only.
    fn advance(&self, name: &str) {
        let file = self
            .repo(name)
            .join(format!("skills/{name}-a/assets/new.txt"));
        fs::write(file, "new\n").unwrap();
        self.commit(name, "second");
    }

    fn behave(&self, name: &str, mode: &str) {
        fs::write(self.s.root.join("behaviour").join(name), mode).unwrap();
    }

    fn skill(&self, id: &str) -> PathBuf {
        self.s.vault.join("skills").join(id)
    }

    fn edit_meta(&self, id: &str, edit: impl FnOnce(&mut toml::Value)) {
        let path = self.s.vault.join(format!("meta/{id}.toml"));
        let mut meta: toml::Value = toml::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        edit(&mut meta);
        fs::write(&path, toml::to_string_pretty(&meta).unwrap()).unwrap();
    }

    /// Rewrites one line of a skill's metadata and commits it, as a user
    /// with an editor and Git could.
    fn set_source(&self, id: &str, key: &str, value: &str) {
        self.edit_meta(id, |meta| {
            meta["source"][key] = toml::Value::String(value.into());
        });
        gitlog::commit_paths(
            &self.s.vault.canonicalize().unwrap(),
            "Edit the source",
            &[format!("meta/{id}.toml").into()],
        )
        .unwrap();
    }

    fn path(&self) -> std::ffi::OsString {
        std::env::join_paths([self.s.root.join("bin"), "/usr/bin".into(), "/bin".into()]).unwrap()
    }

    fn kinana(&self, args: &[&str], environment: &[(&str, &str)], exit: i32) -> Value {
        let output = Command::new("/bin/sh")
            .args(["-c", "umask \"$PROBE_UMASK\"; exec \"$@\"", "sh"])
            .arg(env!("CARGO_BIN_EXE_kinana"))
            .arg("--vault")
            .arg(&self.s.vault)
            .arg("--json")
            .args(args)
            .env("HOME", &self.s.home)
            .env("PATH", self.path())
            .env("PROBE_FIXTURE", &self.s.root)
            .env("PROBE_UMASK", "022")
            .envs(environment.iter().copied())
            .output()
            .unwrap();
        assert_eq!(
            output.status.code(),
            Some(exit),
            "{args:?}: {} {}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        serde_json::from_slice(&output.stdout).unwrap()
    }

    fn forget_operations(&self) {
        fs::write(self.s.root.join("network.jsonl"), "").unwrap();
    }

    fn log(&self) -> Vec<Value> {
        fs::read_to_string(self.s.root.join("network.jsonl"))
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect()
    }

    /// How many times each operation started: `(ls-remote, fetch)`.
    fn operations(&self) -> (usize, usize) {
        let count = |operation: &str| {
            self.log()
                .iter()
                .filter(|line| line["event"] == "start" && line["operation"] == operation)
                .count()
        };
        (count("ls-remote"), count("fetch"))
    }

    /// The report, the same as one made by downloading every group, and the
    /// operations it took.
    fn outdated_with(
        &self,
        environment: &[(&str, &str)],
        exit: i32,
    ) -> (Vec<(String, String)>, (usize, usize)) {
        self.forget_operations();
        let report = self.kinana(&["outdated"], environment, exit);
        let operations = self.operations();
        let mut everything = environment.to_vec();
        everything.push(("PROBE_LISTS_NOTHING", "1"));
        assert_eq!(report, self.kinana(&["outdated"], &everything, exit));
        assert!(!self.s.home.join(".kinana/updates").exists());
        let items = report["items"].as_array().unwrap();
        let text = |item: &Value, key: &str| item[key].as_str().unwrap().to_owned();
        (
            items
                .iter()
                .map(|item| (text(item, "id"), text(item, "reason_code")))
                .collect(),
            operations,
        )
    }

    /// Runs `test` again in a child process with the fake git on its PATH.
    fn cancel_in_child(&self, test: &str, variable: &str) {
        let output = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", test, "--nocapture"])
            .env(variable, &self.s.root)
            .env("PROBE_FIXTURE", &self.s.root)
            .env("HOME", &self.s.home)
            .env("PATH", self.path())
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
    }

    fn outdated(&self, exit: i32) -> (Vec<(String, String)>, (usize, usize)) {
        self.outdated_with(&[], exit)
    }
}

fn chmod(path: &Path, mode: u32) {
    fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
}

fn git(root: &Path, args: &[&str]) -> String {
    let output = Command::new("/usr/bin/git")
        .arg("-C")
        .arg(root)
        .args(["-c", "core.hooksPath=/dev/null"])
        .args(["-c", "user.name=Fixture", "-c", "user.email=test@localhost"])
        .args(args)
        .output()
        .unwrap();
    assert!(output.status.success(), "{args:?}: {output:?}");
    String::from_utf8(output.stdout).unwrap().trim().into()
}

fn codes(items: &[(String, String)]) -> Vec<&str> {
    items.iter().map(|(_, code)| code.as_str()).collect()
}

const SAME: &str = "SOURCE_UNCHANGED";
const ADVANCED: &str = "SOURCE_ADVANCED";
const OUTDATED: &str = "SOURCE_OUTDATED";

#[test]
fn an_unchanged_group_is_asked_once_and_not_downloaded() {
    let f = Fixture::new(&["one"]);
    let (items, operations) = f.outdated(0);
    assert_eq!(codes(&items), [SAME; 3]);
    assert_eq!(operations, (1, 0));
    // The group still counts as checked.
    let report = f.kinana(&["outdated"], &[], 0);
    assert_eq!(report["groups_fetched"], 1);
    assert_eq!(report["complete"], true);

    f.advance("one");
    let (items, operations) = f.outdated(0);
    assert_eq!(codes(&items), [OUTDATED, ADVANCED, ADVANCED]);
    assert_eq!(operations, (1, 1));
}

#[test]
fn branches_tags_the_default_and_fixed_commits_resolve_as_the_download_does() {
    let f = Fixture::new(&["one"]);
    let first = git(&f.repo("one"), &["rev-parse", "HEAD"]);
    for (id, kind, reference) in [
        ("one-a", "tag", "light"),
        ("one-b", "tag", "annotated"),
        ("one-c", "default", "HEAD"),
    ] {
        f.set_source(id, "tracking_kind", kind);
        f.set_source(id, "tracking_ref", reference);
    }
    let (items, operations) = f.outdated(0);
    assert_eq!(codes(&items), [SAME; 3]);
    assert_eq!(operations, (3, 0));
    f.advance("one");
    let (items, operations) = f.outdated(0);
    assert_eq!(codes(&items), [SAME, SAME, ADVANCED]);
    assert_eq!(operations, (3, 1));

    // A remote does not list commits: a fixed one is always downloaded.
    f.set_source("one-c", "tracking_kind", "commit");
    f.set_source("one-c", "tracking_ref", &first);
    let (items, operations) = f.outdated(0);
    assert_eq!(codes(&items), [SAME; 3]);
    assert_eq!(operations, (2, 1));

    // Both tags move.
    git(&f.repo("one"), &["tag", "-f", "light"]);
    git(
        &f.repo("one"),
        &["tag", "-f", "-a", "-m", "moved", "annotated"],
    );
    let (items, operations) = f.outdated(0);
    assert_eq!(codes(&items), [OUTDATED, ADVANCED, SAME]);
    assert_eq!(operations, (2, 3));
}

#[test]
fn a_longer_reference_with_the_same_ending_is_not_taken_for_the_tracked_one() {
    let f = Fixture::new(&["one"]);
    let first = git(&f.repo("one"), &["rev-parse", "HEAD"]);
    f.advance("one");
    git(
        &f.repo("one"),
        &["update-ref", "refs/heads/a/refs/heads/main", &first],
    );
    let (items, operations) = f.outdated(0);
    assert_eq!(codes(&items), [OUTDATED, ADVANCED, ADVANCED]);
    assert_eq!(operations, (1, 1));
}

#[test]
fn one_member_with_another_recorded_commit_downloads_the_group_once() {
    let f = Fixture::new(&["one"]);
    f.advance("one");
    let preview = f.kinana(&["update", "one-a"], &[], 2);
    let token = preview["preview_token"].as_str().unwrap();
    f.kinana(&["update", "one-a", "--confirm", token], &[], 0);
    let (items, operations) = f.outdated(0);
    assert_eq!(codes(&items), [SAME, ADVANCED, ADVANCED]);
    assert_eq!(operations, (1, 1));
}

#[test]
fn deleted_missing_private_and_dropped_sources_fail_alone_and_in_order() {
    let f = Fixture::new(&["fine", "gone", "lost", "auth", "drop"]);
    git(&f.repo("gone"), &["checkout", "-q", "--detach"]);
    git(&f.repo("gone"), &["branch", "-D", "main"]);
    fs::remove_dir_all(f.repo("lost")).unwrap();
    f.behave("auth", "auth");
    f.advance("drop");
    f.behave("drop", "drop");
    let (items, operations) = f.outdated(1);
    let expected = [
        ("auth", "SOURCE_GIT_ERROR"),
        ("drop", "SOURCE_GIT_ERROR"),
        ("fine", SAME),
        ("gone", "SOURCE_GIT_ERROR"),
        ("lost", "SOURCE_GIT_ERROR"),
    ];
    let expected = expected
        .iter()
        .flat_map(|(name, code)| {
            ["a", "b", "c"].map(|part| (format!("{name}-{part}"), code.to_string()))
        })
        .collect::<Vec<_>>();
    assert_eq!(items, expected);
    // A repository that refuses the question is not asked again.
    assert_eq!(operations, (5, 2));
    let report = f.kinana(&["outdated"], &[], 1);
    assert_eq!(report["groups_fetched"], 5);
    assert_eq!(report["complete"], false);
}

/// Metadata records no permissions, so equal commits and equal bytes do not
/// prove the skill is unchanged.
#[test]
fn a_local_permission_change_still_shows_as_outdated() {
    let f = Fixture::new(&["one"]);
    let text = f.skill("one-a").join("SKILL.md");
    let script = f.skill("one-b").join("assets/run.sh");
    let folder = f.skill("one-c").join("assets");
    for (path, changed, original) in [
        (&text, 0o755, 0o644),
        (&text, 0o600, 0o644),
        (&script, 0o644, 0o755),
        (&script, 0o700, 0o755),
        (&folder, 0o700, 0o755),
    ] {
        assert_eq!(
            fs::metadata(path).unwrap().permissions().mode() & 0o777,
            original
        );
        chmod(path, changed);
        let (items, operations) = f.outdated(0);
        assert_eq!(
            codes(&items).iter().filter(|c| **c == OUTDATED).count(),
            1,
            "{} {changed:o}",
            path.display()
        );
        assert_eq!(operations, (1, 1));
        chmod(path, original);
        assert_eq!(f.outdated(0).1, (1, 0));
    }

    // Committed to the vault by hand, together with the metadata.
    chmod(&script, 0o644);
    let meta = f.s.vault.join("meta/one-b.toml");
    let edited = fs::read_to_string(&meta).unwrap() + "\n# note\n";
    fs::write(&meta, edited).unwrap();
    git(&f.s.vault, &["commit", "-qam", "By hand"]);
    let (items, operations) = f.outdated(0);
    assert_eq!(codes(&items), [SAME, OUTDATED, SAME]);
    assert_eq!(operations, (1, 1));
}

#[test]
fn another_umask_is_compared_by_download() {
    let f = Fixture::new(&["one"]);
    let (items, operations) = f.outdated_with(&[("PROBE_UMASK", "077")], 0);
    assert_eq!(codes(&items), [OUTDATED; 3]);
    assert_eq!(operations, (1, 1));
}

#[test]
fn damaged_local_state_is_never_reported_as_unchanged() {
    let f = Fixture::new(&["one"]);
    let script = f.skill("one-a").join("assets/run.sh");
    fs::write(&script, "echo edited\n").unwrap();
    let (items, operations) = f.outdated(1);
    assert_eq!(codes(&items), ["SOURCE_HASH_MISMATCH", SAME, SAME]);
    assert_eq!(operations, (1, 1));
    fs::write(&script, "echo run\n").unwrap();

    f.set_source("one-a", "subpath", "../outside");
    let (items, operations) = f.outdated(1);
    assert_eq!(codes(&items), ["INVALID_SOURCE_SUBPATH", SAME, SAME]);
    assert_eq!(operations, (1, 1));
    f.set_source("one-a", "subpath", "skills/one-a");
    assert_eq!(f.outdated(0).1, (1, 0));

    // A history cut short cannot show who changed a permission.
    fs::write(
        f.s.vault.join(".git/shallow"),
        git(&f.s.vault, &["rev-parse", "HEAD"]) + "\n",
    )
    .unwrap();
    let (items, operations) = f.outdated(0);
    assert_eq!(codes(&items), [SAME; 3]);
    assert_eq!(operations, (1, 1));
}

/// Git fetches the objects a partial clone lacks when a command needs them.
/// Checking for updates must not, from the vault's own remote or any other.
#[test]
fn a_vault_without_all_its_objects_is_compared_by_download() {
    let f = Fixture::new(&["one"]);
    // Gives the imported metadata a later version, so a clone lacks the first.
    let meta = f.s.vault.join("meta/one-a.toml");
    let text = fs::read_to_string(&meta).unwrap();
    fs::write(&meta, format!("{text}\n# A note.\n")).unwrap();
    git(&f.s.vault, &["commit", "-qam", "Edit"]);
    let remote = f.s.root.join("vault-remote");
    fs::rename(&f.s.vault, &remote).unwrap();
    git(&remote, &["config", "uploadpack.allowFilter", "true"]);
    let url = format!("file://{}", remote.display());
    let vault = f.s.vault.to_str().unwrap();
    git(
        &f.s.root,
        &[
            "clone",
            "-q",
            "--template=",
            "--filter=blob:none",
            &url,
            vault,
        ],
    );
    let objects = || git(&f.s.vault, &["count-objects", "-v"]);
    let before = objects();
    let (items, operations) = f.outdated(0);
    assert_eq!(codes(&items), [SAME; 3]);
    assert_eq!(operations, (1, 1));
    assert_eq!(objects(), before);
}

/// Kinana 0.10 and older let the source's `.gitattributes` change the bytes
/// it imported, so the same commit and the recorded bytes prove nothing.
/// UTF-7 leaves plain ASCII: the bytes do not show that they were converted.
#[test]
fn skills_imported_before_exact_checkouts_are_compared_by_download() {
    let f = Fixture::new(&["one"]);
    let upstream = f.repo("one");
    fs::write(
        upstream.join(".gitattributes"),
        "skills/one-a/SKILL.md text eol=crlf\n*.txt text working-tree-encoding=UTF-7\n",
    )
    .unwrap();
    // Written as Git keeps it, without the encoding rule.
    let note = upstream.join("skills/one-b/assets/note.txt");
    fs::write(&note, "caf+AOk-\n").unwrap();
    f.commit("one", "attributes");
    let commit = git(&upstream, &["rev-parse", "HEAD"]);

    // What the old version wrote: a checkout that follows the attributes.
    let old = f.s.root.join("old");
    git(
        &f.s.root,
        &["clone", "-q", "--template=", "upstreams/one", "old"],
    );
    for part in ["a", "b", "c"] {
        let id = format!("one-{part}");
        fs::remove_dir_all(f.skill(&id)).unwrap();
        let copied = Command::new("/bin/cp")
            .arg("-Rp")
            .arg(old.join("skills").join(&id))
            .arg(f.skill(&id))
            .status();
        assert!(copied.unwrap().success());
        f.edit_meta(&id, |meta| {
            meta["source"]["commit"] = toml::Value::String(commit.clone());
            meta["content_hash"] =
                toml::Value::String(hash::hash_directory(&f.skill(&id)).unwrap());
            meta["audit"]["rules_version"] = toml::Value::Integer(7);
        });
    }
    let text = fs::read(f.skill("one-a").join("SKILL.md")).unwrap();
    assert!(text.windows(2).any(|pair| pair == b"\r\n"));
    let note = fs::read(f.skill("one-b").join("assets/note.txt")).unwrap();
    assert!(note.is_ascii());
    let vault = &f.s.vault;
    git(vault, &["add", "--all"]);
    git(
        vault,
        &["commit", "-q", "--amend", "--no-edit", "--allow-empty"],
    );
    assert!(git(vault, &["log", "-1", "--format=%s"]).starts_with("Import 3 skill(s)"));

    let (items, operations) = f.outdated(0);
    assert_eq!(codes(&items), [OUTDATED, OUTDATED, SAME]);
    assert_eq!(operations, (1, 1));
    // A later audit renews the rules version, not the files.
    for part in ["a", "b", "c"] {
        f.edit_meta(&format!("one-{part}"), |meta| {
            meta["audit"]["rules_version"] = toml::Value::Integer(8);
        });
    }
    git(vault, &["commit", "-qam", "Audit"]);
    let (items, operations) = f.outdated(0);
    assert_eq!(codes(&items), [OUTDATED, OUTDATED, SAME]);
    assert_eq!(operations, (1, 1));
}

/// Metadata edited by hand still matches the remote's commit, but it is not
/// what an import or an update recorded.
#[test]
fn a_source_edited_by_hand_is_compared_by_download() {
    let f = Fixture::new(&["one"]);
    f.set_source("one-b", "subpath", "skills/renamed");
    let (items, operations) = f.outdated(1);
    assert_eq!(codes(&items), [SAME, "SOURCE_PATH_MISSING", SAME]);
    assert_eq!(operations, (1, 1));
    f.set_source("one-b", "subpath", "skills/one-b");
    assert_eq!(f.outdated(0).1, (1, 0));

    f.advance("one");
    let commit = git(&f.repo("one"), &["rev-parse", "HEAD"]);
    for part in ["a", "b", "c"] {
        f.set_source(&format!("one-{part}"), "commit", &commit);
    }
    let (items, operations) = f.outdated(0);
    assert_eq!(codes(&items), [OUTDATED, SAME, SAME]);
    assert_eq!(operations, (1, 1));
}

#[test]
fn a_script_added_again_without_its_permission_shows_as_outdated() {
    let f = Fixture::new(&["one"]);
    let script = f.skill("one-b").join("assets/run.sh");
    fs::remove_file(&script).unwrap();
    git(&f.s.vault, &["commit", "-qam", "Remove"]);
    fs::write(&script, "echo run\n").unwrap();
    git(&f.s.vault, &["add", "skills"]);
    git(&f.s.vault, &["commit", "-qm", "Add again"]);
    let (items, operations) = f.outdated(0);
    assert_eq!(codes(&items), [SAME, OUTDATED, SAME]);
    assert_eq!(operations, (1, 1));
}

/// GitHub keeps a reference for every pull request ever made.
#[test]
fn the_remote_lists_only_references_of_the_asked_kind() {
    let f = Fixture::new(&["one"]);
    let commit = git(&f.repo("one"), &["rev-parse", "HEAD"]);
    for number in 0..20 {
        let name = format!("refs/pull/{number}/head");
        git(&f.repo("one"), &["update-ref", &name, &commit]);
    }
    let packets = f.s.root.join("packets");
    for (kind, reference) in [("branch", "main"), ("tag", "annotated")] {
        for part in ["a", "b", "c"] {
            f.set_source(&format!("one-{part}"), "tracking_kind", kind);
            f.set_source(&format!("one-{part}"), "tracking_ref", reference);
        }
        let _ = fs::remove_file(&packets);
        let (items, operations) = f.outdated(0);
        assert_eq!(codes(&items), [SAME; 3], "{kind}");
        assert_eq!(operations, (1, 0), "{kind}");
        let packets = fs::read_to_string(&packets).unwrap();
        assert!(packets.contains(&format!("/{reference}")), "{packets}");
        assert!(!packets.contains("refs/pull/"), "{kind}: {packets}");
    }
}

/// The question runs in a repository of its own: a repository above the
/// state folder (a home folder kept in Git) must not configure it.
#[test]
fn a_repository_above_the_state_folder_does_not_configure_the_question() {
    let f = Fixture::new(&["one"]);
    git(&f.s.home, &["init", "-q", "--template="]);
    git(
        &f.s.home,
        &[
            "config",
            "url./nowhere/.insteadOf",
            &format!("{}/", f.s.root.join("upstreams").display()),
        ],
    );
    let (items, operations) = f.outdated(0);
    assert_eq!(codes(&items), [SAME; 3]);
    assert_eq!(operations, (1, 0));
}

fn names(count: usize) -> Vec<String> {
    (0..count).map(|number| format!("r{number:02}")).collect()
}

#[test]
fn at_most_eight_groups_run_at_once_and_the_order_stays() {
    let names = names(12);
    let f = Fixture::new(&names.iter().map(String::as_str).collect::<Vec<_>>());
    f.advance("r03");
    f.advance("r11");
    f.behave("every", "wait");
    f.forget_operations();
    let report = f.kinana(&["outdated"], &[], 0);
    assert_eq!(f.operations(), (12, 2));
    let (mut running, mut most) = (0_i32, 0);
    for line in f.log() {
        running += if line["event"] == "start" { 1 } else { -1 };
        most = most.max(running);
    }
    assert!((2..=8).contains(&most), "{most} at once");
    let items = report["items"].as_array().unwrap();
    let ids = items
        .iter()
        .map(|item| item["id"].as_str().unwrap().to_owned())
        .collect::<Vec<_>>();
    let expected = names
        .iter()
        .flat_map(|name| ["a", "b", "c"].map(|part| format!("{name}-{part}")))
        .collect::<Vec<_>>();
    assert_eq!(ids, expected);
    for item in items {
        let id = item["id"].as_str().unwrap();
        let expected = match id {
            "r03-a" | "r11-a" => "outdated",
            _ if id.starts_with("r03") || id.starts_with("r11") => "source_advanced",
            _ => "unchanged",
        };
        assert_eq!(item["status"], expected, "{id}");
    }
}

/// `ImportControl` is the desktop's cancel button, so this calls the core
/// itself, in a child copy of this test with the fake git on its PATH.
#[test]
fn cancelling_stops_every_running_group_and_starts_no_other() {
    const CHILD: &str = "PROBE_CANCEL_CHILD";
    if let Some(root) = std::env::var_os(CHILD) {
        return cancel_while_silent(Path::new(&root));
    }
    let names = names(12);
    let f = Fixture::new(&names.iter().map(String::as_str).collect::<Vec<_>>());
    for name in &names {
        f.behave(name, "hang");
    }
    f.cancel_in_child(
        "cancelling_stops_every_running_group_and_starts_no_other",
        CHILD,
    );
    let log = f.log();
    assert_eq!(log.len(), 8, "{log:?}");
    for line in log {
        assert!(!running(&line["pid"].to_string()), "{line} still runs");
    }
    assert!(!f.s.home.join(".kinana/updates").exists());
}

/// One group reads the vault's history for all. Meanwhile the others start
/// their downloads, and cancelling stops the reading too.
#[test]
fn reading_a_long_history_holds_up_neither_downloads_nor_cancelling() {
    const CHILD: &str = "PROBE_HISTORY_CHILD";
    if let Some(root) = std::env::var_os(CHILD) {
        let root = Path::new(&root);
        return cancel_when(root, || {
            root.join("history.pid").exists()
                && fs::read_to_string(root.join("network.jsonl"))
                    .unwrap()
                    .lines()
                    .any(|line| line.contains("end") && line.contains("\"fetch\""))
        });
    }
    let f = Fixture::new(&["changed", "same"]);
    f.advance("changed");
    // It answers after the history is being read.
    f.behave("changed", "late");
    f.behave("history", "hang");
    f.cancel_in_child(
        "reading_a_long_history_holds_up_neither_downloads_nor_cancelling",
        CHILD,
    );
    let history = fs::read_to_string(f.s.root.join("history.pid")).unwrap();
    assert!(!running(&history), "the history is still being read");
    assert!(!f.s.home.join(".kinana/updates").exists());
}

fn running(pid: &str) -> bool {
    Command::new("/bin/kill")
        .args(["-0", pid])
        .output()
        .unwrap()
        .status
        .success()
}

fn cancel_while_silent(root: &Path) {
    cancel_when(root, || {
        let log = fs::read_to_string(root.join("network.jsonl")).unwrap();
        log.lines().count() == 8
    });
}

/// Runs in a child process, which ends itself when a step takes too long: a
/// panic would wait for the stuck threads.
fn cancel_when(root: &Path, ready: impl Fn() -> bool) {
    let vault = Vault::new(root.join("vault"), root.join("home/.kinana/index-v2.db"));
    let control = ImportControl::default();
    let wait = |step: &str, seconds: u64, done: &dyn Fn() -> bool| {
        let started = std::time::Instant::now();
        while !done() {
            if started.elapsed() > std::time::Duration::from_secs(seconds) {
                eprintln!("{step} took longer than {seconds} seconds");
                std::process::exit(1);
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
    };
    std::thread::scope(|scope| {
        let check = scope.spawn(|| source_updates::outdated(&vault, Some(&control)));
        wait("starting", 60, &|| ready() || check.is_finished());
        assert!(!check.is_finished(), "{:?}", check.join());
        assert_eq!(control.progress(), "fetching");
        assert!(control.cancel());
        wait("cancelling", 15, &|| check.is_finished());
        assert_eq!(check.join().unwrap().unwrap_err().code, "CANCELLED");
    });
}
