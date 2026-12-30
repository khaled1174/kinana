//! The desktop list answers favorites, audit and state by the values in the rows
//! of the whole catalog. This holds the core to that: every combination must list
//! the rows with those values. `tests/fixtures/catalog-filters.json` keeps the
//! core's answers, and app/tests/catalog-filters.test.mjs compares the interface.
mod support;

use kinana_core::{
    ClassificationProposal, Description, ImportOptions, SkillMetadata, catalog,
    catalog::CatalogFilter, import, vault::Vault,
};
use serde_json::{Value, json};
use std::{collections::BTreeSet, fs, path::Path};

const FIXTURE: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../tests/fixtures/catalog-filters.json"
);
const AUDITS: [&str; 4] = ["clean", "review", "risky", "unscanned"];
const STATES: [&str; 4] = ["pending", "proposal", "approved", "original"];

/// A fixed linear congruential sequence: the same vault on every run.
struct Dice(u64);
impl Dice {
    fn roll(&mut self, sides: u64) -> u64 {
        self.0 = (self.0 * 1_103_515_245 + 12_345) % (1 << 31);
        (self.0 >> 12) % sides
    }
}

/// 36 skills with independent facts.
fn generated(root: &Path) -> Vault {
    let vault = Vault::new(root.join("vault"), root.join("cache/index.db"));
    vault.init(false).unwrap();
    let ids: Vec<String> = (0..36).map(|n| format!("skill-{n:02}")).collect();
    for id in &ids {
        let directory = root.join("collection").join(id);
        fs::create_dir_all(&directory).unwrap();
        fs::write(
            directory.join("SKILL.md"),
            format!("---\nname: {id}\ndescription: Notes\n---\nBody.\n"),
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
    let mut dice = Dice(7);
    for id in &ids {
        let path = vault.root.join(format!("meta/{id}.toml"));
        let mut metadata: SkillMetadata =
            toml::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        metadata.pinned = dice.roll(3) == 0;
        metadata.audit.level = AUDITS[dice.roll(4) as usize].into();
        metadata.classification.classified_by =
            ["pending", "keywords", "claude"][dice.roll(3) as usize].into();
        if dice.roll(4) == 0 {
            metadata.proposal = Some(
                serde_json::from_value::<ClassificationProposal>(json!({
                    "category": "other", "tags": [], "role": "", "when_to_use": "",
                    "when_not": "", "improved_description": "Another text.",
                    "overlaps_with": [], "confidence": 0.5,
                }))
                .unwrap(),
            );
        }
        if dice.roll(2) == 0 {
            metadata.description = Description {
                improved: Some("Improved text.".into()),
                active: "improved".into(),
                approved_at: Some("2026-12-01T00:00:00Z".into()),
                ..metadata.description
            };
        }
        fs::write(path, toml::to_string_pretty(&metadata).unwrap()).unwrap();
    }
    vault
}

/// One line for each skill and each combination, so a changed rule reads as a diff.
fn text(value: &Value) -> String {
    let lines = |rows: &Value| {
        let rows = rows.as_array().unwrap().iter();
        rows.map(Value::to_string).collect::<Vec<_>>().join(",\n")
    };
    format!(
        "{{\"items\":[\n{}\n],\"cases\":[\n{}\n]}}\n",
        lines(&value["items"]),
        lines(&value["cases"])
    )
}

#[test]
fn favorites_audit_and_state_list_the_rows_that_hold_those_values() {
    let root = support::temp_dir().unwrap();
    let vault = generated(&root);
    let whole = catalog::list(&vault, &CatalogFilter::default()).unwrap();
    assert_eq!(whole.warnings, Vec::<String>::new());
    let mut cases = Vec::new();
    for pinned in [false, true] {
        for audit in [None].into_iter().chain(AUDITS.map(Some)) {
            for state in [None].into_iter().chain(STATES.map(Some)) {
                let filter = CatalogFilter {
                    pinned,
                    audit: audit.map(str::to_owned),
                    state: state.map(str::to_owned),
                    ..Default::default()
                };
                let found = catalog::list(&vault, &filter).unwrap();
                assert_eq!(found.total, whole.total);
                // Whole rows, not only their IDs: a filter changes no value.
                let rows = |items: &[&catalog::CatalogItem]| serde_json::to_value(items).unwrap();
                let expected: Vec<_> = whole
                    .items
                    .iter()
                    .filter(|item| {
                        (!pinned || item.skill.pinned)
                            && audit.is_none_or(|audit| item.skill.audit_level == audit)
                            && state.is_none_or(|state| item.state == state)
                    })
                    .collect();
                assert_eq!(
                    rows(&found.items.iter().collect::<Vec<_>>()),
                    rows(&expected),
                    "{filter:?}"
                );
                let ids: Vec<_> = found.items.iter().map(|item| &item.skill.id).collect();
                cases.push(json!({"pinned": pinned, "audit": audit, "state": state, "ids": ids}));
            }
        }
    }
    fs::remove_dir_all(&root).unwrap();

    // The vault is worth comparing on only if every value occurs.
    let seen = |value: fn(&catalog::CatalogItem) -> String| {
        whole.items.iter().map(value).collect::<BTreeSet<_>>().len()
    };
    assert_eq!(seen(|item| item.skill.pinned.to_string()), 2);
    assert_eq!(seen(|item| item.skill.audit_level.clone()), AUDITS.len());
    assert_eq!(seen(|item| item.state.clone()), STATES.len());

    let items: Vec<_> = whole
        .items
        .iter()
        .map(|item| {
            json!({"skill": {"id": item.skill.id, "pinned": item.skill.pinned,
                "audit_level": item.skill.audit_level}, "state": item.state})
        })
        .collect();
    let actual = text(&json!({"items": items, "cases": cases}));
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
