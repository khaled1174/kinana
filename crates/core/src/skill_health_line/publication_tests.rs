use super::publication::{commit_change, publish_new, verify_capture};
use super::*;
use std::sync::atomic::{AtomicU64, Ordering};

struct Project(PathBuf);
impl Project {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let parent = std::env::temp_dir().canonicalize().unwrap();
        let dir = parent.join(format!(
            "health-line-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&dir).unwrap();
        Self(dir)
    }
}
impl Drop for Project {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

// The editor runs inside the record-write callback, after publication and
// before its deterministic failure. Both operations use only fixture files.
fn fail_record(
    before: Option<&[u8]>,
    change: FileChange,
    editor: impl FnOnce(&Path),
    expected: Option<&[u8]>,
    conflict: bool,
) {
    let project = Project::new();
    let file = project.0.join(FILE_NAME);
    if let Some(bytes) = before {
        fs::write(&file, bytes).unwrap();
    }
    let target = inspect(&project.0).unwrap();
    let error = commit_change(&target, change, || {
        editor(&file);
        Err(Error::new(
            "RECORD_FIXTURE_FAILURE",
            "simulated record write failure",
        ))
    })
    .unwrap_err();
    assert_eq!(fs::read(&file).ok().as_deref(), expected);
    if conflict {
        assert_eq!(error.code, "SKILL_HEALTH_LINE_CONFLICT");
        assert!(error.message.contains("simulated record write failure"));
    } else {
        assert_eq!(error.code, "RECORD_FIXTURE_FAILURE");
    }
}

#[test]
fn record_failure_after_create_keeps_the_editors_bytes() {
    fail_record(
        None,
        FileChange::Create(b"block".to_vec()),
        |p| fs::write(p, b"edited").unwrap(),
        Some(b"edited"),
        true,
    );
}

#[test]
fn record_failure_after_append_keeps_an_edit_in_place() {
    fail_record(
        Some(b"before"),
        FileChange::Replace(b"before with block".to_vec()),
        |p| fs::write(p, b"edited").unwrap(),
        Some(b"edited"),
        true,
    );
}

#[test]
fn record_failure_after_remove_block_keeps_an_editor_replacement() {
    fail_record(
        Some(b"before with block"),
        FileChange::Replace(b"before".to_vec()),
        |p| {
            let temp = p.with_extension("editor");
            fs::write(&temp, b"replacement").unwrap();
            fs::rename(temp, p).unwrap();
        },
        Some(b"replacement"),
        true,
    );
}

#[test]
fn record_failure_after_delete_keeps_the_recreated_file() {
    fail_record(
        Some(b"block"),
        FileChange::Delete,
        |p| fs::write(p, b"recreated").unwrap(),
        Some(b"recreated"),
        true,
    );
}

#[test]
fn a_late_arrival_prevents_exclusive_creation() {
    let project = Project::new();
    let target = project.0.join(FILE_NAME);
    let staged = project.0.join("staged");
    fs::write(&staged, b"candidate").unwrap();
    fs::write(&target, b"editor").unwrap();
    assert!(publish_new(&staged, &target).is_err());
    assert_eq!(fs::read(target).unwrap(), b"editor");
    assert_eq!(fs::read(staged).unwrap(), b"candidate");
}

#[test]
fn record_failure_restores_unchanged_publications() {
    fail_record(
        None,
        FileChange::Create(b"block".to_vec()),
        |_| {},
        None,
        false,
    );
    fail_record(
        Some(b"before"),
        FileChange::Replace(b"after".to_vec()),
        |_| {},
        Some(b"before"),
        false,
    );
    fail_record(
        Some(b"block"),
        FileChange::Delete,
        |_| {},
        Some(b"block"),
        false,
    );
}

#[test]
fn rollback_checks_the_entry_captured_at_the_mutation_boundary() {
    let project = Project::new();
    let file = project.0.join(FILE_NAME);
    let captured = project.0.join("withdrawn");
    fs::write(&file, b"published bytes").unwrap();
    let expected = Snapshot::read(&file).unwrap().unwrap();
    let mut editor = fs::OpenOptions::new().append(true).open(&file).unwrap();
    publish_new(&file, &captured).unwrap();
    std::io::Write::write_all(&mut editor, b", then edited").unwrap();
    verify_capture(&file, &captured, &expected).unwrap_err();
    assert_eq!(fs::read(file).unwrap(), b"published bytes, then edited");
}

#[test]
fn rollback_preserves_two_arrivals_and_reports_the_recovery_path() {
    let project = Project::new();
    let file = project.0.join(FILE_NAME);
    let captured = project.0.join("withdrawn");
    fs::write(&file, b"published").unwrap();
    let expected = Snapshot::read(&file).unwrap().unwrap();
    fs::write(&file, b"first edit").unwrap();
    publish_new(&file, &captured).unwrap();
    fs::write(&file, b"second edit").unwrap();
    let error = verify_capture(&file, &captured, &expected).unwrap_err();
    assert!(error.message.contains(captured.to_str().unwrap()));
    assert_eq!(fs::read(file).unwrap(), b"second edit");
    assert_eq!(fs::read(captured).unwrap(), b"first edit");
}

#[cfg(unix)]
#[test]
fn identical_bytes_in_a_replacement_are_still_the_editors_file() {
    use std::os::unix::fs::MetadataExt;
    let project = Project::new();
    let file = project.0.join(FILE_NAME);
    let target = inspect(&project.0).unwrap();
    let replacement = project.0.join("editor");
    fs::write(&replacement, b"block").unwrap();
    let inode = fs::metadata(&replacement).unwrap().ino();
    let error = commit_change(&target, FileChange::Create(b"block".to_vec()), || {
        fs::rename(replacement, &file).unwrap();
        Err(Error::new(
            "RECORD_FIXTURE_FAILURE",
            "simulated record write failure",
        ))
    })
    .unwrap_err();
    assert_eq!(error.code, "SKILL_HEALTH_LINE_CONFLICT");
    assert_eq!(fs::metadata(file).unwrap().ino(), inode);
}
