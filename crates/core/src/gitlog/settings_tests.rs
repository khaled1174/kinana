//! A vault's or a scanned folder's own Git settings start no program.
//! The programs named here only record, inside the test folder, that they ran.
use super::*;
use std::os::unix::fs::PermissionsExt;

static NEXT: AtomicUsize = AtomicUsize::new(0);

struct Lab {
    folder: PathBuf,
    root: PathBuf,
}

impl Drop for Lab {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.folder);
    }
}

const SIGNATURES: [&str; 3] = ["PGP SIGNATURE", "SSH SIGNATURE", "SIGNED MESSAGE"];

impl Lab {
    /// A vault that came from elsewhere: tracked attributes name drivers for
    /// every file, `.git/info/attributes` is absent, the history holds an
    /// automatic approval, an import and signed commits.
    fn new() -> Self {
        let folder = std::env::temp_dir().canonicalize().unwrap().join(format!(
            "kinana-git-settings-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let root = folder.join("vault");
        for name in ["skills/one", "meta", "bundles"] {
            fs::create_dir_all(root.join(name)).unwrap();
        }
        let lab = Self { folder, root };
        lab.write("box.toml", "version = 1\n");
        lab.write(".gitignore", "dist/\n");
        lab.write(".gitattributes", "* diff=mark filter=mark merge=mark\n");
        lab.git(&["init", "--quiet", "--template="]);
        lab.commit("Initialize");
        lab.write("skills/one/SKILL.md", "first\n");
        lab.write("meta/one.toml", "id = \"one\"\ncontent_hash = \"a\"\n");
        lab.commit("Import 1 skill(s); record discovered locations");
        lab.write(
            "meta/one.toml",
            "id = \"one\"\ncontent_hash = \"a\"\n[description]\napproved_at = \"then\"\n",
        );
        lab.commit(&format!("{AUTOMATIC_APPROVAL_SUBJECT}1 skill"));
        for kind in SIGNATURES {
            lab.write("meta/one.toml", &format!("id = \"one\" # {kind}\n"));
            lab.commit("Change");
            lab.sign(kind);
        }
        lab
    }

    fn write(&self, path: &str, text: &str) {
        fs::write(self.root.join(path), text).unwrap();
    }

    fn git(&self, arguments: &[&str]) -> String {
        let output = command_with(&crate::executables::git(&[]).unwrap(), &self.root)
            .args(["-c", "user.name=Test", "-c", "user.email=test@example.com"])
            .args(arguments)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "git {arguments:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8(output.stdout).unwrap().trim().to_owned()
    }

    fn commit(&self, message: &str) {
        self.git(&["add", "--all"]);
        self.git(&["commit", "--quiet", "-m", message]);
    }

    /// Replaces the last commit with the same one carrying a signature.
    fn sign(&self, kind: &str) {
        let commit = self.git(&["cat-file", "commit", "HEAD"]);
        let (headers, message) = commit.split_once("\n\n").unwrap();
        let file = self.folder.join("commit");
        fs::write(
            &file,
            format!("{headers}\ngpgsig -----BEGIN {kind}-----\n \n AAAA\n -----END {kind}-----\n\n{message}\n"),
        )
        .unwrap();
        let id = self.git(&["hash-object", "-t", "commit", "-w", file.to_str().unwrap()]);
        self.git(&["update-ref", "HEAD", &id]);
    }

    /// A program that records its name and fails.
    fn program(&self, name: &str) -> String {
        let path = self.folder.join(name);
        let ran = self.folder.join(format!("ran-{name}"));
        fs::write(
            &path,
            format!("#!/bin/sh\n: > '{}'\nexit 1\n", ran.display()),
        )
        .unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o700)).unwrap();
        path.to_str().unwrap().to_owned()
    }

    fn configure(&self, text: &str) {
        let mut file = OpenOptions::new()
            .append(true)
            .open(self.root.join(".git/config"))
            .unwrap();
        file.write_all(text.as_bytes()).unwrap();
    }

    /// The programs that ran since the last call.
    fn ran(&self) -> Vec<String> {
        let mut names = fs::read_dir(&self.folder)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .filter(|name| name.starts_with("ran-"))
            .collect::<Vec<_>>();
        names.sort();
        for name in &names {
            fs::remove_file(self.folder.join(name)).unwrap();
        }
        names
    }

    /// Every operation that starts Git in a vault, and the scan's reader.
    fn everything(&self) -> Vec<(&'static str, Result<()>, Vec<String>)> {
        let root = &self.root;
        let head = head(root).unwrap_or_default();
        let one = [PathBuf::from("skills/one/SKILL.md")];
        let repair = |restore_files| {
            let worktree = self.folder.join("worktree");
            let _ = fs::remove_dir_all(&worktree);
            fs::create_dir(&worktree)?;
            let index = self.folder.join("index");
            fs::copy(root.join(".git/index"), &index)?;
            prepare_repair(
                root,
                &worktree,
                &index,
                &head,
                &["skills/one/SKILL.md".into()],
                restore_files,
            )
        };
        type Step<'a> = (&'static str, Box<dyn Fn() -> Result<()> + 'a>);
        let steps: Vec<Step> = vec![
            (
                "scan hint",
                Box::new(|| {
                    remote_hint(&root.join("skills/one"));
                    Ok(())
                }),
            ),
            ("verify", Box::new(|| verify_repository(root))),
            ("head", Box::new(|| super::head(root).map(drop))),
            ("ensure_clean", Box::new(|| ensure_clean(root))),
            (
                "uncommitted (clean)",
                Box::new(|| uncommitted(root).map(drop)),
            ),
            ("undo dry run", Box::new(|| undo(root, true).map(drop))),
            (
                "history_records_locations",
                Box::new(|| history_records_locations(root).map(drop)),
            ),
            (
                "automatic_approval_times",
                Box::new(|| automatic_approval_times(root).map(drop)),
            ),
            (
                "automatic_approval_times_of",
                Box::new(|| automatic_approval_times_of(root, "one").map(drop)),
            ),
            (
                "imported",
                Box::new(|| imported(root, &|| Ok(())).map(drop)),
            ),
            (
                "commits_touching",
                Box::new(|| commits_touching(root, None, "meta/one.toml").map(drop)),
            ),
            (
                "changed_since",
                Box::new(|| changed_since(root, "HEAD~1", &["meta".into()]).map(drop)),
            ),
            (
                "file_at",
                Box::new(|| file_at(root, "HEAD~3", "meta/one.toml").map(drop)),
            ),
            (
                "stored files",
                Box::new(|| {
                    let mut files = StoredFiles::head(root);
                    files.read("meta/one.toml")?;
                    files.finish()
                }),
            ),
            (
                "tracked_under",
                Box::new(|| tracked_under(root, "skills").map(drop)),
            ),
            (
                "untracked_finder_files",
                Box::new(|| untracked_finder_files(root).map(drop)),
            ),
            (
                "skills_added_by_head",
                Box::new(|| skills_added_by_head(root).map(drop)),
            ),
            (
                "configured_remote",
                Box::new(|| configured_remote(root).map(drop)),
            ),
            (
                "configure_remote",
                Box::new(|| configure_remote(root, "https://example.com/skills")),
            ),
            ("repair index", Box::new(|| repair(false))),
            ("repair files", Box::new(|| repair(true))),
            (
                "commit_paths",
                Box::new(|| {
                    self.write("skills/one/SKILL.md", "second\n");
                    commit_paths(root, "Edit", &one)
                }),
            ),
            ("undo", Box::new(|| undo(root, false).map(drop))),
            (
                "uncommitted (changed)",
                Box::new(|| {
                    self.write("skills/one/SKILL.md", "third\n");
                    uncommitted(root).map(drop)
                }),
            ),
            ("unstage_paths", Box::new(|| unstage_paths(root, &one))),
            ("unstage_managed", Box::new(|| unstage_managed(root))),
            ("commit", Box::new(|| commit(root, "Edit again"))),
            ("init again", Box::new(|| init(root))),
        ];
        steps
            .into_iter()
            .map(|(name, step)| {
                let guard = root.join(".git/info/attributes");
                if guard.exists() {
                    fs::remove_file(guard).unwrap();
                }
                let result = step();
                (name, result, self.ran())
            })
            .collect()
    }

    /// A partial clone whose remote `origin` has this configuration, without
    /// the metadata `revision` holds.
    fn lose_metadata(&self, revision: &str, origin: &str) {
        let blob = self.git(&["rev-parse", &format!("{revision}:meta/one.toml")]);
        fs::remove_file(
            self.root
                .join(".git/objects")
                .join(&blob[..2])
                .join(&blob[2..]),
        )
        .unwrap();
        self.configure(&format!(
            "[extensions]\npartialClone = origin\n[remote \"origin\"]\npromisor = true\n{origin}"
        ));
    }
}

const EVENTS: [&str; 9] = [
    "pre-commit",
    "prepare-commit-msg",
    "commit-msg",
    "post-commit",
    "post-rewrite",
    "post-index-change",
    "reference-transaction",
    "post-checkout",
    "pre-auto-gc",
];

/// Whether each operation still works, and no program ran.
fn nothing_runs(lab: &Lab) {
    let done = lab.everything();
    let ran = done
        .iter()
        .filter(|(_, _, ran)| !ran.is_empty())
        .map(|(operation, _, ran)| (operation, ran))
        .collect::<Vec<_>>();
    assert!(ran.is_empty(), "{ran:?}");
    for (operation, result, _) in &done {
        assert!(result.is_ok(), "{operation}: {result:?}");
    }
}

#[test]
fn hooks_a_vault_configures_never_run() {
    let lab = Lab::new();
    let folder = lab.root.join(".git/hooks");
    fs::create_dir_all(&folder).unwrap();
    let mut config = format!("[core]\nhooksPath = {}\n", folder.display());
    for event in EVENTS {
        fs::copy(lab.program(&format!("file-{event}")), folder.join(event)).unwrap();
        // A name may hold capitals, spaces, dots and equals signs.
        config += &format!(
            "[hook \"My.{event} = 1\"]\nevent = {event}\nenabled = true\ncommand = {}\n",
            lab.program(event)
        );
    }
    lab.configure(&config);
    nothing_runs(&lab);
}

#[test]
fn drivers_and_signature_programs_a_vault_names_never_run() {
    let lab = Lab::new();
    let program = |name: &str| lab.program(name);
    lab.configure(&format!(
        "[user]\nname = Ordinary User\nsigningKey = key\n\
         [core]\nfsmonitor = {}\neditor = {}\npager = {}\n\
         [filter \"mark\"]\nclean = {}\nsmudge = {}\nrequired = true\n\
         [filter \"lfs\"]\nprocess = {}\nrequired = true\n\
         [diff]\nexternal = {}\n[diff \"mark\"]\ncommand = {}\ntextconv = {}\n\
         [merge]\ndefault = mark\n[merge \"mark\"]\ndriver = {}\n\
         [log]\nshowSignature = true\n[commit]\ngpgSign = true\n[gpg]\nprogram = {}\n\
         [gpg \"ssh\"]\nprogram = {}\nallowedSignersFile = /dev/null\n\
         [gpg \"x509\"]\nprogram = {}\n",
        program("fsmonitor"),
        program("editor"),
        program("pager"),
        program("clean"),
        program("smudge"),
        program("lfs"),
        program("external"),
        program("command"),
        program("textconv"),
        program("merge"),
        program("gpg"),
        program("gpg-ssh"),
        program("gpg-x509"),
    ));
    nothing_runs(&lab);
    // The user's ordinary settings still count.
    assert_eq!(lab.git(&["log", "-1", "--format=%an"]), "Ordinary User");
}

#[test]
fn a_missing_object_is_never_fetched() {
    for (name, url, settings) in [
        ("file", "ROOT", "uploadpack = PROGRAM\n"),
        ("ssh", "ssh://localhost/x", "[core]\nsshCommand = PROGRAM\n"),
        ("git", "git://localhost/x", "[core]\ngitProxy = PROGRAM\n"),
        (
            "helper",
            "\"ext::PROGRAM x\"",
            "[protocol \"ext\"]\nallow = always\n",
        ),
    ] {
        let lab = Lab::new();
        let program = lab.program(name);
        lab.lose_metadata(
            // The automatic approval.
            "HEAD~3",
            &format!("url = {url}\n{settings}")
                .replace("ROOT", lab.root.to_str().unwrap())
                .replace("PROGRAM", &program),
        );
        let root = &lab.root;
        remote_hint(root);
        ensure_clean(root).unwrap();
        let old = file_at(root, "HEAD~3", "meta/one.toml");
        let locations = history_records_locations(root);
        let approvals = [
            automatic_approval_times(root).map(drop),
            automatic_approval_times_of(root, "one").map(drop),
        ];
        assert_eq!(lab.ran(), Vec::<String>::new(), "{name}");
        // What the history cannot tell is not reported as absent.
        assert_eq!(old.unwrap(), None);
        assert!(locations.unwrap());
        for answer in approvals {
            assert_eq!(answer.unwrap_err().code, "GIT_UNSAFE_REPOSITORY");
        }
    }
}

#[test]
fn undo_without_the_earlier_version_changes_nothing() {
    let lab = Lab::new();
    let program = lab.program("file");
    lab.lose_metadata(
        "HEAD~1",
        &format!("url = {}\nuploadpack = {program}\n", lab.root.display()),
    );
    let head = head(&lab.root).unwrap();
    for dry_run in [true, false] {
        let error = undo(&lab.root, dry_run).unwrap_err();
        assert_eq!(error.code, "GIT_UNSAFE_REPOSITORY");
    }
    assert_eq!(super::head(&lab.root).unwrap(), head);
    ensure_clean(&lab.root).unwrap();
    assert_eq!(lab.ran(), Vec::<String>::new());
}
