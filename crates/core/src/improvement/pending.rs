//! The pending «اقترح تحسينًا» proposals (proposal §3.8): one per skill,
//! kept in local state next to the index, never in the vault or Git.
//!
//! The file is `improvements-<blake3(vault root)>.json` in the state
//! directory (`~/.kinana/` for the default vault), replaced atomically at
//! mode 0600 under the writer lease and the file's lock, as skill health's
//! file is ([`crate::local_state`]). A proposal saved for a version of the
//! skill that has since changed (its SKILL.md as built, or its active
//! description) is stale: shown as made for an earlier source and never
//! approvable.
use super::check::{self, Checked, State};
use crate::vault::Vault;
use crate::{Error, Result, local_state};
use serde::{Deserialize, Serialize};

/// The state file's name before the vault's scope.
pub const FILE_PREFIX: &str = "improvements";
/// The format of the state file.
pub const STATE_VERSION: u32 = 1;
/// A pending proposal made for an earlier source (proposal §3.10).
pub const SOURCE_CHANGED: &str = "IMPROVEMENT_SOURCE_CHANGED";
/// The state file cannot be read (recommendation of the implementer,
/// waiting for the owner).
pub const STATE_UNREADABLE: &str = "IMPROVEMENT_STATE_UNREADABLE";

/// One saved proposal: the checked reply and how it was made.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Pending {
    /// `claude` or `pi`.
    pub provider: String,
    /// The model from the classification settings, when one is set.
    pub model: Option<String>,
    /// When the reply arrived, UTC.
    pub created_at: String,
    pub checked: Checked,
}

impl Pending {
    pub fn id(&self) -> &str {
        &self.checked.id
    }
}

/// A saved proposal and whether it still belongs to the skill as it is.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Shown {
    pub pending: Pending,
    /// The skill's SKILL.md as built, or its active description, changed
    /// after the proposal, or the skill cannot be read now.
    pub stale: bool,
    /// [`SOURCE_CHANGED`] when stale.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason_code: Option<String>,
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct PendingState {
    version: u32,
    proposals: Vec<Pending>,
}

fn unreadable() -> Error {
    Error::new(
        STATE_UNREADABLE,
        "The pending improvements file cannot be read; it was left as it is",
    )
}

struct Loaded {
    path: std::path::PathBuf,
    prior: Option<crate::activation_transaction::Snapshot>,
    state: PendingState,
}

fn load(vault: &Vault) -> Result<Loaded> {
    let path = local_state::vault_scoped_path(vault, FILE_PREFIX)?;
    let prior = local_state::read(&path)?;
    let state = match &prior {
        Some(snapshot) => decode(snapshot.bytes().ok_or_else(unreadable)?)?,
        None => PendingState {
            version: STATE_VERSION,
            proposals: Vec::new(),
        },
    };
    Ok(Loaded { path, prior, state })
}

fn decode(bytes: &[u8]) -> Result<PendingState> {
    let state: PendingState = serde_json::from_slice(bytes).map_err(|_| unreadable())?;
    let mut ids = std::collections::BTreeSet::new();
    let valid = state.version == STATE_VERSION
        && state.proposals.iter().all(|pending| {
            crate::vault::validate_id(pending.id()).is_ok()
                && matches!(pending.provider.as_str(), "claude" | "pi")
                && ids.insert(pending.id().to_owned())
        });
    if valid { Ok(state) } else { Err(unreadable()) }
}

fn save_state(loaded: Loaded) -> Result<()> {
    let data = serde_json::to_vec(&loaded.state).map_err(|_| unreadable())?;
    local_state::write_private(loaded.path, loaded.prior, data)
}

/// Whether `saved` was made for the skill as it is in `now`: the same
/// SKILL.md as built and the same active description.
pub fn same_source(saved: &State, now: &State) -> bool {
    saved.skill_md == now.skill_md && saved.description == now.description
}

fn shown(vault: &Vault, pending: Pending) -> Shown {
    let fresh = check::current_state(vault, pending.id())
        .is_ok_and(|now| same_source(&pending.checked.state, &now));
    Shown {
        pending,
        stale: !fresh,
        reason_code: (!fresh).then(|| SOURCE_CHANGED.into()),
    }
}

/// The pending proposal for `id`, if there is one.
pub fn get(vault: &Vault, id: &str) -> Result<Option<Shown>> {
    crate::vault::validate_id(id)?;
    let state = load(vault)?.state;
    Ok(state
        .proposals
        .into_iter()
        .find(|pending| pending.id() == id)
        .map(|pending| shown(vault, pending)))
}

/// Every pending proposal, by skill id.
pub fn list(vault: &Vault) -> Result<Vec<Shown>> {
    let mut proposals = load(vault)?.state.proposals;
    proposals.sort_by(|a, b| a.id().cmp(b.id()));
    Ok(proposals
        .into_iter()
        .map(|pending| shown(vault, pending))
        .collect())
}

/// Save `pending` as the proposal for its skill, in place of any earlier
/// one. Returns whether one was replaced. The caller has the user's
/// confirmation for a replacement (the estimate token binds it).
pub fn save(vault: &Vault, pending: Pending) -> Result<bool> {
    crate::vault::validate_id(pending.id())?;
    if !matches!(pending.provider.as_str(), "claude" | "pi") {
        return Err(Error::new(
            "INVALID_AGENT",
            "A pending improvement comes from claude or pi",
        ));
    }
    let (_guard, _lock) = local_state::writing(vault, FILE_PREFIX)?;
    let mut loaded = load(vault)?;
    let before = loaded.state.proposals.len();
    loaded
        .state
        .proposals
        .retain(|saved| saved.id() != pending.id());
    let replaced = loaded.state.proposals.len() != before;
    loaded.state.proposals.push(pending);
    save_state(loaded)?;
    Ok(replaced)
}

/// Remove the pending proposal for `id` only when it is the one made at
/// `created_at` with `reply`: after an approval, a proposal saved in the
/// meantime stays (L1, cross review of 0.9). Returns whether one was
/// removed; otherwise nothing is written.
pub fn discard_if_same(
    vault: &Vault,
    id: &str,
    created_at: &str,
    reply: &check::Reply,
) -> Result<bool> {
    crate::vault::validate_id(id)?;
    let (_guard, _lock) = local_state::writing(vault, FILE_PREFIX)?;
    let mut loaded = load(vault)?;
    let before = loaded.state.proposals.len();
    loaded.state.proposals.retain(|saved| {
        saved.id() != id || saved.created_at != created_at || saved.checked.reply != *reply
    });
    if loaded.state.proposals.len() == before {
        return Ok(false);
    }
    save_state(loaded)?;
    Ok(true)
}

/// Remove the pending proposal for `id` from the file, and nothing else.
/// Returns whether there was one; with none, nothing is written.
pub fn discard(vault: &Vault, id: &str) -> Result<bool> {
    crate::vault::validate_id(id)?;
    let (_guard, _lock) = local_state::writing(vault, FILE_PREFIX)?;
    let mut loaded = load(vault)?;
    let before = loaded.state.proposals.len();
    loaded.state.proposals.retain(|saved| saved.id() != id);
    if loaded.state.proposals.len() == before {
        return Ok(false);
    }
    save_state(loaded)?;
    Ok(true)
}
