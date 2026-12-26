//! Provider-owned tool displays: immutable records and verified templates,
//! with read demand independent of a window or transport.

use std::collections::{BTreeMap, HashSet};

use occipital_lang::{
    self as lang, CatalogVersion, CheckContext, HostProjection, HostValues, ToolInputs,
};
use occipital_registry::{canon::canonicalize, digest::sha256_digest};
use serde::Deserialize;
use serde_json::{Value, json};

use super::quick_chat::listed_session;
use super::{
    Op, call_options,
    conn::Conn,
    transcript::{ExactMessage, Key, Message, Part, ToolFile},
};

mod accepted;
pub mod page_reads;
pub use accepted::{NO_DETAIL, names_a_detail, records_over};

pub use alfonso_chat::tool_display::*;

pub const MAX_PINS: usize = 64;

pub fn detail(bytes: &[u8]) -> Result<Value, Failure> {
    // An empty success explicitly says no detail is kept.
    Ok(body(bytes)?.get("detail").cloned().unwrap_or(Value::Null))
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

/// The harness is omitted for Broca, as it is in the read of one message.
fn chat_params(key: &Key) -> Value {
    let mut params = json!({"session": listed_session(key)});
    if key.0 != "broca" {
        params["harness"] = key.0.clone().into();
    }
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

pub fn detail_params(key: &Key, call: &str) -> Value {
    let mut params = chat_params(key);
    params["callKey"] = call.into();
    params
}

/// What the dialog of a call holds, one answer each. Its records come with the call's
/// entry in the chat's list and are never asked for. They are named here because one
/// window keeps them for the next beside the answers.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Read {
    Views(Vec<String>, BTreeMap<String, u64>),
    Template(String),
    Records(Key, Vec<String>),
    Detail(Key, String),
}

impl Read {
    pub async fn fetch(&self, conn: &Conn) -> Result<Vec<u8>, String> {
        let Some((op, params)) = self.request() else {
            return Err("a call\u{2019}s records come with its chat".into());
        };
        conn.call(op, &params, call_options())
            .await
            .map_err(|error| super::out_of_reach("occipital", &error))
    }

    /// None for what is never asked for.
    pub fn request(&self) -> Option<(Op, Value)> {
        Some(match self {
            Self::Views(pins, held) => (
                Op::OccipitalToolViews,
                views_params(pins, held).expect("bounded pins"),
            ),
            Self::Template(digest) => (Op::OccipitalToolTemplate, json!({"digest": digest})),
            Self::Records(..) => return None,
            Self::Detail(key, call) => (Op::OccipitalToolDetail, detail_params(key, call)),
        })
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
    records: BTreeMap<String, Record>,
    /// Each call's detail, with when the read that served it was sent.
    details: BTreeMap<String, (Sent, Value)>,
    /// When the call's record settled: a detail that was read before isn't final.
    settled: BTreeMap<String, Sent>,
    loading_window_ms: Option<u64>,
    /// Each call's start record, with when the read that served it was sent.
    /// It stands in only until the call has a record of its own.
    starts: BTreeMap<String, (Sent, Value)>,
}

/// When a read was sent, as a number that grows with each read. A reply can
/// land after the reply to a read sent later; this tells the two apart.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Sent(u64);

/// How long after a call's end Chat Views says that its record can still come
/// (`loadingWindowMs` in its replies). The chat's list doesn't say it.
const LOADING_WINDOW_MS: u64 = 5_000;

/// Everything the app keeps. A missing pin differs from a known unknown pin;
/// an absent record differs from a served record with null fields.
#[derive(Default)]
pub struct ToolDisplay {
    pub views: BTreeMap<String, PinView>,
    templates: BTreeMap<String, Template>,
    sessions: BTreeMap<Key, Session>,
    /// Templates that arrived and are written for a catalog or profile this
    /// build does not draw. A digest names exact bytes, so asking again can
    /// only bring the same answer; they are never asked for again.
    unsupported_templates: HashSet<String>,
    /// The number the last read sent was given.
    sent: u64,
}

impl ToolDisplay {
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
    /// Tells which window has the newer view of a call.
    pub fn view_revision(&self, pin: &str) -> Option<u64> {
        match self.pin(pin)? {
            PinView::View(view) => Some(view.template_revision),
            PinView::Unknown => None,
        }
    }
    pub fn kept_detail(&self, session: &Key, call: &str) -> Option<&Value> {
        let (_, detail) = self.sessions.get(session)?.details.get(call)?;
        Some(detail)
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
    /// Takes the number of a read about to be sent, for [`Self::land_sent`].
    pub fn sending(&mut self) -> Sent {
        self.sent += 1;
        Sent(self.sent)
    }

    /// Takes what a call's entry in the chat's list says of it: its record, or
    /// its start record until it has one, and whether there is a detail. The list
    /// always has the newest, so it stands over what is held, and a member
    /// it doesn't have takes none away. True when something is different.
    pub fn land_entry(&mut self, key: &Key, call: &str, (record, start): EntryRecords) -> bool {
        let now = Sent(self.sent);
        let session = self.sessions.entry(key.clone()).or_default();
        session.loading_window_ms.get_or_insert(LOADING_WINDOW_MS);
        let held = session.records.get(call);
        let mut new = held.cloned().unwrap_or(Record {
            record: None,
            completion: None,
            detail: false,
        });
        new.refresh(record);
        let mut changed = held != Some(&new);
        if new.record.is_some() {
            changed |= session.starts.remove(call).is_some();
        } else if let Some(start) = start {
            let was = session.starts.insert(call.into(), (now, start));
            changed |= was.map(|(_, start)| start).as_ref()
                != session.starts.get(call).map(|(_, start)| start);
        }
        if new.settled() {
            session.settled.entry(call.into()).or_insert(now);
        }
        session.records.insert(call.into(), new);
        changed
    }

    /// Takes a recorded reply with the records of several calls, each as the call's
    /// entry has them.
    #[cfg(any(test, feature = "test-support"))]
    pub fn land_records(&mut self, key: &Key, bytes: &[u8]) -> Vec<String> {
        let mut records = records(bytes).expect("a reply with records");
        for (call, record) in records.calls.values {
            let start = records.starts.remove(&call);
            self.land_entry(key, &call, (record, start));
        }
        records.calls.skipped
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn landed(&mut self, read: &Read, result: Result<Vec<u8>, String>) -> Vec<String> {
        match result {
            Ok(bytes) => self.land_bytes(read, Ok(&bytes)),
            Err(error) => self.land_bytes(read, Err(error)),
        }
    }

    /// Takes the reply to a read that is sent only now. Bad entries are reported
    /// separately, so a single provider's malformed row cannot discard other
    /// providers' valid data. Failure changes no data.
    pub fn land_bytes(&mut self, read: &Read, result: Result<&[u8], String>) -> Vec<String> {
        let sent = self.sending();
        self.land_sent(read, sent, result)
    }

    /// Lands the reply to a read numbered by [`Self::sending`].
    pub fn land_sent(
        &mut self,
        read: &Read,
        sent: Sent,
        result: Result<&[u8], String>,
    ) -> Vec<String> {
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
                                let older = matches!(
                                    (self.views.get(&pin), &value),
                                    (Some(PinView::View(old)), PinView::View(new))
                                        if old.template_revision > new.template_revision
                                );
                                if !older {
                                    self.views.insert(pin, value);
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
                Read::Records(..) => Err(Failure::Unreadable(
                    "the call\u{2019}s entry has its records".into(),
                )),
                Read::Detail(key, call) => {
                    let detail = detail(bytes)?;
                    let session = self.sessions.entry(key.clone()).or_default();
                    // An answer to an earlier read, or one saying that no detail is
                    // kept, never takes a newer detail away.
                    let stays = session.details.get(call).is_some_and(|(held, kept)| {
                        *held > sent || detail.is_null() && !kept.is_null()
                    });
                    if !stays {
                        session.details.insert(call.clone(), (sent, detail));
                    }
                    Ok(Vec::new())
                }
            }
        });
        result.unwrap_or_else(|error| vec![format!("{read:?}: {error:?}")])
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
    let host = HostValues {
        now: lang::Decimal::from_integer(i128::from(now)).map_err(|e| format!("{e:?}"))?,
        zone: zone.into(),
        ..HostValues::default()
    };
    let evaluated = lang::evaluate_template(template.source.as_bytes(), &context, &host)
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
        // one.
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
            // Published templates name it. Nobody ever wrote one, so it is
            // always null, and such a template finds nothing instead of failing.
            values["live"] = Value::Null;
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
#[path = "tool_display/start_tests.rs"]
mod start_tests;

#[cfg(test)]
#[path = "tool_display/accepted_tests.rs"]
mod accepted_tests;
