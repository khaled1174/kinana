//! One pass over every skill of a vault through open directories.
//!
//! The path checks walk from `/` again for each file, and leave a moment
//! between the look and the read. Here the vault, `skills` and `meta` are
//! opened once, one component at a time and never through a link
//! (`pinned`), and each skill is opened relative to them and judged by what
//! was opened. A link put anywhere on the way, at any moment, is not
//! followed.
//!
//! The pass only answers for a vault it read whole and clean. Whatever stops
//! it (a link, a missing file, a wrong type, a folder that may be entered but
//! not listed, text that does not parse) is `None`: the path checks then read
//! the vault themselves and decide, with their own codes and messages.
use super::{SkillMetadata, SkillRecord, Vault, frontmatter, index, parse_metadata, record};
use crate::pinned::{Dir, Kind, Opened};
use std::{ffi::OsStr, io::Read, path::Path};

pub(super) fn read_all(vault: &Vault) -> Option<Vec<(SkillRecord, SkillMetadata)>> {
    let root = index::validate_path(&vault.root).ok()?;
    let folders = Folders::open(&root)?;
    let mut ids = Vec::new();
    for (name, kind) in folders.skills.entries().ok()? {
        if name == ".DS_Store" {
            continue;
        }
        let id = name.into_string().ok()?;
        super::validate_id(&id).ok()?;
        if kind != Kind::Directory {
            return None;
        }
        ids.push(id);
    }
    ids.sort();
    let mut skills = Vec::with_capacity(ids.len());
    for id in &ids {
        #[cfg(test)]
        super::probe::skill(id);
        skills.push(folders.skill(id)?);
    }
    for (name, kind) in folders.meta.entries().ok()? {
        if name == ".DS_Store" {
            continue;
        }
        let name = name.into_string().ok()?;
        let id = name.strip_suffix(".toml")?;
        if kind != Kind::File
            || ids
                .binary_search_by(|known| known.as_str().cmp(id))
                .is_err()
        {
            return None;
        }
    }
    // The path checks would have met a folder replaced during the pass at the
    // next skill; here the folders read must still be the ones at the path.
    folders.same_as(&Folders::open(&root)?).then_some(skills)
}

struct Folders {
    root: Dir,
    skills: Dir,
    meta: Dir,
}

impl Folders {
    fn open(root: &Path) -> Option<Self> {
        let root = Dir::open(root).ok()??;
        Some(Self {
            skills: root.dir(OsStr::new("skills")).ok()??,
            meta: root.dir(OsStr::new("meta")).ok()??,
            root,
        })
    }

    fn skill(&self, id: &str) -> Option<(SkillRecord, SkillMetadata)> {
        let folder = self.skills.dir(OsStr::new(id)).ok()??;
        let metadata = parse_metadata(id, &text(&self.meta, &format!("{id}.toml"))?).ok()?;
        let manifest = frontmatter::parse_skill(&text(&folder, "SKILL.md")?).ok()?;
        Some((record(id, &metadata, manifest).ok()?, metadata))
    }

    fn same_as(&self, other: &Self) -> bool {
        [
            (&self.root, &other.root),
            (&self.skills, &other.skills),
            (&self.meta, &other.meta),
        ]
        .into_iter()
        .all(|(left, right)| left.same_as(right).unwrap_or(false))
    }
}

/// The text of the regular file `name` in `folder`.
fn text(folder: &Dir, name: &str) -> Option<String> {
    let name = OsStr::new(name);
    // Looked at first, as the path checks do, so that a pipe or a device is
    // not even opened; `file` judges again what it opened.
    if folder.kind_at(name).ok()? != Some(Kind::File) {
        return None;
    }
    let Opened::File(mut file, _) = folder.file(name).ok()? else {
        return None;
    };
    let mut text = String::new();
    file.read_to_string(&mut text).ok()?;
    Some(text)
}
