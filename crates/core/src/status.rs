//! Read-only project observations; lock files remain authoritative.
use crate::activation_transaction::Snapshot;
use crate::{
    ActivationStatus, Error, LockedSkill, ProjectLock, ProjectStatus, Result, StatusReport, hash,
    index, lockfile, project_registry, vault::Vault,
};
use std::{
    cell::OnceCell,
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
};

pub(crate) fn source(vault: &Vault, skill: &LockedSkill) -> PathBuf {
    if skill.invocation == "manual" {
        vault.root.join("dist/.manual").join(&skill.id)
    } else {
        vault.root.join("dist").join(&skill.id)
    }
}

/// Generated skills already read during one read-only report, so a skill many
/// projects use is read once. It holds what was read, never a verdict: each
/// activation is still judged against its own lock entry. Create it inside the
/// call that reports and drop it there; a caller that writes must not use it.
#[derive(Default)]
pub(crate) struct Sources(HashMap<PathBuf, Source>);

enum Source {
    ManifestInvalid,
    Unreadable,
    Readable {
        digest: String,
        /// Read only when a lock entry needs it. `None`: unreadable.
        generation: OnceCell<Option<String>>,
    },
}

impl Sources {
    fn read(&mut self, generated: &Path) -> &Source {
        self.0
            .entry(generated.to_path_buf())
            .or_insert_with(|| Source::read(generated))
    }
}

impl Source {
    fn read(generated: &Path) -> Self {
        let manifest = generated.join("SKILL.md");
        let valid_manifest = index::validate_path(&manifest).and_then(|path| {
            if !fs::symlink_metadata(&path)?.is_file() {
                return Err(Error::new(
                    "INVALID_FRONTMATTER",
                    "Generated SKILL.md must be a regular file",
                ));
            }
            crate::frontmatter::read_skill(&path)
        });
        if valid_manifest.is_err() {
            return Self::ManifestInvalid;
        }
        match hash::hash_directory(generated) {
            Ok(digest) => Self::Readable {
                digest,
                generation: OnceCell::new(),
            },
            Err(_) => Self::Unreadable,
        }
    }
}

/// Inspect one activation, reading its generated skill again.
pub(crate) fn inspect(
    vault: &Vault,
    project: &Path,
    skill: &LockedSkill,
) -> Result<ActivationStatus> {
    inspect_with(vault, project, skill, &mut Sources::default())
}

fn inspect_with(
    vault: &Vault,
    project: &Path,
    skill: &LockedSkill,
    sources: &mut Sources,
) -> Result<ActivationStatus> {
    let target = lockfile::target_path(project, skill)?;
    let observation = |state: &str, reason_code: &str, message: &str| ActivationStatus {
        id: skill.id.clone(),
        agent: skill.agent.clone(),
        target: target.clone(),
        state: state.into(),
        message: message.into(),
        reason_code: reason_code.into(),
    };
    let snapshot = match Snapshot::read(&target) {
        Ok(Some(snapshot)) => snapshot,
        Ok(None) => {
            return Ok(observation(
                "broken",
                "ACTIVATION_TARGET_MISSING",
                "Activation target is missing",
            ));
        }
        Err(_) => {
            return Ok(observation(
                "modified",
                "ACTIVATION_TARGET_UNSAFE",
                "Target is unsafe or contains unsupported files; preserved without following links",
            ));
        }
    };
    if skill
        .ownership
        .as_ref()
        .is_some_and(|identity| *identity != snapshot.ownership())
    {
        return Ok(observation(
            "modified",
            "ACTIVATION_TARGET_MODIFIED",
            "Target identity, permissions or contents changed",
        ));
    }
    let generated = source(vault, skill);
    if skill.mode == "link" && snapshot.link() != Some(generated.as_path()) {
        return Ok(observation(
            "modified",
            "ACTIVATION_LINK_REPLACED",
            "Link no longer points to the recorded generated skill",
        ));
    }
    if skill.mode == "copy" && snapshot.digest() != Some(skill.content_hash.as_str()) {
        return Ok(observation(
            "modified",
            "ACTIVATION_COPY_MODIFIED",
            "Copy differs from its recorded activation hash",
        ));
    }
    Ok(match sources.read(&generated) {
        Source::ManifestInvalid => observation(
            "broken",
            "ACTIVATION_MANIFEST_INVALID",
            "Generated skill has a missing, invalid or unsafe SKILL.md",
        ),
        Source::Unreadable => observation(
            "broken",
            "ACTIVATION_SOURCE_MISSING",
            "Generated skill is missing or unsafe",
        ),
        Source::Readable { digest, generation }
            if *digest == skill.content_hash
                && skill.generation_hash.as_ref().is_none_or(|recorded| {
                    generation
                        .get_or_init(|| {
                            crate::build::source_payload(&generated)
                                .ok()
                                .map(|payload| payload.generation_hash())
                        })
                        .as_ref()
                        == Some(recorded)
                }) =>
        {
            observation(
                "current",
                if skill.ownership.is_some() {
                    "ACTIVATION_CURRENT"
                } else {
                    "ACTIVATION_LEGACY_UNOWNED"
                },
                if skill.ownership.is_some() {
                    "Target and generated skill match the lock"
                } else {
                    "Content matches; legacy lock has no identity proof for deletion"
                },
            )
        }
        Source::Readable { .. } => observation(
            "stale",
            "ACTIVATION_SOURCE_STALE",
            "Generated skill changed since activation",
        ),
    })
}

fn normalized(vault: &Vault) -> Result<Vault> {
    let mut normalized = vault.clone();
    normalized.root = index::validate_path(&vault.root)?;
    Ok(normalized)
}

/// Projects registered for a normalized vault, in path order.
fn registered(vault: &Vault) -> Result<Vec<PathBuf>> {
    let mut projects = project_registry::read(vault)?
        .projects
        .into_iter()
        .filter(|entry| project_registry::belongs_to(vault, &vault.root, entry))
        .map(|entry| entry.path)
        .collect::<Vec<_>>();
    projects.sort();
    projects.dedup();
    Ok(projects)
}

/// The project's checked path and its lock, once the lock and every recorded
/// target path are valid for this vault. `None` when there is no lock.
fn validated_lock(vault: &Vault, project: &Path) -> Result<Option<(PathBuf, ProjectLock)>> {
    let project = index::validate_path(project)?;
    if !fs::symlink_metadata(&project)?.is_dir() {
        return Err(Error::new(
            "INVALID_PROJECT",
            "Project is not a real directory",
        ));
    }
    let Some(lock) = lockfile::read(&project)? else {
        return Ok(None);
    };
    lockfile::validate_for_connected_vault(&project, vault, &lock)?;
    Ok(Some((project, lock)))
}

/// Registered projects whose lock records the skill, and a warning for each
/// project that could not be inspected. Whether an activation is current,
/// stale, modified or broken does not change either list, so no skill is read.
pub(crate) fn projects_using(vault: &Vault, id: &str) -> Result<(Vec<PathBuf>, Vec<String>)> {
    let vault = &normalized(vault)?;
    let mut projects = Vec::new();
    let mut warnings = Vec::new();
    for project in registered(vault)? {
        match validated_lock(vault, &project) {
            Ok(Some((_, lock))) if lock.active.iter().any(|skill| skill.id == id) => {
                projects.push(project);
            }
            Ok(_) => {}
            Err(error) => warnings.push(format!("{}: {}", project.display(), error.message)),
        }
    }
    Ok((projects, warnings))
}

pub fn status(vault: &Vault, project: Option<&Path>) -> Result<StatusReport> {
    status_with(vault, project, &mut Sources::default())
}

/// [`status`] for a caller that reports several projects in one call.
pub(crate) fn status_with(
    vault: &Vault,
    project: Option<&Path>,
    sources: &mut Sources,
) -> Result<StatusReport> {
    let vault = &normalized(vault)?;
    let projects = match project {
        Some(project) => vec![project.to_path_buf()],
        None => registered(vault)?,
    };
    let projects = projects
        .into_iter()
        .map(|project| {
            let mut report = ProjectStatus {
                project: project.clone(),
                state: "ok".into(),
                items: vec![],
                warnings: vec![],
            };
            let observed = (|| -> Result<()> {
                let Some((project, lock)) = validated_lock(vault, &project)? else {
                    report.state = "no_lock".into();
                    return Ok(());
                };
                // One item that cannot be inspected does not hide the others.
                let mut failure = None;
                for skill in &lock.active {
                    match inspect_with(vault, &project, skill, sources) {
                        Ok(item) => report.items.push(item),
                        Err(error) => {
                            failure.get_or_insert(error);
                        }
                    }
                }
                failure.map_or(Ok(()), Err)
            })();
            if let Err(error) = observed {
                report.state = error.code;
                report.warnings.push(error.message);
            }
            report
        })
        .collect();
    Ok(StatusReport { projects })
}

pub(crate) fn validate_mutation_project(
    vault: &Vault,
    project: &Path,
    home: &Path,
) -> Result<PathBuf> {
    let project = index::validate_path(project)?;
    let root = index::validate_path(&vault.root)?;
    let home = index::validate_path(home)?;
    if !fs::symlink_metadata(&project)?.is_dir() {
        return Err(Error::decision(
            "PROTECTED_PROJECT",
            "Choose a real project outside the vault and global skill directories",
        ));
    }
    let directory = crate::directory_guard::Directory::open(&project)?;
    if directory.protected_project(&root, &home)? {
        return Err(Error::decision(
            "PROTECTED_PROJECT",
            "Choose a real project outside the vault and global skill directories",
        ));
    }
    for source in vault.records()?.iter().flat_map(|r| &r.source.found_in) {
        if directory.within_source(source)? {
            return Err(Error::decision(
                "PROTECTED_PROJECT",
                "Cannot modify an imported source tree",
            ));
        }
    }
    Ok(project)
}

#[cfg(test)]
mod tests;
