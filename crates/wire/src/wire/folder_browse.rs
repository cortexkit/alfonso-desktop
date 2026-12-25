//! Agent Coordination's folders-only listing (`folder.browse`), which a
//! paired desktop reads to pick one of the holding computer's folders for a
//! project. A call with no path gives that computer's home folder and local
//! drives; a call with a path gives the folder as that computer resolved it
//! (its own name, canonical path and the folders above it, from the drive's
//! root down) and one page of its subfolders, with an opaque cursor for the
//! next page.
//!
//! Every path is the holding computer's own text. This computer never
//! splits, joins or normalizes one, whatever system either computer runs:
//! a path is only shown, compared byte for byte, and sent back as it came.
//! Folder names and paths can say private things, so nothing here logs or
//! keeps one.

use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Map, Value, json};
use subc_client_rs::CallError;

use super::conn::{DetailsUnavailable, ReadNotShared};
use super::{Op, out_of_reach, result_or_bare};

/// The refusal a paired computer gives an operation its catalog doesn't
/// share with this computer.
const NOT_EXPOSED: &str = "fed_not_exposed";

/// One read of the listing: the first page (no path), or a page of the
/// folder at `path`, continuing after `cursor` when one is given.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request {
    path: Option<String>,
    cursor: Option<String>,
}

impl Request {
    pub fn op(&self) -> Op {
        Op::CoreFolderBrowse
    }

    /// The folder this asks for; none for the first page.
    pub fn path(&self) -> Option<&str> {
        self.path.as_deref()
    }

    /// The cursor this continues after, when it continues a folder.
    pub fn cursor(&self) -> Option<&str> {
        self.cursor.as_deref()
    }

    /// The request's parameters. No page size is sent: the holding computer
    /// picks it, and a long folder is read on with its cursor.
    pub fn params(&self) -> Value {
        let mut params = Map::new();
        if let Some(path) = &self.path {
            params.insert("path".into(), json!(path));
        }
        if let Some(cursor) = &self.cursor {
            params.insert("cursor".into(), json!(cursor));
        }
        Value::Object(params)
    }

    pub fn body(&self) -> Vec<u8> {
        super::request(Op::CoreFolderBrowse, &self.params()).2
    }
}

/// The first page: the holding computer's home folder and local drives.
pub fn places() -> Request {
    Request {
        path: None,
        cursor: None,
    }
}

/// The first page of the folder at `path`, exactly as the holding computer
/// gave it.
pub fn folder(path: &str) -> Request {
    Request {
        path: Some(path.to_owned()),
        cursor: None,
    }
}

/// The page of the folder at `path` after `cursor`, which only that
/// folder's previous page on the same computer gave.
pub fn more(path: &str, cursor: &str) -> Request {
    Request {
        path: Some(path.to_owned()),
        cursor: Some(cursor.to_owned()),
    }
}

/// What a place on the first page is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlaceKind {
    Home,
    Drive,
    /// A kind this app doesn't know yet is still a place to open.
    #[serde(other)]
    Other,
}

/// A place on the first page, with the holding computer's own label.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Place {
    pub kind: PlaceKind,
    pub label: String,
    pub path: String,
}

/// A folder by the holding computer's name and canonical path.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Named {
    pub name: String,
    pub path: String,
}

/// A subfolder on a page. A link names where it leads.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Folder {
    pub name: String,
    pub path: String,
    /// Only a link has one: the destination's name and canonical path, as
    /// the holding computer resolved it.
    #[serde(default)]
    pub link_target: Option<Named>,
}

/// One page of a folder, as the holding computer resolved it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Page {
    pub name: String,
    /// The folder's canonical path: what the picker opens and adds.
    pub path: String,
    /// The folders above it, from the drive's root down.
    pub parents: Vec<Named>,
    pub folders: Vec<Folder>,
    /// More subfolders follow when this is given.
    pub next_cursor: Option<String>,
    /// How many subfolders the folder has, when the holding computer says.
    pub total: Option<u64>,
}

/// Why a read gave no page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
    /// The holding computer doesn't list this folder: it is hidden,
    /// protected, outside home and the local drives, or on a network drive.
    Denied,
    /// The cursor no longer continues the folder, which must be read again
    /// from its first page.
    CursorInvalid,
    /// The holding computer no longer shares the listing with this one.
    NotShared,
    /// Any other refusal, by its code.
    Refused(String),
    /// A reply that couldn't be read.
    Unreadable,
    /// No answer came. The words say why, when the link said.
    Unanswered(String),
}

impl Failure {
    /// Whether the holding computer's own words for the failure are known:
    /// a timeout or a link that couldn't be reached.
    pub fn words(&self) -> Option<&str> {
        match self {
            Self::Unanswered(words) => Some(words),
            _ => None,
        }
    }
}

/// The first page's places.
pub fn places_reply(result: Result<Vec<u8>, CallError>) -> Result<Vec<Place>, Failure> {
    let reply = reply(result)?;
    rows(reply.get("places"), "places").ok_or_else(unreadable)
}

/// One page of a folder.
pub fn page_reply(result: Result<Vec<u8>, CallError>) -> Result<Page, Failure> {
    let reply = reply(result)?;
    let text = |name: &str| {
        reply
            .get(name)
            .and_then(Value::as_str)
            .map(str::to_owned)
            .ok_or_else(unreadable)
    };
    let name = text("name")?;
    let path = text("path")?;
    if path.is_empty() {
        return Err(unreadable());
    }
    let parents: Vec<Named> = rows(reply.get("parents"), "folders above").ok_or_else(unreadable)?;
    let folders: Vec<Folder> = rows(reply.get("folders"), "folders").ok_or_else(unreadable)?;
    let next_cursor = match reply.get("next_cursor") {
        None | Some(Value::Null) => None,
        Some(Value::String(cursor)) if !cursor.is_empty() => Some(cursor.clone()),
        Some(_) => return Err(unreadable()),
    };
    let total = match reply.get("total") {
        None | Some(Value::Null) => None,
        Some(total) => Some(total.as_u64().ok_or_else(unreadable)?),
    };
    Ok(Page {
        name,
        path,
        parents,
        folders,
        next_cursor,
        total,
    })
}

/// The reply's body, bare or wrapped in `{"result": …}`, or why there is
/// none. A refusal's message can name a folder, so only its code is logged.
fn reply(result: Result<Vec<u8>, CallError>) -> Result<Value, Failure> {
    let bytes = result.map_err(failure)?;
    let reply = result_or_bare(&bytes).map_err(|error| {
        log_line!(
            "folder.browse: the reply couldn't be read ({:?} at line {}, column {})",
            error.classify(),
            error.line(),
            error.column()
        );
        Failure::Unreadable
    })?;
    if !reply.is_object() {
        return Err(unreadable());
    }
    Ok(reply)
}

fn failure(error: CallError) -> Failure {
    match &error {
        CallError::Module(body) => {
            log_line!("folder.browse refused: {:?}", body.code);
            match body.code.as_str() {
                "path_denied" => Failure::Denied,
                "cursor_invalid" => Failure::CursorInvalid,
                NOT_EXPOSED => Failure::NotShared,
                code => Failure::Refused(code.to_owned()),
            }
        }
        CallError::NotSent(source) if source.is::<DetailsUnavailable>() => Failure::NotShared,
        _ if ReadNotShared::from_call(&error).is_some() => Failure::NotShared,
        _ => Failure::Unanswered(out_of_reach("prefrontal", &error)),
    }
}

fn unreadable() -> Failure {
    log_line!("folder.browse: the reply leaves out a member it needs");
    Failure::Unreadable
}

/// The rows of a list, each read on its own: one that can't be read, or
/// that has no path to open, is left out and counted in the log, never
/// named there.
fn rows<T: DeserializeOwned + HasPath>(list: Option<&Value>, what: &str) -> Option<Vec<T>> {
    let list = list?.as_array()?;
    let rows: Vec<T> = list
        .iter()
        .filter_map(|row| T::deserialize(row).ok())
        .filter(|row| !row.path().is_empty())
        .collect();
    let skipped = list.len() - rows.len();
    if skipped > 0 {
        log_line!("folder.browse: {skipped} {what} couldn't be read");
    }
    Some(rows)
}

/// A row that names a path.
trait HasPath {
    fn path(&self) -> &str;
}

impl HasPath for Place {
    fn path(&self) -> &str {
        &self.path
    }
}

impl HasPath for Named {
    fn path(&self) -> &str {
        &self.path
    }
}

impl HasPath for Folder {
    fn path(&self) -> &str {
        &self.path
    }
}

#[cfg(test)]
mod tests;
