//! The local MCP servers of this computer, as the adapter that starts them
//! reports them (the module `mcp-stdio-adapter`):
//!
//! - `connectors.list`: one row for each server in the adapter's settings,
//!   with its state and the sandbox saved for it, and which sandboxes this
//!   computer can offer (`access_choices`). Only the state says whether the
//!   server can run in its sandbox here.
//! - `connectors.watch`: a stream of `{epoch, kind: "changed", seq,
//!   version}`, one at once and then one for each change. Each means the
//!   list must be read again.
//!
//! Pinned by `fixtures/connectors-local-mcp-v1`. What none of its files
//! shows, a server that failed to start for one, is written out in
//! `stand_ins` below, for tests alone, until a recording holds it.
//!
//! The vault answers operations of the same names with rows of its own
//! ([`super::connectors`]); only the names are shared.
//!
//! Every code the adapter sends is an open string: a state, a reason or a
//! sandbox this app doesn't know keeps its row readable, and the page says
//! the general sentence for it.
//!
//! The sandboxes on offer are read strictly, because the app must never
//! offer one the adapter didn't: all three must be there, each once, each
//! saying whether it is available. The adapter leaves the member out until it
//! has first checked the computer. Without a readable answer there are no
//! choices ([`List::choices`] is none), which never means that a program may
//! run without a sandbox.
//!
//! The log gets how a read failed and how many rows couldn't be read, never a
//! server's name, a folder or anything else the adapter wrote.

use serde_json::{Value, json};
use subc_client_rs::CallError;

use super::{Op, Request, not_offered, request, result_or_bare};

/// The state of a server the adapter won't start as its settings have it.
const REFUSED: &str = "refused";

/// The adapter's module id, which its settings are kept under too.
pub const MODULE_ID: &str = "mcp-stdio-adapter";

/// What a server's row id begins with, before the server's slug.
const ROW_PREFIX: &str = "mcp:";

/// The adapter's servers and the sandboxes this computer offers.
pub fn list() -> Request {
    request(Op::McpAdapterList, &json!({}))
}

/// The watch that says when to read [`list`] again.
pub fn watch() -> Request {
    request(Op::McpAdapterWatch, &json!({}))
}

/// The sandbox a program runs in, as its settings entry and the adapter's
/// rows and choices name it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Access {
    /// No sandbox: the program runs with the person's own permissions.
    Full,
    /// The program writes only to the selected folders and may use the
    /// internet.
    FoldersInternet,
    /// The program writes only to the selected folders and can't use the
    /// internet.
    FoldersOffline,
}

impl Access {
    /// Every sandbox, in the order the settings schema lists them.
    pub const ALL: [Self; 3] = [Self::Full, Self::FoldersInternet, Self::FoldersOffline];

    /// The word the settings and the adapter write.
    pub fn word(self) -> &'static str {
        match self {
            Self::Full => "full",
            Self::FoldersInternet => "folders_internet",
            Self::FoldersOffline => "folders_offline",
        }
    }

    /// The sandbox `word` names, or none for a word this app doesn't know.
    pub fn of(word: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|access| access.word() == word)
    }

    /// Whether the program can write only to the selected folders.
    pub fn limited(self) -> bool {
        self != Self::Full
    }
}

/// Whether this computer can offer one sandbox now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Choice {
    Available,
    /// Not available. The reason is the adapter's code, none when it gives
    /// none.
    Unavailable {
        reason: Option<String>,
    },
}

/// Which sandboxes this computer offers: always an answer for each of the
/// three.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Choices {
    full: Choice,
    folders_internet: Choice,
    folders_offline: Choice,
}

impl Choices {
    pub fn of(&self, access: Access) -> &Choice {
        match access {
            Access::Full => &self.full,
            Access::FoldersInternet => &self.folders_internet,
            Access::FoldersOffline => &self.folders_offline,
        }
    }

    /// Reads `access_choices`, or says for the log why it can't. A sandbox
    /// this app doesn't know is passed over: the person is only ever offered
    /// the three it knows.
    fn read(value: Option<&Value>) -> Result<Self, &'static str> {
        let rows = match value {
            None | Some(Value::Null) => return Err("missing"),
            Some(Value::Array(rows)) => rows,
            Some(_) => return Err("unreadable"),
        };
        let mut read: [Option<Choice>; 3] = [None, None, None];
        for row in rows {
            let (Some(word), Some(available), Some(reason)) = (
                text(row, "access"),
                row.get("available").and_then(Value::as_bool),
                optional_text(row, "reason"),
            ) else {
                return Err("unreadable");
            };
            let Some(at) = Access::ALL.iter().position(|access| access.word() == word) else {
                continue;
            };
            let choice = if available {
                Choice::Available
            } else {
                Choice::Unavailable { reason }
            };
            if read[at].replace(choice).is_some() {
                return Err("repeated");
            }
        }
        let [Some(full), Some(folders_internet), Some(folders_offline)] = read else {
            return Err("incomplete");
        };
        Ok(Self {
            full,
            folders_internet,
            folders_offline,
        })
    }
}

/// One server in the adapter's settings.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    /// `mcp:` and the server's slug.
    pub id: String,
    pub kind: Option<String>,
    pub transport: Option<String>,
    pub category: Option<String>,
    pub name: Option<String>,
    pub status: Status,
    /// Where the server's settings entry is.
    pub settings: Option<Place>,
    /// The code of the sandbox saved in the settings ([`Row::access`]).
    effective: String,
    /// The folders the settings let the server write to.
    pub folders: Vec<String>,
    pub working_folder: Option<String>,
    /// What the server's tools can do, when the adapter says.
    pub can: Option<Can>,
    /// The vault's ids of the keys the server is started with. Never a key.
    pub credentials: Vec<String>,
}

/// How a server stands: a state's code, and for some states a reason's.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Status {
    pub state: String,
    pub reason: Option<String>,
}

/// A settings entry: the module it belongs to and its path there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    pub module: String,
    pub path: String,
}

/// How many of a server's tools read and how many change things, and the
/// code of the riskiest. A count the adapter doesn't give is none, never 0.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Can {
    pub reads: Option<u64>,
    pub writes: Option<u64>,
    pub highest_risk: Option<String>,
}

impl Row {
    /// The sandbox saved for the server in the settings, or none for a code
    /// this app doesn't know. It says what the person chose, not that the
    /// server runs in it ([`Row::in_force`]).
    pub fn access(&self) -> Option<Access> {
        Access::of(&self.effective)
    }

    /// The sandbox that limits the server when it runs. None for a refused
    /// server, which never runs as its settings have it: its saved sandbox
    /// must not be shown as if it protected anything.
    pub fn in_force(&self) -> Option<Access> {
        self.access().filter(|_| self.status.state != REFUSED)
    }

    /// Reads one row, or none when its id, its status or its sandbox can't be
    /// read: the app states those as facts. Any other member that can't be
    /// read is left out of the row.
    fn read(row: &Value) -> Option<Self> {
        let count = |can: &Value, key: &str| can.get(key).and_then(Value::as_u64);
        let status = row.get("status")?;
        let access = row.get("access")?;
        Some(Self {
            id: text(row, "id")?.to_owned(),
            kind: text(row, "kind").map(str::to_owned),
            transport: text(row, "transport").map(str::to_owned),
            category: text(row, "category").map(str::to_owned),
            name: text(row, "name").map(str::to_owned),
            status: Status {
                state: text(status, "state")?.to_owned(),
                reason: optional_text(status, "reason")?,
            },
            settings: row.get("settings").and_then(|settings| {
                Some(Place {
                    module: text(settings, "module")?.to_owned(),
                    path: text(settings, "path")?.to_owned(),
                })
            }),
            effective: text(access, "effective")?.to_owned(),
            folders: texts(access.get("folders")?)?,
            working_folder: optional_text(access, "working_folder")?,
            can: row.get("can").filter(|can| can.is_object()).map(|can| Can {
                reads: count(can, "reads"),
                writes: count(can, "writes"),
                highest_risk: text(can, "highestRisk").map(str::to_owned),
            }),
            credentials: row.get("credentials").and_then(texts).unwrap_or_default(),
        })
    }
}

/// Why no row can be shown for a server.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoRow {
    /// The list holds none.
    Missing,
    /// The list holds more than one, so none can be told to be the server's.
    Repeated,
    /// Its row can't be read.
    Unreadable,
}

/// The adapter's list as one read answered it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct List {
    /// The version a watch event names while the list stays as read.
    pub version: String,
    /// Whether the adapter serves [`watch`].
    pub watch: bool,
    /// Every row by its id, none in place of a row that can't be read.
    rows: Vec<(Option<String>, Option<Row>)>,
    /// The sandboxes this computer offers. None when the adapter hasn't
    /// checked the computer yet or its answer can't be read, which must show
    /// as an answer that is missing, never as a program without a sandbox.
    pub choices: Option<Choices>,
}

impl List {
    /// The rows that can be read, in the adapter's order.
    pub fn rows(&self) -> impl Iterator<Item = &Row> {
        self.rows.iter().filter_map(|(_, row)| row.as_ref())
    }

    /// The one row of the server with the slug `server`.
    pub fn server(&self, server: &str) -> Result<&Row, NoRow> {
        let mut rows = self.rows.iter().filter(|(id, _)| {
            id.as_deref().and_then(|id| id.strip_prefix(ROW_PREFIX)) == Some(server)
        });
        match (rows.next(), rows.next()) {
            (None, _) => Err(NoRow::Missing),
            (Some(_), Some(_)) => Err(NoRow::Repeated),
            (Some((_, row)), None) => row.as_ref().ok_or(NoRow::Unreadable),
        }
    }
}

/// Why there is no list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Failure {
    /// The adapter is older than this read.
    NotOffered,
    /// The adapter or Subconscious refused the read.
    Refused,
    /// No answer came.
    NoAnswer,
    /// An answer this app can't read.
    Unreadable,
}

/// What the list's call came to.
pub fn list_reply(reply: Result<Vec<u8>, CallError>) -> Result<List, Failure> {
    match reply {
        Ok(body) => decode_list(&body),
        Err(CallError::Module(refusal)) => Err(failed(refused_by(&refusal.code))),
        Err(_) => Err(failed(Failure::NoAnswer)),
    }
}

/// A list's body, wrapped in `{"result": …}` or bare, or why there is none.
pub fn decode_list(body: &[u8]) -> Result<List, Failure> {
    let value = result_or_bare(body).map_err(|_| failed(Failure::Unreadable))?;
    if let Some(error) = value.get("error") {
        return Err(failed(refused_by(text(error, "code").unwrap_or_default())));
    }
    let (Some(version), Some(Value::Array(rows))) = (text(&value, "version"), value.get("rows"))
    else {
        return Err(failed(Failure::Unreadable));
    };
    let rows: Vec<_> = rows
        .iter()
        .map(|row| (text(row, "id").map(str::to_owned), Row::read(row)))
        .collect();
    let unreadable = rows.iter().filter(|(_, row)| row.is_none()).count();
    if unreadable > 0 {
        crate::log_line!("{MODULE_ID} connectors.list: {unreadable} unreadable rows");
    }
    let choices = Choices::read(value.get("access_choices"))
        .inspect_err(|why| {
            crate::log_line!("{MODULE_ID} connectors.list: access_choices {why}");
        })
        .ok();
    Ok(List {
        version: version.to_owned(),
        watch: value.get("watch") == Some(&Value::Bool(true)),
        rows,
        choices,
    })
}

fn refused_by(code: &str) -> Failure {
    if not_offered(code) {
        Failure::NotOffered
    } else {
        Failure::Refused
    }
}

/// `failure`, with its kind in the log. The refusal's own code and message
/// stay out of it: the app doesn't know what they may hold.
fn failed(failure: Failure) -> Failure {
    let why = match failure {
        Failure::NotOffered => "an operation it doesn\u{2019}t offer",
        Failure::Refused => "refused",
        Failure::NoAnswer => "no answer",
        Failure::Unreadable => "an answer this app can\u{2019}t read",
    };
    crate::log_line!("{MODULE_ID} connectors.list: {why}");
    failure
}

/// One event of the watch: the list may differ from the one read before.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    pub epoch: String,
    pub seq: u64,
    pub version: String,
}

/// One watch event's body, wrapped in `{"result": …}` or bare. None for
/// anything but a change.
pub fn decode_change(body: &[u8]) -> Option<Change> {
    let value = result_or_bare(body).ok()?;
    if text(&value, "kind")? != "changed" {
        return None;
    }
    Some(Change {
        epoch: text(&value, "epoch")?.to_owned(),
        seq: value.get("seq")?.as_u64()?,
        version: text(&value, "version")?.to_owned(),
    })
}

fn text<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value.get(key)?.as_str()
}

/// A member that may be left out: `Some(None)` when it is, and none when it
/// is there and isn't text.
fn optional_text(value: &Value, key: &str) -> Option<Option<String>> {
    match value.get(key) {
        None | Some(Value::Null) => Some(None),
        Some(Value::String(text)) => Some(Some(text.clone())),
        Some(_) => None,
    }
}

/// A list of nothing but text.
fn texts(value: &Value) -> Option<Vec<String>> {
    value
        .as_array()?
        .iter()
        .map(|text| text.as_str().map(str::to_owned))
        .collect()
}

/// Replies the adapter's contract describes and no recording shows yet, each
/// made from a recorded one. A recording that shows a case takes its place
/// here, the one place these are written.
#[cfg(any(test, feature = "test-support"))]
pub mod stand_ins {
    use serde_json::{Value, json};

    fn recorded() -> Value {
        serde_json::from_str(fixture!("connectors-local-mcp-v1/list.json"))
            .expect("a recorded list")
    }

    fn body(list: &Value) -> Vec<u8> {
        serde_json::to_vec(list).expect("a list encodes")
    }

    /// The recorded list with `access_choices` replaced, or left out as the
    /// adapter leaves it out before its first check of the computer.
    pub fn with_choices(choices: Option<Value>) -> Vec<u8> {
        let mut list = recorded();
        let members = list.as_object_mut().expect("a list is an object");
        match choices {
            Some(choices) => members.insert("access_choices".into(), choices),
            None => members.shift_remove("access_choices"),
        };
        body(&list)
    }

    /// One member of `access_choices`: available, or not with this reason,
    /// which may be left out.
    pub fn choice(access: &str, unavailable: Option<Option<&str>>) -> Value {
        match unavailable {
            None => json!({ "access": access, "available": true }),
            Some(None) => json!({ "access": access, "available": false }),
            Some(Some(reason)) => {
                json!({ "access": access, "available": false, "reason": reason })
            }
        }
    }

    /// The recorded list with the server `notes` in this state, for this
    /// reason when one is given: `starting`, and `failed` with each reason a
    /// server fails to start for.
    pub fn with_status(state: &str, reason: Option<&str>) -> Vec<u8> {
        let mut list = recorded();
        let row = &mut list["rows"][1];
        assert_eq!(row["id"], "mcp:notes");
        row["status"] = match reason {
            Some(reason) => json!({ "state": state, "reason": reason }),
            None => json!({ "state": state }),
        };
        body(&list)
    }
}

#[cfg(test)]
mod tests;
