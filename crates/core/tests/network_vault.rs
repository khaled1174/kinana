#![cfg(target_os = "macos")]

use kinana_core::{
    ImportOptions, PiSettings, Result, gitlog, import, settings, state, vault::Vault,
};
use std::{
    fs,
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

fn fixture(parent: &Path, name: &str) -> PathBuf {
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let path = parent.join(format!("{name}-{}-{stamp}", std::process::id()));
    fs::create_dir(&path).unwrap();
    path
}

#[test]
fn smb_storage_keeps_git_and_skills_on_the_share_with_a_local_index() -> Result<()> {
    let Some(share) = std::env::var_os("KINANA_TEST_SMB_DIR").map(PathBuf::from) else {
        eprintln!("Set KINANA_TEST_SMB_DIR to run the real SMB vault test");
        return Ok(());
    };
    assert!(share.starts_with("/Volumes") && share.components().count() >= 4 && share.is_dir());
    let server = fixture(&share, "vault-roundtrip");
    let local = fixture(&std::env::temp_dir().canonicalize()?, "kinana-mac");
    let home = local.join("first");
    fs::create_dir(&home)?;
    let other_home = local.join("second");
    fs::create_dir(&other_home)?;
    let index = state::index_path(&home)?;
    let destination = server.join("Shared Skills");
    let previous = Vault::new(home.join("KinanaVault"), index.clone());
    let action = settings::Action::Initialize {
        path: destination.clone(),
    };
    let preview = settings::preview(&previous, &home, &action)?;
    assert!(!destination.exists() && !index.exists());
    assert!(
        preview
            .diagnostic_codes
            .iter()
            .any(|code| code == "NETWORK_VAULT_STORAGE")
    );
    settings::apply(&previous, &home, &action, &preview.token)?;
    assert_eq!(settings::preferred_vault(&home)?, destination);
    assert!(index.is_file());
    assert!(destination.join("Kinana.sparsebundle/bands").is_dir());
    assert!(!destination.join(".kinana-mount.lock").exists());
    let unavailable_preview =
        Vault::connect_preview(destination.clone(), index.clone()).unwrap_err();
    assert_eq!(
        unavailable_preview.code,
        "NETWORK_VAULT_PREVIEW_NEEDS_CONNECTION"
    );
    assert!(!destination.join(".kinana-mount.lock").exists());

    let vault = Vault::connect(destination.clone(), index.clone())?;
    assert_eq!(vault.location(), destination);
    assert_ne!(
        fs::metadata(&vault.root)?.dev(),
        fs::metadata(&index)?.dev()
    );
    let config = vault.config()?;
    let pi = PiSettings {
        enabled: true,
        provider: "openai-codex".into(),
        model: "gpt-5.6-terra".into(),
        ..Default::default()
    };
    let save = settings::Action::Save {
        classification_agent: "pi".into(),
        categories: config.categories,
        stacks: None,
        stages: None,
        scan_paths: vec![],
        record_found_in: false,
        definitions: None,
        pi: Some(pi.clone()),
        claude: None,
        auto_approve_descriptions: None,
    };
    let preview = settings::preview(&vault, &home, &save)?;
    assert!(settings::apply_controlled(&vault, &home, &save, &preview.token, None)?.committed);
    let source = local.join("fixture-skill");
    fs::create_dir(&source)?;
    fs::write(
        source.join("SKILL.md"),
        "---\nname: fixture-skill\ndescription: Read a sample.\n---\n\nRead the sample.\n",
    )?;
    let roots = [source];
    let preview_vault = Vault::connect_preview(destination.clone(), index.clone())?;
    let preview = import::import_scan(
        &preview_vault,
        &roots,
        &ImportOptions {
            dry_run: true,
            ..Default::default()
        },
    )?;
    drop(preview_vault);
    assert_eq!(preview.items.len(), 1);
    assert!(vault.records()?.is_empty());
    assert!(import::import_scan(&vault, &roots, &ImportOptions::default())?.committed);
    let committed = gitlog::head(&vault.root)?;
    let project = local.join("project");
    fs::create_dir(&project)?;
    let mut activation = kinana_core::ActivateOptions {
        project: project.clone(),
        home: home.clone(),
        selections: vec!["fixture-skill".into()],
        agent: "claude".into(),
        mode: "link".into(),
        include_secondary: vec![],
        dry_run: false,
        accept_network: false,
    };
    let link_error = kinana_core::activate::activate(&vault, &activation).unwrap_err();
    assert_eq!(link_error.code, "NETWORK_VAULT_COPY_REQUIRED");
    activation.mode = "copy".into();
    kinana_core::activate::activate(&vault, &activation)?;
    let second = Vault::connect(destination.clone(), state::index_path(&other_home)?).unwrap_err();
    assert_eq!(second.code, "NETWORK_VAULT_BUSY");
    let same_client = Vault::connect(destination.clone(), index.clone())?;
    let last_preview = Vault::connect_preview(destination.clone(), index.clone())?;
    drop(vault);
    assert!(destination.join(".kinana-mount.lock").is_file());
    assert_eq!(same_client.config()?.classification_pi, pi);
    drop(same_client);
    assert!(destination.join(".kinana-mount.lock").is_file());
    assert_eq!(
        Vault::connect(destination.clone(), state::index_path(&other_home)?)
            .unwrap_err()
            .code,
        "NETWORK_VAULT_BUSY"
    );
    drop(last_preview);
    assert!(!destination.join(".kinana-mount.lock").exists());
    let installed_skill = project.join(".claude/skills/fixture-skill/SKILL.md");
    assert!(fs::read_to_string(&installed_skill)?.contains("Read the sample."));

    let disconnected = server.join("Disconnected");
    fs::rename(&destination, &disconnected)?;
    let unavailable = Vault::connect(destination.clone(), index.clone()).unwrap_err();
    assert_eq!(unavailable.code, "NETWORK_VAULT_UNAVAILABLE");
    assert!(!destination.exists());
    fs::rename(&disconnected, &destination)?;

    let reopened = Vault::connect(destination.clone(), state::index_path(&other_home)?)?;
    assert_eq!(gitlog::head(&reopened.root)?, committed);
    assert_eq!(reopened.config()?.classification_pi, pi);
    assert_eq!(reopened.records()?.len(), 1);
    assert_eq!(
        kinana_core::status::status(&reopened, Some(&project))?.projects[0].state,
        "ok"
    );
    fs::create_dir_all(reopened.index_path.parent().unwrap())?;
    kinana_core::index::rebuild(&reopened, false)?;
    assert!(kinana_core::project_registry::record(&reopened, &project, false)?.changed);
    assert!(
        kinana_core::unuse::unuse(
            &reopened,
            &kinana_core::UnuseOptions {
                project,
                ids: vec!["fixture-skill".into()],
                agent: None,
                dry_run: false,
                accept_network: false,
            }
        )?
        .lock_removed
    );
    assert!(!installed_skill.exists());
    drop(reopened);
    assert!(!destination.join(".kinana-mount.lock").exists());

    let claim = destination.join(".kinana-mount.lock");
    let another_device = "01234567-0123-0123-0123-0123456789ab";
    fs::write(&claim, another_device)?;
    let occupied = Vault::connect(destination.clone(), index).unwrap_err();
    assert_eq!(occupied.code, "NETWORK_VAULT_BUSY");
    assert_eq!(fs::read_to_string(&claim)?, another_device);
    fs::remove_file(claim)?;
    fs::remove_dir_all(server)?;
    fs::remove_dir_all(local)?;
    Ok(())
}
