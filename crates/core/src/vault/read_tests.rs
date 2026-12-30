//! The pass over a whole vault: once per command, with the answers of
//! separate reads.
use super::*;
use crate::{
    Bundle, BundleSkill, ImportOptions, bundles,
    catalog::{self, CatalogFilter},
    edit, groups, import, search, suggest,
};
use std::collections::BTreeSet;
use std::sync::atomic::{AtomicUsize, Ordering};

static NEXT: AtomicUsize = AtomicUsize::new(0);

pub(super) struct Fixture {
    pub(super) root: PathBuf,
    pub(super) vault: Vault,
}

impl Fixture {
    pub(super) fn new(skills: usize) -> Self {
        let root = std::env::temp_dir().canonicalize().unwrap().join(format!(
            "kinana-vault-read-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let vault = Vault::new(root.join("vault"), root.join("state/index-v2.db"));
        fs::create_dir(&root).unwrap();
        vault.init(false).unwrap();
        let sources = (0..skills)
            .map(|skill| {
                let source = root.join(format!("sources/sample-{skill}"));
                fs::create_dir_all(&source).unwrap();
                let word = if skill % 2 == 0 { "even" } else { "odd" };
                fs::write(
                    source.join("SKILL.md"),
                    format!("---\nname: sample-{skill}\ndescription: Read an {word} example.\n---\n\nRead it.\n"),
                )
                .unwrap();
                source
            })
            .collect::<Vec<_>>();
        import::import_scan(&vault, &sources, &ImportOptions::default()).unwrap();
        Self { root, vault }
    }

    pub(super) fn edit_meta(&self, id: &str, edit: impl FnOnce(&mut SkillMetadata)) {
        let path = self.vault.root.join(format!("meta/{id}.toml"));
        let mut meta = toml::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        edit(&mut meta);
        fs::write(path, toml::to_string(&meta).unwrap()).unwrap();
    }

    fn bundle(&self, name: &str, ids: &[&str]) {
        let bundle = Bundle {
            name: name.into(),
            title: name.into(),
            agents: vec!["claude".into()],
            skills: ids
                .iter()
                .map(|id| BundleSkill {
                    id: (*id).into(),
                    role: "primary".into(),
                    group: None,
                })
                .collect(),
        };
        fs::write(
            self.vault.root.join(format!("bundles/{name}.toml")),
            toml::to_string(&bundle).unwrap(),
        )
        .unwrap();
    }

    fn reindex(&self) {
        let records = self.vault.records().unwrap();
        index::rebuild_for_vault(&self.vault.index_path, &self.vault.root, &records).unwrap();
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

#[test]
fn a_command_reads_each_skill_once() {
    const SKILLS: usize = 4;
    let f = Fixture::new(SKILLS);
    let project = f.root.join("project");
    fs::create_dir(&project).unwrap();
    let query = CatalogFilter {
        query: "even".into(),
        ..Default::default()
    };
    let v = &f.vault;
    assert_eq!(probe::skills_read(|| bundles::list(v).unwrap()).1, 0);
    for name in ["first", "second", "third"] {
        f.bundle(name, &["sample-0", "sample-1"]);
    }
    let reads = [
        probe::skills_read(|| drop(catalog::list(v, &Default::default()).unwrap())).1,
        probe::skills_read(|| drop(catalog::list(v, &query).unwrap())).1,
        probe::skills_read(|| drop(catalog::brief(v, &Default::default(), 20, 1).unwrap())).1,
        probe::skills_read(|| drop(catalog::brief(v, &query, 20, 1).unwrap())).1,
        probe::skills_read(|| drop(search::search(v, "even").unwrap())).1,
        probe::skills_read(|| drop(groups::discover(v).unwrap())).1,
        probe::skills_read(|| drop(bundles::list(v).unwrap())).1,
        probe::skills_read(|| drop(suggest::suggest(v, &project).unwrap())).1,
    ];
    assert_eq!(reads, [SKILLS; 8]);
    // Nothing is kept: the next command reads the files again.
    f.edit_meta("sample-3", |meta| meta.pinned = true);
    let listed = catalog::list(v, &Default::default()).unwrap();
    assert_eq!(listed.items[0].skill.id, "sample-3");
}

#[test]
fn one_pass_answers_as_separate_reads() {
    let f = Fixture::new(6);
    f.edit_meta("sample-1", |meta| {
        meta.pinned = true;
        meta.classification.category = "testing".into();
        meta.classification.classified_by = "manual".into();
    });
    f.edit_meta("sample-2", |meta| {
        meta.classification.stack = vec!["react".into()];
        meta.classification.classified_by = "manual".into();
    });
    f.edit_meta("sample-4", |meta| {
        meta.pinned = true;
        meta.description.active = "improved".into();
        meta.description.improved = Some("Read an even better example.".into());
        meta.description.approved_at = Some("2026-01-01T00:00:00Z".into());
        meta.classification.classified_by = "manual".into();
    });
    f.reindex();
    let by = |set: &dyn Fn(&mut CatalogFilter)| {
        let mut filter = CatalogFilter::default();
        set(&mut filter);
        filter
    };
    let filters = [
        by(&|_| {}),
        by(&|f| f.query = " even ".into()),
        by(&|f| f.pinned = true),
        by(&|f| f.category = Some("testing".into())),
        by(&|f| f.stack = Some("react".into())),
        by(&|f| f.audit = Some("clean".into())),
        by(&|f| f.agent = Some("codex".into())),
        by(&|f| f.state = Some("pending".into())),
        by(&|f| f.state = Some("approved".into())),
        by(&|f| f.state = Some("original".into())),
        by(&|f| {
            f.query = "example".into();
            f.pinned = true;
        }),
        // Refused alike, a query before a filter.
        by(&|f| f.agent = Some("nobody".into())),
        by(&|f| f.stack = Some("no-such-stack".into())),
        by(&|f| {
            f.query = "!".into();
            f.agent = Some("nobody".into());
        }),
    ];
    for filter in filters {
        let expected = separate_reads(&f.vault, &filter);
        let actual = catalog::list(&f.vault, &filter).map(|report| {
            assert_eq!(report.total, 6);
            report
                .items
                .into_iter()
                .map(|item| (json(&item.skill), item.state, item.classified_by))
                .collect::<Vec<_>>()
        });
        match (actual, expected) {
            (Ok(actual), Ok(expected)) => assert_eq!(actual, expected, "{filter:?}"),
            (Err(actual), Err(expected)) => assert_eq!(
                (actual.code, actual.message),
                (expected.code, expected.message),
                "{filter:?}"
            ),
            (actual, expected) => panic!("{filter:?}: {actual:?} instead of {expected:?}"),
        }
    }
}

pub(super) fn json(record: &SkillRecord) -> String {
    serde_json::to_string(record).unwrap()
}

/// The catalog as it was first written: each step reads the vault itself.
fn separate_reads(vault: &Vault, filter: &CatalogFilter) -> Result<Vec<(String, String, String)>> {
    vault.records()?;
    let matching = if filter.query.trim().is_empty() {
        None
    } else {
        let found = search::search(vault, &filter.query)?;
        Some(
            found
                .items
                .into_iter()
                .map(|s| s.id)
                .collect::<BTreeSet<_>>(),
        )
    };
    let mut items = Vec::new();
    for skill in vault.list(&ListFilter {
        category: filter.category.clone(),
        stack: filter.stack.clone(),
        stage: filter.stage.clone(),
        audit: filter.audit.clone(),
        agent: filter.agent.clone(),
        pinned: filter.pinned,
    })? {
        if matching
            .as_ref()
            .is_some_and(|ids| !ids.contains(&skill.id))
        {
            continue;
        }
        let meta = edit::read_metadata(vault, &skill.id)?;
        let state = if meta.proposal.is_some() {
            "proposal"
        } else if meta.classification.classified_by == "pending" {
            "pending"
        } else if meta.description.active == "improved" {
            "approved"
        } else {
            "original"
        };
        if filter.state.as_ref().is_none_or(|wanted| wanted == state) {
            items.push((
                json(&skill),
                state.into(),
                meta.classification.classified_by,
            ));
        }
    }
    Ok(items)
}
