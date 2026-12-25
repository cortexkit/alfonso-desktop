//! Which ask each of an agent's `ask` calls filed or wrote on, so the Chat
//! tab can open it. A create call's input names only the question;
//! prefrontal's record holds the ask's id (`askId`), and Occipital serves
//! that record by the call's key through `session.tool_records`.
//! The id never changes once filed, so each call is read until its record
//! answers, and then never again.
//!
//! The card then says how the ask stands, from the ask itself and never from
//! the chat: open while prefrontal lists it as waiting on the person, and
//! otherwise as `ask.get` says it ended, which also never changes once read.
//!
//! The same read also asks for the records of the chat's replies to other
//! Alfonsos that name no recipient, which say whom each went to
//! ([`Recipient`]).

use std::{
    collections::{BTreeMap, HashMap, HashSet},
    time::{Duration, Instant},
};

use serde_json::Value;

use crate::model::{Ask, Closing, ThreadEntry};

use super::{
    Op, call_options,
    conn::Conn,
    tool_display::{self, Failure, MAX_CALLS, Records},
    transcript::{Key, Part},
};

mod replies;
#[cfg(test)]
mod reply_tests;

pub use alfonso_chat::ask_calls::{
    Append, Ended, Recipient, Standing, append, form_answers, unaddressed,
};
pub use replies::unaddressed_reply;

/// The key of a call whose record [`AskCalls`] reads: an `ask` call that
/// files an ask ([`filing`]), or a reply that names no recipient
/// ([`unaddressed_reply`]).
pub fn recorded_call(part: &Part) -> Option<&str> {
    filing(part).or_else(|| unaddressed_reply(part))
}

/// How long a failed read waits before the calls it asked about are asked
/// about again.
const RETRY_AFTER: Duration = Duration::from_secs(30);

/// What a call's record says of its ask.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Filed {
    /// The ask the call filed.
    Ask(String),
    /// The record names no ask: the call failed, or did something other
    /// than file one.
    Nothing,
}

#[derive(Default)]
struct Chat {
    filed: HashMap<String, Filed>,
    /// Calls being read now.
    reading: HashSet<String>,
    /// Calls not to ask about again before the time, after a failed read
    /// or a record the provider hasn't written yet.
    waiting: HashMap<String, Instant>,
    /// Whom each reply call that names no recipient went to, once its
    /// record has been read: `None` when the record confirms nobody, or
    /// never came.
    replies: HashMap<String, Option<Recipient>>,
    /// How many reads found a reply call's record missing, for the replies
    /// not settled yet.
    missing: HashMap<String, u8>,
}

/// The asks each chat's `ask` calls filed, as far as they have been read.
#[derive(Default)]
pub struct AskCalls {
    by: HashMap<Key, Chat>,
    /// How each ask ended, by its id, once read.
    ended: HashMap<String, Ended>,
    /// Asks whose ending is being read, each with the chat it is read for: an
    /// ending is read from the computer that chat is read from.
    reading: HashMap<String, Key>,
    /// Asks not to read again before the time, after a failed read.
    waiting: HashMap<String, Instant>,
}

/// A read of the records of some of a chat's `ask` calls, and of its
/// replies that name no recipient, in one `session.tool_records` read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AskRequest {
    pub key: Key,
    pub calls: Vec<String>,
    pub replies: Vec<String>,
}

impl AskRequest {
    /// The read's parameters: every call it asks about, ask calls and
    /// replies together.
    pub fn params(&self) -> Result<Value, String> {
        let calls: Vec<String> = self.calls.iter().chain(&self.replies).cloned().collect();
        tool_display::records_params(&self.key, &calls)
    }
}

/// The key of an `ask` call that files an ask, when `part` is one: the
/// action defaults to `create` only when absent or null. Other actions,
/// such as dismissing an ask, file nothing to open.
pub fn filing(part: &Part) -> Option<&str> {
    let Part::Tool {
        tool,
        call_key: Some(key),
        input,
        arguments,
        arguments_truncated,
        ..
    } = part
    else {
        return None;
    };
    if tool != "ask" {
        return None;
    }
    // Prefer the actual arguments when available. A display preview cut
    // short may be invalid JSON, so fall back to the supplied input object.
    let full = arguments
        .as_deref()
        .filter(|_| !arguments_truncated)
        .and_then(|text| serde_json::from_str::<Value>(text).ok());
    let action = match &full {
        Some(actual) => actual.get("action"),
        None => input.as_ref().and_then(|input| input.get("action")),
    };
    match action {
        None | Some(Value::Null) => Some(key),
        Some(action) if action == "create" => Some(key),
        _ => None,
    }
}

/// Finds the entry written by this call. Trust the one-based position in
/// the reply only if the author and words agree. Otherwise the closest time
/// wins among matching entries (the earlier list entry on a tie). If none
/// matches, open at the end of the thread instead.
pub fn written_entry(
    thread: &[ThreadEntry],
    text: Option<&str>,
    position: Option<usize>,
    call_at_ms: i64,
) -> Option<usize> {
    text.and_then(|text| {
        let matches =
            |entry: &ThreadEntry| entry.who == "agent" && entry.text.trim() == text.trim();
        if let Some(at) = position.and_then(|at| at.checked_sub(1))
            && thread.get(at).is_some_and(matches)
        {
            return Some(at);
        }
        thread
            .iter()
            .enumerate()
            .filter(|(_, entry)| matches(entry))
            .min_by_key(|(_, entry)| entry.at_ms.abs_diff(call_at_ms))
            .map(|(at, _)| at)
    })
    .or_else(|| thread.len().checked_sub(1))
}

impl AskCalls {
    /// Drops the call records and read bookkeeping for a chat now read from
    /// another computer. How an ask ended stays, because that never changes,
    /// but a read of it under way for this chat was stopped with the chat's
    /// others and would otherwise be waited for without an end.
    pub fn forget_chat(&mut self, key: &Key) {
        self.by.remove(key);
        self.reading.retain(|_, held| held != key);
    }

    /// Whether call records, or reads begun for the chat, are held.
    pub fn holds(&self, key: &Key) -> bool {
        self.by.contains_key(key) || self.reading.values().any(|held| held == key)
    }

    pub fn retain_calls(&mut self, key: &Key, kept: &HashSet<&str>) {
        if let Some(chat) = self.by.get_mut(key) {
            chat.filed.retain(|call, _| kept.contains(call.as_str()));
            chat.waiting.retain(|call, _| kept.contains(call.as_str()));
            chat.reading.retain(|call| kept.contains(call.as_str()));
            chat.replies.retain(|call, _| kept.contains(call.as_str()));
            chat.missing.retain(|call, _| kept.contains(call.as_str()));
        }
    }

    pub fn still_reading(&self, key: &Key, call: &str) -> bool {
        self.by
            .get(key)
            .is_some_and(|chat| chat.reading.contains(call))
    }

    /// Leaves in `asked` only the calls still being read: a chat let go or
    /// cut short while the read was out no longer reads the rest. Returns
    /// whether any are left to apply.
    pub fn drop_stale(&self, asked: &mut AskRequest) -> bool {
        let key = &asked.key;
        asked.calls.retain(|call| self.still_reading(key, call));
        asked.replies.retain(|call| self.still_reading(key, call));
        !asked.calls.is_empty() || !asked.replies.is_empty()
    }

    /// Whom the record of `key`'s reply call `call` confirms it went to.
    /// `sent` is the sent message's id as the call's own reply gives it,
    /// when the chat holds that reply: a record that names another message
    /// is not this send's, and confirms nobody. Does not ask for a read.
    pub fn recipient(&self, key: &Key, call: &str, sent: Option<&str>) -> Option<&Recipient> {
        let found = self.by.get(key)?.replies.get(call)?.as_ref()?;
        match (sent, found.message.as_deref()) {
            (Some(sent), Some(message)) if sent != message => None,
            _ => Some(found),
        }
    }

    /// What `key`'s call `call` filed, when its record has been read.
    pub fn filed(&self, key: &Key, call: &str) -> Option<&Filed> {
        self.by.get(key)?.filed.get(call)
    }

    /// How the ask `key`'s call `call` filed stands, and its id once known.
    /// `failed` is the call's own failure, which files nothing; `waiting`
    /// says whether prefrontal lists an ask as waiting on the person.
    pub fn standing(
        &self,
        key: &Key,
        call: &str,
        failed: bool,
        waiting: impl Fn(&str) -> bool,
    ) -> (Standing, Option<String>) {
        if failed {
            return (Standing::NotFiled, None);
        }
        match self.filed(key, call) {
            None => (Standing::Checking, None),
            Some(Filed::Nothing) => (Standing::NotFiled, None),
            Some(Filed::Ask(id)) if waiting(id) => (Standing::Open, Some(id.clone())),
            Some(Filed::Ask(id)) => (
                self.ending(id)
                    .map_or(Standing::Checking, |ended| Standing::Ended(ended.clone())),
                Some(id.clone()),
            ),
        }
    }

    /// The ending already read for an ask named directly, not by a call
    /// that filed it. Does not ask for a read.
    pub fn ending(&self, id: &str) -> Option<&Ended> {
        self.ended.get(id)
    }

    /// Whether ask `id`'s ending is due to be read now: not read, not being
    /// read and not waiting after a failure. Changes nothing.
    pub fn ending_due(&self, id: &str, now: Instant) -> bool {
        !self.ended.contains_key(id)
            && !self.reading.contains_key(id)
            && self.waiting.get(id).is_none_or(|until| *until <= now)
    }

    /// Records ask `id`'s ending as being read for `key`'s chat.
    pub fn begin_ending(&mut self, key: &Key, id: &str) {
        self.reading.insert(id.to_string(), key.clone());
    }

    /// Applies `ask.get`'s answer for ask `id`, and returns how long until
    /// it is due again when the read failed. An ask the read finds still
    /// open, which prefrontal had stopped listing as waiting a moment ago,
    /// is a failure too: it is read again after the pause.
    pub fn apply_ending(
        &mut self,
        id: &str,
        result: Result<Option<(Ask, Closing)>, String>,
        now: Instant,
    ) -> Option<Duration> {
        self.reading.remove(id);
        let ended = match result {
            Ok(Some((ask, closing))) => Ended::Closed {
                closing,
                answer: ask.answer,
                options: ask.options.into_iter().map(|option| option.label).collect(),
                form: ask.form.is_some(),
            },
            Ok(None) => Ended::Pruned,
            Err(reason) => {
                crate::log_line!("ask calls: ask {id} couldn't be read: {reason}");
                self.waiting.insert(id.to_string(), now + RETRY_AFTER);
                return Some(RETRY_AFTER);
            }
        };
        self.waiting.remove(id);
        self.ended.insert(id.to_string(), ended);
        None
    }

    /// The read of `calls` in `key`'s chat due now: those not read yet, not
    /// being read and not waiting, at most [`MAX_CALLS`]. `None` when none
    /// is. Changes nothing, so a pane may ask on every draw.
    pub fn request(&self, key: &Key, calls: &[&str], now: Instant) -> Option<AskRequest> {
        self.request_with_replies(key, calls, &[], now)
    }

    /// [`AskCalls::request`], with the chat's `replies` that name no
    /// recipient ([`unaddressed_reply`]) in the same read, in the room the
    /// `ask` calls leave of [`MAX_CALLS`]. A reply is due like an `ask`
    /// call: until its record is read, or missed too often to be asked for
    /// again.
    pub fn request_with_replies(
        &self,
        key: &Key,
        calls: &[&str],
        replies: &[&str],
        now: Instant,
    ) -> Option<AskRequest> {
        let chat = self.by.get(key);
        let mut due: Vec<String> = calls
            .iter()
            .filter(|call| {
                chat.is_none_or(|chat| {
                    !chat.filed.contains_key(**call)
                        && !chat.reading.contains(**call)
                        && chat.waiting.get(**call).is_none_or(|until| *until <= now)
                })
            })
            .map(|call| call.to_string())
            .collect();
        due.sort();
        due.dedup();
        due.truncate(MAX_CALLS);
        let mut answers: Vec<String> = replies
            .iter()
            .filter(|call| {
                chat.is_none_or(|chat| {
                    !chat.replies.contains_key(**call)
                        && !chat.reading.contains(**call)
                        && chat.waiting.get(**call).is_none_or(|until| *until <= now)
                })
            })
            .map(|call| call.to_string())
            .collect();
        answers.sort();
        answers.dedup();
        answers.truncate(MAX_CALLS - due.len());
        (!due.is_empty() || !answers.is_empty()).then(|| AskRequest {
            key: key.clone(),
            calls: due,
            replies: answers,
        })
    }

    /// Records `asked` as being read.
    pub fn begin(&mut self, asked: &AskRequest) {
        let chat = self.by.entry(asked.key.clone()).or_default();
        chat.reading.extend(asked.calls.iter().cloned());
        chat.reading.extend(asked.replies.iter().cloned());
    }

    /// Applies the records read for `asked`, and returns how long until the
    /// calls still unknown are due again, if any are: a record the provider
    /// hasn't written yet is asked for again after the loading window the
    /// reply names, and a failed read after [`RETRY_AFTER`]. A reply whose
    /// record [`replies::MAX_READS`] reads have missed is settled as
    /// confirming nobody, and not asked for again.
    pub fn apply(
        &mut self,
        asked: &AskRequest,
        result: Result<Records, String>,
        now: Instant,
    ) -> Option<Duration> {
        let chat = self.by.entry(asked.key.clone()).or_default();
        for call in asked.calls.iter().chain(&asked.replies) {
            chat.reading.remove(call);
        }
        let (records, wait) = match result {
            Ok(records) => {
                let wait = Duration::from_millis(records.loading_window_ms.max(1_000));
                (records.calls.values, wait)
            }
            Err(reason) => {
                crate::log_line!("ask calls: a read of their records failed: {reason}");
                (BTreeMap::new(), RETRY_AFTER)
            }
        };
        let mut unknown = false;
        for call in &asked.calls {
            let filed = records
                .get(call)
                .and_then(|row| row.record.as_ref())
                .map(|record| {
                    record
                        .get("askId")
                        .and_then(Value::as_str)
                        .map_or(Filed::Nothing, |id| Filed::Ask(id.into()))
                });
            match filed {
                Some(filed) => {
                    chat.waiting.remove(call);
                    chat.filed.insert(call.clone(), filed);
                }
                None => {
                    unknown = true;
                    chat.waiting.insert(call.clone(), now + wait);
                }
            }
        }
        for call in &asked.replies {
            let settled = match records.get(call).and_then(|row| row.record.as_ref()) {
                Some(record) => replies::confirmed(record),
                None => {
                    let missed = chat.missing.entry(call.clone()).or_default();
                    *missed += 1;
                    if *missed < replies::MAX_READS {
                        unknown = true;
                        chat.waiting.insert(call.clone(), now + wait);
                        continue;
                    }
                    None
                }
            };
            chat.missing.remove(call);
            chat.waiting.remove(call);
            chat.replies.insert(call.clone(), settled);
        }
        unknown.then_some(wait)
    }
}

/// Reads the records of `asked`'s calls.
pub async fn fetch(conn: &Conn, asked: &AskRequest) -> Result<Records, String> {
    let params = asked.params()?;

    let bytes = conn
        .call(Op::OccipitalToolRecords, &params, call_options())
        .await
        .map_err(|error| super::out_of_reach("occipital", &error))?;
    tool_display::records(&bytes).map_err(|failure| match failure {
        Failure::Refused(refusal) => format!("{}: {}", refusal.code, refusal.message),
        // Only a template can be unsupported; a records reply never is. The
        // arm keeps the match whole and reads sensibly if that ever changes.
        Failure::Unreadable(reason) | Failure::Unsupported(reason) => {
            format!("an answer this app cannot read: {reason}")
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(who: &str, text: &str, at_ms: i64) -> ThreadEntry {
        ThreadEntry {
            who: who.into(),
            text: text.into(),
            at_ms,
            attachments: Vec::new(),
            delivered_ms: None,
        }
    }

    #[test]
    fn ask_append_finds_exact_words_in_the_thread() {
        let thread = [entry("agent", "Details", 10), entry("agent", "Later", 20)];
        assert_eq!(written_entry(&thread, Some("Details"), None, 10), Some(0));
    }

    #[test]
    fn ask_append_finds_the_closer_of_the_same_words_written_twice() {
        let thread = [entry("agent", "Details", 10), entry("agent", "Details", 30)];
        assert_eq!(written_entry(&thread, Some("Details"), None, 13), Some(0));
        assert_eq!(written_entry(&thread, Some("Details"), None, 26), Some(1));
    }

    #[test]
    fn ask_append_ignores_surrounding_whitespace() {
        let thread = [
            entry("agent", "\n Details  ", 10),
            entry("agent", "Later", 20),
        ];
        assert_eq!(
            written_entry(&thread, Some(" Details\n"), None, 10),
            Some(0)
        );
    }

    #[test]
    fn ask_append_falls_back_to_the_end_when_the_words_do_not_match() {
        let thread = [entry("agent", "Details", 10), entry("user", "Later", 20)];
        assert_eq!(written_entry(&thread, Some("Different"), None, 10), Some(1));
    }

    #[test]
    fn ask_append_does_not_match_the_persons_words() {
        let thread = [
            entry("user", "Details", 10),
            entry("agent", "Details", 20),
            entry("agent", "Later", 30),
        ];
        assert_eq!(written_entry(&thread, Some("Details"), None, 10), Some(1));
    }

    #[test]
    fn ask_append_has_no_place_in_an_empty_thread() {
        assert_eq!(written_entry(&[], Some("Details"), None, 10), None);
    }

    fn position_from(reply: &str) -> Option<usize> {
        let input = serde_json::json!({"action": "append", "id": "ask_2", "text": "Details"});
        append("ask", input.as_object().unwrap(), Some(reply), false)
            .unwrap()
            .position
    }

    // Prefrontal's own samples of one append: the call, its reply as the
    // chat holds it, and the ask read afterwards. The reply's sentence is
    // the only place the new entry's position is given.
    #[test]
    fn prefrontals_append_sample_gives_the_entry_it_wrote() {
        let input: Value = serde_json::from_str(fixture!("ask-append-v1/input.json")).unwrap();
        let reply = fixture!("ask-append-v1/reply.json");
        let call = append("ask", input.as_object().unwrap(), Some(reply), false).unwrap();
        assert_eq!(call.id, Some("ask_append_desktop_sample"));
        assert_eq!(call.position, Some(2));
        let read: Value = serde_json::from_str(fixture!("ask-append-v1/ask-get.json")).unwrap();
        let thread: Vec<ThreadEntry> =
            serde_json::from_value(read["reply"]["result"]["thread"].clone()).unwrap();
        assert_eq!(thread.len(), 2);
        // The call's own time is far from both entries, so only the
        // position and the words can pick the second.
        assert_eq!(written_entry(&thread, call.text, call.position, 0), Some(1));
        assert_eq!(thread[1].text, call.text.unwrap());
    }

    #[test]
    fn the_pinned_append_samples_are_the_producers_bytes() {
        use sha2::{Digest, Sha256};
        let sums = fixture!("ask-append-v1/SHA256SUMS");
        let files: [(&str, &[u8]); 3] = [
            ("ask-get.json", fixture_bytes!("ask-append-v1/ask-get.json")),
            ("input.json", fixture_bytes!("ask-append-v1/input.json")),
            ("reply.json", fixture_bytes!("ask-append-v1/reply.json")),
        ];
        assert_eq!(sums.lines().count(), files.len());
        for (name, bytes) in files {
            let digest = Sha256::digest(bytes)
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect::<String>();
            assert!(
                sums.lines().any(|line| line == format!("{digest}  {name}")),
                "{name} is not the file SHA256SUMS lists"
            );
        }
    }

    /// Prefrontal's reply to an append that made the thread `entries` long.
    fn appended(entries: &str) -> String {
        format!(
            "ask_2 · clarification appended ({entries}). The user reads it in the ask's thread, \
             in the chat and on the phone, so don't repeat it in your reply."
        )
    }

    #[test]
    fn ask_append_prefers_the_reply_position_when_the_entry_agrees() {
        let thread = [
            entry("agent", "Details", 10),
            entry("agent", " Details ", 30),
        ];
        let position = position_from(&appended("2 thread entries"));
        assert_eq!(position, Some(2));
        assert_eq!(
            written_entry(&thread, Some("Details"), position, 10),
            Some(1)
        );
    }

    #[test]
    fn ask_append_ignores_a_reply_position_on_the_persons_entry() {
        let thread = [entry("agent", "Details", 10), entry("user", "Details", 30)];
        let position = position_from(&appended("2 thread entries"));
        assert_eq!(
            written_entry(&thread, Some("Details"), position, 30),
            Some(0)
        );
    }

    #[test]
    fn ask_append_ignores_a_reply_position_on_other_words() {
        let thread = [entry("agent", "Details", 10), entry("agent", "Other", 30)];
        let position = position_from(&appended("2 thread entries"));
        assert_eq!(
            written_entry(&thread, Some("Details"), position, 30),
            Some(0)
        );
    }

    #[test]
    fn ask_append_ignores_a_reply_position_past_the_thread() {
        let thread = [entry("agent", "Details", 10), entry("agent", "Details", 30)];
        let position = position_from(&appended("3 thread entries"));
        assert_eq!(
            written_entry(&thread, Some("Details"), position, 10),
            Some(0)
        );
    }

    fn key() -> Key {
        ("broca".into(), "alfonso:head".into())
    }

    fn page() -> super::super::transcript::Page {
        super::super::transcript::page(fixture_bytes!("phone-reader-simple-v1/01-newest-page.json"))
            .unwrap()
    }

    /// The calls in the sample page that file an ask: the open one and the
    /// answered one, not the dismissal beside the first.
    #[test]
    fn only_calls_that_file_an_ask_are_read() {
        let page = page();
        let calls: Vec<&str> = page
            .messages
            .iter()
            .flat_map(|message| &message.parts)
            .filter_map(filing)
            .collect();
        assert_eq!(calls, ["ck_ask_open", "ck_ask_done"]);
    }

    #[test]
    fn audit_simple_v2_only_reads_records_of_calls_that_file_asks() {
        let page = super::super::transcript::page(fixture_bytes!(
            "phone-reader-simple-v5/01-newest-page.json"
        ))
        .unwrap();
        let calls: Vec<_> = page
            .messages
            .iter()
            .flat_map(|row| &row.parts)
            .filter_map(filing)
            .collect();
        assert_eq!(calls, ["ck_ask_open", "ck_ask_done"]);
        let mut asks = AskCalls::default();
        let now = Instant::now();
        let asked = asks.request(&key(), &calls, now).unwrap();
        asks.begin(&asked);
        let records =
            tool_display::records(fixture_bytes!("phone-reader-simple-v5/13-ask-records.json"))
                .unwrap();
        assert_eq!(asks.apply(&asked, Ok(records), now), None);
        assert_eq!(
            asks.filed(&key(), "ck_ask_open"),
            Some(&Filed::Ask("ask_1111111111111111".into()))
        );
        assert_eq!(
            asks.filed(&key(), "ck_ask_done"),
            Some(&Filed::Ask("ask_2222222222222222".into()))
        );
    }

    #[test]
    fn audit_ask_filing_checks_the_full_arguments_when_input_is_absent() {
        let part = |arguments: &str| -> Part {
            serde_json::from_value(serde_json::json!({
                "type": "tool", "tool": "ask", "callKey": "ck_ask", "arguments": arguments,
            }))
            .unwrap()
        };
        assert_eq!(filing(&part(r#"{"action":"dismiss"}"#)), None);
        assert_eq!(filing(&part(r#"{"action":4}"#)), None);
        for arguments in [r#"{"action":"create"}"#, r#"{"action":null}"#, "{}"] {
            assert_eq!(filing(&part(arguments)), Some("ck_ask"));
        }
        let projected: Part = serde_json::from_value(serde_json::json!({
            "type": "tool", "tool": "ask", "callKey": "ck_ask", "input": {"action":false},
        }))
        .unwrap();
        assert_eq!(filing(&projected), None);
        let complete: Part = serde_json::from_value(serde_json::json!({
            "type": "tool", "tool": "ask", "callKey": "ck_ask", "input": {},
            "arguments": r#"{"action":"dismiss"}"#,
        }))
        .unwrap();
        assert_eq!(filing(&complete), None);
    }

    #[test]
    fn forgetting_a_chat_drops_its_calls_but_not_ask_endings() {
        let key = key();
        let other = (key.0.clone(), "another-chat".into());
        let mut all = AskCalls::default();
        let now = Instant::now();
        let calls = ["ck_ask_done", "retrying", "reading"];
        let ended = "ask_2222222222222222";
        for session in [&key, &other] {
            let asked = all.request(session, &calls[..2], now).unwrap();
            all.begin(&asked);
            let records =
                tool_display::records(fixture_bytes!("phone-reader-simple-v1/13-ask-records.json"))
                    .unwrap();
            assert!(all.apply(&asked, Ok(records), now).is_some());
            let reading = all.request(session, &calls[2..], now).unwrap();
            all.begin(&reading);
        }
        all.begin_ending(&key, ended);
        assert_eq!(all.apply_ending(ended, Ok(None), now), None);
        all.begin_ending(&key, "reading-ending");
        all.begin_ending(&other, "reading-elsewhere");
        all.begin_ending(&key, "retrying-ending");
        assert!(
            all.apply_ending("retrying-ending", Err("offline".into()), now)
                .is_some()
        );
        all.forget_chat(&key);

        assert!(!all.by.contains_key(&key));
        assert!(all.filed(&key, calls[0]).is_none());
        assert_eq!(
            all.standing(&key, calls[0], false, |_| false),
            (Standing::Checking, None)
        );
        assert_eq!(
            all.request(&key, &calls, now).unwrap().calls,
            ["ck_ask_done", "reading", "retrying"]
        );
        assert_eq!(all.filed(&other, calls[0]), Some(&Filed::Ask(ended.into())));
        assert!(all.request(&other, &calls, now).is_none());
        let chat = &all.by[&other];
        assert_eq!(chat.filed.len(), 1);
        assert_eq!(chat.waiting.len(), 1);
        assert!(chat.waiting["retrying"] > now);
        assert_eq!(chat.reading, HashSet::from(["reading".into()]));
        assert!(matches!(all.ending(ended), Some(Ended::Pruned)));
        assert!(!all.ending_due("retrying-ending", now));
        // The read under way for the forgotten chat was stopped with it, so
        // nothing would ever answer it.
        assert!(all.ending_due("reading-ending", now));
        assert!(!all.ending_due("reading-elsewhere", now));
    }

    /// The read asks for exactly the sample's calls, and its records name
    /// each call's ask; once read, a call is never asked about again.
    #[test]
    fn a_read_names_each_calls_ask_once() {
        let mut all = AskCalls::default();
        let now = Instant::now();
        let asked = all
            .request(&key(), &["ck_ask_open", "ck_ask_done", "ck_ask_open"], now)
            .unwrap();
        let recorded: Value = serde_json::from_slice(fixture_bytes!(
            "phone-reader-simple-v1/13-ask-records.request.json"
        ))
        .unwrap();
        let params = tool_display::records_params(&asked.key, &asked.calls).unwrap();
        let mut sent = params["callKeys"].as_array().unwrap().clone();
        let mut wanted = recorded["params"]["callKeys"].as_array().unwrap().clone();
        sent.sort_by_key(|v| v.to_string());
        wanted.sort_by_key(|v| v.to_string());
        assert_eq!(sent, wanted);
        assert_eq!(params["session"], recorded["params"]["session"]);
        all.begin(&asked);
        assert!(
            all.request(&key(), &["ck_ask_open"], now).is_none(),
            "asked twice at once"
        );
        let records =
            tool_display::records(fixture_bytes!("phone-reader-simple-v1/13-ask-records.json"))
                .unwrap();
        assert_eq!(all.apply(&asked, Ok(records), now), None);
        assert_eq!(
            all.filed(&key(), "ck_ask_open"),
            Some(&Filed::Ask("ask_1111111111111111".into()))
        );
        assert_eq!(
            all.filed(&key(), "ck_ask_done"),
            Some(&Filed::Ask("ask_2222222222222222".into()))
        );
        assert!(
            all.request(&key(), &["ck_ask_open", "ck_ask_done"], now)
                .is_none()
        );
    }

    /// Each way prefrontal's `ask.get` says an ask ended reads as the
    /// phone's state line; an ask prefrontal lists as waiting is open, and a
    /// failed call, or one not read yet, says so.
    #[test]
    fn an_ask_cards_state_line_follows_the_ask() {
        let mut all = AskCalls::default();
        let now = Instant::now();
        let asked = all.request(&key(), &["ck_ask_open"], now).unwrap();
        all.begin(&asked);
        let records =
            tool_display::records(fixture_bytes!("phone-reader-simple-v1/13-ask-records.json"))
                .unwrap();
        all.apply(&asked, Ok(records), now);
        let id = "ask_1111111111111111";
        let line = |all: &AskCalls, waiting: bool| {
            all.standing(&key(), "ck_ask_open", false, |ask| waiting && ask == id)
                .0
                .words()
        };
        assert_eq!(line(&all, true), ("Waiting for your answer".into(), true));
        assert_eq!(line(&all, false), ("Checking\u{2026}".into(), false));
        assert_eq!(
            all.standing(&key(), "ck_ask_done", false, |_| false).0,
            Standing::Checking,
            "a call whose record isn't read"
        );
        assert_eq!(
            all.standing(&key(), "ck_ask_open", true, |_| true).0,
            Standing::NotFiled,
            "a failed call"
        );
        for (file, words) in [
            ("answered-option", "You answered \u{b7} Staging"),
            ("answered-free-text", "You answered"),
            ("answered-form", "You answered"),
            ("dismissed-with-note", "Dismissed"),
            ("cancelled-task-ended", "Cancelled"),
            (
                "auto-proceeded",
                "No answer \u{b7} went ahead with Publish the preview",
            ),
        ] {
            let mut all = AskCalls::default();
            let asked = all.request(&key(), &["ck_ask_open"], now).unwrap();
            all.begin(&asked);
            all.apply(
                &asked,
                Ok(tool_display::records(fixture_bytes!(
                    "phone-reader-simple-v1/13-ask-records.json"
                ))
                .unwrap()),
                now,
            );
            assert!(all.ending_due(id, now));
            all.begin_ending(&key(), id);
            assert!(!all.ending_due(id, now), "read twice at once");
            let exchange: Value = serde_json::from_slice(&match file {
                "answered-option" => fixture_bytes!("ask-closed-v1/answered-option.json").to_vec(),
                "answered-free-text" => {
                    fixture_bytes!("ask-closed-v1/answered-free-text.json").to_vec()
                }
                "answered-form" => fixture_bytes!("ask-closed-v1/answered-form.json").to_vec(),
                "dismissed-with-note" => {
                    fixture_bytes!("ask-closed-v1/dismissed-with-note.json").to_vec()
                }
                "cancelled-task-ended" => {
                    fixture_bytes!("ask-closed-v1/cancelled-task-ended.json").to_vec()
                }
                _ => fixture_bytes!("ask-closed-v1/auto-proceeded.json").to_vec(),
            })
            .unwrap();
            let body = serde_json::to_vec(&exchange["reply"]).unwrap();
            let read = super::super::asks::closed(&body);
            assert_eq!(all.apply_ending(id, read, now), None);
            assert!(!all.ending_due(id, now), "{file} read again");
            assert_eq!(line(&all, false).0, words, "{file}");
        }
        // A form that went ahead on silence took its recommendations.
        let form = Standing::Ended(Ended::Closed {
            closing: Closing::Proceeded { at: 0, with: None },
            answer: None,
            options: Vec::new(),
            form: true,
        });
        assert_eq!(
            form.words().0,
            "No answer \u{b7} went ahead with the recommended answers"
        );
        // A failed read waits before the ask is read again.
        let mut all = AskCalls::default();
        all.begin_ending(&key(), id);
        assert_eq!(
            all.apply_ending(id, Err("prefrontal didn't answer in time".into()), now),
            Some(RETRY_AFTER)
        );
        assert!(!all.ending_due(id, now));
        assert!(all.ending_due(id, now + RETRY_AFTER));
    }

    /// A record not written yet is asked for again after the loading window,
    /// and a failed read after a pause, never at once.
    #[test]
    fn unknown_calls_wait_before_they_are_asked_again() {
        let mut all = AskCalls::default();
        let now = Instant::now();
        let asked = all.request(&key(), &["ck_late"], now).unwrap();
        all.begin(&asked);
        let empty =
            tool_display::records(br#"{"result":{"calls":{},"loadingWindowMs":5000}}"#).unwrap();
        assert_eq!(
            all.apply(&asked, Ok(empty), now),
            Some(Duration::from_secs(5))
        );
        assert!(all.request(&key(), &["ck_late"], now).is_none());
        let later = now + Duration::from_secs(5);
        let asked = all.request(&key(), &["ck_late"], later).unwrap();
        all.begin(&asked);
        assert_eq!(
            all.apply(
                &asked,
                Err("Chat Views didn't answer in time".into()),
                later
            ),
            Some(RETRY_AFTER)
        );
        assert!(
            all.request(&key(), &["ck_late"], later + Duration::from_secs(29))
                .is_none()
        );
        assert!(
            all.request(&key(), &["ck_late"], later + RETRY_AFTER)
                .is_some()
        );
        // A record that names no ask settles the call.
        let asked = all
            .request(&key(), &["ck_late"], later + RETRY_AFTER)
            .unwrap();
        all.begin(&asked);
        let none = tool_display::records(
            br#"{"result":{"calls":{"ck_late":{"detail":false,"record":{"action":"create"}}},"loadingWindowMs":5000}}"#,
        )
        .unwrap();
        assert_eq!(all.apply(&asked, Ok(none), later), None);
        assert_eq!(all.filed(&key(), "ck_late"), Some(&Filed::Nothing));
    }
}
