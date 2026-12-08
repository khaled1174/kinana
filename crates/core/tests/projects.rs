mod support;
use kinana_core::{
    ImportOptions, import,
    projects::{self, Control, Request},
    vault::Vault,
};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};
struct Fixture {
    root: PathBuf,
    vault: Vault,
    project: PathBuf,
}
impl Fixture {
    fn new() -> Self {
        let root = support::temp_dir().unwrap();
        let vault = Vault::new(root.join("vault"), root.join("state/index.db"));
        vault.init(false).unwrap();
        let source = root.join("source");
        fs::create_dir(&source).unwrap();
        fs::write(source.join("SKILL.md"),"---\nname: test-reference\ndescription: Review local design\n---\nRead this local reference.\n").unwrap();
        import::add(
            &vault,
            source.to_str().unwrap(),
            &root.join("scratch"),
            &ImportOptions::default(),
        )
        .unwrap();
        let project = root.join("project");
        fs::create_dir(&project).unwrap();
        fs::write(project.join("README.md"), "unchanged\n").unwrap();
        Self {
            root,
            vault,
            project,
        }
    }
    fn request(&self, agent: &str, mode: &str) -> Request {
        Request::Use {
            project: self.project.clone(),
            selections: vec!["test-reference".into()],
            agent: agent.into(),
            mode: mode.into(),
            include_secondary: vec![],
        }
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}
fn tree(root: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    fn walk(root: &Path, path: &Path, out: &mut BTreeMap<PathBuf, Vec<u8>>) {
        for e in fs::read_dir(path).unwrap() {
            let path = e.unwrap().path();
            let m = fs::symlink_metadata(&path).unwrap();
            let key = path.strip_prefix(root).unwrap().to_path_buf();
            if m.file_type().is_symlink() {
                out.insert(
                    key,
                    fs::read_link(path)
                        .unwrap()
                        .as_os_str()
                        .as_encoded_bytes()
                        .to_vec(),
                );
            } else if m.is_dir() {
                out.insert(key, b"directory".to_vec());
                walk(root, &path, out);
            } else {
                out.insert(key, fs::read(path).unwrap());
            }
        }
    }
    let mut out = BTreeMap::new();
    walk(root, root, &mut out);
    out
}
#[test]
fn preview_confirmation_and_cancel_are_read_only_then_all_agents_restore_exact_tree() {
    for agent in ["claude", "codex", "cursor"] {
        for mode in ["link", "copy"] {
            let f = Fixture::new();
            let before = tree(&f.root);
            let request = f.request(agent, mode);
            let preview = projects::preview(&f.vault, &f.root, &request).unwrap();
            assert!(preview.changed);
            assert_eq!(tree(&f.root), before);
            assert_eq!(
                projects::apply(&f.vault, &f.root, &request, "", &Control::default())
                    .unwrap_err()
                    .code,
                "PROJECT_CONFIRMATION_REQUIRED"
            );
            let control = Control::default();
            assert!(control.cancel());
            assert_eq!(
                projects::apply(&f.vault, &f.root, &request, &preview.token, &control)
                    .unwrap_err()
                    .code,
                "PROJECT_CANCELLED"
            );
            assert_eq!(tree(&f.root), before);
            projects::apply(
                &f.vault,
                &f.root,
                &request,
                &preview.token,
                &Control::default(),
            )
            .unwrap();
            let listed = projects::list(&f.vault, &[]).unwrap();
            assert_eq!(listed.len(), 1);
            assert_eq!(listed[0].activations[0].state, "current");
            assert_eq!(listed[0].activations[0].mode, mode);
            let request = Request::Unuse {
                project: f.project.clone(),
                ids: vec!["test-reference".into()],
                agent: "all".into(),
            };
            let before_unuse = tree(&f.root);
            let plan = projects::preview(&f.vault, &f.root, &request).unwrap();
            assert_eq!(tree(&f.root), before_unuse);
            projects::apply(
                &f.vault,
                &f.root,
                &request,
                &plan.token,
                &Control::default(),
            )
            .unwrap();
            assert_eq!(
                tree(&f.project),
                BTreeMap::from([(PathBuf::from("README.md"), b"unchanged\n".to_vec())])
            );
        }
    }
}
#[test]
fn stale_preview_and_changed_or_foreign_targets_are_preserved() {
    let f = Fixture::new();
    let request = f.request("claude", "copy");
    let preview = projects::preview(&f.vault, &f.root, &request).unwrap();
    let request = f.request("claude", "link");
    let before = tree(&f.project);
    assert_eq!(
        projects::apply(
            &f.vault,
            &f.root,
            &request,
            &preview.token,
            &Control::default()
        )
        .unwrap_err()
        .code,
        "PROJECT_PREVIEW_CHANGED"
    );
    assert_eq!(tree(&f.project), before);
}
#[test]
fn selected_project_inspection_finds_local_skills_without_writes_or_registration() {
    let f = Fixture::new();
    let target = f.project.join(".claude/skills/foreign");
    fs::create_dir_all(&target).unwrap();
    fs::write(
        target.join("SKILL.md"),
        "---\nname: foreign\ndescription: Local only\n---\nRead locally.\n",
    )
    .unwrap();
    let before = tree(&f.root);
    let listed = projects::list(&f.vault, std::slice::from_ref(&f.project)).unwrap();
    assert_eq!(listed[0].local.len(), 1);
    assert_eq!(listed[0].state, "no_lock");
    assert_eq!(tree(&f.root), before);
    assert!(projects::list(&f.vault, &[]).unwrap().is_empty());
    let request = f.request("claude", "link");
    let plan = projects::preview(&f.vault, &f.root, &request).unwrap();
    projects::apply(
        &f.vault,
        &f.root,
        &request,
        &plan.token,
        &Control::default(),
    )
    .unwrap();
    assert!(target.exists());
    let missing = f.root.join("missing");
    assert_eq!(
        projects::list(&f.vault, &[missing]).unwrap()[0].state,
        "IO_ERROR"
    );
}
/// KIN-26 (owner, RC2 notes, 0.8): the window disables «تفعيل» in skill
/// health for a project that is not registered yet, so the project list
/// says whether each project is in projects.toml for this vault.
#[test]
fn kin26_project_list_says_whether_the_project_is_registered() {
    let f = Fixture::new();
    let listed = projects::list(&f.vault, std::slice::from_ref(&f.project)).unwrap();
    assert!(!listed[0].registered, "a selected folder is not registered");
    let request = f.request("claude", "link");
    let plan = projects::preview(&f.vault, &f.root, &request).unwrap();
    projects::apply(
        &f.vault,
        &f.root,
        &request,
        &plan.token,
        &Control::default(),
    )
    .unwrap();
    for selected in [vec![], vec![f.project.clone()]] {
        let listed = projects::list(&f.vault, &selected).unwrap();
        assert_eq!(listed.len(), 1);
        assert!(listed[0].registered, "registered by its first activation");
    }
    // The value is serialized for the window.
    let value =
        kinana_core::diagnostics::project(&projects::list(&f.vault, &[]).unwrap()[0]).unwrap();
    assert_eq!(value["registered"], true);
}

#[test]
fn approval_changing_generated_content_invalidates_the_previous_preview() {
    let f = Fixture::new();
    let request = f.request("claude", "link");
    let plan = projects::preview(&f.vault, &f.root, &request).unwrap();
    let mut metadata = kinana_core::edit::read_metadata(&f.vault, "test-reference").unwrap();
    metadata.description.improved =
        Some("Review interface design and accessibility when building components.".into());
    metadata.description.active = "improved".into();
    metadata.description.approved_at = Some("2026-11-15T00:00:00Z".into());
    kinana_core::edit::apply(
        &f.vault,
        &BTreeMap::from([("test-reference".into(), metadata)]),
        "Accept fixture description",
        false,
    )
    .unwrap();
    let before = tree(&f.project);
    assert_eq!(
        projects::apply(
            &f.vault,
            &f.root,
            &request,
            &plan.token,
            &Control::default()
        )
        .unwrap_err()
        .code,
        "PROJECT_PREVIEW_CHANGED"
    );
    assert_eq!(tree(&f.project), before);
}
#[cfg(unix)]
#[test]
fn project_inspection_never_follows_an_unmanaged_skill_directory_link() {
    let f = Fixture::new();
    let outside = f.root.join("outside");
    fs::create_dir(&outside).unwrap();
    fs::write(outside.join("SKILL.md"), "not a skill to read").unwrap();
    fs::create_dir(f.project.join(".claude")).unwrap();
    std::os::unix::fs::symlink(&outside, f.project.join(".claude/skills")).unwrap();
    let before = tree(&f.root);
    let result = projects::list(&f.vault, std::slice::from_ref(&f.project)).unwrap();
    assert!(result[0].local.is_empty());
    assert!(!result[0].warnings.is_empty());
    assert_eq!(tree(&f.root), before);
}

#[test]
fn only_the_exact_desktop_preview_can_confirm_risk() {
    let f = Fixture::new();
    let source = f.root.join("risky-source");
    fs::create_dir(&source).unwrap();
    fs::write(
        source.join("SKILL.md"),
        "---\nname: risky\ndescription: Test risk\n---\nrm -rf \"$TEST_ROOT\"\n",
    )
    .unwrap();
    import::add(
        &f.vault,
        source.to_str().unwrap(),
        &f.root.join("scratch"),
        &ImportOptions {
            allow_risky: true,
            ..ImportOptions::default()
        },
    )
    .unwrap();
    let request = Request::Use {
        project: f.project.clone(),
        selections: vec!["risky".into()],
        agent: "claude".into(),
        mode: "copy".into(),
        include_secondary: vec![],
    };
    let before = tree(&f.project);
    let preview = projects::preview(&f.vault, &f.root, &request).unwrap();
    assert_eq!(preview.risky.len(), 1);
    assert!(
        preview.risky[0]
            .details
            .iter()
            .any(|detail| detail.line == Some(5))
    );
    assert_eq!(
        projects::apply(
            &f.vault,
            &f.root,
            &request,
            &preview.token,
            &Control::default()
        )
        .unwrap_err()
        .code,
        "RISKY_ACTIVATION_REQUIRES_CONFIRMATION"
    );
    assert_eq!(
        projects::apply_desktop(
            &f.vault,
            &f.root,
            &request,
            "wrong",
            true,
            &Control::default()
        )
        .unwrap_err()
        .code,
        "PROJECT_PREVIEW_CHANGED"
    );
    let cancelled = Control::default();
    cancelled.cancel();
    assert_eq!(
        projects::apply_desktop(
            &f.vault,
            &f.root,
            &request,
            &preview.token,
            true,
            &cancelled
        )
        .unwrap_err()
        .code,
        "PROJECT_CANCELLED"
    );
    assert_eq!(tree(&f.project), before);
    projects::apply_desktop(
        &f.vault,
        &f.root,
        &request,
        &preview.token,
        true,
        &Control::default(),
    )
    .unwrap();
    assert!(f.project.join(".claude/skills/risky/SKILL.md").is_file());
    let next = projects::preview(&f.vault, &f.root, &request).unwrap();
    assert!(next.risky.is_empty());
    assert!(!next.changed);
}

#[cfg(unix)]
#[test]
fn approved_risky_links_materialize_missing_automatic_and_manual_caches() {
    for manual in [false, true] {
        let f = Fixture::new();
        let source = f.root.join("risky-source");
        fs::create_dir(&source).unwrap();
        fs::write(
            source.join("SKILL.md"),
            "---\nname: risky\ndescription: Test risk\n---\nrm -rf \"$TEST_ROOT\"\n",
        )
        .unwrap();
        import::add(
            &f.vault,
            source.to_str().unwrap(),
            &f.root.join("scratch"),
            &ImportOptions {
                allow_risky: true,
                ..Default::default()
            },
        )
        .unwrap();
        if manual {
            let metadata = f.vault.root.join("meta/risky.toml");
            let mut text = fs::read_to_string(&metadata).unwrap();
            text.push_str("\n[invocation]\nmode = \"manual\"\n");
            fs::write(&metadata, text).unwrap();
        }
        fs::remove_dir_all(f.vault.root.join("dist/risky")).unwrap();
        let request = Request::Use {
            project: f.project.clone(),
            selections: vec!["risky".into()],
            agent: "claude".into(),
            mode: "link".into(),
            include_secondary: vec![],
        };
        let before = tree(&f.project);
        let preview = projects::preview(&f.vault, &f.root, &request).unwrap();
        assert_eq!(preview.risky.len(), 1);
        assert_eq!(tree(&f.project), before);
        projects::apply_desktop(
            &f.vault,
            &f.root,
            &request,
            &preview.token,
            true,
            &Control::default(),
        )
        .unwrap();
        let active = f.project.join(".claude/skills/risky");
        let target = f.vault.root.join(if manual {
            "dist/.manual/risky"
        } else {
            "dist/risky"
        });
        assert_eq!(fs::read_link(&active).unwrap(), target);
        assert!(active.join("SKILL.md").is_file());
        assert!(fs::read_dir(&f.project).unwrap().all(|entry| {
            !entry
                .unwrap()
                .file_name()
                .to_string_lossy()
                .starts_with(".skillsbox-activation-")
        }));
    }
}

#[test]
fn protected_directory_identity_governs_activation_and_scan_roots() {
    let f = Fixture::new();
    let home = f.root.join("home");
    fs::create_dir_all(home.join(".agents/skills/child")).unwrap();
    fs::create_dir_all(home.join(".pi/skills")).unwrap();
    fs::create_dir_all(home.join(".codex/skills")).unwrap();
    let alias = |name: &str| f.root.join(name);
    let cases = [
        (home.clone(), alias("HOME")),
        (
            home.join(".agents/skills/child"),
            alias("HOME/.AGENTS/SKILLS/child"),
        ),
        (home.join(".pi/skills"), alias("home/.PI/skills")),
        (home.join(".codex/skills"), alias("home/.CODEX/skills")),
        (f.vault.root.clone(), alias("VAULT")),
        (f.vault.root.join("skills"), alias("VAULT/skills")),
        (alias("source"), alias("SOURCE")),
    ];
    let before = tree(&f.root);
    for (protected, alternate) in cases {
        let mut paths = vec![protected];
        if alternate.is_dir() {
            paths.push(alternate);
        }
        for project in paths {
            let opts = kinana_core::ActivateOptions {
                project: project.clone(),
                home: home.clone(),
                selections: vec!["test-reference".into()],
                agent: "claude".into(),
                mode: "copy".into(),
                include_secondary: vec![],
                dry_run: true,
                accept_network: false,
            };
            assert!(
                kinana_core::activate::activate(&f.vault, &opts).is_err(),
                "CLI accepted {project:?}"
            );
            let request = Request::Use {
                project: project.clone(),
                selections: opts.selections,
                agent: opts.agent,
                mode: opts.mode,
                include_secondary: vec![],
            };
            assert_eq!(
                projects::preview(&f.vault, &home, &request)
                    .unwrap_err()
                    .code,
                "PROTECTED_PROJECT"
            );
        }
    }
    for path in [home.clone(), alias("HOME"), alias("VAULT/skills")] {
        if path.is_dir() {
            assert_eq!(
                kinana_core::settings::validate_scan_paths(&f.vault, &home, &[path])
                    .unwrap_err()
                    .code,
                "INVALID_SCAN_ROOT"
            );
        }
    }
    assert_eq!(tree(&f.root), before);
}

#[test]
fn former_source_with_a_non_directory_ancestor_allows_an_unrelated_project() {
    let f = Fixture::new();
    let parent = f.root.join("retired");
    let source = parent.join("other-skill");
    fs::create_dir_all(&source).unwrap();
    fs::write(
        source.join("SKILL.md"),
        "---\nname: other-skill\ndescription: Another reference\n---\nOther.",
    )
    .unwrap();
    import::add(
        &f.vault,
        source.to_str().unwrap(),
        &f.root.join("scratch"),
        &ImportOptions::default(),
    )
    .unwrap();
    fs::rename(&parent, f.root.join("archived")).unwrap();
    fs::write(parent, "the directory has been replaced").unwrap();
    let before = tree(&f.root);
    assert!(
        projects::preview(&f.vault, &f.root, &f.request("claude", "copy"))
            .unwrap()
            .changed
    );
    assert_eq!(tree(&f.root), before);
}

/// X1: a recorded source that cannot be inspected (its parent is chmod 000)
/// falls back to the name comparison and does not block an unrelated project.
#[cfg(unix)]
#[test]
fn unreadable_former_source_allows_an_unrelated_project() {
    use std::os::unix::fs::PermissionsExt;
    struct Restore(PathBuf);
    impl Drop for Restore {
        fn drop(&mut self) {
            let _ = fs::set_permissions(&self.0, fs::Permissions::from_mode(0o700));
        }
    }
    let f = Fixture::new();
    let parent = f.root.join("locked");
    let source = parent.join("other-skill");
    fs::create_dir_all(&source).unwrap();
    fs::write(
        source.join("SKILL.md"),
        "---\nname: other-skill\ndescription: Another reference\n---\nOther.",
    )
    .unwrap();
    import::add(
        &f.vault,
        source.to_str().unwrap(),
        &f.root.join("scratch"),
        &ImportOptions::default(),
    )
    .unwrap();
    fs::set_permissions(&parent, fs::Permissions::from_mode(0o000)).unwrap();
    let _restore = Restore(parent.clone());
    if fs::metadata(&source).is_ok() {
        eprintln!("skipped: permissions are not enforced (running as root)");
        return;
    }
    let preview = projects::preview(&f.vault, &f.root, &f.request("claude", "copy"));
    assert!(
        preview.as_ref().is_ok_and(|p| p.changed),
        "{:?}",
        preview.err()
    );
    let opts = kinana_core::ActivateOptions {
        project: f.project.clone(),
        home: f.root.join("home"),
        selections: vec!["test-reference".into()],
        agent: "claude".into(),
        mode: "copy".into(),
        include_secondary: vec![],
        dry_run: true,
        accept_network: false,
    };
    let activation = kinana_core::activate::activate(&f.vault, &opts);
    assert!(activation.is_ok(), "{:?}", activation.err());
    // A project named inside the unreadable source is still refused by name.
    let inside = Request::Use {
        project: source.clone(),
        selections: vec!["test-reference".into()],
        agent: "claude".into(),
        mode: "copy".into(),
        include_secondary: vec![],
    };
    assert!(projects::preview(&f.vault, &f.root, &inside).is_err());
}

#[cfg(unix)]
#[test]
fn one_project_that_cannot_be_inspected_does_not_hide_the_others() {
    use std::os::unix::fs::PermissionsExt;
    struct Restore(PathBuf);
    impl Drop for Restore {
        fn drop(&mut self) {
            let _ = fs::set_permissions(&self.0, fs::Permissions::from_mode(0o755));
        }
    }
    let f = Fixture::new();
    let healthy = f.root.join("healthy");
    fs::create_dir_all(healthy.join(".claude/skills")).unwrap();
    let closed = f.project.join(".claude");
    fs::create_dir_all(closed.join("skills")).unwrap();
    fs::set_permissions(&closed, fs::Permissions::from_mode(0o000)).unwrap();
    let _restore = Restore(closed.clone());
    let listed = projects::list(&f.vault, &[healthy.clone(), f.project.clone()])
        .expect("a project that cannot be inspected must not fail the whole list");
    assert_eq!(listed.len(), 2);
    let healthy = listed.iter().find(|p| p.path == healthy).unwrap();
    assert!(healthy.warnings.is_empty(), "{:?}", healthy.warnings);
    let closed = listed.iter().find(|p| p.path == f.project).unwrap();
    assert!(!closed.warnings.is_empty());
}

/// 46 (cross-review): an item inside a project's agent skill folder whose
/// metadata cannot be read (the folder can be listed but not searched,
/// mode 0444) is a warning on that project; the project's other folders and
/// the other projects are still listed.
#[cfg(unix)]
#[test]
fn project_item_whose_metadata_cannot_be_read_is_a_warning() {
    use std::os::unix::fs::PermissionsExt;
    struct Restore(PathBuf);
    impl Drop for Restore {
        fn drop(&mut self) {
            let _ = fs::set_permissions(&self.0, fs::Permissions::from_mode(0o755));
        }
    }
    let f = Fixture::new();
    let healthy = f.root.join("healthy");
    fs::create_dir_all(healthy.join(".claude/skills")).unwrap();
    let listed_only = f.project.join(".claude/skills");
    fs::create_dir_all(listed_only.join("hidden-item")).unwrap();
    let local = f.project.join(".cursor/skills/cursor-local");
    fs::create_dir_all(&local).unwrap();
    fs::write(
        local.join("SKILL.md"),
        "---\nname: cursor-local\ndescription: A local cursor skill\n---\nLocal.\n",
    )
    .unwrap();
    fs::set_permissions(&listed_only, fs::Permissions::from_mode(0o444)).unwrap();
    let _restore = Restore(listed_only.clone());
    if fs::symlink_metadata(listed_only.join("hidden-item")).is_ok() {
        eprintln!("skipped: permissions are not enforced (running as root)");
        return;
    }
    assert!(fs::read_dir(&listed_only).is_ok());
    let listed = projects::list(&f.vault, &[healthy.clone(), f.project.clone()])
        .expect("an item whose metadata cannot be read must not fail the whole list");
    assert_eq!(listed.len(), 2);
    let healthy = listed.iter().find(|p| p.path == healthy).unwrap();
    assert!(healthy.warnings.is_empty(), "{:?}", healthy.warnings);
    let project = listed.iter().find(|p| p.path == f.project).unwrap();
    assert!(
        project
            .warnings
            .iter()
            .any(|w| w.to_lowercase().contains("permission denied")),
        "{:?}",
        project.warnings
    );
    assert!(
        project
            .local
            .iter()
            .any(|l| l.agent == "cursor" && l.entry.path == local),
        "the project's other folders were not inspected: {:?}",
        project.local
    );
}
