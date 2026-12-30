//! Restore points (`backup.list`) and what one holds (`backup.browse`), and
//! the restore a part of one starts.

use serde::Deserialize;
use serde_json::{Map, Value, json};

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
    /// Distinguishes two backups that were given the same number.
    pub manifest_id: Option<String>,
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
    // A part with no recipe can only be looked at.
    #[serde(default)]
    pub restore_options: Vec<RestoreOption>,
}

impl Entry {
    /// The recipe that restores the whole part into a folder the person
    /// chooses, when engram offers one.
    pub fn to_folder<'a>(&'a self, place: &'a Place) -> Option<RestoreRecipe<'a>> {
        self.checked_recipe(place).ok().flatten()
    }

    pub fn check_restore_option(&self, place: &Place) {
        log_invalid(self.checked_recipe(place));
    }

    fn checked_recipe<'a>(&'a self, place: &'a Place) -> CheckedRecipe<'a> {
        checked_recipe(&self.restore_options, place, &self.entry, &self.entry)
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
    /// person chooses, when engram offers it for the child's own path.
    pub fn to_folder<'a>(&'a self, place: &'a Place) -> Option<RestoreRecipe<'a>> {
        self.checked_recipe(place).ok().flatten()
    }

    pub fn check_restore_option(&self, place: &Place) {
        log_invalid(self.checked_recipe(place));
    }

    fn checked_recipe<'a>(&'a self, place: &'a Place) -> CheckedRecipe<'a> {
        let Some(part) = place.entry.as_deref() else {
            return Ok(None);
        };
        let path = std::iter::once(part)
            .chain(place.path.iter().map(String::as_str))
            .chain(std::iter::once(self.name.as_str()))
            .collect::<Vec<_>>()
            .join("/");
        checked_recipe(&self.restore_options, place, part, &path)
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
    /// Keeps the cached browse pages of different backups apart. Not sent
    /// with browse, which still takes the computer, generation and path.
    pub manifest_id: Option<String>,
    pub entry: Option<String>,
    /// Folder names from the part's root down, joined with `/` on the wire.
    pub path: Vec<String>,
}

impl Place {
    pub fn of(point: &RestorePoint) -> Self {
        Self {
            computer: point.computer.clone(),
            generation: point.generation,
            manifest_id: point.manifest_id.clone(),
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

/// A restore option checked against the row and its open restore point.
#[derive(Debug)]
pub struct RestoreRecipe<'a> {
    place: &'a Place,
    part: &'a str,
    params: &'a Map<String, Value>,
}

type CheckedRecipe<'a> = Result<Option<RestoreRecipe<'a>>, &'static str>;

fn log_invalid(result: CheckedRecipe<'_>) {
    if let Err(reason) = result {
        log_line!("backup: ignored restore option: {reason}");
    }
}

fn checked_recipe<'a>(
    options: &'a [RestoreOption],
    place: &'a Place,
    part: &'a str,
    path: &str,
) -> CheckedRecipe<'a> {
    let Some(option) = options.iter().find(|option| option.kind == "to_folder") else {
        return Ok(None);
    };
    let params = option
        .params
        .as_ref()
        .and_then(Value::as_object)
        .ok_or("params is not an object")?;
    let Some([offered]) = params
        .get("paths")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
    else {
        return Err("paths does not contain exactly one path");
    };
    if offered.as_str() != Some(path) {
        return Err("path does not match the row");
    }
    if params
        .get("device")
        .is_some_and(|id| id.as_str() != Some(place.computer.as_str()))
    {
        return Err("device does not match the restore point");
    }
    if params
        .get("generation")
        .is_some_and(|id| id.as_u64() != Some(place.generation))
    {
        return Err("generation does not match the restore point");
    }
    Ok(Some(RestoreRecipe {
        place,
        part,
        params,
    }))
}

impl RestoreRecipe<'_> {
    pub fn into_restore(self, target: String) -> Restore {
        // Keep the wire order older services saw, then carry any extra
        // recipe members in the order the service gave them.
        let mut params = Map::new();
        params.insert(
            "device".into(),
            self.params
                .get("device")
                .cloned()
                .unwrap_or_else(|| json!(self.place.computer)),
        );
        params.insert(
            "generation".into(),
            self.params
                .get("generation")
                .cloned()
                .unwrap_or_else(|| json!(self.place.generation)),
        );
        params.insert("paths".into(), self.params["paths"].clone());
        params.extend(
            self.params
                .iter()
                .filter(|(key, _)| {
                    !matches!(
                        key.as_str(),
                        "device" | "generation" | "paths" | "targetRoot" | "requestKey"
                    )
                })
                .map(|(key, value)| (key.clone(), value.clone())),
        );
        Restore {
            part: self.part.to_owned(),
            params,
            target,
            module_copy: false,
        }
    }
}

/// What the person restores: a whole part of a restore point, or one file or
/// folder inside a part, into a folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Restore {
    part: String,
    params: Map<String, Value>,
    /// The folder the files go into.
    pub target: String,
    module_copy: bool,
}

impl Restore {
    /// Copies all the listed entries of one module without constraining the
    /// job to a single entry. The manifest binds the paths to the open point.
    pub fn module_copy<'a>(
        place: &Place,
        module: &str,
        paths: impl IntoIterator<Item = &'a str>,
        target: String,
    ) -> Option<Self> {
        let manifest_id = place.manifest_id.as_ref()?;
        let paths: Vec<_> = paths.into_iter().collect();
        if place.entry.is_some() || !place.path.is_empty() || paths.is_empty() {
            return None;
        }
        let params = Map::from_iter([
            ("device".into(), json!(place.computer)),
            ("generation".into(), json!(place.generation)),
            ("paths".into(), json!(paths)),
            ("manifestId".into(), json!(manifest_id)),
        ]);
        Some(Self {
            part: module.to_owned(),
            params,
            target,
            module_copy: true,
        })
    }

    /// What a module copy takes from the backup, regardless of where it goes.
    pub fn copy_contents(&self) -> Option<String> {
        self.module_copy
            .then(|| json!([self.part, self.params]).to_string())
    }

    /// The part and the exact recipe, into the chosen folder. Two parts can
    /// contain the same path, and the same generation can be made anew.
    pub fn operation(&self) -> Operation {
        Operation {
            kind: Op::BackupRestoreStart.name(),
            target: json!([self.part, self.params]).to_string(),
            choice: self.target.clone(),
        }
    }

    /// A retry uses the same key only for the same recipe and folder.
    pub fn retry_identity(&self) -> String {
        json!([self.part, self.params, self.target]).to_string()
    }

    /// `restore.start` with the recipe's parameters, the chosen folder and
    /// the key for this attempt.
    pub fn start(&self, request_key: &str) -> Request {
        let mut params = Map::new();
        params.insert("requestKey".into(), json!(request_key));
        params.extend(self.params.clone());
        params.insert("targetRoot".into(), json!(self.target));
        (Op::BackupRestoreStart, Value::Object(params))
    }
}
