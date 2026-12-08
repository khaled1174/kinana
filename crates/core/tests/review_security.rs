//! Regression tests for the independent security review of 0.8 (phase 4),
//! KIN-27, on the automatic approval (`review::approve_not_risky`). Each test
//! is named after the review finding it fixes. The vault is a temporary one.
use kinana_core::{
    ClassificationProposal, ImportOptions, Result, edit, import, review, vault::Vault,
};
use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT: AtomicU64 = AtomicU64::new(0);
const ID: &str = "deployer";
const ORIGINAL: &str = "Deploys the staging site.";

struct Temp(PathBuf);
impl Temp {
    fn new() -> Result<Self> {
        let root = std::env::temp_dir().canonicalize()?.join(format!(
            "kinana-review-security-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed),
        ));
        fs::create_dir(&root)?;
        Ok(Self(root))
    }

    /// A vault with `deployer` and a pending proposal of `description`.
    fn vault(&self, description: &str) -> Result<Vault> {
        self.vault_with(ORIGINAL, description)
    }

    /// [`Temp::vault`] with `original` as SKILL.md's description.
    fn vault_with(&self, original: &str, description: &str) -> Result<Vault> {
        let vault = Vault::new(self.0.join("vault"), self.0.join("cache/index.db"));
        vault.init(false)?;
        let source = self.0.join("source");
        fs::create_dir(&source)?;
        fs::write(
            source.join("SKILL.md"),
            format!(
                "---\nname: {ID}\ndescription: {original}\n---\n# Deployer\nScore three directions before choosing one.\n"
            ),
        )?;
        import::add(
            &vault,
            &source.to_string_lossy(),
            &self.0.join("state"),
            &ImportOptions::default(),
        )?;
        let mut metadata = edit::read_metadata(&vault, ID)?;
        metadata.proposal = Some(ClassificationProposal {
            category: "other".into(),
            stack: vec![],
            stage: vec![],
            tags: vec![],
            role: "Deploy".into(),
            when_to_use: "Deploying".into(),
            when_not: "Reviews".into(),
            improved_description: description.into(),
            overlaps_with: Vec::new(),
            confidence: 0.9,
            category_reason: String::new(),
            description_support: Vec::new(),
        });
        edit::apply(
            &vault,
            &BTreeMap::from([(ID.to_string(), metadata)]),
            "Save a pending proposal",
            false,
        )?;
        Ok(vault)
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        let _cleanup = fs::remove_dir_all(&self.0);
    }
}

/// Minor (reading, 7a): the automatic approval read the vault's SKILL.md
/// with `std::fs`, which follows a link, and then again through the pinned
/// reader. It now reads it once, through the pinned reader: a SKILL.md with
/// a second hard link (here to a copy outside the skill, the same bytes) is
/// not read, and the proposal waits with SKILL_MD_UNREADABLE.
#[test]
fn reading_the_automatic_approval_reads_skill_md_through_the_pinned_reader() -> Result<()> {
    let temp = Temp::new()?;
    let vault = temp.vault(ORIGINAL)?;
    let skill_md = vault.root.join("skills").join(ID).join("SKILL.md");
    let outside = temp.0.join("outside-SKILL.md");
    fs::hard_link(&skill_md, &outside)?;
    let outcome = review::approve_not_risky(&vault, &[ID.to_string()])?;
    assert!(outcome.approved.is_none(), "{outcome:?}");
    assert_eq!(
        outcome.refused[ID].reason_code,
        review::SKILL_MD_UNREADABLE,
        "{outcome:?}"
    );
    // One link again: approved.
    fs::remove_file(&outside)?;
    let outcome = review::approve_not_risky(&vault, &[ID.to_string()])?;
    assert_eq!(
        outcome.approved.map(|approval| approval.ids),
        Some(vec![ID.to_string()])
    );
    Ok(())
}

/// Minor (reading, 7b): `description_support` read back from meta holds at
/// most `SUPPORT_ITEMS_LIMIT` items, each within the agent's limits, as an
/// agent's answer must (Kinana never writes more); a list beyond them (an
/// edited meta file) is read as no quotes, which only keeps the proposal
/// waiting.
#[test]
fn reading_quotes_from_meta_are_limited_as_an_agent_answer() -> Result<()> {
    use kinana_core::SupportClaim;
    use kinana_core::agent_runner::{SUPPORT_ITEMS_LIMIT, SUPPORT_TEXT_LIMIT};
    let temp = Temp::new()?;
    let vault = temp.vault(ORIGINAL)?;
    let quote = "Score three directions before choosing one.";
    let mut metadata = edit::read_metadata(&vault, ID)?;
    metadata
        .proposal
        .as_mut()
        .expect("pending")
        .description_support = vec![
        SupportClaim {
            sentence: "Scores three directions.".into(),
            file: "SKILL.md".into(),
            quote: quote.into(),
        };
        SUPPORT_ITEMS_LIMIT
    ];
    edit::apply(
        &vault,
        &BTreeMap::from([(ID.to_string(), metadata)]),
        "Save the quotes",
        false,
    )?;
    let read = || -> Result<usize> {
        Ok(edit::read_metadata(&vault, ID)?
            .proposal
            .expect("pending")
            .description_support
            .len())
    };
    assert_eq!(read()?, SUPPORT_ITEMS_LIMIT);
    // The meta file edited by hand: one item more, or one quote too long.
    let path = vault.root.join("meta").join(format!("{ID}.toml"));
    let written = fs::read_to_string(&path)?;
    let edit_items = |change: &dyn Fn(&mut Vec<toml::Value>)| -> Result<()> {
        let mut value: toml::Value = toml::from_str(&written).expect("meta");
        let items = value
            .get_mut("proposal_dimensions")
            .and_then(|proposal| proposal.get_mut("description_support"))
            .and_then(toml::Value::as_array_mut)
            .expect("description_support in [proposal_dimensions]");
        change(items);
        fs::write(&path, toml::to_string(&value).expect("toml"))?;
        Ok(())
    };
    edit_items(&|items| items.push(items[0].clone()))?;
    assert_eq!(read()?, 0);
    edit_items(&|items| {
        items.truncate(1);
        items[0]["quote"] = toml::Value::String("x ".repeat(SUPPORT_TEXT_LIMIT));
    })?;
    assert_eq!(read()?, 0);
    edit_items(&|items| items.truncate(1))?;
    assert_eq!(read()?, 1);
    Ok(())
}

/// Active description (automated security review of the 0.8 fixes,
/// medium): a proposal that leaves out a restriction of the description
/// the user approved (not of SKILL.md's original) was approved
/// automatically. It waits with DESCRIPTION_DROPS_ORIGINAL, and the review
/// lists the dropped sentence.
#[test]
fn active_dropping_a_restriction_of_the_approved_description_waits() -> Result<()> {
    let temp = Temp::new()?;
    let vault = temp.vault(ORIGINAL)?;
    let approved = format!("{ORIGINAL} Never touches production.");
    let mut metadata = edit::read_metadata(&vault, ID)?;
    metadata.description.improved = Some(approved.clone());
    metadata.description.active = "improved".into();
    metadata.description.approved_at = Some("2026-12-04T00:00:00Z".into());
    edit::apply(
        &vault,
        &BTreeMap::from([(ID.to_string(), metadata)]),
        "Approve an improved description",
        false,
    )?;
    let dropped = kinana_core::description_support::SentenceSupport {
        sentence: "Never touches production.".into(),
        supported: false,
        reason_code: Some(kinana_core::description_support::ORIGINAL_SENTENCE_DROPPED.into()),
        file: None,
        quote: None,
        hints: vec![kinana_core::description_support::HINT_NEGATION.into()],
    };
    // The pending proposal is the original: nothing new, a restriction of
    // the approved description left out.
    assert_eq!(
        review::pending_support(&vault, ID)?,
        std::slice::from_ref(&dropped)
    );
    let outcome = review::approve_not_risky(&vault, &[ID.to_string()])?;
    assert!(outcome.approved.is_none(), "{outcome:?}");
    assert_eq!(
        outcome.refused[ID].reason_code,
        review::DESCRIPTION_DROPS_ORIGINAL
    );
    assert_eq!(outcome.refused[ID].sentences, [dropped]);
    // Kept, it is approved.
    let mut metadata = edit::read_metadata(&vault, ID)?;
    metadata
        .proposal
        .as_mut()
        .expect("pending")
        .improved_description = format!("{approved} Deploys on request.");
    metadata
        .proposal
        .as_mut()
        .expect("pending")
        .description_support = vec![kinana_core::SupportClaim {
        sentence: "Deploys on request.".into(),
        file: "SKILL.md".into(),
        quote: "Score three directions before choosing one.".into(),
    }];
    edit::apply(
        &vault,
        &BTreeMap::from([(ID.to_string(), metadata)]),
        "Keep the restriction",
        false,
    )?;
    assert!(
        review::pending_support(&vault, ID)?
            .iter()
            .all(|item| item.reason_code.as_deref() != Some("ORIGINAL_SENTENCE_DROPPED"))
    );
    Ok(())
}

/// Restriction words (automated security review of the 0.8 fixes, medium):
/// the list missed common negations and restrictions ("unless", "n't"
/// words other than "don't", and Arabic words with a prefix such as «ولا»).
/// Each dropped sentence below stops the automatic approval.
#[test]
fn restriction_words_dropping_each_restriction_stops_the_automatic_approval() -> Result<()> {
    for restriction in [
        "Don't run it on prod.",
        "Use it unless the user objects.",
        "ولا تشغله.",
    ] {
        let temp = Temp::new()?;
        let vault = temp.vault_with(&format!("{ORIGINAL} {restriction}"), ORIGINAL)?;
        let outcome = review::approve_not_risky(&vault, &[ID.to_string()])?;
        assert!(outcome.approved.is_none(), "{restriction}: {outcome:?}");
        let refusal = &outcome.refused[ID];
        assert_eq!(
            refusal.reason_code,
            review::DESCRIPTION_DROPS_ORIGINAL,
            "{restriction}"
        );
        assert_eq!(
            refusal
                .sentences
                .iter()
                .map(|item| item.sentence.as_str())
                .collect::<Vec<_>>(),
            [restriction]
        );
    }
    Ok(())
}
