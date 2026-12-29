//! How each ask ended that a chat's cards show.
//!
//! A card in the chat says how its ask stands, from the ask itself and never from the
//! chat: open while Prefrontal lists it as waiting on the person, and otherwise as
//! `ask.get` says it ended, which never changes once read. While another Fonso has
//! the ask, `ask.get` says so instead. That does change, and only two things tell of
//! it: the call that filed the ask records that the ask is over, or the ask comes
//! into the list of those waiting on the person, because that Fonso passed it on.

use std::{
    collections::{HashMap, HashSet},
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
    /// The asks that Prefrontal said it doesn't keep, each with the chat it was read
    /// for. While a Fonso moves, the computer it leaves can say so of an ask that
    /// went along.
    gone: HashMap<String, Key>,
    /// Asks whose ending is being read, each with the chat it is read for: an
    /// ending is read from the computer that chat is read from.
    reading: HashMap<String, Key>,
    /// Asks not to read again before the time, after a failed read.
    waiting: HashMap<String, Instant>,
    /// The asks that another Fonso has, as last read.
    with: HashMap<String, Ask>,
    /// Those of `with` whose call has recorded since that they are over.
    over: HashSet<String>,
    /// The asks that another Fonso has or had when they ended, each with the
    /// paired computer it was read from, or none for this one.
    apart: HashMap<String, Option<String>>,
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
    /// Once the same question is open again, a cached ending no longer describes it.
    pub fn reopened(&mut self, id: &str) {
        self.ended.remove(id);
        self.gone.remove(id);
        self.reading.remove(id);
        self.waiting.remove(id);
    }

    /// The chat is read from another computer or over another link from now on. An
    /// ending that was being read for it went with the old one and is asked for
    /// again, and so is an ask that the old one didn't keep. How an ask ended stays,
    /// because that never changes.
    pub fn read_over(&mut self, key: &Key) {
        self.reading.retain(|_, held| held != key);
        for (id, _) in self.gone.extract_if(|_, held| held == key) {
            self.ended.remove(&id);
        }
    }

    /// The ending already read for an ask. Does not ask for a read.
    pub fn ending(&self, id: &str) -> Option<&Ended> {
        self.ended.get(id)
    }

    /// How the ask stands, once anything was read of it. Whether it waits on the
    /// person isn't known here.
    pub fn standing(&self, id: &str) -> Option<Standing> {
        let ended = self.ended.get(id).cloned().map(Standing::Ended);
        ended.or_else(|| Some(Standing::With(self.with.get(id)?.recipient.clone()?)))
    }

    /// Ask `id` as last read, while another Fonso has it.
    pub fn with_fonso(&self, id: &str) -> Option<&Ask> {
        self.with.get(id)
    }

    /// The computer that ask `id` was read from, if another Fonso has it or had it
    /// when it ended. Its files are read from there, and by their own ids:
    /// prefrontal refuses the person a file that is named by such an ask.
    pub fn apart(&self, id: &str) -> Option<Option<&str>> {
        self.apart.get(id).map(Option::as_deref)
    }

    /// Notes from which computer `ask` was read, if another Fonso has or had it.
    pub fn read_from(&mut self, ask: &Ask, computer: Option<&str>) {
        if ask.recipient.is_some() {
            self.apart
                .insert(ask.id.clone(), computer.map(str::to_owned));
        } else {
            self.apart.remove(&ask.id);
        }
    }

    /// Whether the call of an ask in `ids` says that the ask is over, which isn't
    /// noted yet, while this still has another Fonso as the one it waits for.
    pub fn is_news<'a>(&self, mut ids: impl Iterator<Item = &'a String>) -> bool {
        ids.any(|id| self.with.contains_key(id) && !self.over.contains(id))
    }

    /// The calls of these asks say that the asks are over: what was read of them
    /// while another Fonso had them is due to be read again.
    pub fn over(&mut self, ids: &std::collections::BTreeSet<String>) {
        let held = ids.iter().filter(|id| self.with.contains_key(*id));
        let held: Vec<String> = held.cloned().collect();
        self.over.extend(held);
    }

    /// Whether any of these asks, which wait on the person, is one that another Fonso
    /// had when it was last read.
    pub fn was_with_fonso(&self, waiting: &HashSet<String>) -> bool {
        self.with.keys().any(|id| waiting.contains(id))
    }

    /// These asks wait on the person now. What was read of one while another Fonso
    /// had it is over, and it is read again once it has left the person's list.
    pub fn passed_on(&mut self, waiting: &HashSet<String>) {
        self.with.retain(|id, _| !waiting.contains(id));
        self.over.retain(|id| !waiting.contains(id));
        self.apart.retain(|id, _| !waiting.contains(id));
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
    /// read and not waiting after a failure. One that another Fonso has is due once
    /// its call says that it is over. Changes nothing.
    pub fn ending_due(&self, id: &str, now: Instant) -> bool {
        !self.ended.contains_key(id)
            && (!self.with.contains_key(id) || self.over.contains(id))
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
    /// is a failure too: it is read again after the pause. So is one that another
    /// Fonso still has after its call said that it is over.
    pub fn apply_ending(
        &mut self,
        id: &str,
        result: Result<Option<(Ask, Closing)>, String>,
        now: Instant,
    ) -> Option<Duration> {
        let chat = self.reading.remove(id);
        let ended = match result {
            Ok(Some((ask, Closing::WithFonso))) => {
                self.with.insert(id.to_string(), ask);
                if self.over.contains(id) {
                    self.waiting.insert(id.to_string(), now + RETRY_AFTER);
                    return Some(RETRY_AFTER);
                }
                self.waiting.remove(id);
                return None;
            }
            Ok(Some((ask, closing))) => Ended::Closed {
                closing,
                answer: ask.answer,
                options: ask.options.into_iter().map(|option| option.label).collect(),
                form: ask.form.is_some(),
                recipient: ask.recipient,
            },
            Ok(None) => {
                self.gone.extend(chat.map(|chat| (id.to_string(), chat)));
                Ended::Pruned
            }
            Err(reason) => {
                crate::log_line!("ask calls: ask {id} couldn't be read: {reason}");
                self.waiting.insert(id.to_string(), now + RETRY_AFTER);
                return Some(RETRY_AFTER);
            }
        };
        self.waiting.remove(id);
        self.with.remove(id);
        self.over.remove(id);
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
            assert_eq!(
                Standing::Ended(ended).words(sentences::Language::English).0,
                words
            );
        }
        // A form that went ahead on silence took its recommendations.
        let form = Standing::Ended(Ended::Closed {
            closing: Closing::Proceeded { at: 0, with: None },
            answer: None,
            options: Vec::new(),
            form: true,
            recipient: None,
        });
        assert_eq!(
            form.words(sentences::Language::English).0,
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

    fn read(text: &str) -> Result<Option<(Ask, Closing)>, String> {
        let sample: serde_json::Value = serde_json::from_str(text).unwrap();
        super::super::asks::closed(&serde_json::to_vec(&sample["reply"]).unwrap())
    }

    /// An ask that another Fonso has is read once, and again only after something said
    /// that this is over: its call, or the list of the asks waiting on the person.
    #[test]
    fn an_ask_with_another_fonso_is_read_again_once_that_is_over() {
        let open = || read(fixture!("ask-recipient-v1/get-open.json"));
        let answered = || read(fixture!("ask-recipient-v1/get-answered.json"));
        let words = |all: &AskCalls| {
            all.standing("ask_hire")
                .unwrap()
                .words(sentences::Language::English)
                .0
        };
        let key: Key = ("broca".into(), "birch".into());
        let now = Instant::now();
        let ids = ["ask_hire".to_owned()].into_iter().collect();
        let waiting: HashSet<String> = ["ask_hire".to_owned()].into();

        let mut all = AskCalls::default();
        all.begin_ending(&key, "ask_hire");
        assert_eq!(all.apply_ending("ask_hire", open(), now), None);
        assert_eq!(words(&all), "Waits for Ada");
        assert!(!all.ending_due("ask_hire", now + RETRY_AFTER * 9));

        // Its call says that it is over. A read that is too early for the answer goes
        // again after the pause.
        assert!(all.is_news([&"ask_hire".to_owned()].into_iter()));
        all.over(&ids);
        assert!(!all.is_news([&"ask_hire".to_owned()].into_iter()));
        assert!(all.ending_due("ask_hire", now));
        assert_eq!(all.apply_ending("ask_hire", open(), now), Some(RETRY_AFTER));
        assert_eq!(words(&all), "Waits for Ada");
        assert!(!all.ending_due("ask_hire", now));
        let later = now + RETRY_AFTER;
        assert!(all.ending_due("ask_hire", later));
        assert_eq!(all.apply_ending("ask_hire", answered(), later), None);
        assert_eq!(words(&all), "Ada answered \u{b7} Continue");
        assert!(!all.ending_due("ask_hire", later + RETRY_AFTER));

        // Ada passed it on: what was read of it is let go of, and it is read again
        // once it has left the person's list.
        let mut all = AskCalls::default();
        assert_eq!(all.apply_ending("ask_hire", open(), now), None);
        all.read_from(&open().unwrap().unwrap().0, Some("studio"));
        assert_eq!(all.apart("ask_hire"), Some(Some("studio")));
        assert!(all.was_with_fonso(&waiting));
        all.passed_on(&waiting);
        assert!(all.standing("ask_hire").is_none());
        assert_eq!(all.apart("ask_hire"), None);
        assert!(all.ending_due("ask_hire", now));
    }

    #[test]
    fn a_chat_over_another_link_asks_again_for_what_was_being_read() {
        let key: Key = ("broca".into(), "alfonso:head".into());
        let other: Key = (key.0.clone(), "another-chat".into());
        let mut all = AskCalls::default();
        let now = Instant::now();
        all.begin_ending(&key, "ended");
        let answered = read(fixture!("ask-recipient-v1/get-answered.json"));
        assert_eq!(all.apply_ending("ended", answered, now), None);
        // The computer that the chat's Fonso leaves can answer that it doesn't keep
        // the ask before anybody here knows of the move.
        for (chat, id) in [(&key, "gone"), (&other, "gone elsewhere")] {
            all.begin_ending(chat, id);
            assert_eq!(all.apply_ending(id, Ok(None), now), None);
            assert_eq!(all.ending(id), Some(&Ended::Pruned));
            assert!(!all.ending_due(id, now + RETRY_AFTER));
        }
        all.begin_ending(&key, "retrying");
        assert!(
            all.apply_ending("retrying", Err("offline".into()), now)
                .is_some()
        );
        all.begin_ending(&key, "reading");
        all.begin_ending(&other, "reading elsewhere");
        all.read_over(&key);

        assert!(matches!(all.ending("ended"), Some(Ended::Closed { .. })));
        assert!(all.ending("gone").is_none() && all.ending_due("gone", now));
        assert_eq!(all.ending("gone elsewhere"), Some(&Ended::Pruned));
        assert!(!all.ending_due("retrying", now));
        // The read under way went with the old link, so nothing would ever
        // answer it.
        assert!(all.ending_due("reading", now));
        assert!(!all.ending_due("reading elsewhere", now));
    }
}
