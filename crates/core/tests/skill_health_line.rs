//! 0.7 skill health level 1, option B: Kinana's block in `CLAUDE.local.md`
//! (owner decisions 2026-11-30; docs/0.7-health-level1-proposal.md §3).
//! Every write and removal is checked byte for byte.
mod support;

use kinana_core::projects::{self, Control, Request};
use kinana_core::skill_health::{self, ReportInput};
use kinana_core::skill_health_line::{self as line, LineEnding};
use kinana_core::{ImportOptions, ProjectRegistration, ProjectRegistry, import, project_registry};
use kinana_core::{Result, vault::Vault};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

const BOM: &[u8] = b"\xEF\xBB\xBF";

struct Temp {
    root: PathBuf,
    home: PathBuf,
    vault: Vault,
}
impl Temp {
    fn new() -> Self {
        let root = support::temp_dir().unwrap();
        let home = root.join("home");
        fs::create_dir_all(&home).unwrap();
        let vault = Vault::new(root.join("vault"), root.join(".kinana/index-v2.db"));
        vault.init(false).unwrap();
        let source = root.join("source");
        let directory = source.join("api-review");
        fs::create_dir_all(&directory).unwrap();
        fs::write(
            directory.join("SKILL.md"),
            "---\nname: api-review\ndescription: Review contracts\n---\nInert data.\n",
        )
        .unwrap();
        import::add(
            &vault,
            &source.to_string_lossy(),
            &root.join("scratch"),
            &ImportOptions {
                all: true,
                ..Default::default()
            },
        )
        .unwrap();
        Self { root, home, vault }
    }

    /// Create project folders, record them in `projects.toml`, and raise
    /// Claude to level 1 in each.
    fn projects(&self, paths: &[PathBuf]) {
        for path in paths {
            fs::create_dir_all(path).unwrap();
        }
        let registry = ProjectRegistry {
            version: 1,
            projects: paths
                .iter()
                .map(|path| ProjectRegistration {
                    path: path.clone(),
                    vault: self.vault.root.clone(),
                    vault_volume_uuid: None,
                })
                .collect(),
        };
        fs::write(
            project_registry::path(&self.vault).unwrap(),
            toml::to_string_pretty(&registry).unwrap(),
        )
        .unwrap();
        for path in paths {
            skill_health::set_level(&self.vault, path, "claude", 1, true).unwrap();
        }
    }

    fn project(&self, name: &str) -> PathBuf {
        let path = self.root.join(name);
        self.projects(std::slice::from_ref(&path));
        path
    }

    fn write(&self, project: &Path) -> Result<line::LineReport> {
        let preview = line::preview_write(&self.vault, &self.home, project, "claude")?;
        line::confirm_write(
            &self.vault,
            &self.home,
            project,
            "claude",
            &preview.confirmation,
        )
    }

    fn remove(&self, project: &Path) -> Result<line::LineReport> {
        let preview = line::preview_remove(&self.vault, project, "claude")?;
        line::confirm_remove(&self.vault, project, "claude", &preview.confirmation)
    }

    fn record_file(&self) -> PathBuf {
        let scope = blake3::hash(self.vault.root.as_os_str().as_encoded_bytes());
        self.vault
            .index_path
            .with_file_name(format!("skill-health-lines-{scope}.json"))
    }

    fn health_file(&self) -> PathBuf {
        let scope = blake3::hash(self.vault.root.as_os_str().as_encoded_bytes());
        self.vault
            .index_path
            .with_file_name(format!("skill-health-{scope}.json"))
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn file(project: &Path) -> PathBuf {
    project.join("CLAUDE.local.md")
}

fn lf() -> String {
    line::block(LineEnding::Lf)
}

fn code(result: Result<impl std::fmt::Debug>) -> String {
    result.expect_err("refused").code
}

/// Write the block after `before`, check the bytes, remove it, and check the
/// file is back to `before` exactly.
fn round_trip(before: &[u8], after: &[u8], action: &str) {
    let t = Temp::new();
    let app = t.project("app");
    fs::write(file(&app), before).unwrap();
    let preview = line::preview_write(&t.vault, &t.home, &app, "claude").unwrap();
    assert_eq!(preview.action, action);
    assert_eq!(preview.inserted_bytes, after.len() - before.len());
    let report = t.write(&app).unwrap();
    assert_eq!(report.action, "appended");
    assert_eq!(fs::read(file(&app)).unwrap(), after);
    let removal = line::preview_remove(&t.vault, &app, "claude").unwrap();
    assert_eq!(removal.action, "remove_block");
    assert_eq!(removal.removed_bytes, after.len() - before.len());
    assert_eq!(t.remove(&app).unwrap().action, "remove_block");
    assert_eq!(fs::read(file(&app)).unwrap(), before);
    assert!(line::lines(&t.vault).unwrap().is_empty());
}

#[test]
fn an_absent_file_is_created_with_the_block_only_and_deleted_on_removal() {
    let t = Temp::new();
    let app = t.project("app");
    let preview = line::preview_write(&t.vault, &t.home, &app, "claude").unwrap();
    assert_eq!(preview.action, "create");
    assert_eq!(preview.file, file(&app));
    assert_eq!(preview.block, lf());
    assert_eq!(preview.block_bytes, 156);
    assert_eq!(preview.inserted_bytes, 156);
    assert!(!preview.git_repository);
    // The preview writes nothing.
    assert!(!file(&app).exists());
    assert!(!t.record_file().exists());
    let report = t.write(&app).unwrap();
    assert_eq!(report.action, "created");
    assert_eq!(fs::read(file(&app)).unwrap(), lf().as_bytes());
    let [record] = line::lines(&t.vault).unwrap().try_into().unwrap();
    assert!(record.created_file);
    assert!(!record.already_present);
    assert_eq!(record.inserted_bytes, 156);
    assert_eq!(
        record.inserted_blake3,
        format!("blake3:{}", blake3::hash(lf().as_bytes()).to_hex())
    );
    assert_eq!(record.file, file(&app));
    let removal = line::preview_remove(&t.vault, &app, "claude").unwrap();
    assert_eq!(removal.action, "delete_file");
    assert_eq!(t.remove(&app).unwrap().action, "delete_file");
    assert!(!file(&app).exists());
    assert_eq!(fs::read_dir(&app).unwrap().count(), 0);
    assert!(line::lines(&t.vault).unwrap().is_empty());
}

#[test]
fn an_empty_file_gets_the_block_with_no_separator() {
    round_trip(b"", lf().as_bytes(), "append");
}

#[test]
fn a_file_without_a_final_newline_gets_one_then_a_blank_line() {
    round_trip(
        b"Use pnpm.",
        format!("Use pnpm.\n\n{}", lf()).as_bytes(),
        "append",
    );
}

#[test]
fn a_file_with_a_final_newline_gets_a_blank_line() {
    round_trip(
        b"# Notes\nUse pnpm.\n",
        format!("# Notes\nUse pnpm.\n\n{}", lf()).as_bytes(),
        "append",
    );
}

#[test]
fn a_crlf_file_gets_the_block_with_crlf() {
    let crlf = line::block(LineEnding::Crlf);
    assert_eq!(crlf.len(), 159);
    round_trip(
        b"# Notes\r\nUse pnpm.\r\n",
        format!("# Notes\r\nUse pnpm.\r\n\r\n{crlf}").as_bytes(),
        "append",
    );
    round_trip(
        b"# Notes\r\nUse pnpm.",
        format!("# Notes\r\nUse pnpm.\r\n\r\n{crlf}").as_bytes(),
        "append",
    );
}

#[test]
fn a_utf8_bom_is_kept() {
    let mut before = BOM.to_vec();
    before.extend_from_slice("ملاحظات\n".as_bytes());
    let mut after = before.clone();
    after.extend_from_slice(format!("\n{}", lf()).as_bytes());
    round_trip(&before, &after, "append");
    // A file holding only the BOM has no content: no separator.
    let mut after = BOM.to_vec();
    after.extend_from_slice(lf().as_bytes());
    round_trip(BOM, &after, "append");
}

#[test]
fn an_identical_block_already_present_is_recorded_without_a_write() {
    let t = Temp::new();
    let app = t.project("app");
    let before = format!("Mine.\n\n{}Later.\n", lf());
    fs::write(file(&app), &before).unwrap();
    let preview = line::preview_write(&t.vault, &t.home, &app, "claude").unwrap();
    assert_eq!(preview.action, "already_present");
    assert_eq!(preview.inserted_bytes, 0);
    let report = t.write(&app).unwrap();
    assert_eq!(report.action, "recorded");
    assert!(!report.file_changed);
    assert_eq!(fs::read_to_string(file(&app)).unwrap(), before);
    let [record] = line::lines(&t.vault).unwrap().try_into().unwrap();
    assert!(record.already_present && !record.created_file);
    assert_eq!(record.inserted_bytes, 0);
    assert_eq!(
        record.inserted_blake3,
        format!("blake3:{}", blake3::hash(b""))
    );
    let preview = line::preview_remove(&t.vault, &app, "claude").unwrap();
    assert_eq!(preview.action, "record_only");
    assert_eq!(preview.removed_bytes, 0);
    assert!(!t.remove(&app).unwrap().file_changed);
    assert_eq!(fs::read(file(&app)).unwrap(), before.as_bytes());
    assert!(line::lines(&t.vault).unwrap().is_empty());
}

#[test]
fn adopted_blocks_preserve_exact_bytes_and_describe_the_found_block() {
    let t = Temp::new();
    let app = t.project("adopt");
    for ending in [LineEnding::Lf, LineEnding::Crlf] {
        let block = line::block(ending);
        for found in [block.as_str(), block.trim_end_matches(['\r', '\n'])] {
            let mut before = BOM.to_vec();
            before.extend_from_slice("  تعليمات \t\n\n".as_bytes());
            before.extend_from_slice(found.as_bytes());
            if found.ends_with('\n') {
                before.extend_from_slice(b"\r\n  \t");
            }
            fs::write(file(&app), &before).unwrap();
            let preview = line::preview_write(&t.vault, &t.home, &app, "claude").unwrap();
            assert_eq!(preview.block, found);
            assert_eq!(preview.block_bytes, found.len());
            assert_eq!(preview.line_ending, ending);
            assert_eq!(preview.inserted_bytes, 0);
            assert!(!t.write(&app).unwrap().file_changed);
            let removal = t.remove(&app).unwrap();
            assert_eq!(removal.action, "record_only");
            assert!(!removal.file_changed);
            assert_eq!(fs::read(file(&app)).unwrap(), before);
        }
    }
}

#[test]
fn legacy_adopted_records_release_intact_and_edited_user_blocks() {
    let t = Temp::new();
    let app = t.project("legacy");
    let block = line::block(LineEnding::Crlf);
    let mut original = BOM.to_vec();
    original.extend_from_slice(block.as_bytes());
    for bytes in [
        &original[..],
        b"edited by the owner\r\n<!-- kinana:skill-health:start -->",
        b"",
    ] {
        fs::write(file(&app), &original).unwrap();
        t.write(&app).unwrap();
        let path = t.record_file();
        let mut legacy: serde_json::Value =
            serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        legacy["lines"][0]["inserted_bytes"] = serde_json::json!(block.len());
        legacy["lines"][0]["inserted_blake3"] =
            serde_json::json!(format!("blake3:{}", blake3::hash(block.as_bytes())));
        fs::write(path, serde_json::to_vec(&legacy).unwrap()).unwrap();
        fs::write(file(&app), bytes).unwrap();
        let preview = line::preview_remove(&t.vault, &app, "claude").unwrap();
        assert_eq!(
            (preview.action.as_str(), preview.removed_bytes),
            ("record_only", 0)
        );
        assert!(!t.remove(&app).unwrap().file_changed);
        assert_eq!(fs::read(file(&app)).unwrap(), bytes);
        assert!(line::lines(&t.vault).unwrap().is_empty());
    }
}

#[test]
fn appended_block_and_separator_round_trip_with_mixed_whitespace() {
    let t = Temp::new();
    let app = t.project("whitespace");
    for original in [
        b"\r".as_slice(),
        b"\r\n\t \n\r",
        b" \t\r\n\r\n",
        BOM,
        "ملاحظات \t".as_bytes(),
    ] {
        fs::write(file(&app), original).unwrap();
        t.write(&app).unwrap();
        let suffix = b"  editor text\r\n";
        let mut live = fs::OpenOptions::new()
            .append(true)
            .open(file(&app))
            .unwrap();
        std::io::Write::write_all(&mut live, suffix).unwrap();
        t.remove(&app).unwrap();
        assert_eq!(
            fs::read(file(&app)).unwrap(),
            [original, suffix.as_slice()].concat()
        );
    }
}

#[test]
fn an_edited_block_is_never_written_over_or_removed() {
    let t = Temp::new();
    let app = t.project("app");
    // Before any write: an edited block refuses the write.
    let edited = lf().replace("load the `kinana` skill", "do nothing");
    fs::write(file(&app), format!("Mine.\n\n{edited}")).unwrap();
    assert_eq!(
        code(line::preview_write(&t.vault, &t.home, &app, "claude")),
        "SKILL_HEALTH_LINE_CONFLICT"
    );
    assert!(!t.record_file().exists());

    // After a write: the user edits the block, and removal touches nothing.
    fs::write(file(&app), "Mine.\n").unwrap();
    t.write(&app).unwrap();
    let written = fs::read_to_string(file(&app)).unwrap();
    let changed = written.replace("failed skills.", "failed skills!");
    fs::write(file(&app), &changed).unwrap();
    let record = t.record_file();
    let record_before = fs::read(&record).unwrap();
    assert_eq!(
        code(line::preview_remove(&t.vault, &app, "claude")),
        "SKILL_HEALTH_LINE_CONFLICT"
    );
    assert_eq!(fs::read_to_string(file(&app)).unwrap(), changed);
    assert_eq!(fs::read(&record).unwrap(), record_before);

    // A separator Kinana inserted that the user changed is an edit too.
    fs::write(file(&app), written.replacen("\n\n<!--", "\nX<!--", 1)).unwrap();
    assert_eq!(
        code(line::preview_remove(&t.vault, &app, "claude")),
        "SKILL_HEALTH_LINE_CONFLICT"
    );
    // A second copy of the block is not Kinana's to choose between.
    fs::write(file(&app), format!("{written}{}", lf())).unwrap();
    assert_eq!(
        code(line::preview_remove(&t.vault, &app, "claude")),
        "SKILL_HEALTH_LINE_CONFLICT"
    );
}

#[test]
fn a_created_file_the_user_added_to_keeps_their_text() {
    let t = Temp::new();
    let app = t.project("app");
    t.write(&app).unwrap();
    fs::write(file(&app), format!("{}My rule.\n", lf())).unwrap();
    let removal = line::preview_remove(&t.vault, &app, "claude").unwrap();
    assert_eq!(removal.action, "remove_block");
    t.remove(&app).unwrap();
    assert_eq!(fs::read_to_string(file(&app)).unwrap(), "My rule.\n");
}

#[test]
fn a_created_file_the_user_deleted_drops_only_the_record() {
    let t = Temp::new();
    let app = t.project("app");
    t.write(&app).unwrap();
    fs::remove_file(file(&app)).unwrap();
    let removal = line::preview_remove(&t.vault, &app, "claude").unwrap();
    assert_eq!(removal.action, "record_only");
    assert_eq!(removal.removed_bytes, 0);
    let report = t.remove(&app).unwrap();
    assert!(!report.file_changed);
    assert!(!file(&app).exists());
    assert!(line::lines(&t.vault).unwrap().is_empty());
    // The same when the user took the whole block out by hand.
    t.write(&app).unwrap();
    fs::write(file(&app), "Mine.\n").unwrap();
    assert_eq!(
        line::preview_remove(&t.vault, &app, "claude")
            .unwrap()
            .action,
        "record_only"
    );
    t.remove(&app).unwrap();
    assert_eq!(fs::read_to_string(file(&app)).unwrap(), "Mine.\n");
}

#[test]
fn a_project_that_relies_on_agents_md_alone_is_refused_without_a_write() {
    let t = Temp::new();
    let workspace = t.home.join("work");
    let app = workspace.join("app");
    let nested = workspace.join("nested/app");
    t.projects(&[app.clone(), nested.clone()]);

    // AGENTS.md in the project root.
    fs::write(app.join("AGENTS.md"), "Rules.\n").unwrap();
    let error = line::preview_write(&t.vault, &t.home, &app, "claude").unwrap_err();
    assert_eq!(error.code, "SKILL_HEALTH_LINE_AGENTS_MD");
    assert!(error.message.contains("AGENTS.md"));
    // The user scope does not count, and is never looked into.
    fs::create_dir_all(t.home.join(".claude")).unwrap();
    fs::write(t.home.join(".claude/CLAUDE.md"), "User rules.\n").unwrap();
    assert_eq!(
        code(line::preview_write(&t.vault, &t.home, &app, "claude")),
        "SKILL_HEALTH_LINE_AGENTS_MD"
    );
    assert!(!file(&app).exists());
    assert!(!t.record_file().exists());

    // AGENTS.md in an ancestor folder.
    fs::write(workspace.join("AGENTS.md"), "Rules.\n").unwrap();
    assert_eq!(
        code(line::preview_write(&t.vault, &t.home, &nested, "claude")),
        "SKILL_HEALTH_LINE_AGENTS_MD"
    );
    assert!(!file(&nested).exists());

    // A CLAUDE.md in an ancestor: Claude Code already does not rely on
    // AGENTS.md alone, so the write is allowed.
    fs::write(workspace.join("nested/CLAUDE.md"), "@AGENTS.md\n").unwrap();
    t.write(&nested).unwrap();
    assert_eq!(fs::read(file(&nested)).unwrap(), lf().as_bytes());

    // .claude/CLAUDE.md in the project root allows it as well.
    fs::create_dir_all(app.join(".claude")).unwrap();
    fs::write(app.join(".claude/CLAUDE.md"), "Project rules.\n").unwrap();
    t.write(&app).unwrap();
    assert_eq!(fs::read(file(&app)).unwrap(), lf().as_bytes());
}

#[test]
fn an_existing_claude_local_md_is_appended_to_even_beside_agents_md() {
    let t = Temp::new();
    let app = t.project("app");
    fs::write(app.join("AGENTS.md"), "Rules.\n").unwrap();
    fs::write(file(&app), "Mine.\n").unwrap();
    t.write(&app).unwrap();
    assert_eq!(
        fs::read_to_string(file(&app)).unwrap(),
        format!("Mine.\n\n{}", lf())
    );
}

#[cfg(unix)]
#[test]
fn symbolic_links_are_refused_without_a_write() {
    use std::os::unix::fs::symlink;
    let t = Temp::new();
    let app = t.project("app");
    let elsewhere = t.root.join("elsewhere.md");
    fs::write(&elsewhere, "Elsewhere.\n").unwrap();
    symlink(&elsewhere, file(&app)).unwrap();
    assert_eq!(
        code(line::preview_write(&t.vault, &t.home, &app, "claude")),
        "SKILL_HEALTH_LINE_UNSAFE"
    );
    assert_eq!(fs::read_to_string(&elsewhere).unwrap(), "Elsewhere.\n");

    // A project reached through a link.
    let real = t.root.join("real");
    fs::create_dir_all(&real).unwrap();
    let linked = t.root.join("linked");
    symlink(&real, &linked).unwrap();
    t.projects(std::slice::from_ref(&linked));
    assert_eq!(
        code(line::preview_write(&t.vault, &t.home, &linked, "claude")),
        "SKILL_HEALTH_LINE_UNSAFE"
    );
    assert!(!file(&real).exists());

    // A folder where the file should be.
    let other = t.root.join("other");
    t.projects(std::slice::from_ref(&other));
    fs::create_dir(file(&other)).unwrap();
    assert_eq!(
        code(line::preview_write(&t.vault, &t.home, &other, "claude")),
        "SKILL_HEALTH_LINE_UNSAFE"
    );
    assert!(!t.record_file().exists());
}

#[test]
fn a_file_that_is_not_utf8_is_refused_without_a_write() {
    let t = Temp::new();
    let app = t.project("app");
    let before = b"caf\xE9\n".to_vec();
    fs::write(file(&app), &before).unwrap();
    assert_eq!(
        code(line::preview_write(&t.vault, &t.home, &app, "claude")),
        "SKILL_HEALTH_LINE_NOT_UTF8"
    );
    assert_eq!(fs::read(file(&app)).unwrap(), before);
    assert!(!t.record_file().exists());
}

#[test]
fn a_marker_without_its_pair_is_refused_without_a_write() {
    let t = Temp::new();
    let app = t.project("app");
    for before in [
        format!("Mine.\n{}\n", line::START),
        format!("Mine.\n{}\n", line::END),
        format!("{}\n{}\n", line::END, line::START),
        format!("{}{}\n", lf(), line::START),
    ] {
        fs::write(file(&app), &before).unwrap();
        assert_eq!(
            code(line::preview_write(&t.vault, &t.home, &app, "claude")),
            "SKILL_HEALTH_LINE_MARKER",
            "{before:?}"
        );
        assert_eq!(fs::read_to_string(file(&app)).unwrap(), before);
    }
    assert!(!t.record_file().exists());
}

#[test]
fn a_stale_preview_token_is_refused_without_a_write() {
    let t = Temp::new();
    let app = t.project("app");
    fs::write(file(&app), "Mine.\n").unwrap();
    let preview = line::preview_write(&t.vault, &t.home, &app, "claude").unwrap();
    fs::write(file(&app), "Mine, changed.\n").unwrap();
    assert_eq!(
        code(line::confirm_write(
            &t.vault,
            &t.home,
            &app,
            "claude",
            &preview.confirmation
        )),
        "SKILL_HEALTH_LINE_PREVIEW_CHANGED"
    );
    assert_eq!(fs::read_to_string(file(&app)).unwrap(), "Mine, changed.\n");
    assert!(!t.record_file().exists());
    // A file that appears after a "create" preview.
    fs::remove_file(file(&app)).unwrap();
    let preview = line::preview_write(&t.vault, &t.home, &app, "claude").unwrap();
    fs::write(file(&app), "").unwrap();
    assert_eq!(
        code(line::confirm_write(
            &t.vault,
            &t.home,
            &app,
            "claude",
            &preview.confirmation
        )),
        "SKILL_HEALTH_LINE_PREVIEW_CHANGED"
    );
    assert_eq!(fs::read(file(&app)).unwrap(), b"");
    // Removal: the file changes between the preview and the confirmation.
    fs::write(file(&app), "Mine.\n").unwrap();
    t.write(&app).unwrap();
    let removal = line::preview_remove(&t.vault, &app, "claude").unwrap();
    let mut changed = fs::read(file(&app)).unwrap();
    changed.extend_from_slice(b"Later.\n");
    fs::write(file(&app), &changed).unwrap();
    assert_eq!(
        code(line::confirm_remove(
            &t.vault,
            &app,
            "claude",
            &removal.confirmation
        )),
        "SKILL_HEALTH_LINE_PREVIEW_CHANGED"
    );
    assert_eq!(fs::read(file(&app)).unwrap(), changed);
    assert_eq!(line::lines(&t.vault).unwrap().len(), 1);
}

#[test]
fn it_is_offered_for_claude_at_level_1_only() {
    let t = Temp::new();
    let app = t.project("app");
    let off = t.root.join("off");
    t.projects(&[app.clone(), off.clone()]);
    let health = fs::read(t.health_file()).unwrap();
    let preview = skill_health::preview_health_off(&t.vault, &off, "claude").unwrap();
    skill_health::confirm_health_off(&t.vault, &off, "claude", &preview.confirmation).unwrap();
    assert_ne!(fs::read(t.health_file()).unwrap(), health);

    assert!(line::status(&t.vault, &app, "claude").unwrap().offered);
    assert!(!line::status(&t.vault, &off, "claude").unwrap().offered);
    assert!(!line::status(&t.vault, &app, "codex").unwrap().offered);
    assert_eq!(
        code(line::preview_write(&t.vault, &t.home, &off, "claude")),
        "SKILL_HEALTH_LINE_LEVEL"
    );
    skill_health::set_level(&t.vault, &app, "codex", 1, true).unwrap();
    assert_eq!(
        code(line::preview_write(&t.vault, &t.home, &app, "codex")),
        "SKILL_HEALTH_LINE_AGENT"
    );
    assert_eq!(
        code(line::preview_write(
            &t.vault,
            &t.home,
            &t.root.join("nowhere"),
            "claude"
        )),
        "PROJECT_NOT_REGISTERED"
    );
    assert_eq!(
        code(line::preview_remove(&t.vault, &app, "claude")),
        "SKILL_HEALTH_LINE_NOT_RECORDED"
    );
    for project in [&app, &off] {
        assert!(!file(project).exists());
    }
    t.write(&app).unwrap();
    assert_eq!(
        code(line::preview_write(&t.vault, &t.home, &app, "claude")),
        "SKILL_HEALTH_LINE_EXISTS"
    );
    let status = line::status(&t.vault, &app, "claude").unwrap();
    assert_eq!(status.record.unwrap().file, file(&app));
}

#[cfg(unix)]
#[test]
fn the_file_keeps_its_permissions_and_git_files_are_not_touched() {
    use std::os::unix::fs::PermissionsExt;
    let t = Temp::new();
    let app = t.project("app");
    fs::create_dir_all(app.join(".git/info")).unwrap();
    fs::write(app.join(".git/info/exclude"), "# exclude\n").unwrap();
    fs::write(app.join(".gitignore"), "target/\n").unwrap();
    fs::write(file(&app), "Mine.\n").unwrap();
    fs::set_permissions(file(&app), fs::Permissions::from_mode(0o640)).unwrap();
    let preview = line::preview_write(&t.vault, &t.home, &app, "claude").unwrap();
    assert!(preview.git_repository);
    t.write(&app).unwrap();
    assert_eq!(
        fs::metadata(file(&app)).unwrap().permissions().mode() & 0o777,
        0o640
    );
    assert_eq!(
        fs::read_to_string(app.join(".gitignore")).unwrap(),
        "target/\n"
    );
    assert_eq!(
        fs::read_to_string(app.join(".git/info/exclude")).unwrap(),
        "# exclude\n"
    );
    // No staged file is left beside it.
    let names: Vec<_> = fs::read_dir(&app)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    assert_eq!(names.len(), 3, "{names:?}");
    t.remove(&app).unwrap();
    assert_eq!(
        fs::metadata(file(&app)).unwrap().permissions().mode() & 0o777,
        0o640
    );
}

/// F5: the record is its own private file beside the index, replaced
/// atomically; the 0.6 skill health file is not changed by a write or a
/// removal, and 0.6's strict reader still reads it.
#[cfg(unix)]
#[test]
fn f5_the_record_is_a_separate_private_file_and_the_health_file_is_unchanged() {
    use std::os::unix::fs::PermissionsExt;
    let t = Temp::new();
    let app = t.project("app");
    let health = fs::read(t.health_file()).unwrap();
    t.write(&app).unwrap();
    assert_eq!(fs::read(t.health_file()).unwrap(), health);
    assert_eq!(
        fs::metadata(t.record_file()).unwrap().permissions().mode() & 0o777,
        0o600
    );
    let saved: serde_json::Value =
        serde_json::from_slice(&fs::read(t.record_file()).unwrap()).unwrap();
    assert_eq!(saved["version"], 1);
    let keys: Vec<_> = saved["lines"][0]
        .as_object()
        .unwrap()
        .keys()
        .cloned()
        .collect();
    assert_eq!(
        keys,
        [
            "agent",
            "already_present",
            "created_file",
            "file",
            "inserted_blake3",
            "inserted_bytes",
            "project",
            "written_at"
        ]
    );
    t.remove(&app).unwrap();
    assert_eq!(fs::read(t.health_file()).unwrap(), health);
    assert_eq!(skill_health::levels(&t.vault).unwrap().len(), 1);
    // Only the index, the registry and the two private files: nothing staged
    // is left in the state folder.
    let mut names: Vec<_> = fs::read_dir(t.vault.index_path.parent().unwrap())
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .filter(|name| !name.starts_with("index-v2.db"))
        .collect();
    names.sort();
    assert!(
        names.iter().all(|name| !name.ends_with(".tmp")),
        "{names:?}"
    );
    // A damaged record is reported and left as it is.
    fs::write(t.record_file(), b"{\"version\":1,\"lines\":[],\"extra\":1}").unwrap();
    assert_eq!(
        code(line::preview_write(&t.vault, &t.home, &app, "claude")),
        "SKILL_HEALTH_LINE_STATE_UNREADABLE"
    );
    assert!(!file(&app).exists());
}

/// A1: reports are withheld as before while the line is in place; the line
/// itself is fixed text and holds no report.
#[test]
fn a1_withholding_is_unchanged_with_the_line_written() {
    let t = Temp::new();
    let app = t.project("app");
    t.write(&app).unwrap();
    let secret = "Fixture_value_1234";
    let report = skill_health::submit_at(
        &t.vault,
        &app,
        &ReportInput {
            skill_id: "api-review".into(),
            agent: "claude".into(),
            outcome: None,
            tried: "Ran the review".into(),
            expected: "A list".into(),
            happened: format!("It printed export API_TOKEN={secret} and stopped"),
            fix: None,
        },
        false,
        1_795_824_000,
    )
    .unwrap()
    .report;
    assert_eq!(report.happened, None);
    assert_eq!(report.withheld, ["happened"]);
    assert!(
        !String::from_utf8(fs::read(t.health_file()).unwrap())
            .unwrap()
            .contains(secret)
    );
    assert!(
        !fs::read_to_string(t.record_file())
            .unwrap()
            .contains(secret)
    );
    assert_eq!(fs::read(file(&app)).unwrap(), lf().as_bytes());
}

fn tree(root: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    fn walk(root: &Path, path: &Path, out: &mut BTreeMap<PathBuf, Vec<u8>>) {
        for entry in fs::read_dir(path).unwrap() {
            let path = entry.unwrap().path();
            let metadata = fs::symlink_metadata(&path).unwrap();
            let key = path.strip_prefix(root).unwrap().to_path_buf();
            if metadata.is_dir() {
                out.insert(key, b"directory".to_vec());
                walk(root, &path, out);
            } else if metadata.file_type().is_symlink() {
                out.insert(
                    key,
                    fs::read_link(&path)
                        .unwrap()
                        .into_os_string()
                        .into_encoded_bytes(),
                );
            } else {
                out.insert(key, fs::read(path).unwrap());
            }
        }
    }
    let mut out = BTreeMap::new();
    walk(root, root, &mut out);
    out
}

/// A2: the line is neither a skill nor an activation. Writing and removing
/// it leaves the activations as they were, and a risky activation from the
/// CLI path is still refused without the app's confirmation.
#[test]
fn a2_activation_is_unchanged_by_the_line() {
    let t = Temp::new();
    let risky = t.root.join("risky-source");
    fs::create_dir_all(&risky).unwrap();
    fs::write(
        risky.join("SKILL.md"),
        "---\nname: risky\ndescription: Test risk\n---\nrm -rf \"$TEST_ROOT\"\n",
    )
    .unwrap();
    import::add(
        &t.vault,
        &risky.to_string_lossy(),
        &t.root.join("scratch-risky"),
        &ImportOptions {
            allow_risky: true,
            ..ImportOptions::default()
        },
    )
    .unwrap();
    let app = t.root.join("app");
    fs::create_dir_all(&app).unwrap();
    let use_skill = |id: &str| Request::Use {
        project: app.clone(),
        selections: vec![id.into()],
        agent: "claude".into(),
        mode: "copy".into(),
        include_secondary: vec![],
    };
    // A real activation registers the project.
    let safe = use_skill("api-review");
    let preview = projects::preview(&t.vault, &t.home, &safe).unwrap();
    projects::apply(
        &t.vault,
        &t.home,
        &safe,
        &preview.token,
        &Control::default(),
    )
    .unwrap();
    skill_health::set_level(&t.vault, &app, "claude", 1, true).unwrap();
    let activations = projects::list(&t.vault, &[]).unwrap();

    let before = tree(&app);
    t.write(&app).unwrap();
    let mut expected = before.clone();
    expected.insert(PathBuf::from("CLAUDE.local.md"), lf().into_bytes());
    assert_eq!(tree(&app), expected, "only CLAUDE.local.md is added");
    assert_eq!(
        serde_json::to_value(projects::list(&t.vault, &[]).unwrap()).unwrap(),
        serde_json::to_value(&activations).unwrap()
    );

    // The A2 gate: the CLI path still refuses the risky skill and writes nothing.
    let risky_use = use_skill("risky");
    let preview = projects::preview(&t.vault, &t.home, &risky_use).unwrap();
    assert_eq!(preview.risky.len(), 1);
    let written = tree(&app);
    assert_eq!(
        projects::apply(
            &t.vault,
            &t.home,
            &risky_use,
            &preview.token,
            &Control::default()
        )
        .unwrap_err()
        .code,
        "RISKY_ACTIVATION_REQUIRES_CONFIRMATION"
    );
    assert_eq!(tree(&app), written);

    t.remove(&app).unwrap();
    assert_eq!(tree(&app), before);
    assert_eq!(
        serde_json::to_value(projects::list(&t.vault, &[]).unwrap()).unwrap(),
        serde_json::to_value(&activations).unwrap()
    );
}

/// The JSON the app's bridge returns, with the fields `app/src/bridge.ts`
/// reads.
#[test]
fn the_bridge_json_has_the_fields_the_window_reads() {
    let keys = |value: serde_json::Value| -> Vec<String> {
        value.as_object().unwrap().keys().cloned().collect()
    };
    let t = Temp::new();
    let app = t.project("app");
    let status = line::status(&t.vault, &app, "claude").unwrap();
    assert_eq!(
        keys(serde_json::to_value(&status).unwrap()),
        ["agent", "file", "offered", "project", "record"]
    );
    let preview = line::preview_write(&t.vault, &t.home, &app, "claude").unwrap();
    let value = serde_json::to_value(&preview).unwrap();
    assert_eq!(value["line_ending"], "lf");
    assert_eq!(
        keys(value),
        [
            "action",
            "agent",
            "block",
            "block_bytes",
            "confirmation",
            "file",
            "git_repository",
            "inserted_bytes",
            "line_ending",
            "project",
            "utf8_bom"
        ]
    );
    let report = t.write(&app).unwrap();
    assert_eq!(
        keys(serde_json::to_value(&report).unwrap()),
        ["action", "agent", "file", "file_changed", "project"]
    );
    let removal = line::preview_remove(&t.vault, &app, "claude").unwrap();
    assert_eq!(
        keys(serde_json::to_value(&removal).unwrap()),
        [
            "action",
            "agent",
            "confirmation",
            "file",
            "project",
            "removed_bytes"
        ]
    );
}

/// H18 setup only (docs/0.7-health-level1-acceptance-plan.md): Kinana itself
/// writes the block into the synthetic project's `CLAUDE.local.md`, after the
/// user's line, through the app's preview and confirmation (question 5a: no
/// CLI command writes it, and the file is not written by hand). Run once, by
/// name, on the synthetic setup only:
///
/// ```text
/// KINANA_H18_HOME=/private/tmp/kinana-07-h18/home \
/// KINANA_H18_VAULT=/private/tmp/kinana-07-h18/home/KinanaVault \
/// KINANA_H18_PROJECT=/private/tmp/kinana-07-h18/project \
/// scripts/test-without-agents.sh cargo test -p kinana-core --test skill_health_line \
///   --locked --offline -- --ignored --exact --nocapture \
///   h18_setup_kinana_writes_the_block_after_the_user_line
/// ```
#[test]
#[ignore = "H18 setup: writes into KINANA_H18_PROJECT under /private/tmp/kinana-07-h18"]
fn h18_setup_kinana_writes_the_block_after_the_user_line() {
    const BASE: &str = "/private/tmp/kinana-07-h18";
    const USER_LINE: &[u8] = b"Keep answers short.\n";
    // Every path must resolve inside the H18 base: nothing else is touched.
    let under_base = |name: &str| -> PathBuf {
        let value = std::env::var_os(name).unwrap_or_else(|| panic!("{name} is not set"));
        let path = PathBuf::from(&value)
            .canonicalize()
            .unwrap_or_else(|error| panic!("{name}: {error}"));
        assert!(
            path.starts_with(BASE) && path != Path::new(BASE),
            "refusing to run: {name} is not under {BASE}: {}",
            path.display()
        );
        path
    };
    let home = under_base("KINANA_H18_HOME");
    let vault_root = under_base("KINANA_H18_VAULT");
    let project = under_base("KINANA_H18_PROJECT");
    let index = kinana_core::state::index_path(&home).unwrap();
    assert!(index.starts_with(BASE), "index {}", index.display());
    let vault = Vault::new(vault_root, index);

    // The plan: no AGENTS.md in the project or any folder above it.
    for folder in project.ancestors() {
        let agents = folder.join("AGENTS.md");
        assert!(
            fs::symlink_metadata(&agents).is_err(),
            "refusing to run: {} exists",
            agents.display()
        );
    }
    assert_eq!(line::agents_md_hazard(&home, &project), None);

    // The user's line is there, and nothing else.
    let target = file(&project);
    assert_eq!(fs::read(&target).unwrap(), USER_LINE);
    let status = line::status(&vault, &project, "claude").unwrap();
    assert!(
        status.offered,
        "Claude must be at level 1 in a registered project"
    );
    assert_eq!(status.record, None);

    let preview = line::preview_write(&vault, &home, &project, "claude").unwrap();
    println!("preview: {}", serde_json::to_string(&preview).unwrap());
    assert_eq!(preview.file, target);
    assert_eq!(preview.action, "append");
    assert_eq!(preview.block, lf());
    assert_eq!(preview.block_bytes, 156);
    assert_eq!(preview.inserted_bytes, 157);
    assert_eq!(preview.line_ending, LineEnding::Lf);
    assert!(!preview.utf8_bom);

    let report =
        line::confirm_write(&vault, &home, &project, "claude", &preview.confirmation).unwrap();
    println!("report: {}", serde_json::to_string(&report).unwrap());
    assert_eq!(report.action, "appended");
    assert!(report.file_changed);

    // The user's line, one blank line, then the block: byte for byte.
    let mut expected = USER_LINE.to_vec();
    expected.push(b'\n');
    expected.extend_from_slice(lf().as_bytes());
    assert_eq!(fs::read(&target).unwrap(), expected);
    let record = line::status(&vault, &project, "claude")
        .unwrap()
        .record
        .expect("the write is recorded");
    println!("record: {}", serde_json::to_string(&record).unwrap());
    assert!(!record.created_file && !record.already_present);
    assert_eq!(record.inserted_bytes, 157);
}
