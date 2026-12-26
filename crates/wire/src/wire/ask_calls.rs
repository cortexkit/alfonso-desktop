//! How each ask ended that a chat's cards show.
//!
//! A card in the chat says how its ask stands, from the ask itself and never from the
//! chat: open while Prefrontal lists it as waiting on the person, and otherwise as
//! `ask.get` says it ended, which never changes once read.

use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

use crate::model::{Ask, Closing, ThreadEntry};

use super::transcript::Key;

pub use alfonso_chat::ask_calls::{Append, Ended, Standing, append, form_answers};

/// How long a failed read waits before the ask is read again.
const RETRY_AFTER: Duration = Duration::from_secs(30);

/// The endings of the asks that the chats' cards show, as far as they were read.
#[derive(Default)]
pub struct AskCalls {
    /// How each ask ended, by its id, once read.
    ended: HashMap<String, Ended>,
    /// Asks whose ending is being read, each with the chat it is read for: an
    /// ending is read from the computer that chat is read from.
    reading: HashMap<String, Key>,
    /// Asks not to read again before the time, after a failed read.
    waiting: HashMap<String, Instant>,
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
    /// The chat is read from another computer or over another link from now on. An
    /// ending that was being read for it went with the old one and is asked for
    /// again. How an ask ended stays, because that never changes.
    pub fn read_over(&mut self, key: &Key) {
        self.reading.retain(|_, held| held != key);
    }

    /// The ending already read for an ask. Does not ask for a read.
    pub fn ending(&self, id: &str) -> Option<&Ended> {
        self.ended.get(id)
    }

    /// The asks that Prefrontal no longer keeps, as far as that is known.
    pub fn pruned(&self) -> impl Iterator<Item = &str> {
        let pruned = self
            .ended
            .iter()
            .filter(|(_, ended)| **ended == Ended::Pruned);
        pruned.map(|(id, _)| id.as_str())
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
        let input: serde_json::Value =
            serde_json::from_str(fixture!("ask-append-v1/input.json")).unwrap();
        let reply = fixture!("ask-append-v1/reply.json");
        let call = append("ask", input.as_object().unwrap(), Some(reply), false).unwrap();
        assert_eq!(call.id, Some("ask_append_desktop_sample"));
        assert_eq!(call.position, Some(2));
        let read: serde_json::Value =
            serde_json::from_str(fixture!("ask-append-v1/ask-get.json")).unwrap();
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

    /// Each way Prefrontal's `ask.get` says an ask ended reads as the phone's
    /// state line, and is read once.
    #[test]
    fn an_ask_says_how_it_ended_and_is_read_once() {
        let key: Key = ("broca".into(), "alfonso:head".into());
        let now = Instant::now();
        let id = "ask_1111111111111111";
        for (exchange, words) in [
            (
                fixture!("ask-closed-v1/answered-option.json"),
                "You answered \u{b7} Staging",
            ),
            (
                fixture!("ask-closed-v1/answered-free-text.json"),
                "You answered",
            ),
            (fixture!("ask-closed-v1/answered-form.json"), "You answered"),
            (
                fixture!("ask-closed-v1/dismissed-with-note.json"),
                "Dismissed",
            ),
            (
                fixture!("ask-closed-v1/cancelled-task-ended.json"),
                "Cancelled",
            ),
            (
                fixture!("ask-closed-v1/auto-proceeded.json"),
                "No answer \u{b7} went ahead with Publish the preview",
            ),
        ] {
            let mut all = AskCalls::default();
            assert!(all.ending_due(id, now));
            all.begin_ending(&key, id);
            assert!(!all.ending_due(id, now), "read twice at once");
            let exchange: serde_json::Value = serde_json::from_str(exchange).unwrap();
            let body = serde_json::to_vec(&exchange["reply"]).unwrap();
            let read = super::super::asks::closed(&body);
            assert_eq!(all.apply_ending(id, read, now), None);
            assert!(!all.ending_due(id, now), "{words}: read again");
            let ended = all.ending(id).unwrap().clone();
            assert_eq!(Standing::Ended(ended).words().0, words);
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
        all.begin_ending(&key, id);
        assert_eq!(
            all.apply_ending(id, Err("prefrontal didn't answer in time".into()), now),
            Some(RETRY_AFTER)
        );
        assert!(!all.ending_due(id, now));
        assert!(all.ending_due(id, now + RETRY_AFTER));
    }

    #[test]
    fn a_chat_over_another_link_asks_again_for_what_was_being_read() {
        let key: Key = ("broca".into(), "alfonso:head".into());
        let other: Key = (key.0.clone(), "another-chat".into());
        let mut all = AskCalls::default();
        let now = Instant::now();
        all.begin_ending(&key, "ended");
        assert_eq!(all.apply_ending("ended", Ok(None), now), None);
        all.begin_ending(&key, "retrying");
        assert!(
            all.apply_ending("retrying", Err("offline".into()), now)
                .is_some()
        );
        all.begin_ending(&key, "reading");
        all.begin_ending(&other, "reading elsewhere");
        all.read_over(&key);

        assert!(matches!(all.ending("ended"), Some(Ended::Pruned)));
        assert!(!all.ending_due("retrying", now));
        // The read under way went with the old link, so nothing would ever
        // answer it.
        assert!(all.ending_due("reading", now));
        assert!(!all.ending_due("reading elsewhere", now));
    }
}
