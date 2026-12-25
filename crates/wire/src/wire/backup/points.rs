//! Restore points (`backup.list`) and what one holds (`backup.browse`), and
//! the restore a part of one starts.

use serde::Deserialize;
use serde_json::{Value, json};

use super::{Request, paged};
use crate::{gate::Operation, wire::Op};

/// One restore point of a computer of the account.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RestorePoint {
    pub computer: String,
    pub this_computer: bool,
    /// The point's number, counted up per computer.
    pub generation: u64,
    pub captured_at: i64,
    pub state: PointState,
    /// Until when a point past its kept days can still be restored.
    pub restorable_until: Option<i64>,
    /// How many stored pieces it has, when known.
    pub objects: Option<u64>,
    /// How much was new in it, when known.
    pub new_bytes: Option<u64>,
    /// How many parts (module data, folders, repositories) it holds. Only
    /// this computer's newer points carry it.
    pub entries: Option<u64>,
    pub kind: Option<PointKind>,
    /// Whether engram would delete it now. A version of engram from before
    /// restore points could be deleted leaves it out, and the place then
    /// offers no deletion.
    pub deletable: Option<bool>,
    /// Why it can't be deleted now: `newest`, `in_use`, `holds_last_copy`,
    /// `removing`, or `not_available` when engram couldn't tell. A point
    /// that can go has `null` here, which reads as none.
    pub deletable_reason: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PointState {
    Kept,
    /// Past its kept days, still restorable until `restorable_until`.
    RestorableUntil,
    /// Being removed, no longer restorable.
    Removing,
    #[serde(other)]
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PointKind {
    Scheduled,
    Manual,
    #[serde(other)]
    Unknown,
}

/// A page of restore points of every computer of the account.
pub fn list(cursor: Option<&str>) -> Request {
    (Op::BackupList, paged(json!({}), cursor))
}

/// One part a restore point holds: a module's data, a folder, a repository
/// or settings.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    /// engram's name for the part: a path for a folder or a repository, an
    /// id for a module's data.
    pub entry: String,
    pub kind: EntryKind,
    pub size: Option<u64>,
    /// How many items it holds.
    pub items: Option<u64>,
    // engram offers restore recipes only on whole parts, and a part with
    // none offered can only be looked at: absent reads as no recipe.
    #[serde(default)]
    pub restore_options: Vec<RestoreOption>,
}

impl Entry {
    /// The recipe that restores the whole part into a folder the person
    /// chooses, when engram offers one.
    pub fn to_folder(&self) -> Option<&RestoreOption> {
        self.restore_options
            .iter()
            .find(|option| option.kind == "to_folder")
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EntryKind {
    ModuleDatabase,
    Folder,
    Repo,
    Settings,
    #[serde(other)]
    Unknown,
}

/// One way engram offers to restore a part, or a file or folder in one.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct RestoreOption {
    /// `to_folder`, `to_original` or `into_module`.
    pub kind: String,
    pub params: Option<Value>,
}

impl RestoreOption {
    /// The one path the recipe restores, as engram names it for
    /// `restore.start`: a part's id, or for a file or folder inside a part
    /// the part's id and the path under it ("configs/tree/data.bin").
    pub fn path(&self) -> Option<&str> {
        match self.params.as_ref()?.get("paths")?.as_array()?.as_slice() {
            [path] => path.as_str(),
            _ => None,
        }
    }
}

/// One file or folder inside a part.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Child {
    pub name: String,
    pub kind: ChildKind,
    /// A file's size; a folder has none.
    pub size: Option<u64>,
    // An engram from before files and folders could be restored on their
    // own offers no recipe on them, and a link inside a restore point comes
    // back only with its folder, so engram sends none for it: absent reads
    // as nothing to restore here.
    #[serde(default)]
    pub restore_options: Vec<RestoreOption>,
}

impl Child {
    /// The recipe that restores just this file or folder into a folder the
    /// person chooses, with the one path it restores, when engram offers it.
    pub fn to_folder(&self) -> Option<&str> {
        self.restore_options
            .iter()
            .find(|option| option.kind == "to_folder")?
            .path()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChildKind {
    File,
    Folder,
    /// A link, which is restored with its folder and never on its own.
    Symlink,
    #[serde(other)]
    Unknown,
}

/// Which restore point, and where in it: none of `entry` lists the parts it
/// holds, and an `entry` with a `path` the files and folders at that path.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Place {
    pub computer: String,
    pub generation: u64,
    pub entry: Option<String>,
    /// Folder names from the part's root down, joined with `/` on the wire.
    pub path: Vec<String>,
}

impl Place {
    pub fn of(point: &RestorePoint) -> Self {
        Self {
            computer: point.computer.clone(),
            generation: point.generation,
            entry: None,
            path: Vec::new(),
        }
    }

    /// The place one level down: into a part, or into a folder of it.
    pub fn down(&self, name: &str) -> Self {
        let mut next = self.clone();
        match &next.entry {
            None => next.entry = Some(name.into()),
            Some(_) => next.path.push(name.into()),
        }
        next
    }

    /// The place one level up, none from a restore point's top.
    pub fn up(&self) -> Option<Self> {
        let mut next = self.clone();
        if next.path.pop().is_none() {
            next.entry.take()?;
        }
        Some(next)
    }
}

/// A page of what `place` holds.
pub fn browse(place: &Place, cursor: Option<&str>) -> Request {
    let mut params = json!({
        "computer": place.computer,
        "generation": place.generation,
    });
    if let Some(entry) = &place.entry {
        params["entry"] = json!(entry);
        if !place.path.is_empty() {
            params["path"] = json!(place.path.join("/"));
        }
    }
    (Op::BackupBrowse, paged(params, cursor))
}

/// What the person restores: a whole part of a restore point, or one file or
/// folder inside a part, into a folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Restore {
    pub computer: String,
    pub generation: u64,
    /// The one path restored, as engram's recipe names it: a part's id, or
    /// the part's id and the path of a file or folder under it.
    pub entry: String,
    /// The folder the files go into.
    pub target: String,
}

impl Restore {
    /// What a press on the dialog's Restore… authorises: this path of this
    /// restore point, into this folder.
    pub fn operation(&self) -> Operation {
        Operation {
            kind: Op::BackupRestoreStart.name(),
            target: format!("{}/{}/{}", self.computer, self.generation, self.entry),
            choice: self.target.clone(),
        }
    }

    /// `restore.start` with the `to_folder` recipe's parameters: the
    /// computer as `device`, the generation, the part or the file or folder
    /// as the one path, and the chosen folder as `targetRoot`, plus a fresh
    /// request key.
    pub fn start(&self, request_key: &str) -> Request {
        (
            Op::BackupRestoreStart,
            json!({
                "requestKey": request_key,
                "device": self.computer,
                "generation": self.generation,
                "paths": [self.entry],
                "targetRoot": self.target,
            }),
        )
    }
}
