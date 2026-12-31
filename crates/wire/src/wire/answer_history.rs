//! The answers given to requests on one computer, as its Approvals keeps
//! them: what was asked, who answered, when and from which device, and which
//! permissions the person removed. `consent.history` reads them a page at a
//! time, newest first, and `consent.history_delete` deletes them all.
//!
//! Every computer keeps its own. [`held`] puts several computers' answers in
//! one order and says what to read next.
//!
//! An entry is read member by member. Only its id, its time, what was asked
//! and what was answered are needed for a row; everything else may be absent
//! and is then simply not shown. An entry without those four is left out, and
//! the others of its page still show.

use std::collections::BTreeMap;

use serde_json::{Value, json};
use subc_client_rs::{CallError, CallOptions};

use super::conn::Conn;
use super::{Op, conn, decode};

pub mod held;

/// What Approvals says it provides once it keeps this history. It then takes
/// both operations.
pub const CAPABILITY: &str = "answer-history/v1";

/// How many answers one read asks for.
pub const PAGE: usize = 50;

/// How the app names these reads when one is refused.
const WHAT: &str = "the history of answers";

/// Who gave an answer: the person, or a Fonso for one of its workers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum By {
    Person,
    Fonso,
}

impl By {
    fn wire(self) -> &'static str {
        match self {
            Self::Person => "person",
            Self::Fonso => "fonso",
        }
    }

    fn read(word: &str) -> Option<Self> {
        [Self::Person, Self::Fonso]
            .into_iter()
            .find(|by| by.wire() == word)
    }
}

/// Which answers a list holds. The computer filters, so a page is always
/// full of answers that fit.
#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Query {
    /// None for everybody's.
    pub answered_by: Option<By>,
    /// The Fonso the answers concern, with its workers; none for all.
    pub agent: Option<String>,
}

impl Query {
    /// The parameters of one read: the newest page, or the one that follows
    /// the page that gave `before`.
    pub fn params(&self, before: Option<&str>) -> Value {
        let mut params = json!({ "limit": PAGE });
        if let Some(by) = self.answered_by {
            params["answered_by"] = by.wire().into();
        }
        if let Some(agent) = &self.agent {
            params["agent_id"] = agent.as_str().into();
        }
        if let Some(before) = before {
            params["before"] = before.into();
        }
        params
    }
}

/// One page as a computer served it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Page {
    /// Newest first.
    pub entries: Vec<Entry>,
    /// Says that older ones follow, and where; none at the end. A page can
    /// be shorter than asked for and still have it.
    pub next_before: Option<String>,
    /// The names Fonsos have today, by id. One that is gone isn't here.
    pub names: BTreeMap<String, String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub id: String,
    pub answered_at_ms: i64,
    /// What sort of request it was. New sorts come with new versions of
    /// Approvals, so nothing here depends on knowing it.
    pub kind: String,
    pub subject: Subject,
    /// The Fonsos the answer concerns that didn't ask themselves, such as
    /// those a permission was asked for by a service.
    pub about: Vec<String>,
    /// One line that says what was asked.
    pub summary: String,
    /// The question as it was put; empty when it wasn't kept.
    pub prompt: String,
    /// The full name in the Catalog of the plugin asked about, or else of
    /// the service.
    pub service: Option<String>,
    pub facts: Vec<Fact>,
    pub details: Vec<Fact>,
    /// What the person left out when they allowed a part.
    pub refused: Vec<Fact>,
    /// What was answered, in the words every app of the person uses.
    pub answer: String,
    /// The lasting permission's label, when the generic `answer` (such as
    /// "Always allowed") and the facts do not already say what it covers.
    pub answer_label: Option<String>,
    /// Whether the answer left a permission behind that outlasts the one
    /// call.
    pub standing: bool,
    /// The labels selected on a request with lists.
    pub picked: Vec<String>,
    pub answered_by: AnsweredBy,
    /// Long texts were cut when it was saved.
    pub shortened: bool,
}

impl Entry {
    /// Whether the person gave or took this away on a page by themselves, where
    /// nobody had asked them. A kind this app doesn't know counts as an answer.
    pub fn is_choice(&self) -> bool {
        matches!(
            self.kind.as_str(),
            "permission_given" | "permission_removed" | "denial_given" | "denial_removed"
        )
    }
}

/// Who asked.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Subject {
    pub agent: Option<String>,
    /// The Fonso a worker works for, or the Fonso itself.
    pub head: Option<String>,
    /// The name from the time of the request, which can be an id. A module goes
    /// by its plain name.
    pub label: Option<String>,
    pub via_worker: bool,
    pub worker_title: Option<String>,
    pub quick_session: bool,
}

impl Subject {
    /// The Fonso that asked, itself or through a worker.
    pub fn fonso(&self) -> Option<&str> {
        self.head.as_deref().or(self.agent.as_deref())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fact {
    pub label: String,
    pub value: String,
    /// The value is a command.
    pub code: bool,
    /// Arguments are already quoted by Approvals, one per line.
    pub argument_lines: bool,
}

/// Who answered, and from where.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AnsweredBy {
    /// None for somebody this app doesn't know.
    pub by: Option<By>,
    /// A command did it, and who ran that command was never checked. It may
    /// have been the person, a program or a Fonso, so nobody is named.
    pub command: bool,
    /// The Fonso that answered.
    pub agent: Option<String>,
    /// Answered in the app on the computer that keeps this history.
    pub at_computer: bool,
    /// A reported press can name the kind of device without identifying
    /// an app or device. It is relative to the computer keeping the entry.
    pub place: Option<Place>,
    /// The fingerprint of the paired device that answered.
    pub device: Option<String>,
    /// Its name now, or the last one known.
    pub device_name: Option<String>,
    pub device_kind: Option<DeviceKind>,
    /// It isn't paired with that computer any more.
    pub device_removed: bool,
    /// The person passed "Verify it's you".
    pub verified: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    ThisComputer,
    PairedComputer,
    Phone,
}

fn reported_place(by: &Value) -> Option<Place> {
    // Never use a less specific hint to reinterpret a device or a surface
    // that a newer version understands and this one does not.
    if by.get("surface").is_some() || by.get("device").is_some() {
        return None;
    }
    match by.get("place")?.as_str()? {
        "this_computer" => Some(Place::ThisComputer),
        "paired_computer" => Some(Place::PairedComputer),
        "phone" => Some(Place::Phone),
        _ => None,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeviceKind {
    Computer,
    Phone,
}

/// A member's text. One that is blank or no text counts as absent.
fn text(value: &Value, member: &str) -> Option<String> {
    let text = value.get(member)?.as_str()?;
    (!text.trim().is_empty()).then(|| text.to_owned())
}

fn yes(value: &Value, member: &str) -> bool {
    value.get(member).and_then(Value::as_bool) == Some(true)
}

fn texts(value: &Value, member: &str) -> Vec<String> {
    let list = value.get(member).and_then(Value::as_array);
    list.into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .filter(|text| !text.trim().is_empty())
        .map(str::to_owned)
        .collect()
}

fn facts(value: &Value, member: &str) -> Vec<Fact> {
    let list = value.get(member).and_then(Value::as_array);
    let words = value["words"][member].as_array();
    list.into_iter()
        .flatten()
        .enumerate()
        .filter_map(|(index, pair)| {
            let (label, value) = (text(pair, "label"), text(pair, "value"));
            // The label in `words` tells us how to lay out the served English
            // text, even when the app has no translation for that label.
            let argument_lines = words.and_then(|rows| rows.get(index)).is_some_and(|row| {
                row["label"]["module"] == "cingulate" && row["label"]["code"] == "arguments"
            });
            (label.is_some() || value.is_some()).then(|| Fact {
                label: label.unwrap_or_default(),
                value: value.unwrap_or_else(|| "—".into()),
                code: yes(pair, "code"),
                argument_lines,
            })
        })
        .collect()
}

/// A lasting file or tool answer can name the permission more precisely than
/// the short result on the row. Keep the label unless the facts already say
/// what it covers or the label only repeats that result.
fn tool_permission_answer(
    value: &Value,
    choice: &Value,
    facts: &[Fact],
    details: &[Fact],
    answer: &str,
) -> Option<String> {
    if value["kind"] != "tool_permission"
        || choice["effect"] != "grant"
        || !yes(choice, "standing")
        || facts
            .iter()
            .chain(details.iter())
            .any(|fact| fact.label == "Covers")
    {
        return None;
    }
    let label = text(choice, "label")?;
    let normalized = label.trim_end_matches('.');
    let answer = answer.trim_end_matches('.');
    if normalized.eq_ignore_ascii_case(answer)
        || [("Allow", "Allowed"), ("Always allow", "Always allowed")]
            .into_iter()
            .any(|(press, result)| {
                normalized.strip_prefix(press).is_some_and(|rest| {
                    (rest.is_empty() || rest.starts_with(' '))
                        && answer.strip_prefix(result) == Some(rest)
                })
            })
    {
        None
    } else {
        Some(label)
    }
}

/// Reads one entry, or says what it lacks.
fn entry(value: &Value) -> Result<Entry, &'static str> {
    let absent = Value::Null;
    let part = |member: &str| value.get(member).unwrap_or(&absent);
    let (subject, choice) = (part("subject"), part("choice"));
    let (target, by) = (part("target"), part("answeredBy"));
    let answered_at_ms = value.get("answeredAtMs").and_then(Value::as_i64);
    let agent = text(subject, "agentId");
    let mut about = texts(value, "about");
    about.retain(|id| Some(id) != agent.as_ref());
    let subject_facts = facts(value, "facts");
    let details = facts(value, "details");
    let answer = text(choice, "answer").ok_or("no answer")?;
    let answer_label = tool_permission_answer(value, choice, &subject_facts, &details, &answer);
    Ok(Entry {
        id: text(value, "id").ok_or("no id")?,
        answered_at_ms: answered_at_ms.ok_or("no time")?,
        kind: text(value, "kind").unwrap_or_default(),
        subject: Subject {
            agent,
            head: text(subject, "headAgentId"),
            label: text(subject, "label").and_then(|label| {
                // A module's own request is filed under its principal.
                match label.strip_prefix("reserved:") {
                    Some(module) => crate::module_names::plain(module).map(str::to_owned),
                    None => Some(label),
                }
            }),
            via_worker: yes(subject, "viaWorker"),
            worker_title: text(subject, "workerTitle"),
            quick_session: yes(subject, "quickSession"),
        },
        about,
        summary: text(value, "summary")
            .or_else(|| text(value, "title"))
            .ok_or("nothing that says what was asked")?,
        prompt: text(value, "prompt").unwrap_or_default(),
        service: text(target, "id").or_else(|| text(target, "service")),
        facts: subject_facts,
        details,
        refused: facts(value, "refused"),
        answer,
        answer_label,
        standing: yes(choice, "standing"),
        picked: texts(value, "picked"),
        answered_by: AnsweredBy {
            by: text(by, "kind").as_deref().and_then(By::read),
            command: text(by, "kind").as_deref() == Some("command"),
            agent: text(by, "agentId"),
            at_computer: text(by, "surface").as_deref() == Some("operator_app"),
            place: reported_place(by),
            device: text(by, "device"),
            device_name: text(by, "deviceName"),
            device_kind: match text(by, "deviceKind").as_deref() {
                Some("computer") => Some(DeviceKind::Computer),
                Some("phone") => Some(DeviceKind::Phone),
                _ => None,
            },
            device_removed: yes(by, "deviceRemoved"),
            verified: yes(by, "verified"),
        },
        shortened: yes(value, "shortened"),
    })
}

/// Reads one page. Gives the page and a line for each entry left out of it.
pub fn page(body: &[u8]) -> Result<(Page, Vec<String>), String> {
    let value: Value = decode(body).map_err(|error| error.to_string())?;
    let rows = value
        .get("entries")
        .and_then(Value::as_array)
        .ok_or("a page without entries")?;
    let (mut entries, mut left_out) = (Vec::new(), Vec::new());
    for row in rows {
        match entry(row) {
            Ok(entry) => entries.push(entry),
            Err(why) => {
                let id = row.get("id").and_then(Value::as_str).unwrap_or("?");
                left_out.push(format!("answer {id:?}: {why}"));
            }
        }
    }
    let names = value.get("names").and_then(Value::as_object);
    let names = names
        .into_iter()
        .flatten()
        .filter_map(|(id, name)| {
            let name = name.as_str().filter(|name| !name.trim().is_empty())?;
            Some((id.clone(), name.to_owned()))
        })
        .collect();
    let page = Page {
        entries,
        next_before: text(&value, "next_before"),
        names,
    };
    Ok((page, left_out))
}

/// Why a page didn't come.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
    /// The computer keeps no such history, or doesn't share it yet.
    NeedsUpdate,
    /// Any other reason, in words for the person.
    Failed(String),
}

/// What a read of one page came to.
pub fn read_outcome(reply: Result<Vec<u8>, CallError>) -> Result<Page, Failure> {
    let body = reply.map_err(|error| {
        if conn::ReadNotShared::from_call(&error).is_some() {
            return Failure::NeedsUpdate;
        }
        Failure::Failed(match &error {
            CallError::Module(refusal) => super::read_refusal(
                "cingulate",
                WHAT,
                &refusal.code,
                &refusal.message,
                false,
                None,
            ),
            other => super::out_of_reach("cingulate", other),
        })
    })?;
    match page(&body) {
        Ok((page, left_out)) => {
            for line in left_out {
                crate::log_line!("cingulate: {WHAT}: left out {line}");
            }
            Ok(page)
        }
        Err(why) => {
            crate::log_line!("cingulate: {WHAT}: {why}");
            Err(Failure::Failed(
                "This computer’s answers couldn’t be read.".into(),
            ))
        }
    }
}

/// Reads one page from the computer `conn` reaches.
pub async fn read(
    conn: &Conn,
    query: &Query,
    before: Option<&str>,
    declarations: super::consent::Features,
) -> Result<Page, Failure> {
    let mut params = query.params(before);
    declarations.add_recovery(conn, &mut params);
    read_outcome(
        conn.call(Op::ConsentHistory, &params, super::call_options())
            .await,
    )
}

/// What a request to delete a computer's history came to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Deletion {
    Deleted,
    /// "Verify it's you" wasn't passed, so nothing was deleted.
    Declined,
    /// Nothing was deleted, for a reason in words for the person.
    Refused(String),
    /// The request may have gone, and no answer came. Only another read of
    /// the history tells.
    Unknown,
}

/// The parameters of a deletion. A computer's app has none: Approvals asks
/// for "Verify it's you" itself, on the computer in the person's hand.
pub fn delete_params() -> Value {
    json!({})
}

/// Approvals waits for the person's check before it answers.
pub fn delete_options() -> CallOptions {
    super::operation_options(Op::ConsentHistoryDelete, super::call_options(), None)
}

/// What the answer to a deletion means.
pub fn deletion(reply: Result<Vec<u8>, CallError>) -> Deletion {
    let outcome = match &reply {
        Ok(body) => match decode::<Value>(body) {
            Ok(value) if value.get("deleted").is_some_and(Value::is_u64) => Deletion::Deleted,
            _ => Deletion::Unknown,
        },
        Err(CallError::Module(refusal)) if refusal.code == "elicitation_presence_required" => {
            Deletion::Declined
        }
        Err(CallError::Module(refusal)) => {
            super::log_write_refusal("cingulate", Op::ConsentHistoryDelete.name(), refusal);
            Deletion::Refused(
                super::refusal_words(refusal.detail.as_ref(), "The computer refused.").into(),
            )
        }
        Err(error @ CallError::NotSent(_)) => {
            Deletion::Refused(super::out_of_reach("cingulate", error))
        }
        Err(_) => Deletion::Unknown,
    };
    crate::log_line!("cingulate: deleting {WHAT}: {outcome:?}");
    outcome
}

#[cfg(test)]
#[path = "consent/folder_choice/history_tests.rs"]
mod folder_choice_history_tests;
#[cfg(test)]
mod tests;
