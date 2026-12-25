//! In-memory answers for the call reader, shared by all windows.

use std::{collections::VecDeque, sync::Arc};

use serde_json::Value;

use crate::{
    context_parts::Part as Context,
    wire::{
        tool_display::{self, PinView, Read, ViewAnswer},
        transcript::{ExactMessage, Key, Part},
    },
};

use super::{CallId, outcome};

// Keep a long stretch of nearby calls, but let unusually large outputs crowd
// out old calls instead of letting an afternoon of browsing grow without bound.
const CALLS: usize = 200;
const BYTES: usize = 32 * 1024 * 1024;

/// A provider key is stable across transcript updates. Older runners only
/// identify the call by its position in a message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CallKey {
    Provider(String),
    Part(CallId),
}

impl CallKey {
    pub fn of(id: &CallId, part: &Part) -> Self {
        match part {
            Part::Tool {
                call_key: Some(key),
                ..
            } => Self::Provider(key.to_string()),
            _ => Self::Part(id.clone()),
        }
    }
}

#[derive(Clone, Default)]
pub struct CallAnswer {
    pub exact: Option<(Arc<ExactMessage>, usize)>,
    /// The call's records and detail replies, each as what the reader
    /// settled on ([`crate::wire::tool_display::ToolDisplay::accepted`]),
    /// never as the body the wire brought.
    pub pages: Vec<(Read, Arc<[u8]>)>,
    /// False when any read needed for the view failed or was unavailable.
    pub complete: bool,
    /// The transcript can confirm a finished call even when the exact read
    /// failed. Its successful page replies can still be reused.
    pub ended: bool,
    /// The call's page was last seen while what it showed could still
    /// change: the call still ran, or the page held a start record or live
    /// output. The next open of the call checks its view past this cache
    /// once, and reads its records and detail again.
    pub provisional: bool,
    /// The pin of the call's view, for a provisional call: when the call is
    /// dropped from the cache, the views kept for this pin go with it, so
    /// the next open can't take a view this cache no longer knows to check.
    pub pin: Option<String>,
    /// The revision of the call's view its records reply was settled under.
    /// A view that grows can reinterpret a settled record, so where two
    /// windows kept different records, the one read under the newer view
    /// stands ([`Self::over`]).
    pub revision: Option<u64>,
}

impl CallAnswer {
    /// This answer, published after `held` for the same call. A window can
    /// publish late, behind what another window already kept, so nothing
    /// settled is taken back:
    ///
    /// - the records replies are joined member by member
    ///   ([`tool_display::records_over`]): a record or completion either
    ///   kept stays, a detail either says can be read stays readable, and
    ///   where the two differ the one settled under the newer view stands;
    /// - a final detail stands over a reply saying none is kept, in either
    ///   order, and that no detail is kept stands only beside records that
    ///   say none can be read;
    /// - an ended call's message is not replaced by a running one;
    /// - only a publication whose reads all answered can say the call no
    ///   longer changes; once its records and detail are both kept (only
    ///   settled ones are), it is not provisional at all.
    fn over(mut self, held: &CallAnswer) -> Self {
        let behind = held.ended && !self.ended;
        if self.exact.is_none() || behind && held.exact.is_some() {
            self.exact.clone_from(&held.exact);
        }
        self.ended |= held.ended;
        let records = |pages: &[(Read, Arc<[u8]>)]| {
            pages
                .iter()
                .any(|(read, _)| matches!(read, Read::Records(..)))
        };
        let later_revision = self.revision;
        self.revision = match (records(&self.pages), records(&held.pages)) {
            (true, false) => self.revision,
            (false, true) => held.revision,
            _ => self.revision.max(held.revision),
        };
        let earlier_newer = later_revision.unwrap_or(0) < held.revision.unwrap_or(0);
        for (read, kept) in &held.pages {
            let Some((_, bytes)) = self.pages.iter_mut().find(|(later, _)| later == read) else {
                self.pages.push((read.clone(), kept.clone()));
                continue;
            };
            match read {
                Read::Records(..) => {
                    if let Some(joined) = tool_display::records_over(bytes, kept, earlier_newer) {
                        *bytes = joined.into();
                    }
                }
                Read::Detail(..) if **bytes == *tool_display::NO_DETAIL => *bytes = kept.clone(),
                _ => {}
            }
        }
        let named: Vec<Read> = self
            .pages
            .iter()
            .filter_map(|(read, bytes)| match read {
                Read::Records(key, calls) => Some(
                    calls
                        .iter()
                        .filter(|call| tool_display::names_a_detail(bytes, call))
                        .map(|call| Read::Detail(key.clone(), call.clone())),
                ),
                _ => None,
            })
            .flatten()
            .collect();
        self.pages
            .retain(|(read, bytes)| **bytes != *tool_display::NO_DETAIL || !named.contains(read));
        let clears = self.complete;
        self.complete |= held.complete;
        if self.pin.is_none() {
            self.pin.clone_from(&held.pin);
        }
        let settled = records(&self.pages)
            && self
                .pages
                .iter()
                .any(|(read, _)| matches!(read, Read::Detail(..)));
        self.provisional = (self.provisional || !clears && held.provisional) && !settled;
        self
    }

    pub fn needs_refresh(&self, id: &CallId, part: &Part) -> bool {
        !self.exact.as_ref().map_or(self.ended, |(exact, _)| {
            exact.unavailable.is_none()
                && id
                    .in_whole(part, &exact.message)
                    .and_then(outcome)
                    .is_some_and(|outcome| !outcome.running)
        })
    }

    fn bytes(&self) -> usize {
        self.exact.as_ref().map_or(0, |(_, bytes)| *bytes)
            + self
                .pages
                .iter()
                .map(|(_, bytes)| bytes.len())
                .sum::<usize>()
    }
}

#[derive(Clone, PartialEq, Eq)]
enum Slot {
    Call(Key, CallKey),
    Views(Key, Read),
    Template(String),
    Context(Key),
}

/// A permit belongs to a background wire request, not to a neighbour. When
/// that neighbour is selected, the request continues without the permit.
pub struct ReadAhead(Arc<tokio::sync::Semaphore>);

impl Default for ReadAhead {
    fn default() -> Self {
        Self(Arc::new(tokio::sync::Semaphore::new(2)))
    }
}

impl ReadAhead {
    pub fn try_start(&self) -> Option<tokio::sync::OwnedSemaphorePermit> {
        self.0.clone().try_acquire_owned().ok()
    }
}

enum Answer {
    Call(CallAnswer),
    Bytes(Arc<[u8]>),
    /// A views answer, and what it says of each pin's view, read once when
    /// it is kept.
    Views(Arc<[u8]>, Vec<KeptView>),
    Context(Arc<Context>),
}

/// What a kept views answer says of one pin's view: its revision, and its
/// `summary`, the provider's rules for wording a call of it while it runs
/// ([`crate::wire::tool_display::View::summary`]). It lives and goes with
/// the answer it was read from.
struct KeptView {
    pin: String,
    revision: u64,
    summary: Option<Value>,
}

/// Each view `bytes`, a views answer, holds, by its pin.
fn pin_views(bytes: &[u8]) -> Vec<KeptView> {
    let Ok(rows) = tool_display::views(bytes) else {
        return Vec::new();
    };
    rows.values
        .into_iter()
        .filter_map(|(pin, answer)| match answer {
            ViewAnswer::Kept(PinView::View(view)) => Some(KeptView {
                pin,
                revision: view.template_revision,
                summary: view.summary.map(|summary| *summary),
            }),
            _ => None,
        })
        .collect()
}

pub struct Cache {
    entries: VecDeque<(Slot, Answer, usize)>,
    bytes: usize,
    calls: usize,
    max_bytes: usize,
    max_calls: usize,
    /// Rises with every answer kept or let go ([`Self::revision`]).
    changes: u64,
}

impl Default for Cache {
    fn default() -> Self {
        Self::bounded(CALLS, BYTES)
    }
}

impl Cache {
    fn bounded(max_calls: usize, max_bytes: usize) -> Self {
        Self {
            entries: VecDeque::new(),
            bytes: 0,
            calls: 0,
            max_calls,
            max_bytes,
            changes: 0,
        }
    }

    /// A number that rises whenever the cache keeps an answer or lets one
    /// go, and never when one is only looked up or used. While it stays
    /// the same, whatever was worked out from the cache still holds.
    pub fn revision(&self) -> u64 {
        self.changes
    }

    fn used(&mut self, slot: &Slot) -> Option<&Answer> {
        let index = self.entries.iter().position(|(key, _, _)| key == slot)?;
        let entry = self.entries.remove(index)?;
        self.entries.push_back(entry);
        self.entries.back().map(|(_, value, _)| value)
    }

    fn remove(&mut self, index: usize) -> Option<(Slot, Answer)> {
        let (slot, answer, bytes) = self.entries.remove(index)?;
        self.changes += 1;
        self.bytes -= bytes;
        self.calls -= usize::from(matches!(slot, Slot::Call(..)));
        Some((slot, answer))
    }

    /// Drops the entry at `index` to make room. A provisional call takes the
    /// chat's views of its pin with it ([`CallAnswer::pin`]).
    fn evict(&mut self, index: usize) {
        let Some((Slot::Call(chat, _), Answer::Call(answer))) = self.remove(index) else {
            return;
        };
        let Some(pin) = answer.pin.filter(|_| answer.provisional) else {
            return;
        };
        self.entries.retain(|(slot, _, _)| {
            !matches!(slot, Slot::Views(key, Read::Views(pins, _)) if *key == chat && pins.contains(&pin))
        });
        self.recount();
    }

    fn recount(&mut self) {
        self.changes += 1;
        self.bytes = self.entries.iter().map(|(_, _, bytes)| bytes).sum();
        self.calls = self
            .entries
            .iter()
            .filter(|(slot, _, _)| matches!(slot, Slot::Call(..)))
            .count();
    }

    fn insert(&mut self, slot: Slot, answer: Answer, bytes: usize) {
        // Charge room for keys and bookkeeping even for little wire answers.
        let bytes = bytes.saturating_add(256);
        if bytes > self.max_bytes {
            return;
        }
        if let Some(index) = self.entries.iter().position(|(key, _, _)| *key == slot) {
            self.remove(index);
        }
        self.bytes += bytes;
        self.changes += 1;
        self.calls += usize::from(matches!(slot, Slot::Call(..)));
        self.entries.push_back((slot, answer, bytes));
        while self.calls > self.max_calls {
            let oldest_call = self
                .entries
                .iter()
                .position(|(key, _, _)| matches!(key, Slot::Call(..)))
                .unwrap();
            self.evict(oldest_call);
        }
        while self.bytes > self.max_bytes || self.entries.len() > self.max_calls.saturating_mul(4) {
            self.evict(0);
        }
    }

    pub fn call(&mut self, chat: &Key, key: &CallKey) -> Option<CallAnswer> {
        match self.used(&Slot::Call(chat.clone(), key.clone()))? {
            Answer::Call(answer) => Some(answer.clone()),
            _ => None,
        }
    }

    /// A message sometimes contains several calls. Its whole read can serve
    /// each of them once its own part has been checked.
    pub fn exact(&mut self, chat: &Key, id: &str) -> Option<(Arc<ExactMessage>, usize)> {
        let slot =
            self.entries
                .iter()
                .rev()
                .find_map(|(slot, answer, _)| match (slot, answer) {
                    (Slot::Call(key, _), Answer::Call(answer)) if key == chat => answer
                        .exact
                        .as_ref()
                        .filter(|(exact, _)| exact.message.message_id == id)
                        .map(|_| slot.clone()),
                    _ => None,
                })?;
        match self.used(&slot)? {
            Answer::Call(answer) => answer.exact.clone(),
            _ => None,
        }
    }

    /// Keeps what a window publishes of a call, over what was kept of it
    /// before ([`CallAnswer::over`]).
    pub fn keep_call(&mut self, chat: &Key, key: CallKey, answer: CallAnswer) {
        let slot = Slot::Call(chat.clone(), key);
        let answer = match self.entries.iter().find(|(kept, _, _)| *kept == slot) {
            Some((_, Answer::Call(held), _)) => answer.over(held),
            _ => answer,
        };
        if answer.exact.is_some() || !answer.pages.is_empty() || answer.provisional {
            let bytes = answer.bytes();
            self.insert(slot, Answer::Call(answer), bytes);
        }
    }

    /// A views read is kept by its pins alone: a read that names the
    /// revisions already held asks the same question, and its answer is
    /// what the next open of a call on those pins wants.
    fn page_slot(chat: &Key, read: &Read) -> Option<Slot> {
        match read {
            Read::Views(pins, _) => Some(Slot::Views(
                chat.clone(),
                Read::Views(pins.clone(), Default::default()),
            )),
            Read::Template(digest) => Some(Slot::Template(digest.clone())),
            _ => None,
        }
    }

    pub fn page(&mut self, chat: &Key, read: &Read) -> Option<Arc<[u8]>> {
        match self.used(&Self::page_slot(chat, read)?)? {
            Answer::Bytes(bytes) | Answer::Views(bytes, _) => Some(bytes.clone()),
            _ => None,
        }
    }

    /// Keeps a views or template answer. A views answer that names an older
    /// revision of a pin than the one kept, from a window that read it
    /// before the view grew, does not replace it.
    pub fn keep_page(&mut self, chat: &Key, read: &Read, bytes: Arc<[u8]>) {
        let Some(slot) = Self::page_slot(chat, read) else {
            return;
        };
        let len = bytes.len();
        if !matches!(read, Read::Views(..)) {
            self.insert(slot, Answer::Bytes(bytes), len);
            return;
        }
        let views = pin_views(&bytes);
        if let Some((_, Answer::Views(_, kept), _)) =
            self.entries.iter().find(|(key, _, _)| *key == slot)
            && older_views(&views, kept)
        {
            return;
        }
        self.insert(slot, Answer::Views(bytes, views), len);
    }

    /// The newest revision of `pin`'s view that a views answer kept for
    /// `chat` holds, whether its read asked for that pin alone or with
    /// others, with the view's summary. Looking is not a use: asking on
    /// every poll leaves the order in which the cache lets answers go as it
    /// was. `None` when no answer kept for the chat holds a view of the pin,
    /// as once the answers holding it are forgotten or let go.
    pub fn summary(&self, chat: &Key, pin: &str) -> Option<(u64, Option<&Value>)> {
        self.entries
            .iter()
            .filter_map(|(slot, answer, _)| match (slot, answer) {
                (Slot::Views(key, _), Answer::Views(_, views)) if key == chat => {
                    views.iter().find(|view| view.pin == pin)
                }
                _ => None,
            })
            .max_by_key(|view| view.revision)
            .map(|view| (view.revision, view.summary.as_ref()))
    }

    /// The final record a window settled on for call `call` of `chat`, from
    /// the records reply kept for that call, and only while the call's kept
    /// whole message names the call under view pin `pin`: a record kept for
    /// a call its message names under another pin, or that no kept message
    /// names, is no record of it. A start record is never kept, so none is
    /// found here. Looking is not a use, as for [`Self::summary`].
    pub fn kept_record(&self, chat: &Key, call: &str, pin: &str) -> Option<Value> {
        let answer = self
            .entries
            .iter()
            .find_map(|(slot, answer, _)| match (slot, answer) {
                (Slot::Call(key, CallKey::Provider(kept)), Answer::Call(answer))
                    if key == chat && kept == call =>
                {
                    Some(answer)
                }
                _ => None,
            })?;
        let (exact, _) = answer.exact.as_ref()?;
        if !matches!(
            exact.message.keyed_tool(call),
            Some(Part::Tool { schema_pin: Some(named), .. }) if named == pin
        ) {
            return None;
        }
        let bytes = answer.pages.iter().find_map(|(read, bytes)| match read {
            Read::Records(key, calls) if key == chat && calls.iter().any(|one| one == call) => {
                Some(bytes)
            }
            _ => None,
        })?;
        let mut records = tool_display::records(bytes).ok()?;
        records.calls.values.remove(call)?.record
    }

    pub fn context(&mut self, chat: &Key) -> Option<Arc<Context>> {
        match self.used(&Slot::Context(chat.clone()))? {
            Answer::Context(context) => Some(context.clone()),
            _ => None,
        }
    }

    pub fn keep_context(&mut self, chat: &Key, context: Arc<Context>, bytes: usize) {
        self.insert(Slot::Context(chat.clone()), Answer::Context(context), bytes);
    }

    pub fn forget(&mut self, chat: &Key) {
        for i in (0..self.entries.len()).rev() {
            if matches!(&self.entries[i].0, Slot::Call(key, _) | Slot::Views(key, _) | Slot::Context(key) if key == chat)
            {
                self.remove(i);
            }
        }
    }
}

/// Whether the views `new` name an older revision of some pin than the
/// views `kept` do.
fn older_views(new: &[KeptView], kept: &[KeptView]) -> bool {
    new.iter().any(|new| {
        kept.iter()
            .any(|kept| kept.pin == new.pin && kept.revision > new.revision)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::panes::call_dialog::neighbours;
    use crate::wire::transcript::Message;
    use serde_json::json;

    fn key(call: &str) -> CallKey {
        CallKey::Provider(call.into())
    }

    fn message(id: &str, status: &str) -> Message {
        serde_json::from_value(json!({"messageId":id,"role":"assistant","parts":[{
            "type":"tool","tool":"read","callKey":id,"status":status
        }]}))
        .unwrap()
    }

    fn held(id: &str, status: &str, bytes: usize) -> CallAnswer {
        CallAnswer {
            exact: Some((
                Arc::new(ExactMessage {
                    message: message(id, status),
                    unavailable: None,
                }),
                bytes,
            )),
            complete: true,
            ..CallAnswer::default()
        }
    }

    #[test]
    fn evicts_the_least_recently_used_call_at_the_call_bound() {
        let chat = ("opencode2".into(), "chat".into());
        let mut cache = Cache::bounded(2, 8192);
        cache.keep_call(&chat, key("one"), held("one", "completed", 100));
        cache.keep_call(&chat, key("two"), held("two", "completed", 100));
        assert!(cache.call(&chat, &key("one")).is_some());
        cache.keep_call(&chat, key("three"), held("three", "completed", 100));
        assert!(cache.call(&chat, &key("two")).is_none());
        assert!(cache.call(&chat, &key("one")).is_some());
    }

    #[test]
    fn templates_share_the_byte_bound_and_are_kept_once_by_digest() {
        let chat = ("opencode2".into(), "chat".into());
        let other = ("opencode2".into(), "other".into());
        let mut cache = Cache::bounded(4, 1024);
        let template = Read::Template("same digest".into());
        cache.keep_call(&chat, key("one"), held("one", "completed", 250));
        cache.keep_page(&chat, &template, Arc::from(vec![0; 250]));
        let same = cache.page(&chat, &template).unwrap();
        cache.keep_page(&other, &template, same);
        assert_eq!(cache.entries.len(), 2);
        cache.keep_call(&chat, key("two"), held("two", "completed", 250));
        assert!(cache.call(&chat, &key("one")).is_none());
        assert!(cache.page(&other, &template).is_some());
        assert!(cache.bytes <= 1024);
    }

    #[test]
    fn a_running_snapshot_is_refreshed_even_if_the_chat_now_says_done() {
        let id = CallId {
            message: "id".into(),
            part: 0,
        };
        let done = message("id", "completed");
        assert!(held("id", "running", 100).needs_refresh(&id, &done.parts[0]));
        assert!(!held("id", "completed", 100).needs_refresh(&id, &done.parts[0]));
        let page_only = CallAnswer {
            ended: true,
            ..CallAnswer::default()
        };
        assert!(!page_only.needs_refresh(&id, &done.parts[0]));
    }

    #[test]
    fn read_ahead_takes_nearest_calls_in_order_and_has_two_wire_permits() {
        let mut messages: Vec<_> = (0..5)
            .map(|i| message(&i.to_string(), "completed"))
            .collect();
        messages.insert(2, serde_json::from_value(json!({"messageId":"not-a-call","role":"user","parts":[{"type":"text","text":"hi"}]})).unwrap());
        let id = |i: u8| CallId {
            message: i.to_string(),
            part: 0,
        };
        assert_eq!(neighbours(&messages, &id(2)), [id(1), id(3), id(0), id(4)]);
        assert_eq!(neighbours(&messages, &id(0)), [id(1), id(2)]);
        let limit = ReadAhead::default();
        let one = limit.try_start().unwrap();
        let _two = limit.try_start().unwrap();
        assert!(limit.try_start().is_none());
        drop(one);
        assert!(limit.try_start().is_some());
    }

    fn views(pin: &str, revision: u64) -> Arc<[u8]> {
        let reply = json!({"result":{"views":{pin:{"provider":"aft","recordSchema":{},
            "reads":[],"templateRevision":revision,"page":"sha256:page"}}}});
        Arc::from(serde_json::to_vec(&reply).unwrap())
    }

    fn revision(bytes: &[u8]) -> u64 {
        let reply: serde_json::Value = serde_json::from_slice(bytes).unwrap();
        let views = reply["result"]["views"].as_object().unwrap();
        views.values().next().unwrap()["templateRevision"]
            .as_u64()
            .unwrap()
    }

    fn page_read(chat: &Key, call: &str) -> (Read, Arc<[u8]>) {
        (
            Read::Detail(chat.clone(), call.into()),
            Arc::from(b"{}".as_slice()),
        )
    }

    #[test]
    fn views_are_kept_by_pin_and_an_older_revision_never_replaces_a_newer() {
        let chat = ("broca".into(), "chat".into());
        let plain = Read::Views(vec!["pin".into()], Default::default());
        let checked = Read::Views(vec!["pin".into()], [("pin".into(), 1)].into());
        let mut cache = Cache::default();
        cache.keep_page(&chat, &plain, views("pin", 1));
        // The answer to a check that named the held revision serves the
        // next plain open.
        cache.keep_page(&chat, &checked, views("pin", 2));
        assert_eq!(revision(&cache.page(&chat, &plain).unwrap()), 2);
        assert_eq!(revision(&cache.page(&chat, &checked).unwrap()), 2);
        // A window that read the view before it grew publishes too late.
        cache.keep_page(&chat, &plain, views("pin", 1));
        assert_eq!(revision(&cache.page(&chat, &plain).unwrap()), 2);
        assert_eq!(cache.entries.len(), 1);
    }

    #[test]
    fn a_late_publish_never_takes_back_what_was_kept() {
        let chat = ("broca".into(), "chat".into());
        let mut done = held("one", "completed", 100);
        done.ended = true;
        done.pages = vec![
            (
                Read::Records(chat.clone(), vec!["one".into()]),
                Arc::from(b"{}".as_slice()),
            ),
            page_read(&chat, "one"),
        ];
        let mut cache = Cache::default();
        cache.keep_call(&chat, key("one"), done);

        // A window still showing the call as it ran publishes after.
        let behind = CallAnswer {
            provisional: true,
            pin: Some("pin".into()),
            ..held("one", "running", 100)
        };
        cache.keep_call(&chat, key("one"), behind);
        let kept = cache.call(&chat, &key("one")).unwrap();
        assert!(kept.ended && !kept.provisional);
        let id = CallId {
            message: "one".into(),
            part: 0,
        };
        assert!(
            !kept.needs_refresh(&id, &message("one", "completed").parts[0]),
            "the ended message stays"
        );
        assert_eq!(kept.pages.len(), 2);

        // A call not settled yet stays provisional, and a publish with no
        // message keeps the one held.
        cache.keep_call(
            &chat,
            key("two"),
            CallAnswer {
                provisional: true,
                pin: Some("pin".into()),
                ..held("two", "running", 100)
            },
        );
        cache.keep_call(
            &chat,
            key("two"),
            CallAnswer {
                provisional: true,
                pages: vec![page_read(&chat, "two")],
                ..CallAnswer::default()
            },
        );
        let kept = cache.call(&chat, &key("two")).unwrap();
        assert!(kept.provisional && kept.exact.is_some());
        assert_eq!(kept.pin.as_deref(), Some("pin"));

        // A window whose reads did not all answer can't say the call stopped
        // changing; one whose reads all did can.
        let running = || CallAnswer {
            provisional: true,
            ..held("three", "running", 100)
        };
        cache.keep_call(&chat, key("three"), running());
        let incomplete = CallAnswer {
            complete: false,
            ..held("three", "completed", 100)
        };
        cache.keep_call(&chat, key("three"), incomplete);
        assert!(cache.call(&chat, &key("three")).unwrap().provisional);
        cache.keep_call(&chat, key("three"), held("three", "completed", 100));
        assert!(!cache.call(&chat, &key("three")).unwrap().provisional);
    }

    #[test]
    fn a_provisional_call_dropped_from_the_cache_takes_its_pins_views() {
        let chat = ("broca".into(), "chat".into());
        let plain = |pin: &str| Read::Views(vec![pin.into()], Default::default());
        let mut cache = Cache::bounded(1, 1 << 20);
        cache.keep_page(&chat, &plain("running"), views("running", 1));
        cache.keep_page(&chat, &plain("done"), views("done", 1));
        cache.keep_call(
            &chat,
            key("one"),
            CallAnswer {
                provisional: true,
                pin: Some("running".into()),
                ..held("one", "running", 100)
            },
        );
        cache.keep_call(&chat, key("two"), held("two", "completed", 100));
        assert!(cache.call(&chat, &key("one")).is_none());
        // What the cache read of that view goes with it.
        assert_eq!(cache.summary(&chat, "running"), None);
        assert_eq!(cache.summary(&chat, "done"), Some((1, None)));
        assert!(
            cache.page(&chat, &plain("running")).is_none(),
            "a view the dropped call would have checked"
        );
        assert!(cache.page(&chat, &plain("done")).is_some());

        // A settled call that is dropped leaves its views.
        cache.keep_call(&chat, key("three"), held("three", "completed", 100));
        assert!(cache.page(&chat, &plain("done")).is_some());
        let bytes: usize = cache.entries.iter().map(|(_, _, bytes)| bytes).sum();
        assert_eq!((cache.bytes, cache.calls), (bytes, 1));
    }

    /// A views answer with each of `views`: a pin, its revision, and the
    /// words its summary gives a call of it while it runs.
    fn summarised(views: &[(&str, u64, &str)]) -> Arc<[u8]> {
        let mut all = serde_json::Map::new();
        for (pin, revision, now) in views {
            let summary = json!([{"kind": "command", "now": now, "verb": "Ran"}]);
            all.insert(
                (*pin).into(),
                json!({"provider": "aft", "recordSchema": {}, "reads": [],
                    "templateRevision": revision, "summary": summary}),
            );
        }
        Arc::from(serde_json::to_vec(&json!({"result": {"views": all}})).unwrap())
    }

    /// The revision of `pin`'s view the cache holds for `chat`, and the
    /// words of its summary.
    fn said(cache: &Cache, chat: &Key, pin: &str) -> Option<(u64, String)> {
        let (revision, summary) = cache.summary(chat, pin)?;
        Some((revision, summary?[0]["now"].as_str()?.to_owned()))
    }

    #[test]
    fn a_views_summary_is_found_by_its_chat_and_pin_whichever_read_brought_it() {
        let chat = ("broca".into(), "chat".into());
        let other = ("broca".into(), "other".into());
        let alone = Read::Views(vec!["p".into()], Default::default());
        let batch = Read::Views(vec!["p".into(), "q".into()], Default::default());
        let mut cache = Cache::default();
        cache.keep_page(&chat, &alone, summarised(&[("p", 1, "Running")]));
        assert_eq!(said(&cache, &chat, "p"), Some((1, "Running".into())));
        // A read of two pins brings a newer revision: it is the one found.
        let both = summarised(&[("p", 2, "Building"), ("q", 1, "Reading")]);
        cache.keep_page(&chat, &batch, both);
        assert_eq!(said(&cache, &chat, "p"), Some((2, "Building".into())));
        assert_eq!(said(&cache, &chat, "q"), Some((1, "Reading".into())));
        // A newer answer for the pin alone then wins over the batch's.
        cache.keep_page(&chat, &alone, summarised(&[("p", 3, "Compiling")]));
        assert_eq!(said(&cache, &chat, "p"), Some((3, "Compiling".into())));
        // An older one, published late, replaces nothing.
        cache.keep_page(&chat, &alone, summarised(&[("p", 1, "Running")]));
        assert_eq!(said(&cache, &chat, "p"), Some((3, "Compiling".into())));
        // Another chat's views are its own, and a view without a summary is
        // found with none.
        assert_eq!(said(&cache, &other, "p"), None);
        cache.keep_page(&other, &alone, views("p", 5));
        assert_eq!(cache.summary(&other, "p"), Some((5, None)));
    }

    #[test]
    fn looking_up_a_summary_is_not_a_use_and_it_goes_with_its_answer() {
        let chat = ("broca".into(), "chat".into());
        let read = |pin: &str| Read::Views(vec![pin.into()], Default::default());
        let keep = |cache: &mut Cache, pin: &str| {
            cache.keep_page(&chat, &read(pin), summarised(&[(pin, 1, "Running")]));
        };
        // At most four answers.
        let mut cache = Cache::bounded(1, 1 << 20);
        for pin in ["a", "b", "c", "d"] {
            keep(&mut cache, pin);
        }
        for _ in 0..8 {
            assert!(cache.summary(&chat, "a").is_some());
        }
        // Looking left "a" the oldest, so the next answer lets it go.
        keep(&mut cache, "e");
        assert_eq!(cache.summary(&chat, "a"), None);
        // A use does count: "b", read again, outlives "c".
        assert!(cache.page(&chat, &read("b")).is_some());
        keep(&mut cache, "f");
        assert!(cache.summary(&chat, "b").is_some());
        assert_eq!(cache.summary(&chat, "c"), None);
        // Forgetting the chat forgets every summary read for it.
        cache.forget(&chat);
        for pin in ["b", "d", "e", "f"] {
            assert_eq!(cache.summary(&chat, pin), None);
        }
    }

    /// A call kept with its whole message, which names it under `pin`, and
    /// the records reply a window settled on for it.
    fn searched(chat: &Key, call: &str, pin: &str, record: serde_json::Value) -> CallAnswer {
        let message = serde_json::from_value(json!({"messageId": "m", "role": "assistant",
            "parts": [{"type": "tool", "tool": "web_search", "callKey": call,
                "schemaPin": pin, "input": {"resume_id": "rsm"}, "status": "completed"}]}))
        .unwrap();
        let records = json!({"result": {"calls": {call: {"record": record, "detail": false}},
            "loadingWindowMs": 5000}});
        CallAnswer {
            exact: Some((
                Arc::new(ExactMessage {
                    message,
                    unavailable: None,
                }),
                100,
            )),
            pages: vec![(
                Read::Records(chat.clone(), vec![call.into()]),
                Arc::from(serde_json::to_vec(&records).unwrap()),
            )],
            complete: true,
            ended: true,
            ..CallAnswer::default()
        }
    }

    #[test]
    fn a_kept_record_is_found_only_for_its_own_chat_call_and_pin_and_looking_is_no_use() {
        let chat = ("broca".into(), "chat".into());
        let other = ("broca".into(), "other".into());
        let record = json!({"outcome": "success", "query": "library hours"});
        let mut cache = Cache::bounded(2, 1 << 20);
        let before = cache.revision();
        cache.keep_call(
            &chat,
            key("one"),
            searched(&chat, "one", "pin", record.clone()),
        );
        assert!(cache.revision() > before, "keeping is a change");
        let kept = cache.revision();
        for _ in 0..8 {
            assert_eq!(cache.kept_record(&chat, "one", "pin"), Some(record.clone()));
        }
        assert_eq!(cache.kept_record(&chat, "one", "another pin"), None);
        assert_eq!(cache.kept_record(&other, "one", "pin"), None);
        assert_eq!(cache.kept_record(&chat, "two", "pin"), None);
        assert_eq!(cache.revision(), kept, "looking is no change");
        // A call whose message the cache doesn't hold can't be told to be
        // under that pin.
        let unnamed = CallAnswer {
            exact: None,
            ..searched(&chat, "three", "pin", record.clone())
        };
        cache.keep_call(&chat, key("three"), unnamed);
        assert_eq!(cache.kept_record(&chat, "three", "pin"), None);
        // Looking left "one" the oldest: the next call lets it go.
        cache.keep_call(&chat, key("four"), held("four", "completed", 100));
        assert_eq!(cache.kept_record(&chat, "one", "pin"), None);
        let full = cache.revision();
        cache.forget(&chat);
        assert!(cache.revision() > full, "forgetting is a change");
    }
}
