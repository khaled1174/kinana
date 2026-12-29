//! Projects on network volumes (0.8 phase 1, KIN-28; owner decision
//! 2026-12-04). The vault stays on this Mac's disk; a project may be on a
//! network volume (smbfs, afpfs, nfs, webdav) once the user has consented,
//! because saving there is weaker than on a local disk: the volume refuses
//! F_FULLFSYNC and exclusive renames, so Kinana falls back to a plain fsync
//! and a checked rename and reads every published file back.
//!
//! **Where the consent is kept** (the implementer's recommendation, awaiting
//! the owner): in the private local state next to the index
//! ([`crate::local_state`]), one file per vault,
//! `network-projects-<blake3(vault root)>.json` at mode 0600, replaced
//! atomically. Not in the project: the consent is this Mac's user's, and a
//! file on the share would be read by every other machine that opens the
//! project. Not in `projects.toml`: 0.7 reads that file with unknown fields
//! refused. A project is keyed by its path as the activation reads it.
use crate::activation_transaction::Snapshot;
use crate::vault::Vault;
use crate::{Error, Result, index, local_state, volumes};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

const FILE_PREFIX: &str = "network-projects";

/// The error code of a write refused because the project is on a network
/// volume and the user has not consented for it.
pub const CONSENT_REQUIRED: &str = "NETWORK_PROJECT_CONSENT_REQUIRED";

/// What `network-project` reports, and the desktop shows for a project.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct NetworkProjectReport {
    pub project: PathBuf,
    /// Whether the project is on a network volume.
    pub network: bool,
    /// The network file system type, when it is on one.
    pub volume: Option<String>,
    /// Whether the user has consented for this project.
    pub consented: bool,
    /// Whether this command changed the recorded consent.
    pub changed: bool,
    pub dry_run: bool,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Record {
    version: u32,
    /// Project path -> when the consent was given (seconds since 1970).
    projects: BTreeMap<PathBuf, u64>,
}

fn location(vault: &Vault) -> Result<PathBuf> {
    local_state::vault_scoped_path(vault, FILE_PREFIX)
}

fn decode(snapshot: &Snapshot) -> Result<Record> {
    let invalid = || {
        Error::new(
            "NETWORK_CONSENT_INVALID",
            "The local record of network project consents is invalid",
        )
    };
    let record: Record =
        serde_json::from_slice(snapshot.bytes().ok_or_else(invalid)?).map_err(|_| invalid())?;
    if record.version != 1 {
        return Err(invalid());
    }
    Ok(record)
}

fn recorded(vault: &Vault) -> Result<Record> {
    Ok(match local_state::read(&location(vault)?)? {
        Some(snapshot) => decode(&snapshot)?,
        None => Record {
            version: 1,
            ..Record::default()
        },
    })
}

/// Whether the user consented for `project` (a validated path).
pub fn consented(vault: &Vault, project: &Path) -> Result<bool> {
    Ok(recorded(vault)?.projects.contains_key(project))
}

/// The project's network state and consent. Reads only.
pub fn status(vault: &Vault, project: &Path) -> Result<NetworkProjectReport> {
    let project = index::validate_path(project)?;
    let volume = volumes::network_type(&project);
    Ok(NetworkProjectReport {
        consented: volume.is_some() && consented(vault, &project)?,
        network: volume.is_some(),
        volume,
        project,
        changed: false,
        dry_run: false,
    })
}

/// Record (`accept`) or withdraw the consent for a project on a network
/// volume. A project on a local disk has nothing to consent to: nothing is
/// recorded. Withdrawing a consent that is not recorded writes nothing.
pub fn set(
    vault: &Vault,
    project: &Path,
    accept: bool,
    dry_run: bool,
) -> Result<NetworkProjectReport> {
    let mut report = status(vault, project)?;
    report.dry_run = dry_run;
    if accept && !report.network {
        return Ok(report);
    }
    let recorded = if report.network {
        report.consented
    } else {
        consented(vault, &report.project)?
    };
    if recorded == accept {
        return Ok(report);
    }
    report.changed = true;
    report.consented = accept;
    if dry_run {
        return Ok(report);
    }
    let path = location(vault)?;
    let _writing = local_state::writing(vault, FILE_PREFIX)?;
    let prior = local_state::read(&path)?;
    let mut record = match &prior {
        Some(snapshot) => decode(snapshot)?,
        None => Record {
            version: 1,
            ..Record::default()
        },
    };
    if accept {
        record
            .projects
            .insert(report.project.clone(), crate::skill_health::now()?);
    } else {
        record.projects.remove(&report.project);
    }
    let data = serde_json::to_vec_pretty(&record)
        .map_err(|error| Error::new("JSON_ERROR", error.to_string()))?;
    local_state::write_private(path, prior, data)?;
    Ok(report)
}

/// Before any write in `project` (a validated path): the network root the
/// activation transaction may write in, or None for a local project. A
/// project on a network volume without consent (recorded, or `accept` for
/// this command alone) is refused, and nothing is written.
pub(crate) fn gate(vault: &Vault, project: &Path, accept: bool) -> Result<Option<PathBuf>> {
    let Some(volume) = volumes::network_type(project) else {
        return Ok(None);
    };
    if accept || consented(vault, project)? {
        return Ok(Some(project.to_path_buf()));
    }
    Err(Error::decision(
        CONSENT_REQUIRED,
        format!(
            "{} is on a network volume ({volume}). Saving there is weaker than on this Mac's disk: \
             the volume refuses a full sync to the disk, so Kinana uses a plain sync and reads every \
             file back. Consent once for this project in Kinana, or pass --accept-network-project. \
             Nothing was written",
            project.display()
        ),
    ))
}
