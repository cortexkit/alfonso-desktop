//! A named read belongs to one open tool page, not to the cache of chat
//! rows. Chat Views finds the provider and all of the read's inputs in the
//! original call. Desktop supplies only the name and the exact call identity.

use super::{Call, Key, LiveFrame, Message, Notice, Op, Part, ToolDisplay, View};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
    time::{Duration, Instant},
};
use subc_client_rs::CallError;

/// A tool can also declare reads that the page never asks for. Only a name
/// from the page's view can identify a request to Chat Views.
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct Name(String);

fn valid(name: &str) -> bool {
    let mut bytes = name.bytes();
    name.len() <= 64
        && bytes.next().is_some_and(|b| b.is_ascii_lowercase())
        && bytes.all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}

impl Name {
    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn request(&self, chat: &Key, message: &str, call: &str) -> (Op, Value) {
        (
            Op::OccipitalViewRead,
            json!({
                "session": chat.1, "harness": chat.0, "messageId": message,
                "callKey": call, "read": self.0,
            }),
        )
    }
}

/// Take names from `display.views`, not from a template's source or its
/// separate `reads` member. Duplicate names do not identify a unique read.
pub fn names(view: &View) -> BTreeSet<Name> {
    let mut names = BTreeSet::new();
    if view.page.is_none() {
        return names;
    }
    for read in &view.reads {
        let Some(name) = read.get("name") else {
            continue;
        };
        let Some(name) = name.as_str().filter(|s| valid(s)) else {
            return BTreeSet::new();
        };
        if !names.insert(Name(name.to_owned())) {
            return BTreeSet::new();
        }
    }
    names
}

/// A pending read and a successful read of JSON null have different meanings
/// to the page. Only the outer status tells them apart.
#[derive(Debug, PartialEq)]
pub enum Answer {
    Ready(Value),
    /// The provider or the message isn't ready. Wait before trying again.
    Unavailable,
    /// The call has no IDs yet. Only a new record can change that.
    IdsAbsent,
    Failed(String),
}

impl Answer {
    pub fn projection(&self) -> Value {
        match self {
            Self::Ready(value) => json!({"status":"ready", "value":value}),
            Self::Unavailable => Value::Null,
            Self::IdsAbsent => json!({"status":"failed", "code":"read_ids_absent"}),
            Self::Failed(code) => json!({"status":"failed", "code":code}),
        }
    }
}

/// Only Chat Views' envelope is fixed. The contents of `result` are the
/// provider's, including lists and scalar values that aren't display rows.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Envelope {
    result: Value,
}

pub fn answer(reply: Result<Vec<u8>, CallError>) -> Answer {
    match reply {
        Ok(bytes) => match serde_json::from_slice::<Envelope>(&bytes) {
            Ok(body) => Answer::Ready(body.result),
            Err(_) => Answer::Unavailable,
        },
        Err(CallError::Module(error)) => match error.code.as_str() {
            "read_ids_absent" => Answer::IdsAbsent,
            "read_unavailable" | "module_reloading" | "module_warming" => Answer::Unavailable,
            _ => Answer::Failed(error.code),
        },
        Err(_) => Answer::Unavailable,
    }
}

/// Everything that must still match for one open page to keep its reads.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Identity {
    chat: Key,
    message: String,
    call: String,
    pin: String,
    page: String,
    revision: u64,
    names: BTreeSet<Name>,
}

impl ToolDisplay {
    /// `stored` and `part` must come from the stored transcript, not the live
    /// draft or an exact read. Require the selected part itself to be the
    /// unique part with its call key in the stored message.
    pub fn page_read_identity(
        &self,
        chat: &Key,
        stored: &Message,
        part: &Part,
    ) -> Option<Identity> {
        let Part::Tool {
            call_key: Some(call),
            schema_pin: Some(pin),
            ..
        } = part
        else {
            return None;
        };
        if chat.0.is_empty()
            || chat.1.is_empty()
            || stored.message_id.is_empty()
            || call.is_empty()
            || pin.is_empty()
            || !stored
                .keyed_tool(call)
                .is_some_and(|p| std::ptr::eq(p, part))
        {
            return None;
        }
        let super::PinView::View(view) = self.pin(pin)? else {
            return None;
        };
        let page = view.page.as_ref()?;
        let template = self.templates.get(page)?;
        if template.profile != occipital_lang::Profile::ToolPage
            || template.execution_dialect
                != occipital_lang::VersionDescriptor::current().execution_dialect
        {
            return None;
        }
        let names = names(view);
        if names.is_empty() {
            return None;
        }
        Some(Identity {
            chat: chat.clone(),
            message: stored.message_id.clone(),
            call: call.clone(),
            pin: pin.clone(),
            page: page.clone(),
            revision: view.template_revision,
            names,
        })
    }
}

/// A library-owned set of reads for one visible View. The caller drops it
/// on close, replacement, hiding the tab, or a route or link change.
pub struct Opening {
    identity: Arc<Identity>,
    reads: BTreeMap<Name, ReadState>,
    values: Map<String, Value>,
}

pub struct Request {
    pub op: Op,
    pub params: Value,
    pub ticket: Ticket,
}

/// A reply can spend this once, and only on the opening that issued it.
pub struct Ticket {
    opening: Arc<Identity>,
    name: Name,
}

struct ReadState {
    schedule: Schedule,
    retry: usize,
}

#[derive(Clone, Copy)]
enum Schedule {
    Due(Instant),
    InFlight { again: bool },
    OnNotice,
    Final,
}

const RETRY_SECONDS: [u64; 5] = [2, 4, 8, 16, 30];

impl Opening {
    pub fn new(identity: Identity, now: Instant) -> Self {
        let reads = identity
            .names
            .iter()
            .map(|name| {
                (
                    name.clone(),
                    ReadState {
                        schedule: Schedule::Due(now),
                        retry: 0,
                    },
                )
            })
            .collect();
        let values = identity
            .names
            .iter()
            .map(|name| (name.0.clone(), Value::Null))
            .collect();
        Self {
            identity: Arc::new(identity),
            reads,
            values,
        }
    }

    pub fn identity(&self) -> &Identity {
        &self.identity
    }

    /// Takes each due request once, until its ticket lands.
    pub fn due(&mut self, now: Instant) -> Vec<Request> {
        let mut requests = Vec::new();
        for (name, state) in &mut self.reads {
            if matches!(state.schedule, Schedule::Due(at) if at <= now) {
                state.schedule = Schedule::InFlight { again: false };
                let id = &self.identity;
                let (op, params) = name.request(&id.chat, &id.message, &id.call);
                requests.push(Request {
                    op,
                    params,
                    ticket: Ticket {
                        opening: self.identity.clone(),
                        name: name.clone(),
                    },
                });
            }
        }
        requests
    }

    /// The earliest time to poll for initial, refreshed or retried reads.
    pub fn next_due(&self) -> Option<Instant> {
        self.reads
            .values()
            .filter_map(|state| match state.schedule {
                Schedule::Due(at) => Some(at),
                _ => None,
            })
            .min()
    }

    /// Whether a notice naming the call can still ask for a read: some read
    /// is not final. The page wants the chat's watch open for as long.
    pub fn listening(&self) -> bool {
        self.reads
            .values()
            .any(|state| !matches!(state.schedule, Schedule::Final))
    }

    pub fn observe(&mut self, chat: &Key, frame: &LiveFrame, now: Instant) {
        if chat != &self.identity.chat
            || !matches!(frame, LiveFrame::Notice(Notice::Calls(keys)) if keys.contains(&self.identity.call))
        {
            return;
        }
        for state in self.reads.values_mut() {
            state.schedule = match state.schedule {
                Schedule::Due(at) => Schedule::Due(at.min(now)),
                Schedule::OnNotice => Schedule::Due(now),
                Schedule::InFlight { .. } => Schedule::InFlight { again: true },
                Schedule::Final => Schedule::Final,
            };
        }
    }

    /// Applies a reply at the caller's monotonic time. The return value says
    /// whether the template projection changed; the deadline can change even
    /// when the projection doesn't.
    pub fn landed(
        &mut self,
        ticket: Ticket,
        reply: Result<Vec<u8>, CallError>,
        now: Instant,
    ) -> bool {
        if !Arc::ptr_eq(&self.identity, &ticket.opening) {
            return false;
        }
        let state = self
            .reads
            .get_mut(&ticket.name)
            .expect("the opening issued this name");
        let Schedule::InFlight { again } = state.schedule else {
            return false;
        };
        let answer = answer(reply);
        state.schedule = match answer {
            Answer::Failed(_) => Schedule::Final,
            Answer::Ready(_) | Answer::IdsAbsent => {
                state.retry = 0;
                if again {
                    Schedule::Due(now)
                } else {
                    Schedule::OnNotice
                }
            }
            Answer::Unavailable => {
                let delay = Duration::from_secs(RETRY_SECONDS[state.retry]);
                state.retry = (state.retry + 1).min(RETRY_SECONDS.len() - 1);
                Schedule::Due(if again { now } else { now + delay })
            }
        };
        let projected = answer.projection();
        let held = self
            .values
            .get_mut(ticket.name.as_str())
            .expect("the opening projects this name");
        if *held == projected {
            return false;
        }
        *held = projected;
        true
    }

    pub(super) fn values_for(
        &self,
        chat: &Key,
        call: &Call,
        stored: &Message,
        view: &View,
    ) -> Option<&Map<String, Value>> {
        let id = &self.identity;
        (&id.chat == chat
            && id.message == stored.message_id
            && id.call == call.key
            && id.pin == call.pin
            && matches!(stored.keyed_tool(&id.call), Some(Part::Tool { schema_pin: Some(pin), .. }) if pin == &id.pin)
            && view.page.as_ref() == Some(&id.page)
            && view.template_revision == id.revision
            && names(view) == id.names)
            .then_some(&self.values)
    }
}

#[cfg(test)]
mod tests;
