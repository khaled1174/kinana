//! 0.7 level 1 (owner decision 5a, 2026-11-30): Kinana's line in
//! `CLAUDE.local.md` is written from the app only. No CLI source names the
//! module that writes it, and the CLI's help has no command for it.
use std::fs;
use std::path::Path;
use std::process::Command;

#[test]
fn no_cli_command_writes_the_skill_health_line() {
    let sources = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut checked = 0;
    for entry in fs::read_dir(&sources).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_some_and(|extension| extension == "rs") {
            let text = fs::read_to_string(&path).unwrap();
            for needle in ["skill_health_line", "CLAUDE.local.md"] {
                assert!(!text.contains(needle), "{} names {needle}", path.display());
            }
            checked += 1;
        }
    }
    assert!(checked > 0);
    let help = Command::new(env!("CARGO_BIN_EXE_kinana"))
        .arg("--help")
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&help.stdout).to_lowercase();
    assert!(text.contains("report"), "{text}");
    assert!(!text.contains("claude.local"), "{text}");
}
