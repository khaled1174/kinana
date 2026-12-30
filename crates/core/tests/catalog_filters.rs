//! The desktop list answers favorites, audit and state from the facts in one
//! catalog reply. `tests/fixtures/catalog-filters.json` holds what the core
//! itself answers for every combination of them on a generated vault, and
//! app/tests/catalog-filters.test.mjs holds the interface to the same file.
mod support;

use kinana_core::{
    ClassificationProposal, Description, ImportOptions, SkillMetadata, catalog,
    catalog::CatalogFilter, import, index, vault::Vault,
};
use serde_json::{Value, json};
use std::{collections::BTreeSet, fs, path::Path, process::Command};

const FIXTURE: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../tests/fixtures/catalog-filters.json"
);
const AUDITS: [&str; 4] = ["clean", "review", "risky", "unscanned"];
const STATES: [&str; 5] = [
    "pending",
    "proposal",
    "approved",
    "original",
    catalog::AUTO_UNREVIEWED,
];
const APPROVED_AT: &str = "2026-12-01T00:00:00Z";

/// A fixed linear congruential sequence: the same vault on every run.
struct Dice(u64);
impl Dice {
    fn roll(&mut self, sides: u64) -> u64 {
        self.0 = (self.0 * 1_103_515_245 + 12_345) % (1 << 31);
        (self.0 >> 12) % sides
    }
}

fn commit(root: &Path, message: &str) {
    for args in [vec!["add", "-A"], vec!["commit", "-qm", message]] {
        let output = Command::new("git")
            .arg("-C")
            .arg(root)
            .args(["-c", "user.name=Kinana Test"])
            .args(["-c", "user.email=test@example.invalid"])
            .args(&args)
            .output()
            .unwrap();
        assert!(output.status.success(), "git {args:?}: {output:?}");
    }
}

fn change(vault: &Vault, id: &str, edit: impl FnOnce(&mut SkillMetadata)) {
    let path = vault.root.join(format!("meta/{id}.toml"));
    let mut metadata: SkillMetadata = toml::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
    edit(&mut metadata);
    fs::write(path, toml::to_string_pretty(&metadata).unwrap()).unwrap();
}

fn approve(metadata: &mut SkillMetadata, at: &str) {
    metadata.description = Description {
        improved: Some("Improved text.".into()),
        active: "improved".into(),
        approved_at: Some(at.into()),
        ..metadata.description.clone()
    };
}

/// 36 skills with independent facts, and an approval history in which some
/// descriptions were approved automatically and some of those kept by hand.
fn generated(root: &Path) -> Vault {
    let vault = Vault::new(root.join("vault"), root.join("cache/index.db"));
    vault.init(false).unwrap();
    let mut dice = Dice(7);
    let ids: Vec<String> = (0..36).map(|n| format!("skill-{n:02}")).collect();
    for id in &ids {
        let directory = root.join("collection").join(id);
        fs::create_dir_all(&directory).unwrap();
        let word = ["harbor", "meadow"][dice.roll(2) as usize];
        fs::write(
            directory.join("SKILL.md"),
            format!("---\nname: {id}\ndescription: Notes about the {word}\n---\nBody.\n"),
        )
        .unwrap();
    }
    import::add(
        &vault,
        root.join("collection").to_str().unwrap(),
        &root.join("state"),
        &ImportOptions {
            all: true,
            ..Default::default()
        },
    )
    .unwrap();
    let mut automatic = Vec::new();
    for id in &ids {
        let (audit, pinned) = (AUDITS[dice.roll(4) as usize], dice.roll(3) == 0);
        let (by, proposed, approval) = (dice.roll(3), dice.roll(4) == 0, dice.roll(4));
        change(&vault, id, |metadata| {
            metadata.pinned = pinned;
            metadata.audit.level = audit.into();
            metadata.classification.classified_by =
                ["pending", "keywords", "claude"][by as usize].into();
            if proposed {
                metadata.proposal = Some(
                    serde_json::from_value::<ClassificationProposal>(json!({
                        "category": "other", "tags": [], "role": "", "when_to_use": "",
                        "when_not": "", "improved_description": "Another text.",
                        "overlaps_with": [], "confidence": 0.5,
                    }))
                    .unwrap(),
                );
            }
            if approval == 0 {
                approve(metadata, "2026-11-01T00:00:00Z");
            }
        });
        if approval > 1 {
            automatic.push((id, approval == 3));
        }
    }
    commit(&vault.root, "Set the facts");
    for (id, _) in &automatic {
        change(&vault, id, |metadata| approve(metadata, APPROVED_AT));
    }
    commit(
        &vault.root,
        "Approve descriptions automatically for 1 clean skill: generated",
    );
    for (id, _) in automatic.iter().filter(|(_, kept)| *kept) {
        change(&vault, id, |metadata| {
            approve(metadata, "2026-12-02T00:00:00Z")
        });
    }
    commit(&vault.root, "Keep some descriptions");
    index::rebuild_for_vault(&vault.index_path, &vault.root, &vault.records().unwrap()).unwrap();
    vault
}

fn answers(vault: &Vault) -> Value {
    let list = |filter: &CatalogFilter| {
        let report = catalog::list(vault, filter).unwrap();
        assert_eq!(report.warnings, Vec::<String>::new());
        report.items
    };
    let ids = |items: &[catalog::CatalogItem]| -> Vec<String> {
        items.iter().map(|item| item.skill.id.clone()).collect()
    };
    let asks: Vec<Value> = [("", None), ("harbor", Some("codex"))]
        .into_iter()
        .map(|(query, agent)| {
            let asked = CatalogFilter {
                query: query.into(),
                agent: agent.map(str::to_owned),
                ..Default::default()
            };
            let mut cases = Vec::new();
            for pinned in [false, true] {
                for audit in [None].into_iter().chain(AUDITS.map(Some)) {
                    for state in [None].into_iter().chain(STATES.map(Some)) {
                        let found = list(&CatalogFilter {
                            pinned,
                            audit: audit.map(str::to_owned),
                            state: state.map(str::to_owned),
                            ..asked.clone()
                        });
                        cases.push(json!({"pinned": pinned, "audit": audit, "state": state,
                            "ids": ids(&found)}));
                    }
                }
            }
            json!({"query": query, "agent": agent, "ids": ids(&list(&asked)), "cases": cases})
        })
        .collect();
    let items: Vec<Value> = list(&CatalogFilter::default())
        .iter()
        .map(|item| {
            json!({
                "skill": {"id": item.skill.id, "pinned": item.skill.pinned,
                    "audit_level": item.skill.audit_level},
                "state": item.state,
                "auto_approved_unreviewed": item.auto_approved_unreviewed,
            })
        })
        .collect();
    json!({"items": items, "asks": asks})
}

/// One line for each skill and each case, so a changed rule reads as a diff.
fn text(value: &Value) -> String {
    let lines = |rows: &Value| {
        let rows = rows.as_array().unwrap().iter();
        rows.map(Value::to_string).collect::<Vec<_>>().join(",\n")
    };
    let asks: Vec<String> = value["asks"]
        .as_array()
        .unwrap()
        .iter()
        .map(|ask| {
            format!(
                "{{\"query\":{},\"agent\":{},\"ids\":{},\"cases\":[\n{}\n]}}",
                ask["query"],
                ask["agent"],
                ask["ids"],
                lines(&ask["cases"])
            )
        })
        .collect();
    format!(
        "{{\"items\":[\n{}\n],\"asks\":[\n{}\n]}}\n",
        lines(&value["items"]),
        asks.join(",\n")
    )
}

#[test]
fn the_shared_filter_answers_are_the_ones_the_core_gives() {
    let root = support::temp_dir().unwrap();
    let answers = answers(&generated(&root));
    fs::remove_dir_all(&root).unwrap();
    // The vault is worth comparing on only if every fact and answer occurs.
    let items = answers["items"].as_array().unwrap();
    let seen = |pointer: &str| -> BTreeSet<String> {
        items
            .iter()
            .map(|item| item.pointer(pointer).unwrap().to_string())
            .collect()
    };
    assert_eq!(seen("/skill/pinned").len(), 2);
    assert_eq!(seen("/skill/audit_level").len(), AUDITS.len());
    assert_eq!(seen("/state").len(), STATES.len() - 1);
    assert_eq!(seen("/auto_approved_unreviewed").len(), 2);
    assert!(
        items
            .iter()
            .any(|item| item["state"] == "proposal" && item["auto_approved_unreviewed"] == true)
    );

    let actual = text(&answers);
    let expected = fs::read_to_string(FIXTURE).unwrap_or_default();
    if actual != expected {
        let written = Path::new(env!("CARGO_TARGET_TMPDIR")).join("catalog-filters.json");
        fs::write(&written, actual).unwrap();
        panic!(
            "The core's answers differ from {FIXTURE}. If the rule was meant to change, copy {} over it and run the interface tests.",
            written.display()
        );
    }
}
