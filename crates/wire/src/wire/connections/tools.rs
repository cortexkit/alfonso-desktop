//! The tools a plugin's server lists through one of Service Connections'
//! connections, served by the Plexus module to the app:
//!
//! - `connections.tools {connection_id}`: every tool the server lists, in the
//!   service's order, each with its state (on, held for approval or off), its
//!   label (read, write, destructive or unclassified), where that label came
//!   from, and the `revision` that names the version of the tool listed.
//! - `connections.tools.approve {connection_id, tools: [{name, revision}]}`:
//!   approves held tools at the revisions the person saw, after this
//!   computer's own check. The list may be of any length, and it is approved
//!   whole or not at all: one tool that changed since refuses it, and the
//!   refusal's `detail.tool` names that tool.
//! - `connections.tools.set {connection_id, tool, off | label, revision?}`:
//!   switches a tool off or on, or changes its label. Switching it on and
//!   labelling it read name the revision the person saw and make Service
//!   Connections ask this computer's own check. Labelling write names no
//!   revision, and from the version after Service Connections' 0.1.0 on it
//!   asks for the check, too, when the tool counts as destructive now
//!   (`fixtures/connections-app-v1.26`). Switching off and
//!   labelling destructive need neither. The app changes one thing at a time,
//!   so a request holds `off` or `label`, never both, and never `null` for
//!   either.
//!
//! `fixtures/connections-app-v1.17` records the listing status. The v1.13
//! sample omits it, so an empty reply there cannot prove discovery finished.
//! A body is read wrapped in
//! `{"result": …}` or bare, and a refusal as an error frame or as
//! `{"error": …}` in the body, as for the overview.
//!
//! Nothing the server or Service Connections wrote goes to the log: no
//! tool's name, title or description, and no refusal's message or detail.
//! The log gets counts, and the refusal codes this app knows by name.

use std::collections::{HashMap, HashSet};

use serde_json::{Map, Value, json};
use subc_client_rs::CallError;

use super::{MODULE_ID, body_refusal};
use crate::wire::{Op, Request, maybe_sent, out_of_reach, request, result_or_bare};

/// The tools the server of the connection `connection_id` lists.
pub fn list(connection_id: &str) -> Request {
    request(
        Op::ConnectionsTools,
        &json!({ "connection_id": connection_id }),
    )
}

/// Approves the held tools `tools`, each the name and the revision of a row
/// the person reviewed, all in one request.
pub fn approve<'a>(
    connection_id: &str,
    tools: impl IntoIterator<Item = (&'a str, &'a str)>,
) -> Request {
    let tools: Vec<Value> = tools
        .into_iter()
        .map(|(name, revision)| json!({ "name": name, "revision": revision }))
        .collect();
    request(
        Op::ConnectionsToolsApprove,
        &json!({ "connection_id": connection_id, "tools": tools }),
    )
}

/// One change to one tool. Each names either the tool's state or its label,
/// never both, and carries a revision only where Service Connections needs
/// the version the person saw.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change<'a> {
    /// Switches the tool off.
    TurnOff,
    /// Switches the tool back on at the revision the person saw. A held tool
    /// comes back held: switching on never approves it.
    TurnOn { revision: &'a str },
    /// Labels the tool read only, at the revision the person saw.
    MarkRead { revision: &'a str },
    /// Labels the tool as one that changes data.
    MarkWrite,
    /// Labels the tool destructive.
    MarkDestructive,
}

/// Makes the change `change` to the tool `tool` of the connection
/// `connection_id`. Keys the change doesn't set are left out, not sent as
/// `null`.
pub fn set(connection_id: &str, tool: &str, change: Change<'_>) -> Request {
    let (key, value, revision) = match change {
        Change::TurnOff => ("off", json!(true), None),
        Change::TurnOn { revision } => ("off", json!(false), Some(revision)),
        Change::MarkRead { revision } => ("label", json!("read"), Some(revision)),
        Change::MarkWrite => ("label", json!("write"), None),
        Change::MarkDestructive => ("label", json!("destructive"), None),
    };
    let mut params = Map::new();
    params.insert("connection_id".into(), json!(connection_id));
    params.insert("tool".into(), json!(tool));
    params.insert(key.into(), value);
    if let Some(revision) = revision {
        params.insert("revision".into(), json!(revision));
    }
    request(Op::ConnectionsToolsSet, &Value::Object(params))
}

/// A tool's state on this computer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    /// Alfonsos may use it.
    Active,
    /// It waits for the person's approval; [`Tool::held_reason`] says why.
    Held,
    /// The person switched it off.
    Off,
    /// A state newer than this app, or none given. The word itself is not
    /// kept, so it can never be shown.
    Unknown,
}

impl Status {
    fn read(word: Option<&str>) -> Self {
        match word {
            Some("active") => Self::Active,
            Some("held") => Self::Held,
            Some("off") => Self::Off,
            _ => Self::Unknown,
        }
    }
}

/// What using a tool does, as its label says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Label {
    Read,
    Write,
    Destructive,
    /// No one has classified it yet.
    Unclassified,
    /// A label newer than this app, or none given. The word itself is not
    /// kept, so it can never be shown.
    Unknown,
}

impl Label {
    fn read(word: Option<&str>) -> Self {
        match word {
            Some("read") => Self::Read,
            Some("write") => Self::Write,
            Some("destructive") => Self::Destructive,
            Some("unclassified") => Self::Unclassified,
            _ => Self::Unknown,
        }
    }
}

/// Who gave a tool its label.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LabelSource {
    /// The server, in its own description of the tool.
    Server,
    /// A review of the tool.
    Reviewed,
    /// The person, on this computer.
    You,
    /// A source newer than this app, or none given. The word itself is not
    /// kept, so it can never be shown.
    Unknown,
}

impl LabelSource {
    fn read(word: Option<&str>) -> Self {
        match word {
            Some("server") => Self::Server,
            Some("reviewed") => Self::Reviewed,
            Some("you") => Self::You,
            _ => Self::Unknown,
        }
    }
}

/// A fact the server tells about a tool.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tag {
    /// Calling it twice does no more than calling it once.
    Repeatable,
    /// It reaches outside the server's own service.
    External,
    /// A tag newer than this app. The word itself is not kept, so it can
    /// never be shown.
    Unknown,
}

impl Tag {
    fn read(word: Option<&str>) -> Self {
        match word {
            Some("repeatable") => Self::Repeatable,
            Some("external") => Self::External,
            _ => Self::Unknown,
        }
    }
}

/// Why Service Connections holds a tool back.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HeldReason {
    /// The server listed a tool it hadn't listed before.
    NewTool,
    /// The tool changed since it was approved.
    Changed,
    /// The server's program changed, and its own list is being read: until then
    /// nobody knows what a tool of this name does there. The service gives
    /// [`Self::Changed`] for it, and the state of the list tells the two apart.
    ListUnread,
    /// As [`Self::ListUnread`], but reading the list failed. The service tries
    /// again by itself, and there is nothing to approve until it has the list.
    ListFailed,
    /// The tool can return credentials, so it can never be approved.
    ReturnsCredentials,
    /// A reason newer than this app. The word itself is not kept, so it can
    /// never be shown.
    Unknown,
}

impl HeldReason {
    fn read(reason: &Value) -> Option<Self> {
        match reason {
            Value::Null => None,
            Value::String(word) => Some(match word.as_str() {
                "new_tool_requires_approval" => Self::NewTool,
                "tool_changed_requires_approval" => Self::Changed,
                "credential_returning_tool" => Self::ReturnsCredentials,
                _ => Self::Unknown,
            }),
            _ => Some(Self::Unknown),
        }
    }
}

/// Why Service Connections offers a tool to no Fonso, whatever the person
/// chose for it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotOffered {
    /// Another tool goes by the same name.
    NameTaken,
    /// The name is too long, or has characters a Fonso can't call it by.
    InvalidName,
    /// Fonsos can't use the form in which it describes its arguments.
    InvalidSchema,
    /// All servers' tools together don't fit, and this one lists the most.
    TooLarge,
    /// A reason newer than this app. The word itself is not kept, so it can
    /// never be shown.
    Unknown,
}

impl NotOffered {
    fn read(reason: &Value) -> Option<Self> {
        if reason.is_null() {
            return None;
        }
        Some(match reason.as_str() {
            Some("name_taken") => Self::NameTaken,
            Some("invalid_name") => Self::InvalidName,
            Some("invalid_schema") => Self::InvalidSchema,
            Some("too_large") => Self::TooLarge,
            _ => Self::Unknown,
        })
    }
}

/// One tool the server lists, as Service Connections reports it. The
/// server's words are kept as written, to be shown literally.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tool {
    /// The server's name for the tool, which every change names it by.
    /// Never empty.
    pub name: String,
    /// What the tool is called, for the person. Never blank.
    pub title: String,
    /// What the tool does; `None` when the server gives no description.
    pub description: Option<String>,
    /// The version of the tool this row describes, as `sha256:` and 64
    /// lowercase hexadecimal digits. Approving, switching on and labelling
    /// read send it back.
    pub revision: String,
    pub status: Status,
    pub label: Label,
    pub label_source: LabelSource,
    /// The server's tags; a `tags` that isn't a list reads as one unknown
    /// tag, so the row says some details are unavailable.
    pub tags: Vec<Tag>,
    /// Why the tool is held back, if a reason is given.
    pub held_reason: Option<HeldReason>,
    /// Why no Fonso can use the tool, which its `status` doesn't tell. None
    /// as well from a service too old to say.
    pub not_offered: Option<NotOffered>,
    /// Whether nothing may be offered on this row, whatever its values: its
    /// `description` key is missing (or neither text nor `null`), which the
    /// server never promised, or another row in the same list shares its
    /// name, so a change couldn't say which one it means. Rows with unknown
    /// values offer nothing either; that follows from the values themselves.
    pub view_only: bool,
}

impl Tool {
    /// Whether any of the row's values is one this app doesn't know.
    fn holds_unknown(&self) -> bool {
        self.status == Status::Unknown
            || self.label == Label::Unknown
            || self.label_source == LabelSource::Unknown
            || self.tags.contains(&Tag::Unknown)
            || self.held_reason == Some(HeldReason::Unknown)
    }
}

/// An empty array on its own doesn't tell us whether the server has answered.
/// The service keeps the last completed listing through later sign-ins.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Listing {
    /// Older services send no discovery status.
    Unreported,
    /// The list isn't read yet. A local server whose changed program was just
    /// accepted still has the tools known from before.
    Pending,
    Listed,
    /// The last attempt failed, and the connection's overview row says why. A
    /// local server that had listed its tools before still has those.
    Failed,
}

/// A connection's tools, in the service's order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct List {
    pub listing: Listing,
    pub tools: Vec<Tool>,
    /// How many listed rows were left out because they can't be named or
    /// shown: no name, no title, or no well-formed revision. With no tools,
    /// a count above zero means some tools couldn't be shown, not that the
    /// server lists none.
    pub skipped: usize,
}

/// A server address in the overview is not proof that the server currently
/// lists tools. Only the tool service can distinguish that from a read failure.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ListError {
    Unread,
    NotFromServer,
}
use ListError::Unread;

fn list_refusal(code: &str) -> ListError {
    match refused(Op::ConnectionsTools, code) {
        Refusal::NotFromServer => ListError::NotFromServer,
        _ => Unread,
    }
}

/// Why a listed row was left out.
#[derive(Clone, Copy)]
enum LeftOut {
    Name,
    Title,
    Revision,
}

/// Whether `revision` has the form Service Connections writes revisions in.
fn well_formed(revision: &str) -> bool {
    revision.strip_prefix("sha256:").is_some_and(|hex| {
        hex.len() == 64
            && hex
                .bytes()
                .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
    })
}

/// One listed row, or why it was left out.
fn read_row(row: &Value) -> Result<Tool, LeftOut> {
    let text = |key| row.get(key).and_then(Value::as_str);
    let name = text("name")
        .filter(|name| !name.is_empty())
        .ok_or(LeftOut::Name)?;
    let title = text("title")
        .filter(|title| !title.trim().is_empty())
        .ok_or(LeftOut::Title)?;
    let revision = text("revision")
        .filter(|revision| well_formed(revision))
        .ok_or(LeftOut::Revision)?;
    let (description, view_only) = match row.get("description") {
        Some(Value::String(description)) => (Some(description.clone()), false),
        Some(Value::Null) => (None, false),
        _ => (None, true),
    };
    let tags = match row.get("tags") {
        Some(Value::Array(tags)) => tags.iter().map(|tag| Tag::read(tag.as_str())).collect(),
        _ => vec![Tag::Unknown],
    };
    Ok(Tool {
        name: name.to_owned(),
        title: title.to_owned(),
        description,
        revision: revision.to_owned(),
        status: Status::read(text("status")),
        label: Label::read(text("label")),
        label_source: LabelSource::read(text("label_source")),
        tags,
        held_reason: row.get("held_reason").and_then(HeldReason::read),
        not_offered: row.get("not_offered").and_then(NotOffered::read),
        view_only,
    })
}

/// The listed rows that can be named and shown. Names are counted over every
/// row first, the ones left out too, so a tool whose twin was left out still
/// offers nothing.
fn read_rows(rows: &[Value], listing: Listing) -> List {
    let mut names: HashMap<&str, usize> = HashMap::new();
    for row in rows {
        if let Some(name) = row
            .get("name")
            .and_then(Value::as_str)
            .filter(|name| !name.is_empty())
        {
            *names.entry(name).or_default() += 1;
        }
    }
    let mut left_out = [0_usize; 3];
    let mut tools = Vec::new();
    for row in rows {
        match read_row(row) {
            Ok(mut tool) => {
                if names[tool.name.as_str()] > 1 {
                    tool.view_only = true;
                }
                if tool.status == Status::Held && tool.held_reason == Some(HeldReason::Changed) {
                    tool.held_reason = Some(match listing {
                        Listing::Pending => HeldReason::ListUnread,
                        Listing::Failed => HeldReason::ListFailed,
                        Listing::Listed | Listing::Unreported => HeldReason::Changed,
                    });
                }
                tools.push(tool);
            }
            Err(why) => left_out[why as usize] += 1,
        }
    }
    let skipped: usize = left_out.iter().sum();
    let shared = tools
        .iter()
        .filter(|tool| names[tool.name.as_str()] > 1)
        .count();
    let view_only = tools.iter().filter(|tool| tool.view_only).count();
    let unknown = tools.iter().filter(|tool| tool.holds_unknown()).count();
    // One line for the whole list, however long, with counts alone.
    if skipped + view_only + unknown > 0 {
        let [name, title, revision] = left_out;
        crate::log_line!(
            "{}: {skipped} of {} rows left out (no name {name}, no title {title}, \
             no well-formed revision {revision}); {shared} rows share a name, \
             {view_only} offer nothing, {unknown} hold values this app doesn't know",
            Op::ConnectionsTools.name(),
            rows.len(),
        );
    }
    List {
        listing,
        tools,
        skipped,
    }
}

/// A tool list's body, or [`Unread`] with the reason in the log.
fn decode_list(body: &[u8]) -> Result<List, ListError> {
    let op = Op::ConnectionsTools;
    let Ok(value) = result_or_bare(body) else {
        crate::log_line!("{}: an answer this app cannot read", op.name());
        return Err(Unread);
    };
    if let Some((code, _, _)) = body_refusal(&value) {
        return Err(list_refusal(code));
    }
    // An answer without the list says nothing about the tools: it is not an
    // empty list.
    let Some(Value::Array(rows)) = value.get("tools") else {
        crate::log_line!("{}: the answer has no tool list", op.name());
        return Err(Unread);
    };
    let listing = match value.get("listing") {
        None => Listing::Unreported,
        Some(Value::String(status)) if status == "listed" => Listing::Listed,
        Some(Value::String(status)) if status == "pending" => Listing::Pending,
        Some(Value::String(status)) if status == "failed" => Listing::Failed,
        _ => return Err(Unread),
    };
    Ok(read_rows(rows, listing))
}

/// What a tool list's call came to.
pub fn list_reply(reply: Result<Vec<u8>, CallError>) -> Result<List, ListError> {
    match reply {
        Ok(body) => decode_list(&body),
        Err(CallError::Module(refusal)) => Err(list_refusal(&refusal.code)),
        Err(error) => {
            // The client's own wording of the failure goes to the log.
            let _ = out_of_reach(MODULE_ID, &error);
            Err(Unread)
        }
    }
}

/// Why a change to a tool wasn't made, or may not have been. A change is
/// made only when Service Connections answers that it made exactly that
/// change; every other answer is one of these.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// The person declined this computer's check (`outcome: declined`).
    Declined,
    /// This computer couldn't confirm the change
    /// (`operator_confirmation_unavailable`).
    ConfirmationUnavailable,
    /// The tool changed since the revision the request named
    /// (`tool_revision_changed`).
    RevisionChanged,
    /// The server no longer lists the tool (`unknown_tool`).
    UnknownTool,
    /// The tool is no longer held for approval (`tool_not_held`).
    NotHeld,
    /// The connection's tools don't come from a server (`tools_not_from_server`).
    NotFromServer,
    /// The tool can return credentials, so it can't be approved
    /// (`credential_returning_tool`).
    ReturnsCredentials,
    /// Service Connections didn't take the request (`invalid_request`).
    InvalidRequest,
    /// Another refusal.
    Other,
    /// No answer came, or one this app can't read, with an outcome it
    /// doesn't know, or naming another tool: the change may have been made
    /// or not.
    Unconfirmed,
}

/// The refusal Service Connections' `code` means, written to the log. Only
/// a code this app knows is named there: another may hold anything.
fn refused(op: Op, code: &str) -> Refusal {
    let (refusal, named) = match code {
        "operator_confirmation_unavailable" => (
            Refusal::ConfirmationUnavailable,
            "operator_confirmation_unavailable",
        ),
        "tool_revision_changed" => (Refusal::RevisionChanged, "tool_revision_changed"),
        "unknown_tool" => (Refusal::UnknownTool, "unknown_tool"),
        "tool_not_held" => (Refusal::NotHeld, "tool_not_held"),
        "tools_not_from_server" => (Refusal::NotFromServer, "tools_not_from_server"),
        "credential_returning_tool" => (Refusal::ReturnsCredentials, "credential_returning_tool"),
        "invalid_request" => (Refusal::InvalidRequest, "invalid_request"),
        _ => (Refusal::Other, "a code this app doesn’t know"),
    };
    crate::log_line!("{}: refused ({named})", op.name());
    refusal
}

/// [`Refusal::Unconfirmed`], with `why` in the log.
fn unconfirmed(op: Op, why: &str) -> Refusal {
    crate::log_line!("{}: not confirmed: {why}", op.name());
    Refusal::Unconfirmed
}

/// Why an approval of several tools wasn't made, or may not have been, and
/// the one tool Service Connections says is the reason.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Refused {
    pub refusal: Refusal,
    /// The tool the refusal's `detail.tool` names, when it is one the
    /// request named. Only for finding that tool's row: never shown, and
    /// never logged.
    pub tool: Option<String>,
}

impl From<Refusal> for Refused {
    fn from(refusal: Refusal) -> Self {
        Self {
            refusal,
            tool: None,
        }
    }
}

impl Refused {
    /// The refusal `code`, with the tool its `detail` names.
    fn by(op: Op, code: &str, detail: Option<&Value>) -> Self {
        Self {
            refusal: refused(op, code),
            tool: detail
                .and_then(|detail| detail.get("tool"))
                .and_then(Value::as_str)
                .map(str::to_owned),
        }
    }
}

/// What a change's answer body came to: made when its outcome is `made` and
/// `names_tool` finds exactly the tool the request named in it.
fn answered(
    op: Op,
    body: &[u8],
    made: &str,
    names_tool: impl FnOnce(&Value) -> bool,
) -> Result<(), Refused> {
    let Ok(value) = result_or_bare(body) else {
        return Err(unconfirmed(op, "an answer this app cannot read").into());
    };
    if let Some((code, _, detail)) = body_refusal(&value) {
        return Err(Refused::by(op, code, detail));
    }
    match value.get("outcome").and_then(Value::as_str) {
        Some(outcome) if outcome == made => {
            if names_tool(&value) {
                Ok(())
            } else {
                Err(unconfirmed(op, "the answer names another tool").into())
            }
        }
        Some("declined") => {
            crate::log_line!("{}: declined", op.name());
            Err(Refusal::Declined.into())
        }
        _ => Err(unconfirmed(op, "an outcome this app doesn’t know").into()),
    }
}

/// What a change's call (`op`) came to, as `answered` reads its body.
fn change_reply(
    op: Op,
    reply: Result<Vec<u8>, CallError>,
    answered: impl FnOnce(&[u8]) -> Result<(), Refused>,
) -> Result<(), Refused> {
    match reply {
        Ok(body) => answered(&body),
        Err(CallError::Module(refusal)) => {
            Err(Refused::by(op, &refusal.code, refusal.detail.as_ref()))
        }
        Err(error) => {
            // The client's own wording of the failure goes to the log, with
            // whether the change may have gone.
            let _ = out_of_reach(MODULE_ID, &error);
            Err(unconfirmed(
                op,
                if maybe_sent(&error) {
                    "no answer, and it may have been sent"
                } else {
                    "it was never sent"
                },
            )
            .into())
        }
    }
}

/// What approving the tools `names`, each named once, came to: approved only
/// when the answer is `approved` naming exactly those tools, in any order.
pub fn approve_reply<'a>(
    names: impl IntoIterator<Item = &'a str>,
    reply: Result<Vec<u8>, CallError>,
) -> Result<(), Refused> {
    let op = Op::ConnectionsToolsApprove;
    let names: HashSet<&str> = names.into_iter().collect();
    change_reply(op, reply, |body| {
        answered(op, body, "approved", |value| {
            value
                .get("tools")
                .and_then(Value::as_array)
                .is_some_and(|tools| {
                    let approved: HashSet<&str> = tools.iter().filter_map(Value::as_str).collect();
                    tools.len() == names.len() && approved == names
                })
        })
    })
    .map_err(|refused| Refused {
        tool: refused.tool.filter(|tool| names.contains(tool.as_str())),
        ..refused
    })
}

/// What a change to the tool `tool` came to: made only when the answer is
/// `updated` naming that tool.
pub fn set_reply(tool: &str, reply: Result<Vec<u8>, CallError>) -> Result<(), Refusal> {
    let op = Op::ConnectionsToolsSet;
    change_reply(op, reply, |body| {
        answered(op, body, "updated", |value| {
            value.get("tool").and_then(Value::as_str) == Some(tool)
        })
    })
    .map_err(|refused| refused.refusal)
}

#[cfg(test)]
mod tests;
