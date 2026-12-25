//! Provider-owned tool displays: immutable records and verified templates,
//! with read demand independent of a window or transport.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use occipital_lang::{
    self as lang, CatalogVersion, CheckContext, HostProjection, HostValues, ToolInputs,
};
use occipital_registry::{canon::canonicalize, digest::sha256_digest};
use serde::Deserialize;
use serde_json::{Value, json};

use super::{
    Op, call_options,
    conn::Conn,
    notices::{NoticeRecord, view_writer},
    transcript::{ExactMessage, Key, Message, Part, ToolFile},
};

mod accepted;
mod live_watch;
pub mod page_reads;
pub use accepted::{NO_DETAIL, names_a_detail, records_over};
pub use live_watch::{LivePause, follow_live};

pub use alfonso_chat::tool_display::*;

pub const MAX_PINS: usize = 64;
pub const MAX_CALLS: usize = 100;
const WATCH_BUDGET: usize = 24;

pub fn detail(bytes: &[u8]) -> Result<Value, Failure> {
    // An empty success explicitly says no detail is kept.
    Ok(body(bytes)?.get("detail").cloned().unwrap_or(Value::Null))
}

/// A detail reply as a whole. `detail` means what [`detail`] returns: null
/// when the call keeps no detail. `live` is what the call has written so
/// far while it has no detail, as the whole served object with its `seq`.
#[derive(Clone, Debug, PartialEq)]
pub struct DetailReply {
    pub detail: Value,
    pub live: Option<Value>,
}

pub fn detail_reply(bytes: &[u8]) -> Result<DetailReply, Failure> {
    let body = body(bytes)?;
    let detail = body.get("detail").cloned().unwrap_or(Value::Null);
    // A final detail beats the live output served beside it.
    let live = if detail.is_null() {
        body.get("live")
            .filter(|live| live_seq(live).is_some())
            .cloned()
    } else {
        None
    };
    Ok(DetailReply { detail, live })
}

/// Live output can be read only as an object numbered by a nonnegative JSON
/// integer `seq`. Anything else is left out, as if none had been served.
fn live_seq(live: &Value) -> Option<u64> {
    live.as_object()?.get("seq")?.as_u64()
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Template {
    pub profile: lang::Profile,
    pub execution_dialect: String,
    pub catalog: TemplateCatalog,
    pub source: String,
}

#[derive(Clone, Debug, Deserialize)]
pub struct TemplateCatalog {
    pub version: String,
    pub digest: String,
}

/// The digest a template read's `template` document is named by, for tests
/// that serve a template of their own.
#[cfg(any(test, feature = "test-support"))]
pub fn template_digest(document: &serde_json::Value) -> String {
    let bytes = serde_json::to_vec(document).expect("JSON encodes");
    sha256_digest(&canonicalize(&bytes).expect("a template document canonicalizes"))
}

pub fn template(bytes: &[u8], expected: &str) -> Result<Template, Failure> {
    let document = body(bytes)?
        .get("template")
        .cloned()
        .ok_or_else(|| Failure::Unreadable("missing template".into()))?;
    let bytes = serde_json::to_vec(&document).map_err(|e| Failure::Unreadable(e.to_string()))?;
    let canonical = canonicalize(&bytes).map_err(|e| Failure::Unreadable(e.to_string()))?;
    if sha256_digest(&canonical) != expected {
        return Err(Failure::Unreadable("template digest mismatch".into()));
    }
    let template: Template =
        serde_json::from_value(document).map_err(|e| Failure::Unreadable(e.to_string()))?;
    let catalog = lang::CatalogDescriptor::tool_templates();
    if template.catalog.version != catalog.version
        || template.catalog.digest != format!("sha256:{}", catalog.digest)
        || !matches!(
            template.profile,
            lang::Profile::ToolRow | lang::Profile::ToolPage
        )
    {
        return Err(Failure::Unsupported(format!(
            "a {:?} template for catalog {} {}; this build draws tool rows and pages of catalog {} sha256:{}",
            template.profile,
            template.catalog.version,
            template.catalog.digest,
            catalog.version,
            catalog.digest,
        )));
    }
    Ok(template)
}

#[derive(Clone, Debug, PartialEq)]
pub enum Notice {
    Calls(Vec<String>),
    Pins(Vec<String>),
}

pub fn notice(bytes: &[u8]) -> Result<Notice, Failure> {
    let value: Value =
        serde_json::from_slice(bytes).map_err(|e| Failure::Unreadable(e.to_string()))?;
    notice_in(&value)
}

fn notice_in(value: &Value) -> Result<Notice, Failure> {
    let (kind, values) = if let Some(pins) = value.get("pins") {
        (true, pins)
    } else {
        (
            false,
            value
                .get("callKeys")
                .ok_or_else(|| Failure::Unreadable("missing callKeys or pins".into()))?,
        )
    };
    let values: Vec<String> =
        serde_json::from_value(values.clone()).map_err(|e| Failure::Unreadable(e.to_string()))?;
    Ok(if kind {
        Notice::Pins(values)
    } else {
        Notice::Calls(values)
    })
}

/// One frame of the live watch ([`live_watch_params`]).
#[derive(Clone, Debug, PartialEq)]
pub enum LiveFrame {
    /// Call keys or pins, meaning what they mean on the plain watch.
    Notice(Notice),
    /// The call's live output grew; `seq` numbers its newest write.
    Live { call: String, seq: u64 },
    /// A live notice that can't be read: it names nothing, and the watch
    /// keeps listening.
    Ignored,
}

/// Reads a frame of the live watch. A frame naming `callKey` or `liveSeq`
/// is a live notice. One without a `callKey` string, whose `liveSeq` is not
/// a nonnegative JSON integer, or that also names call keys or pins (so it
/// could mean either) is ignored. Any other frame is read as [`notice`]
/// reads it.
pub fn live_frame(bytes: &[u8]) -> Result<LiveFrame, Failure> {
    let value: Value =
        serde_json::from_slice(bytes).map_err(|e| Failure::Unreadable(e.to_string()))?;
    if value.get("callKey").is_none() && value.get("liveSeq").is_none() {
        return notice_in(&value).map(LiveFrame::Notice);
    }
    if value.get("callKeys").is_some() || value.get("pins").is_some() {
        return Ok(LiveFrame::Ignored);
    }
    Ok(
        match (
            value.get("callKey").and_then(Value::as_str),
            value.get("liveSeq").and_then(Value::as_u64),
        ) {
            (Some(call), Some(seq)) => LiveFrame::Live {
                call: call.into(),
                seq,
            },
            _ => LiveFrame::Ignored,
        },
    )
}

/// The harness is omitted for Broca, as it is in the transcript reader.
pub fn watch_params(key: &Key) -> Value {
    let mut params = json!({"session": key.1});
    if key.0 != "broca" {
        params["harness"] = key.0.clone().into();
    }
    params
}

/// The live watch: the plain watch's params with `acceptLive`, so it is also
/// told when a call's live output grows ([`live_frame`]). Only this request
/// asks for that; the records and detail reads stay as they are.
pub fn live_watch_params(key: &Key) -> Value {
    let mut params = watch_params(key);
    params["acceptLive"] = true.into();
    params
}

pub fn views_params(pins: &[String], held: &BTreeMap<String, u64>) -> Result<Value, String> {
    if pins.len() > MAX_PINS {
        return Err("too many pins".into());
    }
    let mut params = json!({"pins": pins});
    if !held.is_empty() {
        params["held"] = json!(held);
    }
    Ok(params)
}

pub fn records_params(key: &Key, calls: &[String]) -> Result<Value, String> {
    if calls.len() > MAX_CALLS {
        return Err("too many call keys".into());
    }
    let mut params = watch_params(key);
    params["callKeys"] = json!(calls);
    Ok(params)
}

pub fn detail_params(key: &Key, call: &str) -> Value {
    let mut params = watch_params(key);
    params["callKey"] = call.into();
    params
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Read {
    Views(Vec<String>, BTreeMap<String, u64>),
    Template(String),
    Records(Key, Vec<String>),
    Detail(Key, String),
}

impl Read {
    pub fn op(&self) -> Op {
        match self {
            Self::Views(..) => Op::OccipitalToolViews,
            Self::Template(..) => Op::OccipitalToolTemplate,
            Self::Records(..) => Op::OccipitalToolRecords,
            Self::Detail(..) => Op::OccipitalToolDetail,
        }
    }
    pub async fn fetch(&self, conn: &Conn) -> Result<Vec<u8>, String> {
        let (op, params) = self.request();
        conn.call(op, &params, call_options())
            .await
            .map_err(|error| super::out_of_reach("occipital", &error))
    }

    pub fn request(&self) -> (Op, Value) {
        match self {
            Self::Views(pins, held) => (
                Op::OccipitalToolViews,
                views_params(pins, held).expect("bounded pins"),
            ),
            Self::Template(digest) => (Op::OccipitalToolTemplate, json!({"digest": digest})),
            Self::Records(key, calls) => (
                Op::OccipitalToolRecords,
                records_params(key, calls).expect("bounded calls"),
            ),
            Self::Detail(key, call) => (Op::OccipitalToolDetail, detail_params(key, call)),
        }
    }
}

/// A template names a returned file by digest, not by its position in the
/// message. Bytes are still fetched only for pictures the page actually draws.
fn page_file(file: &ToolFile) -> Value {
    let mut value = json!({"id": file.sha256, "mime": file.mime, "bytes": file.bytes});
    if let Some(width) = file.width {
        value["width"] = width.into();
    }
    if let Some(height) = file.height {
        value["height"] = height.into();
    }
    value
}

/// A call's bounded row input and nullable timing facts, separate from its
/// output. Only an exact message read may supply a page's output and input.
#[derive(Clone, Debug, PartialEq)]
pub struct Call {
    pub key: String,
    pub pin: String,
    pub input: serde_json::Map<String, Value>,
    pub truncated_fields: Vec<String>,
    pub facts: Value,
    pub finished_at_ms: Option<u64>,
}

impl Call {
    pub fn of(part: &Part) -> Option<Self> {
        let Part::Tool {
            call_key: Some(key),
            schema_pin: Some(pin),
            input: Some(input),
            input_truncated_fields,
            started_at_ms,
            finished_at_ms,
            is_error,
            output_bytes,
            unanswered,
            status,
            ..
        } = part
        else {
            return None;
        };
        let phase = if unanswered.is_some() {
            Some("unanswered")
        } else if finished_at_ms.is_some()
            || status
                .as_deref()
                .is_some_and(|s| matches!(s, "completed" | "error"))
        {
            Some("answered")
        } else if status
            .as_deref()
            .is_some_and(|s| matches!(s, "pending" | "running"))
        {
            Some("running")
        } else {
            None
        };
        Some(Self {
            key: key.clone(),
            pin: pin.clone(),
            input: input.as_ref().clone(),
            truncated_fields: input_truncated_fields.clone(),
            facts: json!({"phase":phase, "startedAtMs": started_at_ms, "finishedAtMs": finished_at_ms, "isError": is_error,
                "outputBytes": output_bytes, "unanswered": unanswered}),
            finished_at_ms: *finished_at_ms,
        })
    }
}

#[derive(Default)]
struct Session {
    calls: BTreeMap<String, Call>,
    notice_pins: BTreeSet<String>,
    shown: Option<u64>,
    records: BTreeMap<String, Record>,
    details: BTreeMap<String, Value>,
    opened: BTreeSet<String>,
    loading_window_ms: Option<u64>,
    force: BTreeSet<String>,
    /// Calls whose held record is read once more because their view grew,
    /// with the number of the last read sent before it grew. Only a records
    /// read sent after that may reinterpret what the call holds; the held
    /// record keeps drawing until such a read lands.
    stale: BTreeMap<String, Sent>,
    /// Each call's start record, with when the read that served it was sent.
    /// It stands in only until the call has a record of its own.
    starts: BTreeMap<String, (Sent, Value)>,
    /// Each call's newest whole live output. It stands in only until the
    /// call has a final detail.
    lives: BTreeMap<String, Value>,
}

/// When a read was sent, as a number that grows with each read. A reply can
/// land after the reply to a read sent later; this tells the two apart.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Sent(u64);

impl Session {
    /// Whether the call's final detail is held: a detail reply served one,
    /// not just said that none is kept.
    fn final_detail(&self, call: &str) -> bool {
        self.details
            .get(call)
            .is_some_and(|detail| !detail.is_null())
    }
}

/// Everything the app keeps. A missing pin differs from a known unknown pin;
/// an absent record differs from a served record with null fields.
#[derive(Default)]
pub struct ToolDisplay {
    pub views: BTreeMap<String, PinView>,
    templates: BTreeMap<String, Template>,
    sessions: BTreeMap<Key, Session>,
    dirty: BTreeSet<String>,
    attempted_pins: HashSet<String>,
    attempted_templates: HashSet<String>,
    /// Templates that arrived and are written for a catalog or profile this
    /// build does not draw. A digest names exact bytes, so asking again can
    /// only bring the same answer; they are never asked for again. Without
    /// this, every fresh draw of a busy chat asked for each of them again,
    /// for as long as an older app ran beside a newer catalog.
    unsupported_templates: HashSet<String>,
    attempted_calls: HashSet<(Key, String)>,
    attempted_details: HashSet<(Key, String)>,
    notice_read_errors: HashSet<String>,
    notice_eval_errors: std::cell::RefCell<HashSet<String>>,
    /// Reads handed out by `due` and not landed yet, with when each was sent.
    pending: HashMap<Read, Sent>,
    /// The number the last read sent was given.
    sent: u64,
    sequence: u64,
}

#[derive(Debug, PartialEq, Eq)]
pub struct WatchPlan {
    pub close: Vec<Key>,
    pub open: Vec<Key>,
}

/// Which chats' live watches ([`live_watch_params`]) to close and open.
/// `demands` holds one entry for each window whose selected call asks for
/// live updates: when that call was selected (a number that grows with each
/// selection) and its chat. Windows on the same chat share one watch, so a
/// chat is ranked by its newest selection, newest first, and chats selected
/// at the same moment in key order, so the order stays the same from one
/// poll to the next. Transcript watches take their `transcript_watches`
/// slots of the budget first; live watches get what is left, and none at
/// all when nothing is left. A chat no window asks for any more is closed.
/// The caller closes every watch in `close`, oldest selection first, before
/// opening those in `open`.
pub fn live_watch_plan(
    transcript_watches: usize,
    demands: &[(u64, Key)],
    current: &[Key],
) -> WatchPlan {
    let mut newest: BTreeMap<&Key, u64> = BTreeMap::new();
    for (selected, key) in demands {
        let held = newest.entry(key).or_insert(*selected);
        *held = (*held).max(*selected);
    }
    let mut ranked: Vec<_> = newest
        .iter()
        .map(|(key, selected)| (*selected, *key))
        .collect();
    ranked.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(b.1)));
    let wanted: Vec<Key> = ranked
        .into_iter()
        .take(WATCH_BUDGET.saturating_sub(transcript_watches))
        .map(|(_, key)| key.clone())
        .collect();
    let mut close: Vec<_> = current
        .iter()
        .filter(|key| !wanted.contains(key))
        .cloned()
        .collect();
    close.sort_by_key(|key| (newest.get(key).copied(), key.clone()));
    let open = wanted
        .into_iter()
        .filter(|key| !current.contains(key))
        .collect();
    WatchPlan { close, open }
}

impl ToolDisplay {
    pub fn shown_sessions(&self) -> Vec<Key> {
        self.sessions
            .iter()
            .filter(|(_, session)| session.shown.is_some() || !session.notice_pins.is_empty())
            .map(|(key, _)| key.clone())
            .collect()
    }
    /// Visibility follows the transcript's holders, not whether a records
    /// watch happened to fit in the budget on the previous frame.
    pub fn retain_shown(&mut self, shown: &[Key]) {
        for (key, session) in &mut self.sessions {
            if !shown.contains(key) {
                session.shown = None;
                session.notice_pins.clear();
            }
        }
    }
    pub fn pin(&self, pin: &str) -> Option<&PinView> {
        self.views.get(pin)
    }
    pub fn kept_template(&self, digest: &str) -> Option<&Template> {
        self.templates.get(digest)
    }
    /// A template for a different catalog is not a transient missing read.
    pub fn unsupported_template(&self, digest: &str) -> bool {
        self.unsupported_templates.contains(digest)
    }
    pub fn record(&self, session: &Key, call: &str) -> Option<&Record> {
        self.sessions.get(session)?.records.get(call)
    }
    /// A newer view can arrive before the records read under it. Until that
    /// read lands, the old fields must not outrank a refresh in another window.
    pub fn record_view_revision(&self, session: &Key, call: &str, pin: &str) -> Option<u64> {
        if self.sessions.get(session)?.stale.contains_key(call) {
            return None;
        }
        match self.pin(pin)? {
            PinView::View(view) => Some(view.template_revision),
            PinView::Unknown => None,
        }
    }
    pub fn kept_detail(&self, session: &Key, call: &str) -> Option<&Value> {
        self.sessions.get(session)?.details.get(call)
    }
    /// The call's start record, only while it has no record of its own.
    pub fn kept_start(&self, session: &Key, call: &str) -> Option<&Value> {
        let session = self.sessions.get(session)?;
        if session
            .records
            .get(call)
            .is_some_and(|record| record.record.is_some())
        {
            return None;
        }
        session.starts.get(call).map(|(_, start)| start)
    }
    /// The call's newest live output, `seq` included, only while it has no
    /// final detail.
    pub fn kept_live(&self, session: &Key, call: &str) -> Option<&Value> {
        let session = self.sessions.get(session)?;
        if session.final_detail(call) {
            return None;
        }
        session.lives.get(call)
    }

    /// Takes the number of a read about to be sent, for [`Self::land_sent`].
    /// The reads [`Self::due`] hands out are numbered there.
    pub fn sending(&mut self) -> Sent {
        self.sent += 1;
        Sent(self.sent)
    }

    /// Called for a fresh chat draw, not for a redraw caused by a read landing.
    /// Unavailable views and absent records can be asked again on this draw.
    pub fn shown(&mut self, key: &Key, calls: Vec<Call>) {
        self.sequence += 1;
        for call in &calls {
            self.attempted_pins.remove(&call.pin);
        }
        self.attempted_calls.retain(|(session, _)| session != key);
        self.attempted_templates.clear();
        let session = self.sessions.entry(key.clone()).or_default();
        session.calls = calls
            .into_iter()
            .map(|call| (call.key.clone(), call))
            .collect();
        session.shown = Some(self.sequence);
    }

    pub fn hidden(&mut self, key: &Key) {
        if let Some(session) = self.sessions.get_mut(key) {
            session.shown = None;
            session.notice_pins.clear();
        }
    }

    /// Notice demand uses the same bounded pin reads and template cache, but
    /// never asks for call records, details or a records watch.
    pub fn shown_notice_pins(&mut self, key: &Key, pins: BTreeSet<String>) {
        let session = self.sessions.entry(key.clone()).or_default();
        for pin in pins.difference(&session.notice_pins) {
            self.attempted_pins.remove(pin);
            if let Some(PinView::View(view)) = self.views.get(pin) {
                for digest in view.row.iter().chain(view.page.iter()) {
                    self.attempted_templates.remove(digest);
                }
            }
        }
        session.notice_pins = pins;
    }

    pub fn notice_pins_match(&self, key: &Key, pins: &BTreeSet<String>) -> bool {
        self.sessions
            .get(key)
            .map_or(pins.is_empty(), |session| &session.notice_pins == pins)
    }

    pub fn open(&mut self, key: &Key, call: &str) {
        self.sessions
            .entry(key.clone())
            .or_default()
            .opened
            .insert(call.into());
        self.attempted_details.remove(&(key.clone(), call.into()));
    }

    /// Newest shown chats win the room left by transcript follows. A caller
    /// closes watches not in this list before opening any new ones.
    pub fn watch_sessions(&self, transcript_watches: usize) -> Vec<Key> {
        let mut eligible: Vec<_> = self
            .sessions
            .iter()
            .filter_map(|(key, session)| {
                let shown = session.shown?;
                session
                    .calls
                    .values()
                    .any(|call| matches!(self.views.get(&call.pin), Some(PinView::View(_))))
                    .then_some((shown, key.clone()))
            })
            .collect();
        eligible.sort_by(|a, b| b.cmp(a));
        eligible
            .into_iter()
            .take(WATCH_BUDGET.saturating_sub(transcript_watches))
            .map(|(_, key)| key)
            .collect()
    }

    pub fn watch_plan(&self, transcript_watches: usize, current: &[Key]) -> WatchPlan {
        let wanted = self.watch_sessions(transcript_watches);
        let mut close: Vec<_> = current
            .iter()
            .filter(|key| !wanted.contains(key))
            .cloned()
            .collect();
        close.sort_by_key(|key| {
            (
                self.sessions.get(key).and_then(|session| session.shown),
                key.clone(),
            )
        });
        let open = wanted
            .into_iter()
            .filter(|key| !current.contains(key))
            .collect();
        WatchPlan { close, open }
    }

    pub fn watch_notice(&mut self, key: &Key, hint: Notice) {
        match hint {
            Notice::Pins(pins) => {
                for pin in pins {
                    self.attempted_pins.remove(&pin);
                    self.dirty.insert(pin);
                }
            }
            Notice::Calls(calls) => {
                let session = self.sessions.entry(key.clone()).or_default();
                let calls = if calls.is_empty() {
                    session.calls.keys().cloned().collect()
                } else {
                    calls
                };
                for call in calls {
                    // A notice can announce a new member of an existing
                    // record. Keep it due even if an older read is in flight.
                    if session.calls.contains_key(&call) {
                        self.attempted_calls.remove(&(key.clone(), call.clone()));
                        session.force.insert(call);
                    }
                }
            }
        }
    }

    /// A view that grew under its pin may declare a field its calls' held
    /// records lack: the provider wrote it before the view declared it, and
    /// Occipital left it out. So each such record is read once more, outside
    /// the loading window too, and replaced when the new one lands.
    fn reread_records(&mut self, pin: &str) {
        let grew = Sent(self.sent);
        for (key, session) in &mut self.sessions {
            let calls: Vec<String> = session
                .calls
                .values()
                .filter(|call| call.pin == pin && session.records.contains_key(&call.key))
                .map(|call| call.key.clone())
                .collect();
            for call in calls {
                self.attempted_calls.remove(&(key.clone(), call.clone()));
                session.force.insert(call.clone());
                session.stale.insert(call, grew);
            }
        }
    }

    /// Marks one call to be read again because the view of its pin grew,
    /// for a reader that follows the call itself rather than the shown
    /// chat (`alfonso_core::panes::call_dialog::page::refresh`). Unlike
    /// [`Self::reread_records`], it marks the call whether or not a record
    /// is held yet: a records read already on its way was asked under the
    /// older view, so even the first reply may need reinterpreting.
    pub fn reread(&mut self, key: &Key, call: &str) {
        let grew = Sent(self.sent);
        self.sessions
            .entry(key.clone())
            .or_default()
            .stale
            .insert(call.into(), grew);
    }

    /// A closed watch requires a read even before its replacement listens.
    pub fn watch_ended(&mut self, key: &Key) {
        self.watch_notice(key, Notice::Calls(Vec::new()));
    }

    /// Marks due reads in flight. The attempted sets avoid a failed read
    /// spinning; a fresh draw or watch notice supplies the next opportunity.
    pub fn due(&mut self, now: u64) -> Vec<Read> {
        // A notice received during a read must survive until it lands: the
        // read may have captured its snapshot before the watch listened.
        let pending_pins: HashSet<_> = self
            .pending
            .keys()
            .filter_map(|read| match read {
                Read::Views(pins, _) => Some(pins.iter().cloned()),
                _ => None,
            })
            .flatten()
            .collect();
        let pending_calls: HashSet<_> = self
            .pending
            .keys()
            .flat_map(|read| match read {
                Read::Records(key, calls) => calls
                    .iter()
                    .map(|call| (key.clone(), call.clone()))
                    .collect(),
                _ => Vec::new(),
            })
            .collect();
        let pins: BTreeSet<_> = self
            .sessions
            .values()
            .flat_map(|s| {
                s.calls
                    .values()
                    .filter(|_| s.shown.is_some())
                    .map(|c| &c.pin)
                    .chain(&s.notice_pins)
            })
            .cloned()
            .chain(self.dirty.iter().cloned())
            .collect();
        let pins: Vec<_> = pins
            .into_iter()
            .filter(|pin| {
                (!self.views.contains_key(pin) || self.dirty.contains(pin))
                    && !self.attempted_pins.contains(pin)
                    && !pending_pins.contains(pin)
            })
            .collect();
        let mut due = Vec::new();
        for chunk in pins.chunks(MAX_PINS) {
            let held = chunk
                .iter()
                .filter_map(|pin| match self.views.get(pin) {
                    Some(PinView::View(view)) => Some((pin.clone(), view.template_revision)),
                    _ => None,
                })
                .collect();
            self.attempted_pins.extend(chunk.iter().cloned());
            for pin in chunk {
                self.dirty.remove(pin);
            }
            due.push(Read::Views(chunk.to_vec(), held));
        }
        let digests: BTreeSet<_> = self
            .views
            .values()
            .filter_map(|v| match v {
                PinView::View(v) => Some(v),
                _ => None,
            })
            .flat_map(|v| v.row.iter().chain(v.page.iter()).cloned())
            .collect();
        // The driver reads one template at a time. Queue notice rows ahead of
        // optional pages so a slow page read cannot block its own card.
        let notice_rows: BTreeSet<_> = self
            .views
            .iter()
            .filter_map(|(pin, answer)| {
                if let PinView::View(view) = answer
                    && view_writer(pin).is_some()
                {
                    view.row.as_ref()
                } else {
                    None
                }
            })
            .collect();
        for digest in digests
            .iter()
            .filter(|digest| notice_rows.contains(digest))
            .chain(
                digests
                    .iter()
                    .filter(|digest| !notice_rows.contains(digest)),
            )
        {
            if !self.templates.contains_key(digest)
                && !self.unsupported_templates.contains(digest)
                && self.attempted_templates.insert(digest.clone())
            {
                due.push(Read::Template(digest.clone()));
            }
        }
        for (key, session) in &mut self.sessions {
            for call in &session.opened {
                if !session.details.contains_key(call)
                    && self.attempted_details.insert((key.clone(), call.clone()))
                {
                    due.push(Read::Detail(key.clone(), call.clone()));
                }
            }
            if session.shown.is_none() {
                continue;
            }
            let calls: Vec<_> = session
                .calls
                .values()
                .filter(|call| {
                    matches!(self.views.get(&call.pin), Some(PinView::View(_)))
                        && (!session.records.contains_key(&call.key)
                            || session.force.contains(&call.key)
                            || session.stale.contains_key(&call.key))
                        && (session.force.contains(&call.key)
                            || inside_window(call.finished_at_ms, session.loading_window_ms, now))
                        && !self
                            .attempted_calls
                            .contains(&(key.clone(), call.key.clone()))
                        && !pending_calls.contains(&(key.clone(), call.key.clone()))
                })
                .map(|call| call.key.clone())
                .collect();
            for chunk in calls.chunks(MAX_CALLS) {
                for call in chunk {
                    self.attempted_calls.insert((key.clone(), call.clone()));
                    session.force.remove(call);
                }
                due.push(Read::Records(key.clone(), chunk.to_vec()));
            }
        }
        due.retain(|read| {
            if self.pending.contains_key(read) {
                return false;
            }
            self.sent += 1;
            self.pending.insert(read.clone(), Sent(self.sent));
            true
        });
        due
    }

    /// Bad entries are reported separately, so a single provider's malformed
    /// row cannot discard other providers' valid data. Failure changes no data.
    pub fn landed(&mut self, read: &Read, result: Result<Vec<u8>, String>) -> Vec<String> {
        match result {
            Ok(bytes) => self.land_bytes(read, Ok(&bytes)),
            Err(error) => self.land_bytes(read, Err(error)),
        }
    }

    pub fn land_bytes(&mut self, read: &Read, result: Result<&[u8], String>) -> Vec<String> {
        // A read this display did not hand out counts as sent when it lands.
        let sent = match self.pending.get(read) {
            Some(sent) => *sent,
            None => self.sending(),
        };
        self.land_sent(read, sent, result)
    }

    /// Lands the reply to a read numbered by [`Self::sending`]. A records
    /// reply sent before the one whose start is held cannot replace it.
    pub fn land_sent(
        &mut self,
        read: &Read,
        sent: Sent,
        result: Result<&[u8], String>,
    ) -> Vec<String> {
        self.pending.remove(read);
        let result = result.map_err(Failure::Unreadable).and_then(|bytes| {
            match read {
                Read::Views(pins, _) => {
                    let rows = views(bytes)?;
                    for (pin, answer) in rows.values {
                        if !pins.contains(&pin) {
                            continue;
                        }
                        match answer {
                            ViewAnswer::Unavailable => {
                                self.views.remove(&pin);
                            }
                            ViewAnswer::Kept(value) => {
                                let (older, grew) = match (self.views.get(&pin), &value) {
                                    (Some(PinView::View(old)), PinView::View(new)) => (
                                        old.template_revision > new.template_revision,
                                        new.template_revision > old.template_revision,
                                    ),
                                    _ => (false, false),
                                };
                                if !older {
                                    self.views.insert(pin.clone(), value);
                                }
                                if grew {
                                    self.reread_records(&pin);
                                }
                            }
                        }
                    }
                    Ok(rows.skipped)
                }
                Read::Template(digest) => {
                    let value = match template(bytes, digest) {
                        Ok(value) => value,
                        Err(failure) => {
                            if matches!(failure, Failure::Unsupported(_)) {
                                self.unsupported_templates.insert(digest.clone());
                            }
                            return Err(failure);
                        }
                    };
                    self.templates.entry(digest.clone()).or_insert(value);
                    Ok(Vec::new())
                }
                Read::Records(key, calls) => {
                    let records = records(bytes)?;
                    let session = self.sessions.entry(key.clone()).or_default();
                    session.loading_window_ms = Some(records.loading_window_ms);
                    for (call, value) in records.calls.values {
                        if !calls.contains(&call) {
                            continue;
                        }
                        let was_available = session.records.get(&call).is_some_and(|r| r.detail);
                        // Only a new view can reinterpret an existing member,
                        // and only through a read sent after the view grew.
                        let stale = session.stale.get(&call).is_some_and(|grew| sent > *grew);
                        if stale {
                            session.stale.remove(&call);
                        }
                        let taken = match session.records.get_mut(&call) {
                            Some(record) if stale => {
                                record.refresh(value);
                                true
                            }
                            Some(record) => record.extend(value),
                            None => {
                                session.records.insert(call.clone(), value);
                                true
                            }
                        };
                        if session.records[&call].record.is_some() {
                            // A record replaces the start for good, however
                            // late a reply still serving the start lands.
                            session.starts.remove(&call);
                        } else if taken
                            && let Some(start) = records.starts.get(&call)
                            && session
                                .starts
                                .get(&call)
                                .is_none_or(|(held, _)| *held < sent)
                        {
                            session.starts.insert(call.clone(), (sent, start.clone()));
                        }
                        if !was_available
                            && session.records[&call].detail
                            && session.opened.contains(&call)
                        {
                            self.attempted_details.remove(&(key.clone(), call));
                        }
                    }
                    Ok(records.calls.skipped)
                }
                Read::Detail(key, call) => {
                    let reply = detail_reply(bytes)?;
                    let session = self.sessions.entry(key.clone()).or_default();
                    // A reply saying no detail is kept never takes a final
                    // detail away.
                    if !(reply.detail.is_null() && session.final_detail(call)) {
                        session.details.insert(call.clone(), reply.detail);
                    }
                    if session.final_detail(call) {
                        // A final detail replaces live output for good,
                        // however late a reply still serving it lands.
                        session.lives.remove(call);
                    } else if let Some(live) = reply.live
                        && session
                            .lives
                            .get(call)
                            .and_then(live_seq)
                            .is_none_or(|held| live_seq(&live) > Some(held))
                    {
                        // Each snapshot is whole: a newer one replaces the
                        // last, and an older or equal one is dropped.
                        session.lives.insert(call.clone(), live);
                    }
                    Ok(Vec::new())
                }
            }
        });
        result.unwrap_or_else(|error| {
            if let Read::Views(pins, _) = read {
                self.dirty.extend(pins.iter().cloned());
            }
            if let Read::Template(digest) = read
                && self.views.iter().any(|(pin, answer)| {
                    view_writer(pin).is_some()
                        && matches!(answer, PinView::View(view)
                        if view.row.as_ref() == Some(digest) || view.page.as_ref() == Some(digest))
                })
                && !self.notice_read_errors.insert(digest.clone())
            {
                return Vec::new();
            }
            vec![format!("{read:?}: {error:?}")]
        })
    }
}

fn inside_window(finished: Option<u64>, window: Option<u64>, now: u64) -> bool {
    match (finished, window) {
        (Some(finished), Some(window)) => now.saturating_sub(finished) < window,
        _ => true,
    }
}

/// A missing Slot never evaluates its children. Its path indexes into the
/// evaluated tree, allowing a renderer to keep the provider's reserved box.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Slot {
    pub path: Vec<usize>,
    pub state: SlotState,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SlotState {
    Loading,
    NotKept,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Display {
    Plain,
    Rich { tree: lang::Tree, slots: Vec<Slot> },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NoticeDisplay {
    Reading,
    Folded,
    Rich { row: lang::Tree, page: NoticePage },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NoticePage {
    Reading,
    None,
    Some(lang::Tree),
}

/// The tree is returned unmodified, including waiting slots. Slot status
/// is separate because loading expires without changing the provider's tree.
pub fn evaluate(
    template: &Template,
    input: Value,
    view: Value,
    fields: Vec<String>,
    now: u64,
    zone: &str,
) -> Result<lang::Tree, String> {
    let context = template_context(template, input, view, fields);
    evaluate_in(template, &context, now, zone)
}

fn evaluate_in(
    template: &Template,
    context: &CheckContext,
    now: u64,
    zone: &str,
) -> Result<lang::Tree, String> {
    let host = HostValues {
        now: lang::Decimal::from_integer(i128::from(now)).map_err(|e| format!("{e:?}"))?,
        zone: zone.into(),
        ..HostValues::default()
    };
    let evaluated = lang::evaluate_template(template.source.as_bytes(), context, &host)
        .map_err(|e| format!("{e:?}"))?;
    evaluated
        .tree
        .ok_or_else(|| format!("template evaluation aborted: {:?}", evaluated.abort))
}

fn template_context(
    template: &Template,
    input: Value,
    view: Value,
    fields: Vec<String>,
) -> CheckContext {
    let mut context = CheckContext::new(template.profile);
    context.catalog = CatalogVersion::Tool1_1;
    context.execution_dialect = template.execution_dialect.clone();
    // Occipital checked the document against the real schemas before serving
    // its digest. A host projection here accepts any value, including null.
    let schema = lang::Schema::default();
    context.tool = Some(ToolInputs {
        input: HostProjection {
            value: input,
            schema: schema.clone(),
        },
        view: HostProjection {
            value: view,
            schema,
        },
        truncated: !fields.is_empty(),
        truncated_fields: fields,
    });
    context
}

impl ToolDisplay {
    /// Evaluates either a message's notice record or one that rode a tool
    /// result. Its original text remains the fallback until a row is ready.
    pub fn notice_card(
        &self,
        record: Option<&NoticeRecord>,
        now: u64,
        zone: &str,
    ) -> NoticeDisplay {
        let Some((record, pin)) = record.and_then(|record| Some((record, record.pin()?))) else {
            return NoticeDisplay::Folded;
        };
        let view = match self.views.get(pin) {
            Some(PinView::View(view)) if view.provider == record.sender => view,
            None if !self.attempted_pins.contains(pin)
                || self.pending.keys().any(
                    |read| matches!(read, Read::Views(pins, _) if pins.iter().any(|p| p == pin)),
                ) =>
            {
                return NoticeDisplay::Reading;
            }
            _ => return NoticeDisplay::Folded,
        };
        match self.notice_tree(
            record,
            view.row.as_deref(),
            lang::Profile::ToolRow,
            now,
            zone,
        ) {
            NoticePage::Reading => NoticeDisplay::Reading,
            NoticePage::None => NoticeDisplay::Folded,
            NoticePage::Some(row) => NoticeDisplay::Rich {
                row,
                page: self.notice_tree(
                    record,
                    view.page.as_deref(),
                    lang::Profile::ToolPage,
                    now,
                    zone,
                ),
            },
        }
    }

    fn notice_tree(
        &self,
        record: &NoticeRecord,
        digest: Option<&str>,
        profile: lang::Profile,
        now: u64,
        zone: &str,
    ) -> NoticePage {
        let Some(digest) = digest else {
            return NoticePage::None;
        };
        let Some(template) = self.templates.get(digest) else {
            // No read is coming for a template this build cannot draw, so the
            // notice must not wait for one.
            if self.unsupported_templates.contains(digest) {
                return NoticePage::None;
            }
            return if !self.attempted_templates.contains(digest)
                || self
                    .pending
                    .keys()
                    .any(|read| matches!(read, Read::Template(pending) if pending == digest))
            {
                NoticePage::Reading
            } else {
                NoticePage::None
            };
        };
        // A notice is not a tool call. Only its own input supplies facts;
        // the other bindings have the fixed values Occipital checked with.
        let mut view = json!({
            "call": {"phase": "answered", "startedAtMs": null, "finishedAtMs": null,
                     "isError": null, "outputBytes": null, "unanswered": null},
            "record": null,
            "completion": null,
        });
        if profile == lang::Profile::ToolPage {
            view["detail"] = Value::Null;
            view["output"] = Value::Null;
        }
        let tree = if template.profile == profile {
            // Notices share the tool profiles, but the registry checks them
            // as notices. A notice need not start with a tool header.
            let mut context = template_context(template, record.data.clone(), view, Vec::new());
            context.notice = true;
            evaluate_in(template, &context, now, zone)
        } else {
            Err("template profile does not match the view".into())
        };
        match tree {
            Ok(tree) => NoticePage::Some(tree),
            Err(error) => {
                if self.notice_eval_errors.borrow_mut().insert(digest.into()) {
                    crate::log_line!("notice view: {digest}: {error}");
                }
                NoticePage::None
            }
        }
    }

    pub fn row(&self, key: &Key, call: &Call, now: u64, zone: &str) -> Display {
        self.display(key, call, DisplayFor::Row, now, zone)
    }

    /// `exact` comes from the existing ordinal transcript read. While it
    /// waits, bounded input keeps its truncation metadata and output is null.
    /// The exact read replaces the input, never just its truncation flag.
    pub fn page(
        &self,
        key: &Key,
        call: &Call,
        exact: Option<&ExactMessage>,
        now: u64,
        zone: &str,
    ) -> Display {
        self.display(
            key,
            call,
            DisplayFor::Page { exact, reads: None },
            now,
            zone,
        )
    }

    /// Projects reads only if the opening is for the current stored call and
    /// its current template. A late exact read must not mix two messages.
    pub fn page_with_reads(
        &self,
        key: &Key,
        call: &Call,
        exact: Option<&ExactMessage>,
        reads: (&Message, &page_reads::Opening),
        now: u64,
        zone: &str,
    ) -> Display {
        self.display(
            key,
            call,
            DisplayFor::Page {
                exact,
                reads: Some(reads),
            },
            now,
            zone,
        )
    }

    fn display(
        &self,
        key: &Key,
        call: &Call,
        target: DisplayFor<'_>,
        now: u64,
        zone: &str,
    ) -> Display {
        let Some(PinView::View(view)) = self.views.get(&call.pin) else {
            return Display::Plain;
        };
        let page = matches!(target, DisplayFor::Page { .. });
        let digest = if page { &view.page } else { &view.row };
        let Some(template) = digest.as_ref().and_then(|d| self.templates.get(d)) else {
            return Display::Plain;
        };
        if template.profile
            != if page {
                lang::Profile::ToolPage
            } else {
                lang::Profile::ToolRow
            }
        {
            return Display::Plain;
        }
        let record = self.record(key, &call.key);
        // The start record is offered beside the record until the call has
        // one. Live output is for the page alone: a row never shows it.
        let mut values = json!({"call": call.facts, "record": record.and_then(|r| r.record.as_ref()), "completion": record.and_then(|r| r.completion.as_ref()), "start": self.kept_start(key, &call.key)});
        let mut input = Value::Object(call.input.clone());
        let mut fields = call.truncated_fields.clone();
        if let DisplayFor::Page { exact, reads } = target {
            let part = exact.and_then(|exact| exact.message.keyed_tool(&call.key));
            values["output"] = Value::Null;
            values["media"] = Value::Array(Vec::new());
            if let Some(Part::Tool {
                arguments,
                input: whole_input,
                input_truncated_fields,
                arguments_truncated,
                content,
                media,
                ..
            }) = part
            {
                let full = if !arguments_truncated {
                    arguments
                        .as_ref()
                        .and_then(|args| serde_json::from_str::<Value>(args).ok())
                } else {
                    None
                }
                .or_else(|| {
                    input_truncated_fields
                        .is_empty()
                        .then(|| whole_input.clone().map(|input| Value::Object(*input)))
                        .flatten()
                });
                if let Some(value @ Value::Object(_)) = full {
                    input = value;
                    fields.clear();
                }
                if exact.is_some_and(|e| e.unavailable.is_none()) {
                    values["output"] = json!(content);
                    values["media"] = Value::Array(media.iter().map(page_file).collect());
                }
            }
            values["detail"] = self
                .kept_detail(key, &call.key)
                .cloned()
                .unwrap_or(Value::Null);
            values["live"] = json!(self.kept_live(key, &call.key));
            if let Some((stored, opening)) = reads
                && exact.is_none_or(|e| e.message.message_id == stored.message_id)
                && let Some(reads) = opening.values_for(key, call, stored, view)
            {
                values["reads"] = Value::Object(reads.clone());
            }
        }
        match evaluate(template, input, values, fields, now, zone) {
            Ok(tree) => {
                let window = self.sessions.get(key).and_then(|s| s.loading_window_ms);
                let state = if inside_window(call.finished_at_ms, window, now) {
                    SlotState::Loading
                } else {
                    SlotState::NotKept
                };
                let mut slots = Vec::new();
                collect_slots(&tree.blocks, &mut Vec::new(), state, &mut slots);
                Display::Rich { tree, slots }
            }
            Err(error) => {
                crate::log_line!("tool display: {}: {error}", call.key);
                Display::Plain
            }
        }
    }
}

enum DisplayFor<'a> {
    Row,
    Page {
        exact: Option<&'a ExactMessage>,
        reads: Option<(&'a Message, &'a page_reads::Opening)>,
    },
}

fn collect_slots(
    nodes: &[lang::TreeNode],
    path: &mut Vec<usize>,
    state: SlotState,
    slots: &mut Vec<Slot>,
) {
    for (index, node) in nodes.iter().enumerate() {
        path.push(index);
        match node {
            lang::TreeNode::Component {
                name,
                props,
                children,
                ..
            } => {
                if name.as_str() == "Slot"
                    && props.iter().any(|(name, value)| {
                        name.as_str() == "waiting"
                            && matches!(value, lang::TreeValue::Boolean(true))
                    })
                {
                    slots.push(Slot {
                        path: path.clone(),
                        state,
                    });
                }
                collect_slots(children, path, state, slots);
            }
            lang::TreeNode::Markdown { children, .. } => {
                collect_slots(children, path, state, slots)
            }
            _ => {}
        }
        path.pop();
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
#[path = "tool_display/notice_records_tests.rs"]
mod notice_records_tests;

#[cfg(test)]
#[path = "tool_display/live_tests.rs"]
mod live_tests;

#[cfg(test)]
#[path = "tool_display/accepted_tests.rs"]
mod accepted_tests;
