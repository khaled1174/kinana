use crate::dimensions::{self, Dimension};
use crate::{
    BoxConfig, Error, InitReport, ListFilter, Result, SkillDetail, SkillManifest, SkillMetadata,
    SkillRecord,
};
use crate::{agents, frontmatter, gitlog, index};
use std::collections::BTreeMap;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Component, Path, PathBuf};
use std::process::Command;

#[cfg(target_os = "macos")]
mod pass;
#[cfg(all(test, target_os = "macos"))]
mod pass_tests;
#[cfg(test)]
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub(crate) mod probe;
#[cfg(test)]
mod read_tests;

/// Inside the vault's `.git`: the revert commit of an undo whose refresh of
/// `dist/` and the index failed (0.7 item 25).
const UNFINISHED_UNDO: &str = "kinana-undo-unfinished";

#[derive(Debug, Clone)]
pub struct Vault {
    pub root: PathBuf,
    pub index_path: PathBuf,
    location: Option<PathBuf>,
    volume_uuid: Option<String>,
    #[cfg(target_os = "macos")]
    network_mount: Option<std::sync::Arc<crate::network_vault::Mount>>,
}

impl Vault {
    pub fn new(root: PathBuf, index_path: PathBuf) -> Self {
        Self {
            root,
            index_path,
            location: None,
            volume_uuid: None,
            #[cfg(target_os = "macos")]
            network_mount: None,
        }
    }

    /// The location selected by the user. Network vaults have a separate
    /// filesystem root while their image is mounted.
    pub fn location(&self) -> &Path {
        self.location.as_deref().unwrap_or(&self.root)
    }

    pub fn is_network_vault(&self) -> bool {
        self.location.is_some()
    }

    pub(crate) fn volume_uuid(&self) -> Option<&str> {
        self.volume_uuid.as_deref()
    }

    pub(crate) fn normalized(&self) -> Result<Self> {
        Ok(Self {
            root: index::validate_path(&self.root)?,
            index_path: index::validate_path(&self.index_path)?,
            ..self.clone()
        })
    }

    pub fn has_network_connection(path: &Path, index: &Path) -> bool {
        crate::network_vault::known(path, index)
            || (crate::network_vault::supported(path)
                && crate::network_vault::inspect(path, false).is_ok())
    }

    pub fn connect(location: PathBuf, index_path: PathBuf) -> Result<Self> {
        Self::connect_with(location, index_path, false)
    }

    pub fn connect_preview(location: PathBuf, index_path: PathBuf) -> Result<Self> {
        Self::connect_with(location, index_path, true)
    }

    fn connect_with(location: PathBuf, index_path: PathBuf, preview: bool) -> Result<Self> {
        let normalized = index::validate_path(&location)?;
        let known = crate::network_vault::known(&normalized, &index_path);
        let image_found = fs::symlink_metadata(crate::network_vault::image(&normalized)).is_ok();
        if known && (!crate::network_vault::supported(&normalized) || !image_found) {
            return Err(crate::network_vault::unavailable(&normalized));
        }
        if image_found && crate::network_vault::supported(&normalized) {
            #[cfg(target_os = "macos")]
            return if preview {
                let mount = crate::network_vault::Mount::preview(&normalized, &index_path)?;
                Ok(Self::from_mount(normalized, index_path, mount))
            } else {
                Self::connect_network(normalized, index_path, false)
            };
        }
        #[cfg(not(target_os = "macos"))]
        let _ = preview;
        Ok(Self::new(location, index_path))
    }

    #[cfg(target_os = "macos")]
    fn connect_network(location: PathBuf, index_path: PathBuf, create: bool) -> Result<Self> {
        let mount = crate::network_vault::Mount::open(&location, &index_path, create)?;
        Ok(Self::from_mount(location, index_path, mount))
    }

    #[cfg(target_os = "macos")]
    fn from_mount(
        location: PathBuf,
        index_path: PathBuf,
        mount: crate::network_vault::Mount,
    ) -> Self {
        Self {
            root: mount.root(),
            index_path,
            location: Some(location),
            volume_uuid: Some(mount.volume_uuid().to_owned()),
            network_mount: Some(std::sync::Arc::new(mount)),
        }
    }

    pub fn connected(&self) -> Result<Self> {
        #[cfg(target_os = "macos")]
        if let Some(mount) = &self.network_mount {
            mount.check()?;
            return Ok(self.clone());
        }
        Self::connect(self.root.clone(), self.index_path.clone())
    }

    pub fn init(&self, dry_run: bool) -> Result<InitReport> {
        let root = index::validate_path(&self.root)?;
        #[cfg(target_os = "macos")]
        if crate::network_vault::supported(&root) {
            let exists = crate::network_vault::inspect(&root, true)?;
            if dry_run {
                index::validate_target(&self.index_path)?;
                return Ok(InitReport {
                    vault: root,
                    index: self.index_path.clone(),
                    agents: vec![],
                    dry_run,
                    created: false,
                    planned_actions: if exists {
                        vec!["Connect to the network vault and check the local index".into()]
                    } else {
                        vec!["Create an APFS disk image and Git vault on the SMB share".into()]
                    },
                    router: None,
                });
            }
            let mounted = Self::connect_network(root.clone(), self.index_path.clone(), true)?;
            let mut report = mounted.init(false)?;
            report.vault = root;
            return Ok(report);
        }
        if crate::network_vault::known(&root, &self.index_path) {
            return Err(crate::network_vault::unavailable(&root));
        }
        crate::volumes::refuse_network(&root)?;
        let exists = match fs::symlink_metadata(&root) {
            Ok(metadata) if metadata.is_dir() => fs::read_dir(&root)?.next().transpose()?.is_some(),
            Ok(_) => {
                return Err(Error::decision(
                    "VAULT_CONFLICT",
                    "Vault path is not a directory",
                ));
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => false,
            Err(error) => return Err(error.into()),
        };
        if exists {
            self.validate_structure()?;
        }
        let has_index = index::validate_target(&self.index_path)?;
        let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE"));
        let detected = match home {
            Some(path) => agents::detect(Path::new(&path)),
            None => Vec::new(),
        };
        let mut planned_actions = Vec::new();
        if !exists {
            planned_actions.extend([
                format!("Create vault directories at {}", root.display()),
                "Write box.toml and .gitignore".into(),
                "Initialize git and commit the vault configuration".into(),
            ]);
        }
        if !has_index {
            planned_actions.push(format!(
                "Create SQLite index at {}",
                self.index_path.display()
            ));
        }
        if !dry_run {
            // The lease file exists, complete, before the first writer needs it.
            if let Some(home) = self
                .index_path
                .parent()
                .filter(|state| state.file_name().is_some_and(|name| name == ".kinana"))
                .and_then(Path::parent)
            {
                crate::state::ensure_lease_file(home)?;
            }
            let _state_guard = crate::state::write_guard(&self.index_path, false)?;
            if !exists {
                preflight_git()?;
                let config = BoxConfig {
                    detected_agents: detected
                        .iter()
                        .filter(|agent| agent.available)
                        .map(|agent| agent.name.clone())
                        .collect(),
                    ..BoxConfig::default()
                };
                let config = toml::to_string_pretty(&config)?;
                let mut transaction = InitTransaction::default();
                transaction.ensure_directory(&root)?;
                for name in ["skills", "meta", "bundles", "dist", ".git"] {
                    transaction.create_directory(&root.join(name))?;
                }
                transaction.write_file(&root.join("box.toml"), config.as_bytes())?;
                transaction.write_file(&root.join(".gitignore"), b"dist/\n.DS_Store\n")?;
                let initialized = gitlog::init(&root);
                transaction.capture_git_outputs(&root.join(".git"))?;
                initialized?;
                let committed = gitlog::commit(&root, "Initialize Kinana vault");
                transaction.capture_git_outputs(&root.join(".git"))?;
                committed?;
                transaction.finished = true;
            }
            if !has_index {
                index::initialize(&self.index_path)?;
            }
        }
        Ok(InitReport {
            vault: self.location().to_path_buf(),
            index: self.index_path.clone(),
            agents: detected,
            dry_run,
            created: !exists && !dry_run,
            planned_actions,
            router: None,
        })
    }

    pub fn undo(&self, dry_run: bool) -> Result<crate::UndoReport> {
        self.undo_expecting(dry_run, None)
    }

    /// Like [`Vault::undo`]; with `expected`, only while that commit is the
    /// latest vault change.
    pub fn undo_expecting(
        &self,
        dry_run: bool,
        expected: Option<&str>,
    ) -> Result<crate::UndoReport> {
        let _state_guard = crate::state::write_guard(&self.index_path, dry_run)?;
        self.config()?;
        gitlog::ensure_clean(&self.root)?;
        if expected.is_some_and(|commit| gitlog::head(&self.root).is_ok_and(|head| head != commit))
        {
            return Err(gitlog::not_latest());
        }
        self.refuse_unfinished_undo(dry_run)?;
        // Reverting the commit that introduced a skill deletes it. Like
        // `remove`, refuse while a registered project still has it active.
        for id in gitlog::skills_added_by_head(&self.root)? {
            let using = crate::remove::projects_using(self, &id)?;
            if !using.is_empty() {
                return Err(Error::decision(
                    "SKILL_IN_USE",
                    format!(
                        "Undoing the latest change would remove skill '{id}', which is active in registered project(s): {}. Run unuse for each project first; nothing was changed",
                        using
                            .iter()
                            .map(|project| project.display().to_string())
                            .collect::<Vec<_>>()
                            .join(", ")
                    ),
                ));
            }
        }
        // Finder files that are a skill's only difference are removed first,
        // and only once the undo is known to be valid without them.
        let leftovers = crate::build::finder_leftovers(self)?;
        crate::build::preview_skipping(self, &leftovers)?;
        let manual_ids = crate::build::manual_cache_ids(self)?;
        if !dry_run && !leftovers.is_empty() {
            gitlog::undo_expecting(&self.root, true, expected)?;
            crate::build::remove_finder_leftovers(self, &leftovers)?;
        }
        let mut report = gitlog::undo_expecting(&self.root, dry_run, expected)?;
        report.finder_files_removed = crate::build::leftover_names(&leftovers);
        if !dry_run {
            let refreshed = crate::layout::restore(&self.root)
                .and_then(|()| {
                    crate::build::build(self, &[], false)
                        .and_then(|_| crate::build::refresh_manual_cache(self, &manual_ids))
                        .map_err(|error| {
                            Error::new(
                                "DIST_REFRESH_FAILED",
                                format!("Vault reverted, but dist refresh failed: {error}"),
                            )
                        })
                })
                .and_then(|()| {
                    index::rebuild_for_vault(&self.index_path, &self.root, &self.records()?)
                        .map_err(|error| {
                            Error::new(
                                "INDEX_REFRESH_FAILED",
                                format!("Vault reverted, but index refresh failed: {error}"),
                            )
                        })
                });
            if let Err(error) = refreshed {
                self.record_unfinished_undo(report.resulting_commit.as_deref());
                return Err(error);
            }
        }
        Ok(report)
    }

    fn unfinished_undo_marker(&self) -> Result<PathBuf> {
        index::validate_path(&self.root.join(".git").join(UNFINISHED_UNDO))
    }

    /// The revert is committed before `dist/` and the index are refreshed.
    /// When that refresh fails, the revert commit is recorded inside `.git`
    /// (never tracked), so the next `undo` can tell it apart from an undo
    /// that finished. Best effort: the refresh error is what is reported.
    fn record_unfinished_undo(&self, commit: Option<&str>) {
        if let (Some(commit), Ok(path)) = (commit, self.unfinished_undo_marker()) {
            let _ = fs::write(path, format!("{commit}\n"));
        }
    }

    /// 0.7 item 25 (owner decision 2026-12-02, option a): while the latest
    /// commit is an undo whose refresh failed and `dist/` or the index is
    /// still not refreshed, another undo would revert that undo. It is
    /// refused, in a preview too, before any write. Once both are current
    /// (`kinana build`, `kinana doctor --rebuild-index`), the record is
    /// dropped and undo works as before; a newer commit makes it obsolete.
    fn refuse_unfinished_undo(&self, dry_run: bool) -> Result<()> {
        let path = self.unfinished_undo_marker()?;
        let recorded = match fs::read_to_string(&path) {
            Ok(text) => text.trim().to_owned(),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(error) => return Err(error.into()),
        };
        if recorded == gitlog::head(&self.root)? && !self.derived_files_current() {
            return Err(Error::decision(
                "UNDO_REFRESH_INCOMPLETE",
                format!(
                    "The last undo was saved as commit {}, but refreshing dist or the index failed. Run kinana build, then kinana doctor --rebuild-index, to finish it; undoing again now would reverse that undo. Nothing was changed",
                    recorded.get(..12).unwrap_or(&recorded)
                ),
            ));
        }
        if !dry_run {
            match fs::remove_file(&path) {
                Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
                    return Err(error.into());
                }
                _ => {}
            }
        }
        Ok(())
    }

    /// `dist/` as `kinana build` would leave it, and the index rows as
    /// `search` checks them (`INDEX_STALE`).
    fn derived_files_current(&self) -> bool {
        crate::build::preview(self, &[], &BTreeMap::new()).is_ok_and(|report| {
            report.removed.is_empty() && report.items.iter().all(|item| !item.changed)
        }) && index::current_for_vault(self)
    }

    fn validate_structure(&self) -> Result<()> {
        self.config().map_err(|error| {
            Error::decision(
                "VAULT_CONFLICT",
                format!("Not an initialized Kinana vault: {error}"),
            )
        })?;
        for name in ["skills", "meta", "bundles", "dist", ".git"] {
            require_directory(&self.root.join(name))?;
        }
        require_file(&self.root.join(".gitignore"))?;
        Ok(())
    }

    pub fn config(&self) -> Result<BoxConfig> {
        let path = self.root.join("box.toml");
        require_file(&path)?;
        let config: BoxConfig = toml::from_str(&fs::read_to_string(path)?)?;
        if config.version != 1 {
            return Err(Error::new(
                "UNSUPPORTED_VAULT",
                format!("Unsupported vault version {}", config.version),
            ));
        }
        Ok(config)
    }

    /// Read the source files each time. The SQLite cache is never authoritative.
    pub fn records(&self) -> Result<Vec<SkillRecord>> {
        let skills = self.read_all()?;
        Ok(skills.into_iter().map(|(record, _)| record).collect())
    }

    /// Every skill in ID order, with the metadata its record was made from.
    /// One command reads the vault once and passes this on; nothing keeps it
    /// for the next command.
    pub(crate) fn read_all(&self) -> Result<Vec<(SkillRecord, SkillMetadata)>> {
        self.config()?;
        #[cfg(target_os = "macos")]
        if let Some(skills) = pass::read_all(self) {
            return Ok(skills);
        }
        self.read_all_by_path()
    }

    /// The same pass with every path checked from `/` before it is read: the
    /// only one outside macOS, and there the one that names what is wrong.
    fn read_all_by_path(&self) -> Result<Vec<(SkillRecord, SkillMetadata)>> {
        require_directory(&self.root.join("skills"))?;
        require_directory(&self.root.join("meta"))?;
        let mut ids = Vec::new();
        for entry in fs::read_dir(self.root.join("skills"))? {
            let entry = entry?;
            if entry.file_name() == ".DS_Store" {
                continue;
            }
            let path = entry.path();
            require_directory(&path)?;
            let id = entry
                .file_name()
                .into_string()
                .map_err(|_| Error::new("INVALID_SKILL_ID", "Skill IDs must be valid Unicode"))?;
            validate_id(&id)?;
            ids.push(id);
        }
        ids.sort();
        let mut skills = Vec::with_capacity(ids.len());
        for id in &ids {
            #[cfg(test)]
            probe::skill(id);
            let detail = self.read_detail(id)?;
            skills.push((detail.skill, detail.metadata));
        }
        // Metadata without a matching source is also inconsistent, rather than
        // silently disappearing from a file-backed inventory.
        for entry in fs::read_dir(self.root.join("meta"))? {
            let entry = entry?;
            if entry.file_name() == ".DS_Store" {
                continue;
            }
            require_file(&entry.path())?;
            let filename = entry.file_name().into_string().map_err(|_| {
                Error::new("INVALID_SKILL_ID", "Metadata names must be valid Unicode")
            })?;
            let id = filename.strip_suffix(".toml").ok_or_else(|| {
                Error::new(
                    "INVALID_METADATA",
                    format!("Unexpected metadata file: {filename}"),
                )
            })?;
            validate_id(id)?;
            if ids
                .binary_search_by(|candidate| candidate.as_str().cmp(id))
                .is_err()
            {
                return Err(Error::new(
                    "ORPHAN_METADATA",
                    format!("Metadata has no source skill: {id}"),
                ));
            }
        }
        Ok(skills)
    }

    pub fn list(&self, filter: &ListFilter) -> Result<Vec<SkillRecord>> {
        self.check_filter(filter)?;
        let listed = filtered(filter, self.read_all()?);
        Ok(listed.into_iter().map(|(record, _)| record).collect())
    }

    pub(crate) fn check_filter(&self, filter: &ListFilter) -> Result<()> {
        if let Some(agent) = &filter.agent
            && !matches!(agent.as_str(), "claude" | "codex" | "cursor")
        {
            return Err(Error::new(
                "INVALID_AGENT",
                format!("Unsupported agent: {agent}"),
            ));
        }
        // A misspelled dimension value is an error, not a silently empty list.
        if filter.stack.is_some() || filter.stage.is_some() {
            let config = self.config()?;
            for (dimension, value) in [
                (Dimension::Stack, &filter.stack),
                (Dimension::Stage, &filter.stage),
            ] {
                if let Some(value) = value {
                    dimensions::validate(
                        dimension,
                        std::slice::from_ref(value),
                        dimension.allowed(&config),
                    )?;
                }
            }
        }
        Ok(())
    }

    pub fn show(&self, id: &str) -> Result<SkillDetail> {
        self.config()?;
        let mut detail = self.read_detail(id)?;
        if let Ok((locations, variants)) = index::detail_locations(self, id) {
            for path in locations {
                if !detail.locations.contains(&path) {
                    detail.locations.push(path);
                }
            }
            detail.locations.sort();
            detail.variants = variants;
        }
        Ok(detail)
    }

    pub(crate) fn read_detail(&self, id: &str) -> Result<SkillDetail> {
        validate_id(id)?;
        let directory = self.root.join("skills").join(id);
        require_directory(&directory)?;
        let skill_path = directory.join("SKILL.md");
        require_file(&skill_path)?;
        let metadata_path = self.root.join("meta").join(format!("{id}.toml"));
        require_file(&metadata_path)?;
        let metadata = parse_metadata(id, &fs::read_to_string(metadata_path)?)?;
        let (manifest, raw_skill_md) = frontmatter::read_skill_text(&skill_path)?;
        let skill = record(id, &metadata, manifest)?;
        Ok(SkillDetail {
            skill,
            locations: metadata.source.found_in.clone(),
            metadata,
            raw_skill_md,
            variants: Vec::new(),
        })
    }
}

/// The text of `meta/<id>.toml`, which must name the same ID.
fn parse_metadata(id: &str, text: &str) -> Result<SkillMetadata> {
    let metadata: SkillMetadata = toml::from_str(text)?;
    if metadata.id != id {
        return Err(Error::new(
            "METADATA_ID_MISMATCH",
            format!("Metadata ID {} does not match filename {id}", metadata.id),
        ));
    }
    Ok(metadata)
}

/// The record of a skill from its two files.
fn record(id: &str, metadata: &SkillMetadata, manifest: SkillManifest) -> Result<SkillRecord> {
    let description = match metadata.description.active.as_str() {
        "original" => manifest.description,
        "improved"
            if metadata
                .description
                .approved_at
                .as_ref()
                .is_none_or(|approved| approved.trim().is_empty()) =>
        {
            return Err(Error::new(
                "INVALID_METADATA",
                format!("Active improved description has no approval: {id}"),
            ));
        }
        "improved" => metadata
            .description
            .improved
            .clone()
            .filter(|value| !value.trim().is_empty())
            .ok_or_else(|| {
                Error::new(
                    "INVALID_METADATA",
                    format!("Active improved description is missing: {id}"),
                )
            })?,
        _ => {
            return Err(Error::new(
                "INVALID_METADATA",
                format!("Unknown active description for {id}"),
            ));
        }
    };
    Ok(SkillRecord {
        pinned: metadata.pinned,
        id: id.into(),
        name: manifest.name,
        description,
        category: metadata.classification.category.clone(),
        stack: metadata.classification.stack.clone(),
        stage: metadata.classification.stage.clone(),
        audit_level: metadata.audit.level.clone(),
        content_hash: metadata.content_hash.clone(),
        source: metadata.source.clone(),
        added_at: metadata.added_at.clone(),
        role: metadata.classification.role.clone(),
        tags: metadata.classification.tags.clone(),
        when_to_use: metadata.classification.when_to_use.clone(),
    })
}

/// The skills that pass a checked `filter`, favorites first, then by ID.
pub(crate) fn filtered(
    filter: &ListFilter,
    mut skills: Vec<(SkillRecord, SkillMetadata)>,
) -> Vec<(SkillRecord, SkillMetadata)> {
    // All supported agents accept the common manifest; phase one has no activation data.
    skills.retain(|(record, _)| {
        (!filter.pinned || record.pinned)
            && filter
                .category
                .as_ref()
                .is_none_or(|category| &record.category == category)
            && filter
                .stack
                .as_ref()
                .is_none_or(|stack| record.stack.contains(stack))
            && filter
                .stage
                .as_ref()
                .is_none_or(|stage| record.stage.contains(stage))
            && filter
                .audit
                .as_ref()
                .is_none_or(|audit| &record.audit_level == audit)
    });
    skills.sort_by(|(a, _), (b, _)| b.pinned.cmp(&a.pinned).then(a.id.cmp(&b.id)));
    skills
}

pub(crate) fn validate_id(id: &str) -> Result<()> {
    let mut components = Path::new(id).components();
    if id.is_empty()
        || id.contains(['/', '\\'])
        || !matches!(components.next(), Some(Component::Normal(_)))
        || components.next().is_some()
        || !id.chars().all(|character| {
            (character.is_alphanumeric() && !character.is_uppercase()) || character == '-'
        })
        || !id
            .chars()
            .next()
            .is_some_and(|character| character.is_alphanumeric() && !character.is_uppercase())
    {
        return Err(Error::new(
            "INVALID_SKILL_ID",
            format!("Unsafe skill ID: {id}"),
        ));
    }
    Ok(())
}

fn require_directory(path: &Path) -> Result<()> {
    let path = index::validate_path(path)?;
    if !fs::symlink_metadata(&path)?.is_dir() {
        return Err(Error::new(
            "INVALID_VAULT",
            format!("Expected directory: {}", path.display()),
        ));
    }
    Ok(())
}

fn require_file(path: &Path) -> Result<()> {
    let path = index::validate_path(path)?;
    if !fs::symlink_metadata(&path)?.is_file() {
        return Err(Error::new(
            "INVALID_VAULT",
            format!("Expected regular file: {}", path.display()),
        ));
    }
    Ok(())
}

fn preflight_git() -> Result<()> {
    // GIT_TOOLS_MISSING before the macOS stub can open an install prompt, or
    // GIT_ERROR naming every searched location.
    let executable = crate::executables::git(&[])?;
    let mut command = Command::new(executable);
    crate::executables::set_child_locale(&mut command);
    let output = command.arg("--version").output().map_err(|error| {
        Error::new(
            "GIT_ERROR",
            format!("Git is required to initialize a vault: {error}"),
        )
    })?;
    if !output.status.success() {
        return Err(Error::new(
            "GIT_ERROR",
            "Git is unavailable; no vault files were created",
        ));
    }
    Ok(())
}

#[derive(Default)]
struct InitTransaction {
    created: BTreeMap<PathBuf, OwnedEntry>,
    finished: bool,
}

struct OwnedEntry {
    metadata: fs::Metadata,
    bytes: Option<Vec<u8>>,
}

impl InitTransaction {
    fn ensure_directory(&mut self, path: &Path) -> Result<()> {
        index::validate_path(path)?;
        match fs::symlink_metadata(path) {
            Ok(metadata) if metadata.is_dir() => Ok(()),
            Ok(_) => Err(Error::decision(
                "VAULT_CONFLICT",
                "Vault parent is not a directory",
            )),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                let parent = path
                    .parent()
                    .ok_or_else(|| Error::new("INVALID_PATH", "Vault has no parent"))?;
                self.ensure_directory(parent)?;
                self.create_directory(path)
            }
            Err(error) => Err(error.into()),
        }
    }

    fn create_directory(&mut self, path: &Path) -> Result<()> {
        index::validate_path(path)?;
        fs::create_dir(path)?;
        self.created.insert(
            path.to_path_buf(),
            OwnedEntry {
                metadata: fs::symlink_metadata(path)?,
                bytes: None,
            },
        );
        Ok(())
    }

    fn write_file(&mut self, path: &Path, bytes: &[u8]) -> Result<()> {
        index::validate_path(path)?;
        let mut file = OpenOptions::new().write(true).create_new(true).open(path)?;
        self.created.insert(
            path.to_path_buf(),
            OwnedEntry {
                metadata: file.metadata()?,
                bytes: Some(Vec::new()),
            },
        );
        let mut written = 0;
        while written < bytes.len() {
            let count = match file.write(&bytes[written..]) {
                Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
                result => result?,
            };
            if count == 0 {
                return Err(std::io::Error::from(std::io::ErrorKind::WriteZero).into());
            }
            written += count;
            if let Some(entry) = self.created.get_mut(path) {
                entry.bytes = Some(bytes[..written].to_vec());
            }
        }
        Ok(())
    }

    fn capture_git_outputs(&mut self, git: &Path) -> Result<()> {
        index::validate_path(git)?;
        let head = git.join("HEAD");
        let branch = index::validate_path(&head)
            .ok()
            .and_then(|path| fs::read_to_string(path).ok())
            .and_then(|head| head.trim().strip_prefix("ref: ").map(PathBuf::from))
            .filter(|path| {
                path.starts_with("refs/heads")
                    && path
                        .components()
                        .all(|part| matches!(part, Component::Normal(_)))
            });
        for entry in walkdir::WalkDir::new(git).min_depth(1).follow_links(false) {
            let entry = entry.map_err(|error| Error::new("IO_ERROR", error.to_string()))?;
            let path = entry.path();
            let relative = path
                .strip_prefix(git)
                .map_err(|error| Error::new("INVALID_PATH", error.to_string()))?;
            if entry.file_type().is_symlink()
                || !is_git_initialization_output(
                    relative,
                    entry.file_type().is_dir(),
                    branch.as_deref(),
                )
            {
                continue;
            }
            index::validate_path(path)?;
            let metadata = fs::symlink_metadata(path)?;
            let bytes = if metadata.is_file() {
                Some(fs::read(path)?)
            } else {
                None
            };
            self.created
                .insert(path.to_path_buf(), OwnedEntry { metadata, bytes });
        }
        Ok(())
    }
}

impl Drop for InitTransaction {
    fn drop(&mut self) {
        if self.finished {
            return;
        }
        // Remove only recorded outputs that still have the same identity and
        // contents. remove_dir preserves all unrecorded or concurrent entries.
        for (path, owned) in self.created.iter().rev() {
            if index::validate_path(path).is_err() {
                continue;
            }
            let Ok(current) = fs::symlink_metadata(path) else {
                continue;
            };
            if !same_entry(&owned.metadata, &current) || current.file_type().is_symlink() {
                continue;
            }
            if let Some(expected) = &owned.bytes {
                if fs::read(path).is_ok_and(|actual| actual == *expected) {
                    let _cleanup = fs::remove_file(path);
                }
            } else {
                let _cleanup = fs::remove_dir(path);
            }
        }
    }
}

#[cfg(unix)]
fn same_entry(original: &fs::Metadata, current: &fs::Metadata) -> bool {
    use std::os::unix::fs::MetadataExt;
    original.dev() == current.dev() && original.ino() == current.ino()
}

#[cfg(not(unix))]
fn same_entry(original: &fs::Metadata, current: &fs::Metadata) -> bool {
    original.file_type() == current.file_type()
        && original
            .created()
            .ok()
            .zip(current.created().ok())
            .is_some_and(|(a, b)| a == b)
}

fn is_git_initialization_output(path: &Path, directory: bool, branch: Option<&Path>) -> bool {
    if directory
        && matches!(
            path.to_str(),
            Some(
                "objects"
                    | "objects/info"
                    | "objects/pack"
                    | "refs"
                    | "refs/heads"
                    | "refs/tags"
                    | "logs"
                    | "logs/refs"
                    | "logs/refs/heads"
                    | "info"
            )
        )
    {
        return true;
    }
    if !directory
        && matches!(
            path.to_str(),
            Some(
                "HEAD"
                    | "config"
                    | "description"
                    | "index"
                    | "COMMIT_EDITMSG"
                    | "logs/HEAD"
                    | "info/attributes"
            )
        )
    {
        return true;
    }
    if let Some(branch) = branch {
        let log = Path::new("logs").join(branch);
        if (!directory && (path == branch || path == log))
            || (directory && (branch.starts_with(path) || log.starts_with(path)))
        {
            return true;
        }
    }
    let parts: Vec<_> = path
        .components()
        .map(|part| part.as_os_str().to_str())
        .collect();
    let hex = |value: Option<&str>, lengths: &[usize]| {
        value.is_some_and(|value| {
            lengths.contains(&value.len()) && value.bytes().all(|byte| byte.is_ascii_hexdigit())
        })
    };
    matches!(parts.as_slice(), [Some("objects"), prefix] if directory && hex(*prefix, &[2]))
        || matches!(parts.as_slice(), [Some("objects"), prefix, object]
            if !directory && hex(*prefix, &[2]) && hex(*object, &[38, 62]))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        ActivateOptions, ImportOptions, UnuseOptions, activate, import, lockfile, project_registry,
        remove, status, unuse,
    };
    use std::time::{SystemTime, UNIX_EPOCH};

    const UUID: &str = "01234567-0123-0123-0123-0123456789ab";

    struct Sandbox(PathBuf);

    impl Sandbox {
        fn new() -> Result<Self> {
            let stamp = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos();
            let path = std::env::temp_dir().canonicalize()?.join(format!(
                "kinana-vault-identity-{}-{stamp}",
                std::process::id()
            ));
            fs::create_dir(&path)?;
            Ok(Self(path))
        }
    }

    impl Drop for Sandbox {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn a_network_copy_can_be_managed_after_the_vault_mount_path_changes() -> Result<()> {
        let sandbox = Sandbox::new()?;
        let first = sandbox.0.join("first-vault");
        let second = sandbox.0.join("second-vault");
        let project = sandbox.0.join("project");
        let existing = sandbox.0.join("existing-project");
        let home = sandbox.0.join("home");
        let source = sandbox.0.join("sample");
        for dir in [&project, &existing, &home, &source] {
            fs::create_dir(dir)?;
        }
        fs::write(
            source.join("SKILL.md"),
            "---\nname: sample\ndescription: Read an example.\n---\n\nRead an example.\n",
        )?;
        let mut vault = Vault::new(first.clone(), sandbox.0.join("state/index-v2.db"));
        vault.init(false)?;
        import::import_scan(&vault, &[source], &ImportOptions::default())?;
        let mut options = ActivateOptions {
            project: existing.clone(),
            home,
            selections: vec!["sample".into()],
            agent: "claude".into(),
            mode: "copy".into(),
            include_secondary: vec![],
            dry_run: false,
            accept_network: false,
        };
        let original_empty = format!(
            "# keep these bytes\nvault = {:?}\n",
            first.to_str().unwrap()
        );
        let existing_lock = existing.join(lockfile::NAME);
        fs::write(&existing_lock, &original_empty)?;
        // A legacy local-path lock and registry still match at the old mount.
        activate::activate(&vault, &options)?;
        let legacy = fs::read(&existing_lock)?;
        vault.location = Some(sandbox.0.join("share"));
        vault.volume_uuid = Some(UUID.into());
        let mut moved = vault.clone();
        moved.root = second.clone();
        fs::rename(&vault.root, &second)?;
        assert_eq!(
            status::status(&moved, Some(&existing))?.projects[0].state,
            "FOREIGN_PROJECT_LOCK"
        );
        fs::rename(&second, &first)?;
        assert_eq!(
            status::status(&vault, Some(&existing))?.projects[0].state,
            "ok"
        );
        options.dry_run = true;
        assert!(activate::activate(&vault, &options)?.changed);
        assert_eq!(fs::read(&existing_lock)?, legacy);
        options.dry_run = false;
        activate::activate(&vault, &options)?;
        assert_eq!(
            lockfile::read(&existing)?
                .unwrap()
                .vault_volume_uuid
                .as_deref(),
            Some(UUID)
        );

        options.project = project.clone();
        activate::activate(&vault, &options)?;
        assert_eq!(
            remove::remove(&vault, "sample", true).unwrap_err().code,
            "SKILL_IN_USE"
        );
        fs::rename(&first, &second)?;
        // A recorded path is display data for an identified network vault.
        // A stale link occupying that path must not be followed.
        #[cfg(unix)]
        std::os::unix::fs::symlink(sandbox.0.join("inaccessible-home"), &first)?;
        assert_eq!(status::status(&moved, None)?.projects.len(), 2);
        let listed = crate::projects::list(&moved, &[])?;
        assert_eq!(listed.len(), 2);
        assert!(listed.iter().all(|p| p.registered && p.state == "ok"));
        let report = status::status(&moved, Some(&project))?;
        assert_eq!(report.projects[0].state, "ok");
        assert_eq!(report.projects[0].items[0].state, "current");
        assert!(
            project_registry::inspect(&moved)?
                .projects
                .iter()
                .all(|project| project.status == "ok")
        );
        assert_eq!(
            remove::remove(&moved, "sample", true).unwrap_err().code,
            "SKILL_IN_USE"
        );
        index::rebuild(&moved, false)?;
        assert!(!activate::activate(&moved, &options)?.changed);

        let mut unrelated = moved.clone();
        unrelated.volume_uuid = Some("ab234567-0123-0123-0123-0123456789ab".into());
        assert!(crate::projects::list(&unrelated, &[])?.is_empty());
        let same_path_lock = crate::ProjectLock {
            vault: second.clone(),
            vault_volume_uuid: Some(UUID.into()),
            restoration: None,
            bundle: None,
            active: vec![],
        };
        assert_eq!(
            lockfile::validate_for_connected_vault(&project, &unrelated, &same_path_lock)
                .unwrap_err()
                .code,
            "FOREIGN_PROJECT_LOCK"
        );
        assert_eq!(
            activate::activate(&unrelated, &options).unwrap_err().code,
            "FOREIGN_PROJECT_LOCK"
        );

        // A second account has its own index and registry.
        moved.index_path = sandbox.0.join("second-state/index-v2.db");
        fs::create_dir(moved.index_path.parent().unwrap())?;
        index::rebuild(&moved, false)?;
        assert!(project_registry::record(&moved, &project, false)?.changed);
        assert!(project_registry::record(&moved, &existing, false)?.changed);
        assert_eq!(
            crate::improvement::approve::projects(&moved, "sample")?
                .copied
                .len(),
            2
        );
        let mut removal = UnuseOptions {
            project: project.clone(),
            ids: vec!["sample".into()],
            agent: None,
            dry_run: false,
            accept_network: false,
        };
        assert!(unuse::unuse(&moved, &removal)?.lock_removed);
        assert!(!project.join(lockfile::NAME).exists());
        removal.project = existing.clone();
        assert!(unuse::unuse(&moved, &removal)?.changed);
        assert_eq!(fs::read_to_string(&existing_lock)?, original_empty);
        Ok(())
    }
}
