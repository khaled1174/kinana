//! C18 (0.6, L2): the load check is a hint. Its most severe results leave the
//! audit level as it was and do not stop an activation.
mod support;
use kinana_core::{
    ImportOptions,
    agent_load::{self, Effect, LoadAgent},
    audit, hash, import,
    projects::{self, Control, Request},
    vault::Vault,
};
use std::fs;

#[test]
fn the_most_severe_load_result_changes_neither_the_audit_nor_activation() {
    let root = support::temp_dir().unwrap();
    let vault = Vault::new(root.join("vault"), root.join("state/index.db"));
    vault.init(false).unwrap();
    let source = root.join("source");
    fs::create_dir(&source).unwrap();
    // Cursor's documentation is contradicted (CU-1: capitals and an
    // underscore), Codex loads it with a caveat (CX-2), and the body is long.
    fs::write(
        source.join("SKILL.md"),
        format!(
            "---\nname: Review_Local\ndescription: Review local design notes before a release\ndisable-model-invocation: true\n---\n{}",
            "Read the notes.\n".repeat(600)
        ),
    )
    .unwrap();
    let report = import::add(
        &vault,
        source.to_str().unwrap(),
        &root.join("scratch"),
        &ImportOptions::default(),
    )
    .unwrap();
    let id = report.imported[0].clone();
    let skill = vault.root.join("skills").join(&id);
    let level = vault.show(&id).unwrap().skill.audit_level;
    let audited = audit::audit_skill(&skill).unwrap().level;
    let vault_hash = hash::hash_directory(&vault.root).unwrap();

    let rows = agent_load::check(&skill).unwrap();
    let cursor = rows
        .iter()
        .find(|row| row.agent == LoadAgent::Cursor)
        .unwrap();
    assert_eq!(cursor.status, Effect::ContradictsDocs);
    let codex = rows
        .iter()
        .find(|row| row.agent == LoadAgent::Codex)
        .unwrap();
    assert_eq!(codex.status, Effect::LoadsWithCaveat);

    assert_eq!(vault.show(&id).unwrap().skill.audit_level, level);
    assert_eq!(audit::audit_skill(&skill).unwrap().level, audited);
    assert_eq!(hash::hash_directory(&vault.root).unwrap(), vault_hash);

    for agent in ["cursor", "claude"] {
        let project = root.join(format!("project-{agent}"));
        fs::create_dir(&project).unwrap();
        let request = Request::Use {
            project: project.clone(),
            selections: vec![id.clone()],
            agent: agent.into(),
            mode: "copy".into(),
            include_secondary: vec![],
        };
        let preview = projects::preview(&vault, &root, &request).unwrap();
        assert!(preview.changed, "{agent}");
        projects::apply(&vault, &root, &request, &preview.token, &Control::default()).unwrap();
    }
    let listed = projects::list(&vault, &[]).unwrap();
    assert_eq!(listed.len(), 2);
    assert!(
        listed
            .iter()
            .all(|project| project.activations.iter().all(|a| a.state == "current"))
    );
    let _ = fs::remove_dir_all(&root);
}
