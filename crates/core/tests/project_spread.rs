//! 0.6 V3a: skill spread across projects, "enabled in N of M projects".
mod support;

use kinana_core::{
    ImportOptions, import,
    projects::{self, Control, LocalSpread, Request, SpreadProject},
    vault::Vault,
};
use std::fs;
use std::path::{Path, PathBuf};

struct Fixture {
    root: PathBuf,
    vault: Vault,
}

impl Fixture {
    fn new() -> Self {
        let root = support::temp_dir().unwrap();
        let vault = Vault::new(root.join("vault"), root.join("state/index.db"));
        vault.init(false).unwrap();
        let source = root.join("source");
        for id in ["alpha", "beta", "gamma"] {
            let directory = source.join(id);
            fs::create_dir_all(&directory).unwrap();
            fs::write(
                directory.join("SKILL.md"),
                format!("---\nname: {id}\ndescription: Review local design\n---\nRead this.\n"),
            )
            .unwrap();
        }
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
        Self { root, vault }
    }

    fn project(&self, name: &str) -> PathBuf {
        let path = self.root.join(name);
        fs::create_dir_all(&path).unwrap();
        path
    }

    fn enable(&self, project: &Path, ids: &[&str], agent: &str) {
        let request = Request::Use {
            project: project.to_path_buf(),
            selections: ids.iter().map(|id| (*id).into()).collect(),
            agent: agent.into(),
            mode: "link".into(),
            include_secondary: vec![],
        };
        let plan = projects::preview(&self.vault, &self.root, &request).unwrap();
        projects::apply(
            &self.vault,
            &self.root,
            &request,
            &plan.token,
            &Control::default(),
        )
        .unwrap();
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn local_skill(project: &Path, directory: &str, name: &str) {
    let target = project.join(directory).join(name);
    fs::create_dir_all(&target).unwrap();
    fs::write(
        target.join("SKILL.md"),
        format!("---\nname: {name}\ndescription: Local only\n---\nRead locally.\n"),
    )
    .unwrap();
}

fn at(path: &Path, name: &str, agents: &[&str]) -> SpreadProject {
    SpreadProject {
        path: path.to_path_buf(),
        name: name.into(),
        agents: agents.iter().map(|agent| (*agent).into()).collect(),
    }
}

#[test]
fn v3a_one_destination_counts_once_unscannable_projects_are_outside_m_and_local_skills_apart() {
    let f = Fixture::new();
    let web = f.project("web");
    let api = f.project("api");
    // Codex and Cursor share .agents/skills: one destination for both.
    f.enable(&web, &["alpha"], "all");
    f.enable(&api, &["alpha"], "codex");
    f.enable(&api, &["beta"], "cursor");
    local_skill(&web, ".claude/skills", "foreign");
    local_skill(&web, ".agents/skills", "foreign");
    let missing = f.root.join("missing");
    let not_a_directory = f.root.join("notes.txt");
    fs::write(&not_a_directory, "not a project\n").unwrap();

    let listed = projects::list(
        &f.vault,
        &[
            web.clone(),
            api.clone(),
            missing.clone(),
            not_a_directory.clone(),
        ],
    )
    .unwrap();
    let web_listed = listed.iter().find(|project| project.path == web).unwrap();
    let shared: Vec<_> = web_listed
        .activations
        .iter()
        .filter(|activation| activation.agent != "claude")
        .map(|activation| (&activation.agent, &activation.target))
        .collect();
    assert_eq!(shared.len(), 2, "{shared:?}");
    assert_eq!(shared[0].1, shared[1].1, "codex and cursor share a target");

    let spread = projects::spread(&listed, &f.vault.records().unwrap());

    assert_eq!(spread.scanned, 2, "M counts only the inspected projects");
    let mut unscanned: Vec<_> = spread
        .unscanned
        .iter()
        .map(|project| (project.path.clone(), project.state.clone()))
        .collect();
    unscanned.sort();
    assert_eq!(
        unscanned,
        vec![
            (missing, "IO_ERROR".to_string()),
            (not_a_directory, "INVALID_PROJECT".to_string()),
        ]
    );
    let counts: Vec<_> = spread
        .skills
        .iter()
        .map(|skill| (skill.id.as_str(), skill.projects.len()))
        .collect();
    assert_eq!(counts, [("alpha", 2), ("beta", 1), ("gamma", 0)]);
    assert_eq!(
        spread.skills[0].projects,
        vec![
            at(&api, "api", &["codex"]),
            at(&web, "web", &["claude", "codex", "cursor"]),
        ],
        "web counts once although three agents use alpha there"
    );
    assert_eq!(
        spread.skills[1].projects,
        vec![at(&api, "api", &["cursor"])]
    );
    // The unmanaged local skill has its own section and is not a vault skill.
    assert_eq!(
        spread.local,
        vec![LocalSpread {
            name: "foreign".into(),
            projects: vec![at(&web, "web", &["claude", "codex"])],
        }]
    );
    assert!(spread.skills.iter().all(|skill| skill.id != "foreign"));
}

#[test]
fn no_projects_gives_zero_of_zero_for_every_skill() {
    let f = Fixture::new();
    let spread = projects::spread(&[], &f.vault.records().unwrap());
    assert_eq!(spread.scanned, 0);
    assert!(spread.unscanned.is_empty() && spread.local.is_empty());
    assert_eq!(spread.skills.len(), 3);
    assert!(spread.skills.iter().all(|skill| skill.projects.is_empty()));
}
