//! Private activation-only publication. Never remove a changed or replaced node.
use crate::{Error, Result, build::ActivationPayload, hash, index};
use std::collections::BTreeMap;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT: AtomicU64 = AtomicU64::new(0);

pub(crate) fn directory_identity(path: &Path) -> Result<Option<String>> {
    index::validate_path(path)?;
    let metadata = fs::symlink_metadata(path)?;
    if !metadata.is_dir() {
        return Ok(None);
    }
    Ok(path_identity(path, &metadata))
}

/// `anchor_identity`, but on a network volume (0.8 phase 1) the inode alone:
/// the share reports another mode for a node between two reads, and another
/// device number after it is mounted again. Digits and colons, as a lock's
/// owned directory identity must be.
pub(crate) fn path_identity(path: &Path, metadata: &fs::Metadata) -> Option<String> {
    #[cfg(unix)]
    if crate::volumes::is_network(path) {
        use std::os::unix::fs::MetadataExt;
        return Some(format!("0:{}:0", metadata.ino()));
    }
    anchor_identity(metadata)
}

pub(crate) fn anchor_identity(metadata: &fs::Metadata) -> Option<String> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        Some(format!(
            "{}:{}:{}",
            metadata.dev(),
            metadata.ino(),
            metadata.mode()
        ))
    }
    #[cfg(not(unix))]
    {
        let _ = metadata;
        None
    }
}

#[derive(Clone)]
pub(crate) enum Data {
    Tree(ActivationPayload),
    /// A tree whose root directory gets this mode instead of the private one.
    TreeWithMode(ActivationPayload, u32),
    Link(PathBuf),
    File(Vec<u8>),
    FileWithMode(Vec<u8>, u32),
    ProjectLock(crate::ProjectLock),
    Remove,
}

#[derive(Clone)]
enum Contents {
    Tree(String),
    Link(PathBuf),
    File(Vec<u8>),
    Directory,
}

#[derive(Clone)]
pub(crate) struct Snapshot {
    nodes: BTreeMap<PathBuf, fs::Metadata>,
    contents: Contents,
    /// Read on a network volume (0.8 phase 1): the share reports another
    /// mode and time for a node after a rename or between two reads, so a
    /// node is the same one by its inode, type and size, and its contents.
    relaxed: bool,
}

impl Snapshot {
    pub(crate) fn file_mode(&self) -> Option<u32> {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            Some(self.nodes[Path::new("")].permissions().mode() & 0o7777)
        }
        #[cfg(not(unix))]
        {
            None
        }
    }
    pub(crate) fn directory(path: &Path) -> Result<Self> {
        index::validate_path(path)?;
        let metadata = fs::symlink_metadata(path)?;
        if !metadata.is_dir() {
            return Err(changed("Owned directory is no longer a real directory"));
        }
        Ok(Self {
            nodes: BTreeMap::from([(PathBuf::new(), metadata)]),
            contents: Contents::Directory,
            relaxed: crate::volumes::is_network(path),
        })
    }

    pub(crate) fn ownership(&self) -> String {
        let mut hash = blake3::Hasher::new();
        if self.relaxed {
            // A network volume: the inode, type and size of each node, not
            // the device, mode or time the share reports (0.8 phase 1).
            hash.update(b"network\0");
        }
        for (path, metadata) in &self.nodes {
            hash.update(path.as_os_str().as_encoded_bytes());
            hash.update(&[0]);
            #[cfg(unix)]
            {
                use std::os::unix::fs::MetadataExt;
                if !self.relaxed {
                    hash.update(&metadata.dev().to_le_bytes());
                }
                // A link on a network volume is made in place (0.8 review
                // I3), so its inode is not the staged one's.
                if !(self.relaxed && metadata.file_type().is_symlink()) {
                    hash.update(&metadata.ino().to_le_bytes());
                }
                if !self.relaxed {
                    hash.update(&metadata.mode().to_le_bytes());
                }
            }
            if self.relaxed {
                hash.update(&[u8::from(metadata.is_dir()), u8::from(metadata.is_file())]);
                if metadata.is_file() {
                    hash.update(&metadata.len().to_le_bytes());
                }
                if metadata.file_type().is_symlink()
                    && let Contents::Link(destination) = &self.contents
                {
                    // Without its inode, a link is known by its destination.
                    hash.update(b"link\0");
                    hash.update(destination.as_os_str().as_encoded_bytes());
                }
                continue;
            }
            hash.update(&metadata.len().to_le_bytes());
            if let Ok(time) = metadata.modified() {
                hash.update(format!("{time:?}").as_bytes());
            }
        }
        format!("blake3:{}", hash.finalize().to_hex())
    }
    pub(crate) fn evidence(&self) -> String {
        let mut hash = blake3::Hasher::new();
        hash.update(self.ownership().as_bytes());
        match &self.contents {
            Contents::Tree(digest) => hash.update(digest.as_bytes()),
            Contents::Link(path) => hash.update(path.as_os_str().as_encoded_bytes()),
            Contents::File(bytes) => hash.update(bytes),
            Contents::Directory => hash.update(b"directory"),
        };
        hash.finalize().to_hex().to_string()
    }

    pub(crate) fn matches_payload(&self, payload: &ActivationPayload) -> bool {
        if self.digest() != Some(payload.content_hash.as_str())
            || self.nodes.len() != payload.entries.len() + 1
        {
            return false;
        }
        payload.entries.iter().all(|entry| {
            self.nodes.get(&entry.relative).is_some_and(|metadata| {
                if metadata.is_file() != entry.bytes.is_some() {
                    return false;
                }
                let permissions = metadata.permissions();
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    permissions.mode() & 0o7777 == entry.permissions.mode() & 0o7777
                }
                #[cfg(not(unix))]
                {
                    permissions.readonly() == entry.permissions.readonly()
                }
            })
        })
    }

    pub(crate) fn read(path: &Path) -> Result<Option<Self>> {
        index::validate_path(
            path.parent()
                .ok_or_else(|| changed("Target has no parent"))?,
        )?;
        let metadata = match fs::symlink_metadata(path) {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error.into()),
        };
        let mut nodes = BTreeMap::from([(PathBuf::new(), metadata.clone())]);
        let contents = if metadata.file_type().is_symlink() {
            Contents::Link(fs::read_link(path)?)
        } else if metadata.is_file() {
            Contents::File(fs::read(path)?)
        } else if metadata.is_dir() {
            let digest = hash::hash_directory(path)?;
            fn visit(
                root: &Path,
                relative: &Path,
                nodes: &mut BTreeMap<PathBuf, fs::Metadata>,
            ) -> Result<()> {
                for child in fs::read_dir(root.join(relative))? {
                    let child = child?;
                    let relative = relative.join(child.file_name());
                    let path = index::validate_path(&root.join(&relative))?;
                    let metadata = fs::symlink_metadata(&path)?;
                    if !metadata.is_dir() && !metadata.is_file() {
                        return Err(changed("Special files are not activation payloads"));
                    }
                    let directory = metadata.is_dir();
                    nodes.insert(relative.clone(), metadata);
                    if directory {
                        visit(root, &relative, nodes)?;
                    }
                }
                Ok(())
            }
            visit(path, Path::new(""), &mut nodes)?;
            Contents::Tree(digest)
        } else {
            return Err(changed(format!(
                "Special activation target: {}",
                path.display()
            )));
        };
        let relaxed = crate::volumes::is_network(path);
        if !same_stamp(&metadata, &fs::symlink_metadata(path)?, relaxed) {
            return Err(changed("Target changed while being inspected"));
        }
        Ok(Some(Self {
            nodes,
            contents,
            relaxed,
        }))
    }

    pub(crate) fn digest(&self) -> Option<&str> {
        match &self.contents {
            Contents::Tree(hash) => Some(hash),
            _ => None,
        }
    }
    pub(crate) fn link(&self) -> Option<&Path> {
        match &self.contents {
            Contents::Link(path) => Some(path),
            _ => None,
        }
    }
    pub(crate) fn bytes(&self) -> Option<&[u8]> {
        match &self.contents {
            Contents::File(bytes) => Some(bytes),
            _ => None,
        }
    }

    fn same(&self, other: &Self) -> bool {
        let contents = match (&self.contents, &other.contents) {
            (Contents::Tree(left), Contents::Tree(right)) => left == right,
            (Contents::File(left), Contents::File(right)) => left == right,
            (Contents::Link(left), Contents::Link(right)) => left == right,
            _ => false,
        };
        let relaxed = self.relaxed || other.relaxed;
        contents
            && self.nodes.len() == other.nodes.len()
            && self.nodes.iter().all(|(path, metadata)| {
                other
                    .nodes
                    .get(path)
                    .is_some_and(|other| same_stamp(metadata, other, relaxed))
            })
    }
}

pub(crate) fn matches(path: &Path, expected: Option<&Snapshot>) -> Result<bool> {
    if let Some(expected) = expected
        && matches!(expected.contents, Contents::Directory)
    {
        let actual = Snapshot::directory(path)?;
        return Ok(
            same_entry(&expected.nodes[Path::new("")], &actual.nodes[Path::new("")])
                && (expected.relaxed
                    || actual.relaxed
                    || same_permissions(
                        &expected.nodes[Path::new("")],
                        &actual.nodes[Path::new("")],
                    )),
        );
    }
    if expected.is_none() {
        index::validate_path(
            path.parent()
                .ok_or_else(|| changed("Target has no parent"))?,
        )?;
        return match fs::symlink_metadata(path) {
            Ok(_) => Ok(false),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(true),
            Err(error) => Err(error.into()),
        };
    }
    Ok(match (Snapshot::read(path)?, expected) {
        (None, None) => true,
        (Some(actual), Some(expected)) => actual.same(expected),
        _ => false,
    })
}

pub(crate) struct PlannedWrite {
    pub target: PathBuf,
    pub stage_parent: PathBuf,
    pub before: Option<Snapshot>,
    pub data: Data,
}

pub(crate) fn preflight(
    plans: &[PlannedWrite],
    observations: &[(PathBuf, Option<Snapshot>)],
    anchors: &[(PathBuf, fs::Metadata)],
) -> Result<()> {
    preflight_with(plans, observations, anchors, &[])
}

/// Whether `path` may be written on a network volume: only inside a project
/// root the user consented for (0.8 phase 1). Everything else, the vault
/// first, stays refused (0.7 item 32).
fn refuse_network_outside(path: &Path, network: &[PathBuf]) -> Result<()> {
    if network.iter().any(|root| path.starts_with(root)) {
        return Ok(());
    }
    crate::volumes::refuse_network(path)
}

/// `preflight`, where the targets and staging folders inside the `network`
/// roots (consented network projects) may be on a network volume.
pub(crate) fn preflight_with(
    plans: &[PlannedWrite],
    observations: &[(PathBuf, Option<Snapshot>)],
    anchors: &[(PathBuf, fs::Metadata)],
    network: &[PathBuf],
) -> Result<()> {
    // Before any write, and in previews: no target or staging folder on a
    // network volume (0.7 item 32), but in a consented network project.
    for plan in plans {
        refuse_network_outside(&plan.target, network)?;
        refuse_network_outside(&plan.stage_parent, network)?;
    }
    for (path, expected) in anchors {
        index::validate_path(path)?;
        if !same_entry(expected, &fs::symlink_metadata(path)?) {
            return Err(changed("An activation anchor was replaced after planning"));
        }
    }
    for (path, expected) in observations {
        if !matches(path, expected.as_ref())? {
            return Err(changed(format!(
                "Preflight data changed: {}",
                path.display()
            )));
        }
    }
    for plan in plans {
        if !matches(&plan.target, plan.before.as_ref())? {
            return Err(changed("An activation target changed after planning"));
        }
    }
    Ok(())
}

struct PreparedWrite {
    plan: PlannedWrite,
    /// The target is in a consented network project (0.8 phase 1): plain
    /// fsync and checked renames where the volume refuses the full ones, and
    /// every published node is read back.
    network: bool,
    stage: PathBuf,
    identity: fs::Metadata,
    after: Option<Snapshot>,
    partial_files: Vec<(PathBuf, Snapshot)>,
    partial_directories: Vec<(PathBuf, fs::Metadata)>,
    backed_up: bool,
    published: bool,
}

pub(crate) struct ActivationTransaction {
    writes: Vec<PreparedWrite>,
    observations: Vec<(PathBuf, Option<Snapshot>)>,
    anchors: Vec<(PathBuf, fs::Metadata)>,
    created: Vec<(PathBuf, fs::Metadata)>,
    /// Consented network project roots this transaction may write in.
    network: Vec<PathBuf>,
    finished: bool,
}

impl ActivationTransaction {
    pub(crate) fn prepare(
        plans: Vec<PlannedWrite>,
        observations: Vec<(PathBuf, Option<Snapshot>)>,
        anchors: Vec<(PathBuf, fs::Metadata)>,
    ) -> Result<Self> {
        Self::prepare_guarded(plans, observations, anchors, &|_, _| Ok(()))
    }

    pub(crate) fn prepare_guarded(
        plans: Vec<PlannedWrite>,
        observations: Vec<(PathBuf, Option<Snapshot>)>,
        anchors: Vec<(PathBuf, fs::Metadata)>,
        check_stage: &impl Fn(&Path, &Path) -> Result<()>,
    ) -> Result<Self> {
        Self::prepare_network(plans, observations, anchors, check_stage, Vec::new())
    }

    /// `prepare_guarded`, allowed to write inside the consented network
    /// project roots `network` (0.8 phase 1).
    pub(crate) fn prepare_network(
        plans: Vec<PlannedWrite>,
        observations: Vec<(PathBuf, Option<Snapshot>)>,
        anchors: Vec<(PathBuf, fs::Metadata)>,
        check_stage: &impl Fn(&Path, &Path) -> Result<()>,
        network: Vec<PathBuf>,
    ) -> Result<Self> {
        let mut transaction = Self {
            writes: Vec::new(),
            observations,
            anchors,
            created: Vec::new(),
            network,
            finished: false,
        };
        let result = (|| {
            preflight_with(
                &plans,
                &transaction.observations,
                &transaction.anchors,
                &transaction.network,
            )?;
            for mut plan in plans {
                if !matches(&plan.target, plan.before.as_ref())? {
                    return Err(changed("Target changed after preflight"));
                }
                transaction.ensure_directory(
                    plan.target
                        .parent()
                        .ok_or_else(|| changed("Target has no parent"))?,
                )?;
                transaction.ensure_directory(&plan.stage_parent)?;
                if let Data::ProjectLock(lock) = &mut plan.data {
                    let project = plan.target.parent().expect("project lock parent");
                    if let Some(restoration) = &mut lock.restoration {
                        for (path, _) in &transaction.created {
                            if let Ok(relative) = path.strip_prefix(project)
                                && let Some(relative) = relative.to_str()
                                && crate::lockfile::allowed_owned_directory(relative)
                                && let Some(identity) = directory_identity(path)?
                            {
                                restoration
                                    .directories
                                    .retain(|directory| directory.path != relative);
                                restoration.directories.push(crate::OwnedProjectDirectory {
                                    path: relative.into(),
                                    identity,
                                });
                            }
                        }
                        restoration.directories.sort_by(|a, b| a.path.cmp(&b.path));
                    }
                    for skill in &mut lock.active {
                        let target = crate::lockfile::target_path(project, skill)?;
                        if let Some(prepared) = transaction
                            .writes
                            .iter()
                            .find(|write| write.plan.target == target)
                            && let Some(snapshot) = &prepared.after
                        {
                            skill.ownership = Some(snapshot.ownership());
                        }
                    }
                    crate::lockfile::validate(lock)?;
                    crate::lockfile::validate_project_targets(project, lock)?;
                    plan.data = Data::File(crate::lockfile::serialize_preserving(project, lock)?);
                }
                let stage = loop {
                    let candidate = plan.stage_parent.join(format!(
                        ".skillsbox-activation-{}-{}",
                        std::process::id(),
                        NEXT.fetch_add(1, Ordering::Relaxed)
                    ));
                    before_step("stage", &candidate);
                    match private_directory(&candidate) {
                        Ok(identity) => break (candidate, identity),
                        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                        Err(error) => {
                            return Err(Error::io_failure("create folder", &candidate, error));
                        }
                    }
                };
                let (stage, identity) = stage;
                let network = transaction
                    .network
                    .iter()
                    .any(|root| plan.target.starts_with(root))
                    && crate::volumes::is_network(&plan.target);
                transaction.writes.push(PreparedWrite {
                    plan,
                    network,
                    stage,
                    identity,
                    after: None,
                    partial_files: Vec::new(),
                    partial_directories: Vec::new(),
                    backed_up: false,
                    published: false,
                });
                let last = transaction.writes.last_mut().expect("new stage");
                check_stage(&last.plan.target, &last.stage)?;
                let new = last.stage.join("new");
                match &last.plan.data {
                    Data::Tree(payload) | Data::TreeWithMode(payload, _) => {
                        let metadata = private_directory(&new)
                            .map_err(|error| Error::io_failure("create folder", &new, error))?;
                        last.partial_directories.push((new.clone(), metadata));
                        // Only generated in-memory files and directories are copied.
                        for entry in &payload.entries {
                            let path = index::validate_path(&new.join(&entry.relative))?;
                            if let Some(bytes) = &entry.bytes {
                                // On a network volume every file is synced.
                                write_tracked(
                                    &path,
                                    bytes,
                                    Some(&entry.permissions),
                                    last.network,
                                    last.network,
                                    &mut last.partial_files,
                                )?;
                            } else {
                                before_step("folder", &path);
                                let metadata = private_directory(&path).map_err(|error| {
                                    Error::io_failure("create folder", &path, error)
                                })?;
                                last.partial_directories.push((path, metadata));
                            }
                        }
                        for entry in payload
                            .entries
                            .iter()
                            .rev()
                            .filter(|entry| entry.bytes.is_none())
                        {
                            let path = new.join(&entry.relative);
                            before_step("mode", &path);
                            let changed =
                                directory_permissions(&path, entry.permissions.clone())
                                    .map_err(|error| Error::io_failure("set mode", &path, error))?;
                            if let Some((_, metadata)) = last
                                .partial_directories
                                .iter_mut()
                                .find(|(partial, _)| *partial == path)
                            {
                                *metadata = changed;
                            }
                        }
                        #[cfg(unix)]
                        if let Data::TreeWithMode(_, mode) = &last.plan.data {
                            use std::os::unix::fs::PermissionsExt;
                            before_step("root mode", &new);
                            let changed =
                                directory_permissions(&new, fs::Permissions::from_mode(*mode))
                                    .map_err(|error| Error::io_failure("set mode", &new, error))?;
                            if let Some((_, metadata)) = last
                                .partial_directories
                                .iter_mut()
                                .find(|(path, _)| *path == new)
                            {
                                *metadata = changed;
                            }
                        }
                        if hash::hash_directory(&new)? != payload.content_hash {
                            return Err(changed("Staged activation payload changed"));
                        }
                    }
                    Data::Link(target) => create_link(target, &new).map_err(|error| {
                        Error::io_failure(
                            &format!("symbolic link to {}", target.display()),
                            &new,
                            error,
                        )
                    })?,
                    Data::File(bytes) | Data::FileWithMode(bytes, _) => {
                        #[cfg(unix)]
                        let permissions = if let Data::FileWithMode(_, mode) = &last.plan.data {
                            use std::os::unix::fs::PermissionsExt;
                            Some(fs::Permissions::from_mode(*mode))
                        } else {
                            None
                        };
                        #[cfg(not(unix))]
                        let permissions = None;
                        write_tracked(
                            &new,
                            bytes,
                            permissions.as_ref(),
                            true,
                            last.network,
                            &mut last.partial_files,
                        )?;
                    }
                    Data::Remove => continue,
                    Data::ProjectLock(_) => {
                        unreachable!("project lock was rendered after recording identities")
                    }
                }
                for (path, expected) in &last.partial_files {
                    if !matches(path, Some(expected))? {
                        return Err(changed("Staged file was replaced or modified"));
                    }
                }
                for (path, expected) in &last.partial_directories {
                    if !fs::symlink_metadata(path).is_ok_and(|actual| {
                        same_entry(expected, &actual)
                            && (last.network || same_permissions(expected, &actual))
                    }) {
                        return Err(changed("Staged directory was replaced or modified"));
                    }
                }
                if let Data::Link(target) = &last.plan.data
                    && fs::read_link(&new)? != *target
                {
                    return Err(changed("Staged link was replaced"));
                }
                last.after = Snapshot::read(&new)?;
            }
            Ok(())
        })();
        if let Err(error) = result {
            return Err(transaction.abort(error));
        }
        Ok(transaction)
    }

    fn ensure_directory(&mut self, path: &Path) -> Result<()> {
        let path = index::validate_path(path)?;
        match fs::symlink_metadata(&path) {
            Ok(metadata) if metadata.is_dir() => return Ok(()),
            Ok(_) => return Err(changed("Activation parent must be a directory")),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
        self.ensure_directory(
            path.parent()
                .ok_or_else(|| changed("Directory has no parent"))?,
        )?;
        before_step("parent", &path);
        match private_directory(&path) {
            Ok(metadata) => self.created.push((path, metadata)),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                index::validate_path(&path)?;
                if !fs::symlink_metadata(&path)?.is_dir() {
                    return Err(changed("Activation parent appeared with a different type"));
                }
            }
            Err(error) => return Err(Error::io_failure("create folder", &path, error)),
        }
        Ok(())
    }

    fn check_anchors(&self) -> Result<()> {
        for (path, expected) in self.anchors.iter().chain(self.created.iter()) {
            let path = index::validate_path(path)?;
            if !same_entry(expected, &fs::symlink_metadata(path)?) {
                return Err(changed("An activation parent or index was replaced"));
            }
        }
        Ok(())
    }

    fn check_observations(&self) -> Result<()> {
        self.check_anchors()?;
        for (path, expected) in &self.observations {
            if !matches(path, expected.as_ref())? {
                return Err(changed(format!(
                    "Preflight data changed: {}",
                    path.display()
                )));
            }
        }
        Ok(())
    }

    fn check_stage(&self, write: &PreparedWrite) -> Result<()> {
        self.check_anchors()?;
        index::validate_path(&write.stage)?;
        if !same_entry(&write.identity, &fs::symlink_metadata(&write.stage)?) {
            return Err(changed("Private activation staging was replaced"));
        }
        Ok(())
    }

    pub(crate) fn verify_staging(
        &self,
        check_stage: &impl Fn(&Path, &Path) -> Result<()>,
    ) -> Result<()> {
        for write in &self.writes {
            check_stage(&write.plan.target, &write.stage)?;
        }
        Ok(())
    }

    pub(crate) fn apply(&mut self) -> Result<()> {
        self.apply_with(|_| Ok(()))
    }

    pub(crate) fn staged_file(&self, target: &Path) -> Option<&[u8]> {
        self.writes.iter().find_map(|write| {
            if write.plan.target == target
                && let Data::File(bytes) = &write.plan.data
            {
                Some(bytes.as_slice())
            } else {
                None
            }
        })
    }

    fn apply_with(&mut self, mut after: impl FnMut(usize) -> Result<()>) -> Result<()> {
        self.check_observations()?;
        for write in &self.writes {
            if !matches(&write.plan.target, write.plan.before.as_ref())? {
                return Err(changed("Activation target changed before publication"));
            }
        }
        for index in 0..self.writes.len() {
            self.check_stage(&self.writes[index])?;
            let write = &mut self.writes[index];
            if !matches(&write.plan.target, write.plan.before.as_ref())? {
                return Err(changed("Activation target changed during publication"));
            }
            if write.plan.before.is_some() {
                if write
                    .plan
                    .before
                    .as_ref()
                    .is_some_and(|snapshot| matches!(snapshot.contents, Contents::Directory))
                    && matches!(write.plan.data, Data::Remove)
                    && fs::read_dir(&write.plan.target)?
                        .next()
                        .transpose()?
                        .is_some()
                {
                    return Err(changed("Owned directory gained contents; it was preserved"));
                }
                rename_exclusive(
                    &write.plan.target,
                    &write.stage.join("old"),
                    write.network,
                    "backup",
                )?;
                write.backed_up = true;
                if !matches(&write.stage.join("old"), write.plan.before.as_ref())? {
                    return Err(changed(
                        "A concurrent replacement was preserved in activation staging",
                    ));
                }
            }
            if matches!(write.plan.data, Data::Remove) {
                write.published = true;
                after(index)?;
                continue;
            }
            if !matches(&write.stage.join("new"), write.after.as_ref())? {
                return Err(changed("Staged activation data changed"));
            }
            let staged = write.stage.join("new");
            if crate::volumes::fault("rename", &write.plan.target) {
                return Err(rename_failure(&staged, &write.plan.target, disconnected()));
            }
            if let (true, Data::Link(destination)) = (write.network, &write.plan.data) {
                // 0.8 review I3: on a network volume a link is made in place,
                // which is exclusive there, instead of renamed. It is the
                // staged one by its destination (`same_stamp`); the staged
                // one is removed with the staging.
                link_pinned(destination, &write.plan.target)?;
            } else {
                rename_exclusive(&staged, &write.plan.target, write.network, "publish")?;
            }
            write.published = true;
            if write.network {
                // Saved where the volume allows (plain fsync), so the folder
                // is synced and the node read back against what was written.
                let parent = write.plan.target.parent().expect("target parent");
                sync_directory(parent, true)?;
                verify_published(&write.plan.target, write.after.as_ref())?;
            }
            after(index)?;
        }
        self.verify()
    }

    pub(crate) fn verify(&self) -> Result<()> {
        self.check_observations()?;
        for write in &self.writes {
            self.check_stage(write)?;
            if !write.published || !matches(&write.plan.target, write.after.as_ref())? {
                return Err(changed("Published activation data changed"));
            }
        }
        Ok(())
    }

    pub(crate) fn abort(&mut self, mut error: Error) -> Error {
        self.rollback();
        // A target rollback could not reach (or found replaced) keeps what
        // is there now; name it beside any preserved staging.
        let mut warnings = self
            .writes
            .iter()
            .filter(|write| write.published || write.backed_up)
            .map(|write| {
                format!(
                    "Activation target was not restored: {}",
                    write.plan.target.display()
                )
            })
            .collect::<Vec<_>>();
        warnings.extend(self.cleanup());
        if !warnings.is_empty() {
            error
                .message
                .push_str(&format!(". {}", warnings.join("; ")));
        }
        error
    }

    pub(crate) fn finish(mut self) -> Vec<String> {
        self.finished = true;
        self.cleanup()
    }

    pub(crate) fn finish_removal(mut self, mut directories: Vec<(PathBuf, String)>) -> Vec<String> {
        self.finished = true;
        let mut warnings = self.cleanup();
        for (path, metadata) in &self.created {
            if let Some(identity) = path_identity(path, metadata) {
                directories.push((path.clone(), identity));
            }
        }
        directories
            .sort_by_key(|(path, _)| (std::cmp::Reverse(path.components().count()), path.clone()));
        directories.dedup_by(|(a, _), (b, _)| a == b);
        for (path, identity) in directories {
            match directory_identity(&path) {
                Ok(Some(actual)) if actual == identity => {
                    if let Err(error) = remove_empty_directory(&path) {
                        warnings.push(format!("Directory preserved because it is nonempty or could not be removed: {} ({error})",path.display()));
                    }
                }
                Err(error) if matches!(error.code.as_str(), "IO_ERROR") && !path.exists() => {}
                _ => warnings.push(format!(
                    "Replaced or modified directory preserved: {}",
                    path.display()
                )),
            }
        }
        warnings
    }

    fn rollback(&mut self) {
        for index in (0..self.writes.len()).rev() {
            if self.check_stage(&self.writes[index]).is_err() {
                continue;
            }
            let write = &mut self.writes[index];
            if write.published
                && matches(&write.plan.target, write.after.as_ref()).unwrap_or(false)
                && write
                    .after
                    .as_ref()
                    .is_none_or(|after| remove_pinned(&write.plan.target, after, true).is_ok())
            {
                write.published = false;
            }
            if write.backed_up
                && matches(&write.stage.join("old"), write.plan.before.as_ref()).unwrap_or(false)
                && rename_exclusive(
                    &write.stage.join("old"),
                    &write.plan.target,
                    write.network,
                    "restore",
                )
                .is_ok()
            {
                write.backed_up = false;
            }
        }
    }

    fn cleanup(&self) -> Vec<String> {
        let mut warnings = Vec::new();
        for write in &self.writes {
            // Only a stage that is gone needs nothing; one that cannot be
            // inspected (permission denied, a disk that went away) is reported.
            if fs::symlink_metadata(&write.stage)
                .is_err_and(|error| error.kind() == std::io::ErrorKind::NotFound)
            {
                continue;
            }
            if self.check_stage(write).is_ok() {
                if write.after.is_none() {
                    let mut directories = Vec::new();
                    // This write was never prepared, so never published. Its
                    // stage holds only what it created; a file system that
                    // reports another mode or time between two reads (smbfs)
                    // must not make it stay (0.7 item 32). A directory is
                    // matched by identity alone, since only an empty one is
                    // removed; a file by identity and the bytes written.
                    for (path, expected) in &write.partial_directories {
                        // 0.9 item 4: the folder opened as `write_tracked`
                        // opens its file's, judged and made writable through
                        // its descriptor, so a link put in place of it or of
                        // a folder above it is not followed.
                        let Ok(Some(folder)) =
                            pinned_parent(path).and_then(|(dir, name)| dir.dir(name))
                        else {
                            continue;
                        };
                        if folder
                            .metadata()
                            .is_ok_and(|actual| same_entry(expected, &actual))
                        {
                            before_step("cleanup mode", path);
                            #[cfg(unix)]
                            {
                                use std::os::unix::fs::PermissionsExt;
                                let _ = folder.set_permissions(fs::Permissions::from_mode(
                                    expected.permissions().mode() | 0o700,
                                ));
                            }
                            if let Ok(metadata) = folder.metadata() {
                                directories.push((path, metadata));
                            }
                        }
                    }
                    for (path, expected) in &write.partial_files {
                        if matches(path, Some(expected)).unwrap_or(false)
                            || written_by_us(path, expected)
                        {
                            let _ = remove_pinned(path, expected, true);
                        }
                    }
                    for (path, expected) in directories.into_iter().rev() {
                        if fs::symlink_metadata(path)
                            .is_ok_and(|actual| same_entry(&expected, &actual))
                        {
                            let _ = remove_empty_directory(path);
                        }
                    }
                }
                for (name, expected, removable) in [
                    ("new", write.after.as_ref(), true),
                    (
                        "old",
                        write.plan.before.as_ref(),
                        self.finished || !write.backed_up,
                    ),
                ] {
                    let path = write.stage.join(name);
                    if let Some(snapshot) = expected
                        && removable
                        && matches(&path, expected).unwrap_or(false)
                    {
                        // An owned folder only when empty; anything else
                        // whole (0.8 re-review N5: through the folder opened
                        // without following a link).
                        let whole = !matches!(snapshot.contents, Contents::Directory);
                        let _ = remove_pinned(&path, snapshot, whole);
                    }
                }
                if remove_empty_directory(&write.stage).is_ok() {
                    continue;
                }
            }
            warnings.push(format!(
                "Activation staging with modified, partial or unrecovered data was preserved at {}",
                write.stage.display()
            ));
        }
        if !self.finished {
            for (path, expected) in self.created.iter().rev() {
                if index::validate_path(path).is_ok()
                    && fs::symlink_metadata(path).is_ok_and(|actual| same_entry(expected, &actual))
                {
                    let _ = remove_empty_directory(path); // Empty directories only; never foreign contents.
                }
            }
        }
        warnings
    }
}

impl Drop for ActivationTransaction {
    fn drop(&mut self) {
        if !self.finished {
            self.rollback();
        }
        let _ = self.cleanup();
    }
}

/// The same file (device and inode) holding exactly the bytes written to it,
/// whatever mode or time the file system reports now.
fn written_by_us(path: &Path, expected: &Snapshot) -> bool {
    let Contents::File(bytes) = &expected.contents else {
        return false;
    };
    fs::symlink_metadata(path)
        .is_ok_and(|actual| actual.is_file() && same_entry(&expected.nodes[Path::new("")], &actual))
        && fs::read(path).is_ok_and(|actual| actual == *bytes)
}

/// The folder `path` made with mode 0700 relative to the folder holding it,
/// opened from `/` without following a link, as `write_tracked` makes a file
/// (0.9 item 4), and its metadata read from the new folder opened the same
/// way. A link put in place of the staging folder, or of a folder above it,
/// after the checks is not followed, so no folder is made outside the
/// project. `AlreadyExists` when anything, a link too, is at `path`.
fn private_directory(path: &Path) -> std::io::Result<fs::Metadata> {
    let (dir, name) = pinned_parent(path)?;
    dir.create_dir(name, 0o700)?;
    opened_directory(&dir, name, path)?.metadata()
}

/// The folder `path` gets `permissions` through its descriptor, opened
/// relative to the folder holding it without following a link (0.9 item 4),
/// so a link put in place of it or of a folder above it after the checks
/// changes no mode outside the project. Its metadata afterwards.
fn directory_permissions(
    path: &Path,
    permissions: fs::Permissions,
) -> std::io::Result<fs::Metadata> {
    let (dir, name) = pinned_parent(path)?;
    let folder = opened_directory(&dir, name, path)?;
    folder.set_permissions(permissions)?;
    folder.metadata()
}

/// The folder `name` in `dir`, opened without following a link.
fn opened_directory(
    dir: &crate::pinned::Dir,
    name: &std::ffi::OsStr,
    path: &Path,
) -> std::io::Result<crate::pinned::Dir> {
    dir.dir(name)?.ok_or_else(|| {
        std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            format!(
                "{} is a symbolic link or not a folder when opened",
                path.display()
            ),
        )
    })
}

fn write_tracked(
    path: &Path,
    bytes: &[u8],
    permissions: Option<&fs::Permissions>,
    sync: bool,
    network: bool,
    owned: &mut Vec<(PathBuf, Snapshot)>,
) -> Result<()> {
    // R3-4: created relative to its folder, opened from `/` without
    // following a link (as `remove_pinned` reaches it), so a link put in
    // place of the staging folder or a folder above it after the checks
    // does not move the file outside the project.
    let (dir, name) =
        pinned_parent(path).map_err(|error| Error::io_failure("create", path, error))?;
    let mut file = dir
        .create_new(name, 0o600)
        .map_err(|error| Error::io_failure("create", path, error))?;
    owned.push((
        path.into(),
        Snapshot {
            nodes: BTreeMap::from([(PathBuf::new(), file.metadata()?)]),
            contents: Contents::File(Vec::new()),
            relaxed: network,
        },
    ));
    let snapshot = &mut owned.last_mut().expect("new owned file").1;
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
        snapshot.contents = Contents::File(bytes[..written].to_vec());
        snapshot.nodes.insert(PathBuf::new(), file.metadata()?);
    }
    if let Some(permissions) = permissions {
        file.set_permissions(permissions.clone())?;
    }
    snapshot.nodes.insert(PathBuf::new(), file.metadata()?);
    if sync {
        sync_checked(&file, path, network)?;
    }
    Ok(())
}

/// F_FULLFSYNC, or on a network volume that refuses it (ENOTSUP, as smbfs
/// does) a plain fsync (0.8 phase 1). The error names the operation, the
/// path and the system's error with its number.
fn sync_checked(file: &fs::File, path: &Path, network: bool) -> Result<()> {
    if crate::volumes::fault("sync", path) {
        return Err(Error::io_failure("fsync", path, disconnected()));
    }
    match sync_file(file, path) {
        Ok(()) => Ok(()),
        Err(error) if network && unsupported(&error) => {
            plain_fsync(file).map_err(|error| Error::io_failure("fsync", path, error))
        }
        Err(error) => Err(Error::io_failure("fsync (F_FULLFSYNC)", path, error)),
    }
}

fn unsupported(error: &std::io::Error) -> bool {
    error.raw_os_error() == Some(45) || error.kind() == std::io::ErrorKind::Unsupported
}

/// fsync(2) without F_FULLFSYNC: on macOS `File::sync_all` asks for
/// F_FULLFSYNC, which a network volume refuses.
fn plain_fsync(file: &fs::File) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::fd::AsRawFd;
        unsafe extern "C" {
            fn fsync(fd: std::ffi::c_int) -> std::ffi::c_int;
        }
        // The descriptor is open for the lifetime of `file`.
        if unsafe { fsync(file.as_raw_fd()) } == 0 {
            return Ok(());
        }
        Err(std::io::Error::last_os_error())
    }
    #[cfg(not(unix))]
    {
        file.sync_all()
    }
}

/// Sync a folder after a rename in it, so the new entry is saved.
fn sync_directory(path: &Path, network: bool) -> Result<()> {
    let directory =
        fs::File::open(path).map_err(|error| Error::io_failure("open folder", path, error))?;
    sync_checked(&directory, path, network)
}

/// Read a node published on a network volume back and compare it with what
/// was written: the bytes of a file, the BLAKE3 of a tree, a link's target,
/// and each node's inode, type and size (0.8 phase 1).
fn verify_published(target: &Path, expected: Option<&Snapshot>) -> Result<()> {
    if crate::volumes::fault("reread", target) {
        return Err(Error::io_failure(
            "verify (re-read)",
            target,
            disconnected(),
        ));
    }
    let actual = Snapshot::read(target).map_err(|mut error| {
        if error.code == "IO_ERROR" {
            error.message = format!(
                "verify (re-read) failed for {}: {}",
                target.display(),
                error.message
            );
        }
        error
    })?;
    let same = !crate::volumes::fault("digest", target)
        && match (&actual, expected) {
            (Some(actual), Some(expected)) => actual.same(expected),
            (None, None) => true,
            _ => false,
        };
    if !same {
        let mut error = Error::new(
            "IO_ERROR",
            format!(
                "verify (re-read) failed for {}: what was read back does not match what was written",
                target.display()
            ),
        );
        error.reason_code = "IO_VERIFY_MISMATCH".into();
        return Err(error);
    }
    Ok(())
}

/// The error a dropped SMB session gives (ENOTCONN, 57 on macOS); only the
/// simulated faults of the debug builds use it (0.8 item N3).
fn disconnected() -> std::io::Error {
    std::io::Error::from_raw_os_error(57)
}

/// Debug builds and the .e2e build only (0.8 phase 1): a folder the tests
/// report as smbfs (`KINANA_TEST_NETWORK_VOLUME`) refuses F_FULLFSYNC and
/// exclusive renames with ENOTSUP, as the owner's SMB share did in the probe
/// of 2026-12-04.
fn simulated_unsupported(path: &Path) -> std::io::Result<()> {
    if crate::volumes::simulated(path) {
        return Err(std::io::Error::from_raw_os_error(45));
    }
    Ok(())
}

/// Debug builds and the .e2e build only: a node renamed on a folder the
/// tests report as smbfs reports another mode afterwards, as the share
/// reported 0770 for every renamed file, folder and symbolic link (the link's
/// own mode, 0755 to 0770) in the probe and the SMB runs.
fn simulated_mode_drift(path: &Path) {
    #[cfg(target_os = "macos")]
    if crate::volumes::simulated(path) {
        use std::os::unix::ffi::OsStrExt;
        unsafe extern "C" {
            // lchmod(2): the link's own mode; the node it points to is not
            // touched.
            fn lchmod(path: *const std::ffi::c_char, mode: u16) -> std::ffi::c_int;
        }
        if let Ok(path) = std::ffi::CString::new(path.as_os_str().as_bytes()) {
            // The string is NUL-terminated and lives for the call.
            unsafe { lchmod(path.as_ptr(), 0o770) };
        }
    }
}

#[cfg(test)]
thread_local! {
    /// Tests only: the next `sync_file` on this thread fails as smbfs does
    /// (ENOTSUP for F_FULLFSYNC) and the file's reported mode changes, as
    /// smbfs reports it differently between two reads (0.7 item 32).
    static SMB_SYNC: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

#[cfg(test)]
type StepHook = Box<dyn FnMut(&str, &Path)>;

#[cfg(test)]
thread_local! {
    /// Tests only (0.9 item 4): run on this thread before each staging step
    /// the caller's stage check (`prepare_guarded`) cannot reach: a folder
    /// made above the stage (`parent`), the stage itself (`stage`), a folder
    /// of a tree (`folder`), a folder's mode (`mode`), the root mode of a
    /// tree (`root mode`), and a folder made writable in cleanup (`cleanup
    /// mode`). The stage check runs once, after the stage is made and
    /// before `new`, so it stays the hook for `new`, a link and a file.
    /// 0.10 item 8: also before an empty folder is removed (`remove dir`)
    /// and before an exclusive rename (`backup`, `publish`, `restore`),
    /// after the checks that precede them.
    static BEFORE_STEP: std::cell::RefCell<Option<StepHook>> =
        const { std::cell::RefCell::new(None) };
}

fn before_step(step: &str, path: &Path) {
    #[cfg(test)]
    BEFORE_STEP.with(|hook| {
        if let Some(hook) = hook.borrow_mut().as_mut() {
            hook(step, path);
        }
    });
    #[cfg(not(test))]
    let _ = (step, path);
}

fn sync_file(file: &fs::File, path: &Path) -> std::io::Result<()> {
    simulated_unsupported(path)?;
    #[cfg(all(test, unix))]
    if SMB_SYNC.with(|fault| fault.replace(false)) {
        use std::os::unix::fs::PermissionsExt;
        file.set_permissions(fs::Permissions::from_mode(0o770))?;
        return Err(std::io::Error::from_raw_os_error(45));
    }
    file.sync_all()
}

#[cfg(test)]
fn remove_node(path: &Path) -> std::io::Result<()> {
    let metadata = fs::symlink_metadata(path)?;
    if metadata.is_dir() {
        fn writable(path: &Path) -> std::io::Result<()> {
            let metadata = fs::symlink_metadata(path)?;
            if !metadata.is_dir() {
                return Ok(());
            }
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                fs::set_permissions(
                    path,
                    fs::Permissions::from_mode(metadata.permissions().mode() | 0o700),
                )?;
            }
            #[cfg(not(unix))]
            {
                let mut permissions = metadata.permissions();
                permissions.set_readonly(false);
                fs::set_permissions(path, permissions)?;
            }
            for entry in fs::read_dir(path)? {
                writable(&entry?.path())?;
            }
            Ok(())
        }
        // The caller has verified the complete owned snapshot before cleanup.
        writable(path)?;
        fs::remove_dir_all(path)
    } else {
        fs::remove_file(path)
    }
}

/// Removes the node at `path`, checked against `expected`, relative to the
/// folder holding it (0.8 re-review N5). The folder is opened from `/` one
/// component at a time without following a link, the node in it must be the
/// one `expected` read (its device and inode; for a link, a link whose
/// destination, read through the folder, is exactly the one `expected`
/// read: R3-4, on a network volume too), and it is removed
/// through that descriptor: a folder by its contents first, each folder
/// opened the same way, or only when empty unless `whole`. A link put in
/// place of a folder on the way after the check is not followed, so nothing
/// outside the project is removed. When the folder was moved away in the
/// meantime the removal is reported as not done at `path`.
fn remove_pinned(path: &Path, expected: &Snapshot, whole: bool) -> std::io::Result<()> {
    use crate::pinned::Kind;
    let replaced = || {
        std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            format!("{} was replaced before its removal", path.display()),
        )
    };
    let (dir, name) = pinned_parent(path)?;
    let root = &expected.nodes[Path::new("")];
    let child = match dir.kind_at(name)? {
        None => return Err(std::io::Error::from(std::io::ErrorKind::NotFound)),
        Some(Kind::Link) if root.file_type().is_symlink() => {
            // R3-4 (owner 2026-12-05): a link is removed only while it
            // points, exactly as written, to the destination it was made
            // with (the vault folder for an activation). Read through the
            // folder's descriptor, on a network volume as well: a relaxed
            // snapshot judges any link the same by its metadata.
            let destination = expected.link().ok_or_else(replaced)?;
            if dir.read_link_at(name)? != destination {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::InvalidInput,
                    format!(
                        "{} was replaced or points elsewhere than {} before its removal; it was preserved",
                        path.display(),
                        destination.display()
                    ),
                ));
            }
            None
        }
        Some(Kind::Directory) if root.is_dir() => {
            let child = dir.dir(name)?.ok_or_else(replaced)?;
            if !same_entry(root, &child.metadata()?) {
                return Err(replaced());
            }
            Some(child)
        }
        Some(Kind::File) if root.is_file() && same_node(&dir, name, root)? => None,
        Some(_) => return Err(replaced()),
    };
    crate::volumes::removal_race(path);
    match child {
        Some(child) => {
            if whole {
                child.remove_contents()?;
            }
            dir.remove_dir(name)?;
        }
        None => dir.unlink(name)?,
    }
    if !still_in_place(&dir, path) {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            format!(
                "the folder holding {} was replaced during its removal",
                path.display()
            ),
        ));
    }
    Ok(())
}

/// Whether `name` in `dir` is the node `expected` describes (device and
/// inode), a link not followed.
fn same_node(
    dir: &crate::pinned::Dir,
    name: &std::ffi::OsStr,
    expected: &fs::Metadata,
) -> std::io::Result<bool> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        Ok(dir.identity_at(name)? == Some((expected.dev(), expected.ino())))
    }
    #[cfg(not(unix))]
    {
        let _ = (dir, name, expected);
        Ok(false)
    }
}

/// The staged link `path` to `target`, made relative to the folder holding
/// it, opened from `/` without following a link, as `write_tracked` makes a
/// file (0.9 item 4): a link put in place of the staging folder, or of a
/// folder above it, after the checks is not followed, so no link is made
/// outside the project. A directory link on Windows, as before.
fn create_link(target: &Path, path: &Path) -> std::io::Result<()> {
    let (dir, name) = pinned_parent(path)?;
    dir.symlink(target, name)
}

/// The empty folder `path` removed relative to the folder holding it,
/// opened from `/` without following a link (`unlinkat` with
/// `AT_REMOVEDIR`; 0.10 item 8), as the staging steps are made since 0.9
/// item 4. A link put in place of that folder, or of a folder above it,
/// after the caller's checks is not followed, so no empty folder of the
/// same name outside the project is removed: the removal is refused.
fn remove_empty_directory(path: &Path) -> std::io::Result<()> {
    before_step("remove dir", path);
    let (dir, name) = pinned_parent(path)?;
    dir.remove_dir(name)
}

/// An exclusive rename relative to the folders holding `source` and
/// `target`, each opened from `/` without following a link (0.10 item 8):
/// a link put in place of either folder, or of a folder above it, after the
/// checks is not followed, so nothing is renamed out of the project or into
/// it from outside; the rename is refused naming the link. `step` names it
/// for the tests' `before_step`: `backup`, `publish` or `restore`. On a
/// network volume that refuses it (ENOTSUP, as smbfs does; 0.8 phase 1) the
/// publication of [`rename_pinned`]. The user consented to this weaker
/// saving for the project.
fn rename_exclusive(source: &Path, target: &Path, network: bool, step: &str) -> Result<()> {
    before_step(step, target);
    simulated_unsupported(target)
        .and_then(|()| rename_exclusive_pinned(source, target))
        .or_else(|error| {
            if !(network && unsupported(&error)) {
                return Err(error);
            }
            rename_pinned(source, target)
        })
        .inspect(|()| simulated_mode_drift(target))
        .map_err(|error| {
            if matches!(
                error.kind(),
                std::io::ErrorKind::AlreadyExists | std::io::ErrorKind::InvalidInput
            ) {
                changed(format!("Exclusive activation publication refused: {error}"))
            } else {
                rename_failure(source, target, error)
            }
        })
}

/// `renameatx_np` with `RENAME_EXCL` between the folders holding `source`
/// and `target`, opened without following a link. When the folder holding
/// `target` was moved away between its opening and the rename, the node goes
/// back to its name in the source folder and the rename is refused, as in
/// [`rename_pinned`].
fn rename_exclusive_pinned(source: &Path, target: &Path) -> std::io::Result<()> {
    let (source_dir, source_name) = pinned_parent(source)?;
    let (target_dir, target_name) = pinned_parent(target)?;
    source_dir.rename_exclusive_to(source_name, &target_dir, target_name)?;
    if !still_in_place(&target_dir, target) {
        return Err(undo_moved(
            &source_dir,
            source_name,
            &target_dir,
            target_name,
            target,
        ));
    }
    Ok(())
}

/// The folder holding `path`, opened from `/` one component at a time
/// without following a link (as [`crate::pinned`] reads a skill), and the
/// name of `path` in it.
fn pinned_parent(path: &Path) -> std::io::Result<(crate::pinned::Dir, &std::ffi::OsStr)> {
    let refused = || {
        std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            format!(
                "a folder on the way to {} is a symbolic link or missing",
                path.display()
            ),
        )
    };
    let (Some(parent), Some(name)) = (path.parent(), path.file_name()) else {
        return Err(refused());
    };
    let dir = crate::pinned::Dir::open(parent)?.ok_or_else(refused)?;
    Ok((dir, name))
}

/// A publication on a network volume that refuses an exclusive rename (0.8
/// review I3), with the smallest window the volume allows. Both folders are
/// opened first without following a link and every step is taken relative
/// to them, so a link put in place of either folder afterwards is not
/// followed. A file is published as a second hard link, which fails when
/// anything is at `target`, and its staged name removed. A folder, a link,
/// or a file on a share that refuses hard links is renamed after a check
/// that nothing is at `target`: a folder never replaces a file or a
/// non-empty folder, so between the check and the rename only a file (where
/// hard links are refused) or an empty folder put there could be replaced.
/// When the folder holding `target` was moved away in the meantime, the
/// publication is undone through the same descriptors and refused.
fn rename_pinned(source: &Path, target: &Path) -> std::io::Result<()> {
    use crate::pinned::Kind;
    let (source_dir, source_name) = pinned_parent(source)?;
    let (target_dir, target_name) = pinned_parent(target)?;
    let kind = source_dir
        .kind_at(source_name)?
        .ok_or_else(|| std::io::Error::from(std::io::ErrorKind::NotFound))?;
    crate::volumes::early_race(target);
    if target_dir.kind_at(target_name)?.is_some() {
        return Err(std::io::Error::from(std::io::ErrorKind::AlreadyExists));
    }
    crate::volumes::race(target);
    let linked = kind == Kind::File
        && match if crate::volumes::hard_links_refused(target) {
            Err(std::io::Error::from_raw_os_error(1))
        } else {
            source_dir.link_to(source_name, &target_dir, target_name)
        } {
            Ok(()) => true,
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                return Err(error);
            }
            // Hard links refused by the share: the rename below.
            Err(_) => false,
        };
    if linked {
        source_dir.unlink(source_name)?;
    } else {
        source_dir
            .rename_to(source_name, &target_dir, target_name)
            .map_err(occupied)?;
    }
    if !still_in_place(&target_dir, target) {
        return Err(undo_moved(
            &source_dir,
            source_name,
            &target_dir,
            target_name,
            target,
        ));
    }
    Ok(())
}

/// Whether `dir`, opened as the folder holding `path`, is still the one
/// reached at that path without following a link.
fn still_in_place(dir: &crate::pinned::Dir, path: &Path) -> bool {
    matches!(pinned_parent(path), Ok((now, _)) if now.same_as(dir).unwrap_or(false))
}

/// The folder holding `target` was moved away while it was published into
/// it: the node goes back to its staged name, through the descriptors.
fn undo_moved(
    source_dir: &crate::pinned::Dir,
    source_name: &std::ffi::OsStr,
    target_dir: &crate::pinned::Dir,
    target_name: &std::ffi::OsStr,
    target: &Path,
) -> std::io::Error {
    let undone = target_dir.rename_to(target_name, source_dir, source_name);
    std::io::Error::new(
        std::io::ErrorKind::InvalidInput,
        format!(
            "the folder holding {} was replaced during publication{}",
            target.display(),
            if undone.is_ok() {
                "; the publication was undone"
            } else {
                ""
            }
        ),
    )
}

/// Something at the target when a rename on a network volume ran: a
/// folder refused over a non-empty folder or a file, or a file over a
/// folder. Named as a node in the way, not as a failed write.
fn occupied(error: std::io::Error) -> std::io::Error {
    const EEXIST: i32 = 17;
    const ENOTDIR: i32 = 20;
    const EISDIR: i32 = 21;
    #[cfg(target_os = "macos")]
    const ENOTEMPTY: i32 = 66;
    #[cfg(not(target_os = "macos"))]
    const ENOTEMPTY: i32 = 39;
    match error.raw_os_error() {
        Some(EEXIST | ENOTDIR | EISDIR | ENOTEMPTY) => {
            std::io::Error::new(std::io::ErrorKind::AlreadyExists, error)
        }
        _ => error,
    }
}

/// A symbolic link published on a network volume (0.8 review I3): made in
/// place, in the folder opened without following a link, so it fails when
/// anything is at `target` instead of replacing it.
fn link_pinned(destination: &Path, target: &Path) -> Result<()> {
    let (dir, name) = pinned_parent(target)
        .map_err(|error| changed(format!("Exclusive activation publication refused: {error}")))?;
    crate::volumes::early_race(target);
    crate::volumes::race(target);
    dir.symlink(destination, name).map_err(|error| {
        if error.kind() == std::io::ErrorKind::AlreadyExists {
            changed(format!("Exclusive activation publication refused: {error}"))
        } else {
            Error::io_failure(
                &format!("symbolic link at {}", target.display()),
                target,
                error,
            )
        }
    })?;
    if !still_in_place(&dir, target) {
        let _ = dir.unlink(name);
        return Err(changed(format!(
            "Exclusive activation publication refused: the folder holding {} was replaced during publication; the publication was undone",
            target.display()
        )));
    }
    simulated_mode_drift(target);
    Ok(())
}

fn rename_failure(source: &Path, target: &Path, error: std::io::Error) -> Error {
    Error::io_failure(
        &format!("exclusive rename to {}", target.display()),
        source,
        error,
    )
}

pub(crate) fn same_entry(left: &fs::Metadata, right: &fs::Metadata) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        left.dev() == right.dev() && left.ino() == right.ino()
    }
    #[cfg(not(unix))]
    {
        left.file_type() == right.file_type() && left.created().ok() == right.created().ok()
    }
}
fn same_stamp(left: &fs::Metadata, right: &fs::Metadata, relaxed: bool) -> bool {
    if relaxed {
        // A symbolic link on a network volume is made in place, not renamed
        // from its staging (0.8 review I3): any link is the same one; its
        // destination is compared with the contents.
        if left.file_type().is_symlink() && right.file_type().is_symlink() {
            return true;
        }
        // A network volume: the same node of the same type and, for a file,
        // size; the share's mode and time are not stable (0.8 phase 1).
        return same_entry(left, right)
            && left.file_type() == right.file_type()
            && (!left.is_file() || left.len() == right.len());
    }
    same_entry(left, right)
        && left.len() == right.len()
        && left.modified().ok() == right.modified().ok()
        && same_permissions(left, right)
}

fn same_permissions(left: &fs::Metadata, right: &fs::Metadata) -> bool {
    let permissions = left.permissions().readonly() == right.permissions().readonly();
    #[cfg(unix)]
    let permissions = {
        use std::os::unix::fs::PermissionsExt;
        permissions && left.permissions().mode() == right.permissions().mode()
    };
    permissions
}

pub(crate) fn changed(message: impl Into<String>) -> Error {
    Error::decision("ACTIVATION_CONFLICT", message)
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Temp(PathBuf);
    impl Temp {
        fn new() -> Self {
            loop {
                let path = std::env::temp_dir().canonicalize().unwrap().join(format!(
                    "sb-at-{}-{}",
                    std::process::id(),
                    NEXT.fetch_add(1, Ordering::Relaxed)
                ));
                match fs::create_dir(&path) {
                    Ok(()) => return Self(path),
                    Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                    Err(error) => panic!("create test directory: {error}"),
                }
            }
        }
    }
    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = remove_node(&self.0);
        }
    }
    fn file(target: PathBuf, stage_parent: PathBuf, text: &str) -> PlannedWrite {
        PlannedWrite {
            before: Snapshot::read(&target).unwrap(),
            target,
            stage_parent,
            data: Data::File(text.as_bytes().to_vec()),
        }
    }
    fn tree(root: &Path) -> ActivationPayload {
        let source = root.join("source");
        fs::create_dir(&source).unwrap();
        fs::write(source.join("asset"), "source bytes").unwrap();
        ActivationPayload {
            content_hash: hash::hash_directory(&source).unwrap(),
            entries: vec![crate::build::PayloadEntry {
                relative: "asset".into(),
                bytes: Some(b"source bytes".to_vec()),
                permissions: fs::metadata(source.join("asset")).unwrap().permissions(),
            }],
        }
    }

    #[test]
    fn failure_after_each_publication_restores_old_files_and_cleans_created_parents() {
        for fail_after in 0..3 {
            let temp = Temp::new();
            let project = temp.0.join("project");
            fs::create_dir(&project).unwrap();
            let old = project.join("old");
            fs::write(&old, "old bytes").unwrap();
            let old_identity = fs::metadata(&old).unwrap();
            let lock = project.join(".kinana.lock");
            fs::write(&lock, "old lock").unwrap();
            let parent = project.join(".claude/skills");
            let plans = vec![
                file(old.clone(), parent.clone(), "new bytes"),
                file(project.join("new"), parent.clone(), "created"),
                file(lock.clone(), parent, "new lock"),
            ];
            let mut transaction = ActivationTransaction::prepare(
                plans,
                vec![],
                vec![(project.clone(), fs::metadata(&project).unwrap())],
            )
            .unwrap();
            let error = transaction
                .apply_with(|index| {
                    if index == fail_after {
                        Err(changed("injected publication failure"))
                    } else {
                        Ok(())
                    }
                })
                .unwrap_err();
            transaction.abort(error);
            drop(transaction);
            assert_eq!(fs::read_to_string(&old).unwrap(), "old bytes");
            assert!(same_entry(&old_identity, &fs::metadata(&old).unwrap()));
            assert_eq!(fs::read_to_string(&lock).unwrap(), "old lock");
            assert!(!project.join("new").exists());
            assert!(!project.join(".claude").exists());
        }
    }

    /// 47: a rollback that cannot reach the stage or the target (the disk
    /// went away) names both in the error instead of passing silently.
    #[cfg(unix)]
    #[test]
    fn an_unreachable_rollback_names_the_target_and_the_stage() {
        use std::os::unix::fs::PermissionsExt;
        let temp = Temp::new();
        let volume = temp.0.join("volume");
        fs::create_dir(&volume).unwrap();
        let target = volume.join("item");
        fs::write(&target, "old bytes").unwrap();
        let plans = vec![file(target.clone(), volume.clone(), "new bytes")];
        let mut transaction = ActivationTransaction::prepare(plans, vec![], vec![]).unwrap();
        transaction.apply().unwrap();
        let stage = transaction.writes[0].stage.clone();
        fs::set_permissions(&volume, fs::Permissions::from_mode(0o000)).unwrap();
        if fs::symlink_metadata(&stage).is_ok() {
            fs::set_permissions(&volume, fs::Permissions::from_mode(0o700)).unwrap();
            eprintln!("skipped: permissions are not enforced (running as root)");
            return;
        }
        let error = transaction.abort(changed("injected disconnect"));
        fs::set_permissions(&volume, fs::Permissions::from_mode(0o700)).unwrap();
        assert!(
            error.message.contains(&stage.display().to_string())
                && error.message.contains(&target.display().to_string()),
            "{}",
            error.message
        );
        assert_eq!(fs::read_to_string(stage.join("old")).unwrap(), "old bytes");
    }

    #[test]
    fn a_foreign_target_appearing_mid_batch_is_never_overwritten_or_removed() {
        let temp = Temp::new();
        let parent = temp.0.join(".claude/skills");
        let a = parent.join("a");
        let b = parent.join("b");
        let plans = vec![
            file(a.clone(), parent.clone(), "owned"),
            file(b.clone(), parent, "owned"),
        ];
        let mut transaction = ActivationTransaction::prepare(plans, vec![], vec![]).unwrap();
        let error = transaction
            .apply_with(|index| {
                if index == 0 {
                    fs::write(&b, "foreign").unwrap();
                }
                Ok(())
            })
            .unwrap_err();
        transaction.abort(error);
        drop(transaction);
        assert!(!a.exists());
        assert_eq!(fs::read_to_string(&b).unwrap(), "foreign");
    }

    #[test]
    fn an_identical_byte_child_replacement_survives_failed_tree_rollback() {
        let temp = Temp::new();
        let payload = tree(&temp.0);
        let target = temp.0.join("project/.claude/skills/item");
        let parent = target.parent().unwrap().to_path_buf();
        let plan = PlannedWrite {
            target: target.clone(),
            stage_parent: parent,
            before: None,
            data: Data::Tree(payload),
        };
        let mut transaction = ActivationTransaction::prepare(vec![plan], vec![], vec![]).unwrap();
        let saved = temp.0.join("saved-original");
        let error = transaction
            .apply_with(|_| {
                fs::rename(target.join("asset"), &saved).unwrap();
                fs::write(target.join("asset"), "source bytes").unwrap();
                Err(changed("injected user replacement"))
            })
            .unwrap_err();
        transaction.abort(error);
        drop(transaction);
        assert_eq!(
            fs::read_to_string(target.join("asset")).unwrap(),
            "source bytes"
        );
        assert_eq!(fs::read_to_string(saved).unwrap(), "source bytes");
    }

    #[test]
    fn exclusive_rename_does_not_replace_an_empty_foreign_directory() {
        let temp = Temp::new();
        let source = temp.0.join("new");
        let target = temp.0.join("foreign");
        fs::create_dir(&source).unwrap();
        fs::create_dir(&target).unwrap();
        let identity = fs::metadata(&target).unwrap();
        assert!(rename_exclusive(&source, &target, false, "publish").is_err());
        assert!(source.is_dir());
        assert!(same_entry(&identity, &fs::metadata(&target).unwrap()));
    }

    #[test]
    fn removal_failures_restore_files_and_nested_directories_after_every_step() {
        for fail_after in 0..4 {
            let temp = Temp::new();
            let parent = temp.0.join("project/.claude/skills");
            fs::create_dir_all(&parent).unwrap();
            let target = parent.join("owned");
            fs::write(&target, "owned data").unwrap();
            let lock = temp.0.join("project/.kinana.lock");
            fs::write(&lock, "lock data").unwrap();
            let stage = temp.0.join("state");
            fs::create_dir(&stage).unwrap();
            let original = Snapshot::read(&target).unwrap().unwrap();
            let plans = vec![
                PlannedWrite {
                    target: target.clone(),
                    stage_parent: stage.clone(),
                    before: Some(original.clone()),
                    data: Data::Remove,
                },
                PlannedWrite {
                    target: parent.clone(),
                    stage_parent: stage.clone(),
                    before: Some(Snapshot::directory(&parent).unwrap()),
                    data: Data::Remove,
                },
                PlannedWrite {
                    target: parent.parent().unwrap().into(),
                    stage_parent: stage.clone(),
                    before: Some(Snapshot::directory(parent.parent().unwrap()).unwrap()),
                    data: Data::Remove,
                },
                PlannedWrite {
                    target: lock.clone(),
                    stage_parent: stage,
                    before: Snapshot::read(&lock).unwrap(),
                    data: Data::Remove,
                },
            ];
            let mut transaction = ActivationTransaction::prepare(plans, vec![], vec![]).unwrap();
            let error = transaction
                .apply_with(|index| {
                    if index == fail_after {
                        Err(changed("injected removal or commit failure"))
                    } else {
                        Ok(())
                    }
                })
                .unwrap_err();
            transaction.abort(error);
            drop(transaction);
            assert!(matches(&target, Some(&original)).unwrap());
            assert_eq!(fs::read_to_string(&lock).unwrap(), "lock data");
            assert_eq!(fs::read_dir(temp.0.join("state")).unwrap().count(), 0);
        }
    }

    #[test]
    fn a_foreign_child_added_during_removal_is_preserved_and_owned_files_return() {
        let temp = Temp::new();
        let parent = temp.0.join("project/.claude/skills");
        fs::create_dir_all(&parent).unwrap();
        let target = parent.join("owned");
        fs::write(&target, "owned").unwrap();
        let stage = temp.0.join("state");
        fs::create_dir(&stage).unwrap();
        let plans = vec![
            PlannedWrite {
                target: target.clone(),
                stage_parent: stage.clone(),
                before: Snapshot::read(&target).unwrap(),
                data: Data::Remove,
            },
            PlannedWrite {
                target: parent.clone(),
                stage_parent: stage,
                before: Some(Snapshot::directory(&parent).unwrap()),
                data: Data::Remove,
            },
        ];
        let mut transaction = ActivationTransaction::prepare(plans, vec![], vec![]).unwrap();
        let error = transaction
            .apply_with(|index| {
                if index == 0 {
                    fs::write(parent.join("foreign"), "preserve").unwrap();
                }
                Ok(())
            })
            .unwrap_err();
        transaction.abort(error);
        drop(transaction);
        assert_eq!(fs::read_to_string(target).unwrap(), "owned");
        assert_eq!(
            fs::read_to_string(parent.join("foreign")).unwrap(),
            "preserve"
        );
    }

    #[test]
    fn foreign_contents_in_an_empty_directory_backup_are_never_recursively_deleted() {
        let temp = Temp::new();
        let directory = temp.0.join("empty");
        fs::create_dir(&directory).unwrap();
        let stage = temp.0.join("state");
        fs::create_dir(&stage).unwrap();
        let mut transaction = ActivationTransaction::prepare(
            vec![PlannedWrite {
                target: directory.clone(),
                stage_parent: stage,
                before: Some(Snapshot::directory(&directory).unwrap()),
                data: Data::Remove,
            }],
            vec![],
            vec![],
        )
        .unwrap();
        transaction.apply().unwrap();
        let backup = transaction.writes[0].stage.join("old/foreign");
        fs::write(&backup, "preserve").unwrap();
        let warnings = transaction.finish();
        assert!(!directory.exists());
        assert!(!warnings.is_empty());
        assert_eq!(fs::read_to_string(backup).unwrap(), "preserve");
    }

    #[test]
    fn final_empty_directory_cleanup_preserves_foreign_children() {
        let temp = Temp::new();
        let directory = temp.0.join("project/.claude/skills");
        fs::create_dir_all(&directory).unwrap();
        let identity = directory_identity(&directory).unwrap().unwrap();
        let file = directory.join("owned");
        fs::write(&file, "owned").unwrap();
        let mut transaction = ActivationTransaction::prepare(
            vec![PlannedWrite {
                target: file.clone(),
                stage_parent: directory.clone(),
                before: Snapshot::read(&file).unwrap(),
                data: Data::Remove,
            }],
            vec![],
            vec![],
        )
        .unwrap();
        transaction.apply().unwrap();
        fs::write(directory.join("foreign"), "keep").unwrap();
        let warnings = transaction.finish_removal(vec![(directory.clone(), identity)]);
        assert!(!file.exists());
        assert!(!warnings.is_empty());
        assert_eq!(
            fs::read_to_string(directory.join("foreign")).unwrap(),
            "keep"
        );
    }

    #[test]
    fn adoption_failure_restores_the_original_directory_and_its_identity() {
        let temp = Temp::new();
        let target = temp.0.join("project/.claude/skills/item");
        fs::create_dir_all(&target).unwrap();
        fs::write(target.join("SKILL.md"), "original bytes").unwrap();
        let original = Snapshot::read(&target).unwrap().unwrap();
        let mut transaction = ActivationTransaction::prepare(
            vec![PlannedWrite {
                target: target.clone(),
                stage_parent: target.parent().unwrap().into(),
                before: Some(original.clone()),
                data: Data::Link(temp.0.join("generated")),
            }],
            vec![],
            vec![],
        )
        .unwrap();
        let error = transaction
            .apply_with(|_| Err(changed("injected failure after adoption publication")))
            .unwrap_err();
        transaction.abort(error);
        drop(transaction);
        assert!(matches(&target, Some(&original)).unwrap());
        assert_eq!(
            fs::read_to_string(target.join("SKILL.md")).unwrap(),
            "original bytes"
        );
    }

    #[test]
    fn a_replaced_parent_is_not_followed_during_rollback() {
        let temp = Temp::new();
        let parent = temp.0.join("project/.claude/skills");
        let target = parent.join("item");
        let mut transaction = ActivationTransaction::prepare(
            vec![file(target, parent.clone(), "owned")],
            vec![],
            vec![],
        )
        .unwrap();
        let moved = temp.0.join("moved");
        let error = transaction
            .apply_with(|_| {
                fs::rename(parent.parent().unwrap(), &moved).unwrap();
                fs::create_dir_all(&parent).unwrap();
                fs::write(parent.join("sentinel"), "foreign").unwrap();
                Err(changed("injected parent replacement"))
            })
            .unwrap_err();
        transaction.abort(error);
        drop(transaction);
        assert_eq!(
            fs::read_to_string(parent.join("sentinel")).unwrap(),
            "foreign"
        );
        assert_eq!(
            fs::read_to_string(moved.join("skills/item")).unwrap(),
            "owned"
        );
    }

    #[test]
    fn partial_preparation_cleans_only_files_it_created() {
        let temp = Temp::new();
        let mut payload = tree(&temp.0);
        let mut invalid = payload.entries[0].clone();
        invalid.relative = "missing/asset".into();
        payload.entries.push(invalid);
        let parent = temp.0.join("project/.claude/skills");
        let target = parent.join("item");
        assert!(
            ActivationTransaction::prepare(
                vec![PlannedWrite {
                    target,
                    stage_parent: parent,
                    before: None,
                    data: Data::Tree(payload)
                }],
                vec![],
                vec![]
            )
            .is_err()
        );
        assert!(!temp.0.join("project").exists());
    }

    #[test]
    fn partial_staging_preserves_foreign_data_and_reports_its_location() {
        let temp = Temp::new();
        let payload = tree(&temp.0);
        let parent = temp.0.join("project/.claude/skills");
        let mut transaction = ActivationTransaction::prepare(
            vec![PlannedWrite {
                target: parent.join("item"),
                stage_parent: parent,
                before: None,
                data: Data::Tree(payload),
            }],
            vec![],
            vec![],
        )
        .unwrap();
        let stage = transaction.writes[0].stage.clone();
        // Model an error after the owned files were written but before the
        // completed tree snapshot could be recorded.
        transaction.writes[0].after = None;
        fs::write(stage.join("new/foreign"), "keep foreign bytes").unwrap();
        let error = transaction.abort(changed("injected preparation failure"));
        drop(transaction);
        assert!(error.message.contains(&stage.display().to_string()));
        assert_eq!(
            fs::read_to_string(stage.join("new/foreign")).unwrap(),
            "keep foreign bytes"
        );
        assert!(!stage.join("new/asset").exists());
    }

    /// 0.7 item 32 (owner decision 2026-12-02, options 1 and 3 and the
    /// staging leak): smbfs refuses F_FULLFSYNC with ENOTSUP. The error names
    /// the operation, the path and the OS error under `IO_UNSUPPORTED`, and
    /// the staging folder it was preparing does not stay in the project.
    #[cfg(unix)]
    #[test]
    fn a_refused_sync_names_operation_and_path_and_leaves_no_staging() {
        let temp = Temp::new();
        let parent = temp.0.join("project/.claude/skills");
        fs::create_dir_all(&parent).unwrap();
        SMB_SYNC.with(|fault| fault.set(true));
        let result = ActivationTransaction::prepare(
            vec![file(parent.join("item"), parent.clone(), "lock text")],
            vec![],
            vec![],
        );
        SMB_SYNC.with(|fault| fault.set(false));
        let error = result.err().expect("the sync was refused");
        assert_eq!(error.code, "IO_ERROR");
        assert_eq!(error.reason_code, "IO_UNSUPPORTED", "{}", error.message);
        assert!(error.message.contains("F_FULLFSYNC"), "{}", error.message);
        assert!(error.message.contains("os error 45"), "{}", error.message);
        assert!(
            error.message.contains(&parent.display().to_string())
                && error.message.contains(".skillsbox-activation-"),
            "{}",
            error.message
        );
        let left = fs::read_dir(&parent)
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect::<Vec<_>>();
        assert!(left.is_empty(), "staging left in the project: {left:?}");
    }

    #[cfg(unix)]
    #[test]
    fn readonly_generated_directories_do_not_prevent_owned_tree_rollback() {
        use std::os::unix::fs::PermissionsExt;
        let temp = Temp::new();
        let source = temp.0.join("source");
        fs::create_dir_all(source.join("readonly")).unwrap();
        fs::write(source.join("readonly/asset"), "data").unwrap();
        fs::set_permissions(source.join("readonly"), fs::Permissions::from_mode(0o555)).unwrap();
        let payload = ActivationPayload {
            content_hash: hash::hash_directory(&source).unwrap(),
            entries: vec![
                crate::build::PayloadEntry {
                    relative: "readonly".into(),
                    bytes: None,
                    permissions: fs::metadata(source.join("readonly")).unwrap().permissions(),
                },
                crate::build::PayloadEntry {
                    relative: "readonly/asset".into(),
                    bytes: Some(b"data".to_vec()),
                    permissions: fs::metadata(source.join("readonly/asset"))
                        .unwrap()
                        .permissions(),
                },
            ],
        };
        let parent = temp.0.join("project/.claude/skills");
        let target = parent.join("item");
        let mut transaction = ActivationTransaction::prepare(
            vec![PlannedWrite {
                target: target.clone(),
                stage_parent: parent,
                before: None,
                data: Data::Tree(payload),
            }],
            vec![],
            vec![],
        )
        .unwrap();
        let error = transaction
            .apply_with(|_| Err(changed("injected failure")))
            .unwrap_err();
        transaction.abort(error);
        drop(transaction);
        assert!(!target.exists());
        assert!(!temp.0.join("project").exists());
        assert_eq!(
            fs::metadata(source.join("readonly"))
                .unwrap()
                .permissions()
                .mode()
                & 0o777,
            0o555
        );
    }

    /// R3-4 (owner 2026-12-05): a linked activation as `activate` makes it,
    /// a link in the project's skills folder to a generated folder of the
    /// vault (its absolute path), with the snapshot taken of it before
    /// publication. Returns the link, the vault folder, a folder elsewhere,
    /// and the snapshot.
    #[cfg(unix)]
    fn linked_activation(temp: &Temp) -> (PathBuf, PathBuf, PathBuf, Snapshot) {
        let vault = temp.0.join("vault/generated/item");
        fs::create_dir_all(&vault).unwrap();
        fs::write(vault.join("SKILL.md"), "vault bytes").unwrap();
        let elsewhere = temp.0.join("elsewhere");
        fs::create_dir(&elsewhere).unwrap();
        fs::write(elsewhere.join("keep"), "foreign bytes").unwrap();
        let parent = temp.0.join("project/.claude/skills");
        fs::create_dir_all(&parent).unwrap();
        let link = parent.join("item");
        std::os::unix::fs::symlink(&vault, &link).unwrap();
        let expected = Snapshot::read(&link).unwrap().unwrap();
        assert_eq!(expected.link(), Some(vault.as_path()));
        (link, vault, elsewhere, expected)
    }

    /// R3-4: the link pointing to the vault at the path it was made with is
    /// removed, and the vault folder it points to is left whole.
    #[cfg(unix)]
    #[test]
    fn remove_pinned_removes_a_link_to_the_expected_vault_path() {
        let temp = Temp::new();
        let (link, vault, _, expected) = linked_activation(&temp);
        remove_pinned(&link, &expected, true).unwrap();
        assert!(fs::symlink_metadata(&link).is_err());
        assert_eq!(
            fs::read_to_string(vault.join("SKILL.md")).unwrap(),
            "vault bytes"
        );
    }

    /// R3-4: the link was replaced, after the caller's check, by a link of
    /// the same name to another absolute path. It is refused, named as
    /// pointing elsewhere, and left in place with what it points to.
    #[cfg(unix)]
    #[test]
    fn remove_pinned_refuses_a_link_retargeted_to_another_path() {
        let temp = Temp::new();
        let (link, _, elsewhere, expected) = linked_activation(&temp);
        fs::remove_file(&link).unwrap();
        std::os::unix::fs::symlink(&elsewhere, &link).unwrap();
        let error = remove_pinned(&link, &expected, true).unwrap_err();
        assert!(error.to_string().contains("points elsewhere"), "{error}");
        assert_eq!(fs::read_link(&link).unwrap(), elsewhere);
        assert_eq!(
            fs::read_to_string(elsewhere.join("keep")).unwrap(),
            "foreign bytes"
        );
    }

    /// R3-4: a relative link is never the expected path. One that resolves
    /// elsewhere is refused, and so is one that resolves to the vault folder
    /// itself by another spelling: only the exact path the link was made
    /// with is removed.
    #[cfg(unix)]
    #[test]
    fn remove_pinned_refuses_a_link_retargeted_to_a_relative_path() {
        let temp = Temp::new();
        let (link, vault, elsewhere, expected) = linked_activation(&temp);
        for relative in ["../../../elsewhere", "../../../vault/generated/item"] {
            fs::remove_file(&link).unwrap();
            std::os::unix::fs::symlink(relative, &link).unwrap();
            assert!(remove_pinned(&link, &expected, true).is_err(), "{relative}");
            assert_eq!(fs::read_link(&link).unwrap(), Path::new(relative));
        }
        assert!(fs::metadata(&link).unwrap().is_dir());
        assert_eq!(
            fs::read_to_string(vault.join("SKILL.md")).unwrap(),
            "vault bytes"
        );
        assert_eq!(
            fs::read_to_string(elsewhere.join("keep")).unwrap(),
            "foreign bytes"
        );
    }

    /// R3-4: the link was replaced by a regular file, then by a folder with
    /// contents: neither is removed (the kind check before R3-4 already
    /// refused these; kept here so every case has a test).
    #[cfg(unix)]
    #[test]
    fn remove_pinned_refuses_a_link_replaced_by_a_file_or_a_folder() {
        let temp = Temp::new();
        let (link, _, _, expected) = linked_activation(&temp);
        fs::remove_file(&link).unwrap();
        fs::write(&link, "foreign file").unwrap();
        assert!(remove_pinned(&link, &expected, true).is_err());
        assert_eq!(fs::read_to_string(&link).unwrap(), "foreign file");
        fs::remove_file(&link).unwrap();
        fs::create_dir(&link).unwrap();
        fs::write(link.join("keep"), "foreign folder").unwrap();
        assert!(remove_pinned(&link, &expected, true).is_err());
        assert_eq!(
            fs::read_to_string(link.join("keep")).unwrap(),
            "foreign folder"
        );
    }

    /// R3-4 on a network volume (0.8 phase 1): the snapshot is relaxed, so
    /// any link has the same metadata as another (`same_stamp`). The
    /// destination is still checked: a retargeted link is refused, absolute
    /// or relative, and the link to the vault path is removed.
    #[cfg(unix)]
    #[test]
    fn remove_pinned_checks_the_destination_on_a_network_volume_too() {
        let temp = Temp::new();
        let (link, vault, elsewhere, mut expected) = linked_activation(&temp);
        expected.relaxed = true;
        for other in [elsewhere.as_path(), Path::new("../../../elsewhere")] {
            fs::remove_file(&link).unwrap();
            std::os::unix::fs::symlink(other, &link).unwrap();
            assert!(
                remove_pinned(&link, &expected, true).is_err(),
                "{}",
                other.display()
            );
            assert_eq!(fs::read_link(&link).unwrap(), other);
        }
        // Made again in place, as a network publication makes it: another
        // inode, the expected destination.
        fs::remove_file(&link).unwrap();
        std::os::unix::fs::symlink(&vault, &link).unwrap();
        remove_pinned(&link, &expected, true).unwrap();
        assert!(fs::symlink_metadata(&link).is_err());
        assert_eq!(
            fs::read_to_string(elsewhere.join("keep")).unwrap(),
            "foreign bytes"
        );
    }

    /// R3-4: the staging folder is replaced by a link to a folder outside
    /// the project after it was made and checked (here through the stage
    /// check the caller passes), before the staged file is created in it.
    /// The file is not created through the link: the preparation is refused
    /// and the folder outside stays empty.
    #[cfg(unix)]
    #[test]
    fn a_staged_file_is_not_created_through_a_link_put_in_place_of_its_folder() {
        let temp = Temp::new();
        let parent = temp.0.join("project/.claude/skills");
        fs::create_dir_all(&parent).unwrap();
        let outside = temp.0.join("outside");
        fs::create_dir(&outside).unwrap();
        let result = ActivationTransaction::prepare_guarded(
            vec![file(parent.join("item"), parent.clone(), "staged bytes")],
            vec![],
            vec![],
            &|_, stage| {
                let mut moved = stage.as_os_str().to_owned();
                moved.push(".moved");
                fs::rename(stage, &moved)?;
                std::os::unix::fs::symlink(&outside, stage)?;
                Ok(())
            },
        );
        let left = fs::read_dir(&outside)
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect::<Vec<_>>();
        assert!(left.is_empty(), "created outside the project: {left:?}");
        let error = result.err().expect("the redirected creation was refused");
        assert!(error.message.contains("symbolic link"), "{}", error.message);
    }

    /// 0.9 item 4: every node under `root` by its path, links not followed,
    /// with its kind and mode, a file's bytes and a link's destination.
    #[cfg(unix)]
    fn listing(root: &Path) -> Vec<(PathBuf, String)> {
        use std::os::unix::fs::PermissionsExt;
        fn visit(root: &Path, relative: &Path, out: &mut Vec<(PathBuf, String)>) {
            let Ok(children) = fs::read_dir(root.join(relative)) else {
                return;
            };
            for child in children {
                let relative = relative.join(child.unwrap().file_name());
                let path = root.join(&relative);
                let metadata = fs::symlink_metadata(&path).unwrap();
                let mode = metadata.permissions().mode() & 0o7777;
                let node = if metadata.file_type().is_symlink() {
                    format!("link to {}", fs::read_link(&path).unwrap().display())
                } else if metadata.is_dir() {
                    format!("folder {mode:o}")
                } else {
                    format!(
                        "file {mode:o} {:?}",
                        String::from_utf8_lossy(&fs::read(&path).unwrap())
                    )
                };
                out.push((relative.clone(), node));
                if metadata.is_dir() {
                    visit(root, &relative, out);
                }
            }
        }
        let mut out = Vec::new();
        visit(root, Path::new(""), &mut out);
        out.sort();
        out
    }

    /// A tree with a folder (mode 0750) holding a file.
    #[cfg(unix)]
    fn tree_with_folder(root: &Path) -> ActivationPayload {
        use std::os::unix::fs::PermissionsExt;
        let source = root.join("source");
        fs::create_dir_all(source.join("sub")).unwrap();
        fs::write(source.join("sub/asset"), "source bytes").unwrap();
        fs::set_permissions(source.join("sub"), fs::Permissions::from_mode(0o750)).unwrap();
        ActivationPayload {
            content_hash: hash::hash_directory(&source).unwrap(),
            entries: vec![
                crate::build::PayloadEntry {
                    relative: "sub".into(),
                    bytes: None,
                    permissions: fs::metadata(source.join("sub")).unwrap().permissions(),
                },
                crate::build::PayloadEntry {
                    relative: "sub/asset".into(),
                    bytes: Some(b"source bytes".to_vec()),
                    permissions: fs::metadata(source.join("sub/asset"))
                        .unwrap()
                        .permissions(),
                },
            ],
        }
    }

    /// The folder a test puts a link in place of.
    #[cfg(unix)]
    #[derive(Clone, Copy)]
    enum Swap {
        /// The project's `.claude`, just before `.claude/skills` is made in it.
        Claude,
        /// The folder holding the stage, just before the stage is made in it.
        StageParent,
        /// The stage.
        Stage,
    }

    /// Clears this thread's `BEFORE_STEP` when dropped.
    #[cfg(unix)]
    struct StepHookGuard;
    #[cfg(unix)]
    impl Drop for StepHookGuard {
        fn drop(&mut self) {
            BEFORE_STEP.with(|hook| *hook.borrow_mut() = None);
        }
    }

    /// 0.9 item 4: the activation of `data` (at `.claude/skills/item` of a
    /// project, or its lock when `lock`) where, at the step `at` (`check`:
    /// the caller's stage check; otherwise a `before_step` name), the folder
    /// `swap` is moved out of the project and a link put in its place to a
    /// folder outside it, holding the folders `outside_folders` with those
    /// modes. Nothing appears outside, at any step or after, no mode there
    /// changes, the activation is refused naming the link, and the project
    /// is as it was but for the folder the test moved away. Returns what did
    /// not hold, each named by the step.
    #[cfg(unix)]
    fn staging_through_a_link(
        data: impl Fn(&Path) -> Data,
        lock: bool,
        at: &'static str,
        swap: Swap,
        outside_folders: &[(&str, u32)],
    ) -> Vec<String> {
        use std::cell::{Cell, RefCell};
        use std::os::unix::fs::PermissionsExt;
        use std::rc::Rc;
        let scenario = format!("step {at}");
        let temp = Temp::new();
        let project = temp.0.join("project");
        let parent = project.join(".claude/skills");
        if matches!(swap, Swap::Claude) {
            fs::create_dir(&project).unwrap();
        } else {
            fs::create_dir_all(&parent).unwrap();
        }
        let outside = temp.0.join("outside");
        fs::create_dir(&outside).unwrap();
        fs::write(outside.join("keep"), "foreign bytes").unwrap();
        for (folder, mode) in outside_folders {
            fs::create_dir_all(outside.join(folder)).unwrap();
            fs::set_permissions(outside.join(folder), fs::Permissions::from_mode(*mode)).unwrap();
        }
        let moved = temp.0.join("moved");
        let project_before = listing(&project);
        let outside_before = listing(&outside);
        let plan = PlannedWrite {
            target: if lock {
                project.join(crate::lockfile::NAME)
            } else {
                parent.join("item")
            },
            stage_parent: parent,
            before: None,
            data: data(&temp.0),
        };
        let swapped: Rc<RefCell<Option<PathBuf>>> = Rc::default();
        let appeared = Rc::new(Cell::new(false));
        let race = {
            let (project, outside, moved) = (project.clone(), outside.clone(), moved.clone());
            let (swapped, appeared, outside_before) =
                (swapped.clone(), appeared.clone(), outside_before.clone());
            Rc::new(move |step: &str, path: &Path| {
                if listing(&outside) != outside_before {
                    appeared.set(true);
                }
                if step != at || swapped.borrow().is_some() {
                    return;
                }
                let folder = match swap {
                    Swap::Claude if path.ends_with(".claude/skills") => project.join(".claude"),
                    Swap::Claude => return,
                    Swap::StageParent => path.parent().unwrap().to_path_buf(),
                    Swap::Stage => path
                        .ancestors()
                        .find(|folder| {
                            folder.file_name().is_some_and(|name| {
                                name.to_string_lossy().starts_with(".skillsbox-activation-")
                            })
                        })
                        .unwrap()
                        .to_path_buf(),
                };
                fs::rename(&folder, &moved).unwrap();
                std::os::unix::fs::symlink(&outside, &folder).unwrap();
                *swapped.borrow_mut() = Some(folder);
            })
        };
        let guard = StepHookGuard;
        BEFORE_STEP.with(|hook| {
            let race = race.clone();
            *hook.borrow_mut() = Some(Box::new(move |step, path| race(step, path)));
        });
        let result =
            ActivationTransaction::prepare_guarded(vec![plan], vec![], vec![], &|_, stage| {
                race("check", stage);
                Ok(())
            });
        drop(guard);
        let mut failures = Vec::new();
        let Some(folder) = swapped.borrow().clone() else {
            return vec![format!("{scenario}: the folder was not swapped")];
        };
        if appeared.get() {
            failures.push(format!(
                "{scenario}: something appeared outside the project during staging"
            ));
        }
        let outside_after = listing(&outside);
        if outside_after != outside_before {
            failures.push(format!(
                "{scenario}: outside the project {outside_before:?} became {outside_after:?}"
            ));
        }
        match result {
            Ok(_) => failures.push(format!(
                "{scenario}: staging through a link was not refused"
            )),
            Err(error) if !error.message.contains("symbolic link") => {
                failures.push(format!("{scenario}: unclear refusal: {}", error.message));
            }
            Err(_) => {}
        }
        // The test's own link goes; what it moved away stays away.
        fs::remove_file(&folder).unwrap();
        let swapped = folder.strip_prefix(&project).unwrap();
        let (inside, kept): (Vec<_>, Vec<_>) = project_before
            .into_iter()
            .partition(|(path, _)| path.starts_with(swapped) && path != swapped);
        let kept = kept
            .into_iter()
            .filter(|(path, _)| path != swapped)
            .collect::<Vec<_>>();
        let project_after = listing(&project);
        if project_after != kept {
            failures.push(format!(
                "{scenario}: the project {kept:?} became {project_after:?}"
            ));
        }
        if !matches!(swap, Swap::Stage) {
            // A project folder moved away holds what it held, nothing more.
            let inside = inside
                .into_iter()
                .map(|(path, node)| (path.strip_prefix(swapped).unwrap().to_path_buf(), node))
                .collect::<Vec<_>>();
            let moved_after = listing(&moved);
            if moved_after != inside {
                failures.push(format!(
                    "{scenario}: the moved folder {inside:?} became {moved_after:?}"
                ));
            }
        }
        failures
    }

    /// 0.9 item 4: the steps every payload takes: a missing folder above
    /// the stage, and the stage itself.
    #[cfg(unix)]
    const FOLDER_STEPS: [(&str, Swap); 2] =
        [("parent", Swap::Claude), ("stage", Swap::StageParent)];

    /// 0.9 item 4, `Data::Tree`: the folders above the stage, the stage,
    /// `new`, a folder of the tree, and its mode.
    #[cfg(unix)]
    #[test]
    fn a_tree_is_not_staged_through_a_link_put_in_place_of_a_folder() {
        let data = |root: &Path| Data::Tree(tree_with_folder(root));
        let mut failures = Vec::new();
        for (at, swap) in FOLDER_STEPS {
            failures.extend(staging_through_a_link(data, false, at, swap, &[]));
        }
        failures.extend(staging_through_a_link(
            data,
            false,
            "check",
            Swap::Stage,
            &[],
        ));
        failures.extend(staging_through_a_link(
            data,
            false,
            "folder",
            Swap::Stage,
            &[("new", 0o755)],
        ));
        failures.extend(staging_through_a_link(
            data,
            false,
            "mode",
            Swap::Stage,
            &[("new/sub", 0o755)],
        ));
        assert!(failures.is_empty(), "{failures:#?}");
    }

    /// 0.9 item 4, `Data::TreeWithMode`: as a tree, and the root's mode.
    #[cfg(unix)]
    #[test]
    fn a_tree_with_a_mode_is_not_staged_through_a_link_put_in_place_of_a_folder() {
        let data = |root: &Path| Data::TreeWithMode(tree_with_folder(root), 0o750);
        let mut failures = Vec::new();
        for (at, swap) in FOLDER_STEPS {
            failures.extend(staging_through_a_link(data, false, at, swap, &[]));
        }
        failures.extend(staging_through_a_link(
            data,
            false,
            "check",
            Swap::Stage,
            &[],
        ));
        failures.extend(staging_through_a_link(
            data,
            false,
            "folder",
            Swap::Stage,
            &[("new", 0o755)],
        ));
        failures.extend(staging_through_a_link(
            data,
            false,
            "mode",
            Swap::Stage,
            &[("new/sub", 0o755)],
        ));
        failures.extend(staging_through_a_link(
            data,
            false,
            "root mode",
            Swap::Stage,
            &[("new", 0o755)],
        ));
        assert!(failures.is_empty(), "{failures:#?}");
    }

    /// 0.9 item 4, `Data::Link`: the folders above the stage, the stage,
    /// and the link.
    #[cfg(unix)]
    #[test]
    fn a_link_is_not_staged_through_a_link_put_in_place_of_a_folder() {
        let data = |root: &Path| Data::Link(root.join("vault/generated/item"));
        let mut failures = Vec::new();
        for (at, swap) in FOLDER_STEPS {
            failures.extend(staging_through_a_link(data, false, at, swap, &[]));
        }
        failures.extend(staging_through_a_link(
            data,
            false,
            "check",
            Swap::Stage,
            &[],
        ));
        assert!(failures.is_empty(), "{failures:#?}");
    }

    /// 0.9 item 4, `Data::File`: the folders above the stage, the stage,
    /// and the file (`write_tracked`, R3-4).
    #[cfg(unix)]
    #[test]
    fn a_file_is_not_staged_through_a_link_put_in_place_of_a_folder() {
        let data = |_: &Path| Data::File(b"staged bytes".to_vec());
        let mut failures = Vec::new();
        for (at, swap) in FOLDER_STEPS {
            failures.extend(staging_through_a_link(data, false, at, swap, &[]));
        }
        failures.extend(staging_through_a_link(
            data,
            false,
            "check",
            Swap::Stage,
            &[],
        ));
        assert!(failures.is_empty(), "{failures:#?}");
    }

    /// 0.9 item 4, `Data::FileWithMode`: as a file, its mode set through
    /// the file opened (R3-4).
    #[cfg(unix)]
    #[test]
    fn a_file_with_a_mode_is_not_staged_through_a_link_put_in_place_of_a_folder() {
        let data = |_: &Path| Data::FileWithMode(b"staged bytes".to_vec(), 0o640);
        let mut failures = Vec::new();
        for (at, swap) in FOLDER_STEPS {
            failures.extend(staging_through_a_link(data, false, at, swap, &[]));
        }
        failures.extend(staging_through_a_link(
            data,
            false,
            "check",
            Swap::Stage,
            &[],
        ));
        assert!(failures.is_empty(), "{failures:#?}");
    }

    /// 0.9 item 4, `Data::ProjectLock`: rendered as a file, so as a file.
    #[cfg(unix)]
    #[test]
    fn a_project_lock_is_not_staged_through_a_link_put_in_place_of_a_folder() {
        let data = |root: &Path| {
            Data::ProjectLock(crate::ProjectLock {
                vault: root.join("vault"),
                vault_volume_uuid: None,
                restoration: None,
                bundle: None,
                active: Vec::new(),
            })
        };
        let mut failures = Vec::new();
        for (at, swap) in FOLDER_STEPS {
            failures.extend(staging_through_a_link(data, true, at, swap, &[]));
        }
        failures.extend(staging_through_a_link(
            data,
            true,
            "check",
            Swap::Stage,
            &[],
        ));
        assert!(failures.is_empty(), "{failures:#?}");
    }

    /// 0.9 item 4: a preparation that failed makes the folders it made
    /// writable before removing them. `new` is replaced by a link to a
    /// folder outside after the folder in it was found to be the one made:
    /// no mode outside changes, and the staging is reported as preserved.
    #[cfg(unix)]
    #[test]
    fn cleanup_does_not_change_a_mode_through_a_link_put_in_place_of_a_folder() {
        use std::os::unix::fs::PermissionsExt;
        let temp = Temp::new();
        let mut payload = tree_with_folder(&temp.0);
        let mut invalid = payload.entries[1].clone();
        invalid.relative = "missing/asset".into();
        payload.entries.push(invalid);
        let parent = temp.0.join("project/.claude/skills");
        fs::create_dir_all(&parent).unwrap();
        let outside = temp.0.join("outside");
        fs::create_dir_all(outside.join("sub")).unwrap();
        fs::write(outside.join("sub/keep"), "foreign bytes").unwrap();
        fs::set_permissions(outside.join("sub"), fs::Permissions::from_mode(0o755)).unwrap();
        let outside_before = listing(&outside);
        let moved = temp.0.join("moved");
        let guard = StepHookGuard;
        BEFORE_STEP.with(|hook| {
            let (outside, moved) = (outside.clone(), moved.clone());
            *hook.borrow_mut() = Some(Box::new(move |step, path| {
                if step == "cleanup mode" && path.ends_with("new/sub") {
                    let new = path.parent().unwrap();
                    fs::rename(new, &moved).unwrap();
                    std::os::unix::fs::symlink(&outside, new).unwrap();
                }
            }));
        });
        let result = ActivationTransaction::prepare(
            vec![PlannedWrite {
                target: parent.join("item"),
                stage_parent: parent,
                before: None,
                data: Data::Tree(payload),
            }],
            vec![],
            vec![],
        );
        drop(guard);
        assert!(moved.is_dir(), "the folder was not swapped");
        assert_eq!(listing(&outside), outside_before, "outside");
        let error = result.err().expect("the invalid payload was refused");
        assert!(error.message.contains("preserved"), "{}", error.message);
    }

    /// 0.10 item 8: runs `act` with `BEFORE_STEP` set so that, the first
    /// time `step` comes for a path `pick` accepts, the folder `pick`
    /// returns is moved to `moved` and a link to `outside` put in its place
    /// (after `prepare` makes `name` in `outside`, when given). Returns
    /// whether the swap happened.
    #[cfg(unix)]
    fn swapped_at(
        step: &'static str,
        pick: impl Fn(&Path) -> Option<PathBuf> + 'static,
        outside: &Path,
        moved: &Path,
        prepare: impl Fn(&Path, &Path) + 'static,
        act: impl FnOnce(),
    ) -> bool {
        use std::cell::Cell;
        use std::rc::Rc;
        let done = Rc::new(Cell::new(false));
        let guard = StepHookGuard;
        BEFORE_STEP.with(|hook| {
            let (outside, moved, done) = (outside.to_path_buf(), moved.to_path_buf(), done.clone());
            *hook.borrow_mut() = Some(Box::new(move |at, path| {
                if at != step || done.get() {
                    return;
                }
                let Some(folder) = pick(path) else {
                    return;
                };
                prepare(&outside, path);
                fs::rename(&folder, &moved).unwrap();
                std::os::unix::fs::symlink(&outside, &folder).unwrap();
                done.set(true);
            }));
        });
        act();
        drop(guard);
        done.get()
    }

    /// 0.10 item 8 (owner, 2026-12-08; docs/0.10-plan.md item 2): an empty
    /// folder is removed relative to the folder holding it, opened without
    /// following a link (`unlinkat` with `AT_REMOVEDIR`). At each removal
    /// (cleanup of a partial folder, of the stage and of a folder made above
    /// it, and `finish_removal`), the folder holding it is replaced by a link
    /// to a folder outside the project that holds an empty folder of the
    /// same name, after the checks and before the removal: the folder
    /// outside stays.
    #[cfg(unix)]
    #[test]
    fn an_empty_folder_is_not_removed_through_a_link_put_in_place_of_its_parent() {
        let mut failures = Vec::new();
        let check =
            |scenario: &str, swapped: bool, outside: &Path, before: &[(PathBuf, String)]| {
                let mut failures = Vec::new();
                if !swapped {
                    failures.push(format!("{scenario}: the folder was not swapped"));
                }
                let after = listing(outside);
                if after != before {
                    failures.push(format!("{scenario}: outside {before:?} became {after:?}"));
                }
                failures
            };
        let empty_named = |outside: &Path, path: &Path| {
            let _ = fs::create_dir(outside.join(path.file_name().unwrap()));
        };

        // A partial folder of a tree whose preparation failed (cleanup).
        let temp = Temp::new();
        let mut payload = tree_with_folder(&temp.0);
        let mut invalid = payload.entries[1].clone();
        invalid.relative = "missing/asset".into();
        payload.entries.push(invalid);
        let parent = temp.0.join("project/.claude/skills");
        fs::create_dir_all(&parent).unwrap();
        let (outside, moved) = (temp.0.join("outside"), temp.0.join("moved"));
        fs::create_dir_all(outside.join("sub")).unwrap();
        let before = listing(&outside);
        let swapped = swapped_at(
            "remove dir",
            |path| {
                path.ends_with("new/sub")
                    .then(|| path.parent().unwrap().to_path_buf())
            },
            &outside,
            &moved,
            |_, _| {},
            || {
                let result = ActivationTransaction::prepare(
                    vec![PlannedWrite {
                        target: parent.join("item"),
                        stage_parent: parent.clone(),
                        before: None,
                        data: Data::Tree(payload),
                    }],
                    vec![],
                    vec![],
                );
                assert!(result.is_err());
            },
        );
        failures.extend(check("partial folder", swapped, &outside, &before));

        // The stage, after a publication (finish).
        let temp = Temp::new();
        let parent = temp.0.join("project/.claude/skills");
        fs::create_dir_all(&parent).unwrap();
        let (outside, moved) = (temp.0.join("outside"), temp.0.join("moved"));
        fs::create_dir(&outside).unwrap();
        let target = parent.join("item");
        let swapped = swapped_at(
            "remove dir",
            |path| {
                path.file_name()
                    .is_some_and(|name| {
                        name.to_string_lossy().starts_with(".skillsbox-activation-")
                    })
                    .then(|| path.parent().unwrap().to_path_buf())
            },
            &outside,
            &moved,
            empty_named,
            || {
                let mut transaction = ActivationTransaction::prepare(
                    vec![file(target.clone(), parent.clone(), "new")],
                    vec![],
                    vec![],
                )
                .unwrap();
                transaction.apply().unwrap();
                transaction.finish();
            },
        );
        // The test made an empty folder of the stage's name outside; it
        // must still be there, alone.
        let after = listing(&outside);
        if !swapped {
            failures.push("stage: the folder was not swapped".into());
        }
        if after.len() != 1
            || !after[0]
                .0
                .to_string_lossy()
                .starts_with(".skillsbox-activation-")
        {
            failures.push(format!("stage: outside became {after:?}"));
        }

        // A folder made above the stage, after a failed preparation.
        let temp = Temp::new();
        let mut payload = tree_with_folder(&temp.0);
        let mut invalid = payload.entries[1].clone();
        invalid.relative = "missing/asset".into();
        payload.entries.push(invalid);
        let project = temp.0.join("project");
        fs::create_dir(&project).unwrap();
        let parent = project.join(".claude/skills");
        let (outside, moved) = (temp.0.join("outside"), temp.0.join("moved"));
        fs::create_dir_all(outside.join("skills")).unwrap();
        let before = listing(&outside);
        let swapped = swapped_at(
            "remove dir",
            |path| {
                path.ends_with(".claude/skills")
                    .then(|| path.parent().unwrap().to_path_buf())
            },
            &outside,
            &moved,
            |_, _| {},
            || {
                let result = ActivationTransaction::prepare(
                    vec![PlannedWrite {
                        target: parent.join("item"),
                        stage_parent: parent.clone(),
                        before: None,
                        data: Data::Tree(payload),
                    }],
                    vec![],
                    vec![],
                );
                assert!(result.is_err());
            },
        );
        failures.extend(check("created folder", swapped, &outside, &before));

        // A folder `finish_removal` is given.
        let temp = Temp::new();
        let parent = temp.0.join("project/.claude/skills");
        let owned = parent.join("owned");
        fs::create_dir_all(&owned).unwrap();
        let identity = directory_identity(&owned).unwrap().unwrap();
        let (outside, moved) = (temp.0.join("outside"), temp.0.join("moved"));
        fs::create_dir_all(outside.join("owned")).unwrap();
        let before = listing(&outside);
        let mut warnings = Vec::new();
        let swapped = swapped_at(
            "remove dir",
            |path| {
                path.ends_with("skills/owned")
                    .then(|| path.parent().unwrap().to_path_buf())
            },
            &outside,
            &moved,
            |_, _| {},
            || {
                let transaction = ActivationTransaction::prepare(vec![], vec![], vec![]).unwrap();
                warnings = transaction.finish_removal(vec![(owned.clone(), identity)]);
            },
        );
        if !warnings.iter().any(|w| w.contains("preserved")) {
            failures.push(format!(
                "finish_removal: the refusal was not reported: {warnings:?}"
            ));
        }
        failures.extend(check("finish_removal", swapped, &outside, &before));
        assert!(failures.is_empty(), "{failures:#?}");
    }

    /// 0.10 item 8 (owner, 2026-12-08; docs/0.10-plan.md item 2): the
    /// exclusive rename is made relative to both folders, opened without
    /// following a link (`renameatx_np` with `RENAME_EXCL`). At each rename
    /// (the backup of the target into the stage, the publication, and the
    /// restore in a rollback), a folder on the way is replaced by a link to
    /// a folder outside the project after the checks and before the rename:
    /// nothing appears outside, and the step is refused naming the link.
    #[cfg(unix)]
    #[test]
    fn an_exclusive_rename_is_not_made_through_a_link_put_in_place_of_a_folder() {
        let mut failures = Vec::new();
        // The backup renames into the stage, so the stage is swapped; the
        // publication and the restore rename into `skills`, so it is.
        for step in ["backup", "publish", "restore"] {
            let temp = Temp::new();
            let claude = temp.0.join("project/.claude");
            let parent = claude.join("skills");
            fs::create_dir_all(&parent).unwrap();
            let target = parent.join("item");
            fs::write(&target, "old").unwrap();
            let (outside, moved) = (temp.0.join("outside"), temp.0.join("moved"));
            fs::create_dir(&outside).unwrap();
            let before = listing(&outside);
            let mut outcome = None;
            // The stage is made in `.claude`, beside `skills`, so a link put
            // in place of `skills` leaves the stage where it was.
            let swapped = swapped_at(
                step,
                |path| path.parent().map(Path::to_path_buf),
                &outside,
                &moved,
                |_, _| {},
                || {
                    let mut transaction = ActivationTransaction::prepare(
                        vec![file(target.clone(), claude.clone(), "new")],
                        vec![],
                        vec![],
                    )
                    .unwrap();
                    let result = if step == "restore" {
                        transaction
                            .apply_with(|_| Err(changed("simulated failure after publication")))
                    } else {
                        transaction.apply()
                    };
                    outcome = Some(match result {
                        Ok(()) => Ok(()),
                        Err(error) => Err(transaction.abort(error).message),
                    });
                },
            );
            if !swapped {
                failures.push(format!("{step}: the folder was not swapped"));
            }
            let after = listing(&outside);
            if after != before {
                failures.push(format!("{step}: outside {before:?} became {after:?}"));
            }
            // The restore is refused inside the rollback, which names the
            // target it could not restore.
            let expected = if step == "restore" {
                "Activation target was not restored"
            } else {
                "symbolic link"
            };
            match outcome {
                Some(Err(message)) if message.contains(expected) => {}
                other => failures.push(format!("{step}: not refused as expected: {other:?}")),
            }
        }
        assert!(failures.is_empty(), "{failures:#?}");
    }
}
