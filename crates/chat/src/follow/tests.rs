//! One test for each step of the reader that no test over the app's
//! connection covers. Those stand in `alfonso-wire`, beside its driver.

use super::*;
use crate::transcript::{Transcript, Unlocking, readable_for, through};
use serde_json::json;
use std::collections::VecDeque;
use subc_protocol::ErrorBody;

/// Answers for a [`Follow`] by hand, and checks after every event that it
/// asks for no more than it may.
pub(super) struct Bench {
    pub follow: Follow,
    pub now: Millis,
    pub wake_at: Option<Millis>,
    /// What was asked and has neither ended nor been closed.
    pub open: VecDeque<Request>,
    pub updates: Vec<Update>,
    pub log: Vec<String>,
    readable: bool,
    connected: bool,
}

impl Bench {
    pub fn new(chat: Key, resume: Option<Held>) -> Self {
        Self {
            follow: Follow::new(chat, resume, Limits { page: 20 }),
            now: 0,
            wake_at: None,
            open: VecDeque::new(),
            updates: Vec::new(),
            log: Vec::new(),
            readable: false,
            connected: true,
        }
    }

    /// A chat that is shown and may be read.
    fn shown(resume: Option<Held>) -> Self {
        let mut bench = Self::hidden(resume);
        bench.give(Event::Shown(true));
        bench
    }

    fn hidden(resume: Option<Held>) -> Self {
        let mut bench = Self::new(chat(), resume);
        bench.give(Event::Readable(Readable::Ready));
        bench.updates.clear();
        bench
    }

    pub fn give(&mut self, event: Event) {
        match &event {
            Event::Readable(readable) => self.readable = *readable == Readable::Ready,
            Event::Connection(false) => {
                self.connected = false;
                self.open.clear();
            }
            Event::Connection(true) => self.connected = true,
            Event::Reply(id, _) => self.open.retain(|open| call(open) != Some(*id)),
            Event::Ended(id, _) => self.open.retain(|open| watch(open) != Some(*id)),
            _ => {}
        }
        let out = self.follow.handle(event, self.now);
        if !self.readable {
            // An app drops a page's request with the chat it was for.
            self.open.retain(|open| call(open).is_none());
        }
        self.updates.extend(out.updates);
        self.log.extend(out.log);
        for id in out.close {
            assert!(
                self.open.iter().any(|open| watch(open) == Some(id)),
                "closed a watch that isn't open"
            );
            self.open.retain(|open| watch(open) != Some(id));
        }
        self.open.extend(out.requests);
        self.wake_at = out.wake_at;
        let rows = self.open.iter().filter(|open| is_rows(open)).count();
        assert!(rows <= 1, "two requests for stored messages");
        let live = self.live();
        assert!(
            live.len() < 2 || (live.len() == 2 && live[0] != live[1]),
            "two watches of one kind"
        );
        if !self.readable || !self.connected {
            assert!(self.open.is_empty(), "asked while nothing may be read");
            assert_eq!(self.wake_at, None);
        }
    }

    /// Lets the pause that is due next run out, and returns how long it was.
    fn wait(&mut self) -> Millis {
        let due = self.wake_at.expect("something waits");
        let waited = due - self.now;
        if due > self.now {
            self.now = due - 1;
            let before = self.open.len();
            self.give(Event::Tick);
            assert_eq!(self.open.len(), before, "went on before the pause ran out");
        }
        self.now = due;
        self.give(Event::Tick);
        waited
    }

    /// The one request open for stored messages.
    fn rows(&self) -> &Request {
        self.open
            .iter()
            .find(|open| is_rows(open))
            .expect("asks for the stored messages")
    }

    fn params(&self) -> &Value {
        let (Request::Call { params, .. } | Request::Watch { params, .. }) = self.rows();
        params
    }

    fn assert_page(&self) {
        assert!(matches!(self.rows(), Request::Call { .. }));
        assert!(self.params().get("claim").is_none(), "a fresh newest page");
    }

    /// The transcript's watch stands open, or is being opened, from the
    /// message `since`.
    fn assert_watch(&self, since: &str) {
        assert!(matches!(self.rows(), Request::Watch { .. }));
        assert_eq!(self.params()["claim"]["sinceMessageId"], since);
    }

    fn assert_empty_watch(&self) {
        assert!(matches!(self.rows(), Request::Watch { .. }));
        assert_eq!(self.params()["claim"], json!({"heldVersion": "v1"}));
    }

    fn reply(&mut self, result: Result<Vec<u8>, Refusal>) {
        let id = call(self.rows()).expect("a page is asked");
        self.give(Event::Reply(id, result));
    }

    pub fn id(&self, what: Watched) -> WatchId {
        self.open
            .iter()
            .find_map(|open| match open {
                Request::Watch { id, what: open, .. } if *open == what => Some(*id),
                _ => None,
            })
            .expect("the watch is open")
    }

    fn open(&mut self) -> WatchId {
        let id = self.id(Watched::Transcript);
        self.give(Event::Opened(id));
        id
    }

    fn end(&mut self, result: Result<(), Refusal>) {
        let id = self.id(Watched::Transcript);
        self.give(Event::Ended(id, result));
    }

    fn live(&self) -> Vec<Watched> {
        self.open
            .iter()
            .filter_map(|open| match open {
                Request::Watch { what, .. } if *what != Watched::Transcript => Some(*what),
                _ => None,
            })
            .collect()
    }

    fn failures(&self) -> Vec<&str> {
        self.updates
            .iter()
            .filter_map(|update| match update {
                Update::Failed(words) => Some(words.as_str()),
                _ => None,
            })
            .collect()
    }
}

pub(super) fn is_rows(request: &Request) -> bool {
    matches!(
        request,
        Request::Call { .. }
            | Request::Watch {
                what: Watched::Transcript,
                ..
            }
    )
}

pub(super) fn call(request: &Request) -> Option<RequestId> {
    match request {
        Request::Call { id, .. } => Some(*id),
        Request::Watch { .. } => None,
    }
}

pub(super) fn watch(request: &Request) -> Option<WatchId> {
    match request {
        Request::Watch { id, .. } => Some(*id),
        Request::Call { .. } => None,
    }
}

fn chat() -> Key {
    ("broca".into(), "chat".into())
}

fn row(id: &str, ordinal: u64) -> Value {
    json!({"messageId": id, "ordinal": ordinal, "role": "assistant", "timestamp": 0,
        "parts": [{"type": "text", "text": "A message"}]})
}

fn result(body: Value) -> Result<Vec<u8>, Refusal> {
    Ok(serde_json::to_vec(&json!({ "result": body })).unwrap())
}

fn holding() -> Result<Vec<u8>, Refusal> {
    result(json!({"version": "v1", "messages": [row("m1", 1), row("m2", 2)]}))
}

fn empty() -> Result<Vec<u8>, Refusal> {
    result(json!({"version": "v1", "messages": []}))
}

fn matched() -> Vec<u8> {
    serde_json::to_vec(&json!({"claim": "matched", "vouchedFromMessageId": "m1", "newTurns": []}))
        .unwrap()
}

fn refused(code: &str) -> Refusal {
    Refusal::Module(ErrorBody::new(code, "not now"))
}

fn held() -> Option<Held> {
    through::chat(3).held_copy().cloned()
}

/// Follows a chat with messages, whose watch is asked for.
fn watching(shown: bool) -> Bench {
    let mut bench = if shown {
        Bench::shown(None)
    } else {
        Bench::hidden(None)
    };
    bench.reply(holding());
    bench.assert_watch("m2");
    bench.updates.clear();
    bench
}

fn watching_empty() -> Bench {
    let mut bench = Bench::hidden(None);
    bench.reply(empty());
    bench.assert_empty_watch();
    bench.updates.clear();
    bench
}

/* ----------------------------------------------------- who runs the chat */

/// The chats' requests stay behind the runner's record, the watches
/// included.
#[test]
fn an_unrecorded_runner_sends_no_chat_requests() {
    for (runner, asks) in [(None, false), (Some("broca"), true)] {
        let mut bench = Bench::new(chat(), None);
        bench.give(Event::Shown(true));
        bench.give(Event::Readable(readable_for("opencode", runner)));
        assert_eq!(!bench.open.is_empty(), asks, "{runner:?}");
    }
}

#[test]
fn an_unknown_runner_sends_no_chat_requests() {
    for (runner, asks) in [("own-server", false), ("thalamus-pi", true)] {
        let mut bench = Bench::new(chat(), None);
        bench.give(Event::Shown(true));
        bench.give(Event::Readable(readable_for("opencode", Some(runner))));
        assert_eq!(!bench.open.is_empty(), asks, "{runner}");
    }
}

#[test]
fn a_change_of_who_runs_the_chat_closes_everything_and_reads_it_anew() {
    let mut bench = Bench::shown(held());
    assert_eq!(bench.params()["claim"]["sinceMessageId"], "m3");
    let late = call(bench.rows()).unwrap();
    bench.give(Event::Readable(Readable::Unrecorded));
    // The answer to the request given up is on its way still.
    bench.updates.clear();
    bench.give(Event::Reply(late, holding()));
    assert!(bench.updates.is_empty(), "took an answer it gave up");
    bench.give(Event::Readable(Readable::Ready));
    bench.assert_page();
    assert_eq!(bench.live(), [Watched::Display, Watched::Notices]);
    // The same answer again changes nothing, though the chat hears it.
    let before = bench.open.clone();
    bench.give(Event::Readable(Readable::Ready));
    assert_eq!(bench.open, before);
    assert_eq!(bench.updates.len(), 2);
}

/* ------------------------------------------------------------------ page */

#[test]
fn the_app_says_how_many_messages_a_page_has() {
    let bench = Bench::shown(None);
    assert_eq!(bench.params()["limit"], 20);
    let bench = Bench::shown(held());
    assert_eq!(bench.params()["limit"], 20);
}

#[test]
fn page_that_cannot_be_read_as_one_waits_longer_each_time() {
    let mut bench = Bench::hidden(None);
    for pause in [1_000, 2_000, 4_000] {
        bench.reply(Ok(b"{".to_vec()));
        assert_eq!(bench.wait(), pause);
        bench.assert_page();
    }
    assert_eq!(bench.failures().len(), 3);
    bench.reply(holding());
    bench.end(Ok(()));
    bench.wait();
    bench.reply(Err(refused("busy")));
    assert_eq!(bench.wait(), 1_000, "a page that arrived starts it over");
}

#[test]
fn page_refused_because_the_agent_moved_is_read_again_after_five_minutes() {
    let mut bench = Bench::hidden(None);
    bench.reply(Err(refused("session_held_elsewhere")));
    assert_eq!(bench.failures().len(), 1);
    assert_eq!(bench.wait(), 300_000);
    bench.assert_page();
    bench.reply(Err(refused("busy")));
    assert_eq!(bench.wait(), 1_000, "it doesn't count as a failure");
}

#[test]
fn page_refused_otherwise_says_why_and_waits() {
    let mut bench = Bench::hidden(None);
    let mut body = ErrorBody::new("provider_unavailable", "locked");
    body.detail = Some(json!({"cause": "key_unavailable"}));
    bench.reply(Err(Refusal::Module(body)));
    assert!(matches!(
        bench.updates[..],
        [Update::Unlocking {
            cause: Unlocking::KeyUnavailable,
            ..
        }]
    ));
    assert_eq!(bench.wait(), 1_000);
    bench.assert_page();
}

/// A page can hold messages and still have nothing to watch from.
#[test]
fn page_without_a_version_is_read_again_at_the_end_of_the_next_reply() {
    let mut bench = Bench::shown(None);
    bench.reply(result(json!({"messages": [row("m1", 1)]})));
    assert!(!bench.open.iter().any(is_rows));
    let words = bench.id(Watched::Display);
    bench.give(Event::Opened(words));
    let frames = |seq: u64, frame: Value| {
        serde_json::to_vec(&json!({"seq": seq, "frames": [{"seq": seq, "frame": frame}]})).unwrap()
    };
    let gap = json!({"seq": 1, "frame": {"kind": "display_gap"}});
    bench.give(Event::Notice(words, serde_json::to_vec(&gap).unwrap()));
    assert!(!bench.open.iter().any(is_rows), "nothing has ended yet");
    bench.give(Event::Notice(
        words,
        frames(2, json!({"kind": "display_end"})),
    ));
    bench.assert_page();
    // One that ended while the page was read isn't lost.
    bench.give(Event::Notice(
        words,
        frames(3, json!({"kind": "display_end"})),
    ));
    bench.reply(result(json!({"messages": []})));
    bench.assert_page();
    bench.reply(result(json!({"messages": []})));
    assert!(!bench.open.iter().any(is_rows), "each end is used once");
    // A chat shown again may have missed one.
    bench.give(Event::Shown(false));
    assert!(!bench.open.iter().any(is_rows));
    bench.give(Event::Shown(true));
    bench.assert_page();
}

/* ---------------------------------------------------------------- resume */

#[test]
fn resume_with_a_verdict_that_does_not_apply_reads_the_page() {
    let mut bench = Bench::hidden(held());
    bench.reply(result(json!({"claim": "a_new_verdict"})));
    bench.assert_page();
    assert_eq!(bench.wake_at, None);
}

#[test]
fn resume_with_any_other_failure_reads_the_page_and_tells_nobody() {
    for failure in [
        Ok(b"{".to_vec()),
        Err(refused("busy")),
        Err(Refusal::Other("The reader can't be reached.".into())),
    ] {
        let mut bench = Bench::hidden(held());
        bench.reply(failure);
        bench.assert_page();
        assert!(bench.updates.is_empty());
    }
}

#[test]
fn a_chat_no_app_may_read_ends_everything() {
    for resume in [None, held()] {
        let mut bench = Bench::shown(resume);
        bench.reply(Err(refused("chat_not_readable")));
        assert!(bench.open.is_empty());
        assert!(matches!(bench.updates.last(), Some(Update::NotReadable(_))));
        assert_eq!(bench.wake_at, None);
        bench.updates.clear();
        bench.give(Event::Shown(false));
        bench.give(Event::Connection(false));
        bench.give(Event::Connection(true));
        bench.give(Event::Readable(Readable::Ready));
        assert!(bench.updates.is_empty() && bench.open.is_empty());
    }
}

/* ----------------------------------------------------------------- watch */

#[test]
fn watch_that_lost_its_route_opens_again_with_the_same_claim() {
    let mut bench = watching(true);
    let claim = bench.params().clone();
    for pause in [1_000, 2_000] {
        bench.open();
        bench.end(Err(Refusal::RouteDead("the route is gone".into())));
        // The live watches have pauses of their own; none runs here.
        assert_eq!(bench.wait(), pause);
        assert_eq!(bench.params(), &claim);
    }
    assert!(bench.updates.is_empty(), "a lost route is no failure");
    let id = bench.open();
    bench.give(Event::Notice(id, matched()));
    bench.end(Err(Refusal::RouteDead("the route is gone".into())));
    assert_eq!(bench.wait(), 1_000, "a notice starts the pause over");
}

#[test]
fn watch_refused_before_it_opened_says_so_and_one_that_ended_after_only_logs() {
    let mut bench = watching(false);
    bench.end(Err(refused("busy")));
    assert_eq!(bench.failures().len(), 1);
    assert_eq!(bench.wait(), 1_000);
    bench.assert_page();

    let mut bench = watching(false);
    bench.open();
    bench.end(Err(refused("busy")));
    assert!(bench.failures().is_empty());
    assert_eq!(
        bench.log.last().unwrap(),
        "transcript: chat: the watch ended, Chat Views is busy right now. The app tries again."
    );
    assert_eq!(bench.wait(), 1_000);
    bench.assert_page();
}

#[test]
fn watch_that_sent_something_and_ended_reads_the_page_at_once() {
    let mut bench = watching(false);
    let id = bench.open();
    bench.give(Event::Notice(id, matched()));
    bench.end(Ok(()));
    bench.assert_page();
    bench.reply(holding());
    bench.open();
    assert_eq!(
        bench.log.last().unwrap(),
        "transcript: chat: the watch reopened after the watch closed normally"
    );
}

/// Once the watch confirmed what is held, that is what the next claim names.
#[test]
fn watch_whose_claim_was_answered_makes_a_new_one_after_a_refusal() {
    let mut bench = watching(true);
    let id = bench.open();
    let more =
        json!({"claim": "matched", "vouchedFromMessageId": "m1", "newTurns": [row("m3", 3)]});
    bench.give(Event::Notice(id, serde_json::to_vec(&more).unwrap()));
    bench.end(Err(refused("observation_unstable")));
    assert_eq!(bench.wait(), 250);
    bench.assert_watch("m3");
}

#[test]
fn reread_closes_the_watch_and_reads_the_page() {
    let mut chat = through::chat(401);
    let mut bench = Bench::hidden(chat.held_copy().cloned());
    bench.reply(result(
        json!({"claim": "matched", "vouchedFromMessageId": "m1", "newTurns": []}),
    ));
    assert!(
        bench.follow.watched_floor().is_none(),
        "nobody listens before the watch stands"
    );
    bench.open();
    assert!(bench.follow.watched_floor().is_some());
    cut_away(&mut chat);
    bench.give(Event::Reread);
    bench.assert_page();
}

#[test]
fn reread_that_was_due_before_the_watch_stood_counts_once_it_does() {
    let mut chat = through::chat(401);
    let mut bench = Bench::hidden(chat.held_copy().cloned());
    bench.reply(result(
        json!({"claim": "matched", "vouchedFromMessageId": "m1", "newTurns": []}),
    ));
    cut_away(&mut chat);
    bench.open();
    bench.assert_page();
}

/// Cuts `chat` and lets it hear a row from below the cut.
fn cut_away(chat: &mut Transcript) {
    assert!(chat.cut_history());
    chat.apply_alone(Update::Turns(through::rows(5, 5)));
}

/* ----------------------------------------------------------- empty watch */

#[test]
fn empty_watch_that_cannot_be_applied_waits_and_reads_the_page() {
    for notice in [
        json!({"unchanged": true, "version": "another"}),
        json!({"claim": "cursor_expired", "version": "v2"}),
        json!(17),
    ] {
        let mut bench = watching_empty();
        let id = bench.open();
        bench.give(Event::Notice(id, serde_json::to_vec(&notice).unwrap()));
        assert!(bench.open.is_empty(), "{notice}");
        assert_eq!(bench.wait(), 1_000, "{notice}");
        bench.assert_page();
    }
}

#[test]
fn empty_watch_of_a_history_being_taken_in_says_so_and_reads_the_page() {
    let mut bench = watching_empty();
    let id = bench.open();
    let intake = json!({"unchanged": true, "version": "v1", "historyIntake": "running"});
    bench.give(Event::Notice(id, serde_json::to_vec(&intake).unwrap()));
    assert!(matches!(bench.updates[..], [Update::Intake]));
    assert_eq!(bench.wait(), 1_000);
    bench.assert_page();
}

/// The three ways a reader says that it takes no claim for an empty page.
/// Only one sent before the watch stood is a failure of its own.
#[test]
fn empty_watch_refused_for_good_reads_pages_at_the_end_of_replies_instead() {
    let terminal = json!({"error": {"code": "invalid_claim", "message": "no", "terminal": true}});
    for by_notice in [true, false] {
        let mut bench = watching_empty();
        let id = bench.open();
        if by_notice {
            bench.give(Event::Notice(id, serde_json::to_vec(&terminal).unwrap()));
        } else {
            bench.end(Err(refused("invalid_claim")));
        }
        bench.assert_page();
        assert!(bench.failures().is_empty());
        bench.reply(empty());
        assert!(bench.open.is_empty(), "made the refused claim again");
        assert_eq!(bench.wake_at, None);
    }
    let mut bench = watching_empty();
    bench.end(Err(refused("invalid_claim")));
    assert_eq!(bench.failures().len(), 1);
    bench.wait();
    bench.reply(empty());
    bench.assert_empty_watch();
}

#[test]
fn empty_watch_that_lost_its_route_opens_again() {
    let mut bench = watching_empty();
    bench.end(Err(Refusal::RouteDead("the route is gone".into())));
    assert_eq!(bench.wait(), 1_000);
    bench.assert_empty_watch();
}

/// The page read in between has tries of its own.
#[test]
fn empty_watch_goes_on_counting_its_tries_after_a_page_was_read() {
    let mut bench = watching_empty();
    bench.give(Event::Shown(true));
    let unstable = || Err(refused("observation_unstable"));
    for pause in [250, 1_000] {
        bench.end(unstable());
        assert_eq!(bench.wait(), pause);
    }
    for pause in [5_000, 10_000, 20_000] {
        bench.end(Err(refused("watch_capacity")));
        assert_eq!(bench.wait(), pause);
    }
    assert_eq!(bench.params()["claim"], json!({"heldVersion": "v1"}));
    bench.reply(result(json!({"unchanged": true, "version": "v1"})));
    bench.assert_empty_watch();
    bench.end(unstable());
    assert_eq!(bench.wait(), 2_000);
    bench.end(unstable());
    bench.assert_page();
}

/* ------------------------------------------------- live words and notices */

#[test]
fn hiding_closes_the_live_watches_once_and_showing_opens_them_again() {
    let mut bench = watching(true);
    let old = bench.id(Watched::Display);
    bench.give(Event::Ended(old, Ok(())));
    assert_eq!(bench.wait(), 1_000);
    let old = bench.id(Watched::Display);
    bench.give(Event::Shown(false));
    assert!(matches!(bench.updates[..], [Update::Unwatched]));
    assert_eq!(bench.live(), []);
    bench.assert_watch("m2");
    bench.give(Event::Shown(false));
    assert_eq!(bench.updates.len(), 1);
    bench.give(Event::Shown(true));
    assert_eq!(bench.live(), [Watched::Display, Watched::Notices]);
    // What the closed watch had on its way isn't taken for the new one's.
    let gap = json!({"seq": 1, "frame": {"kind": "display_gap"}});
    bench.give(Event::Notice(old, serde_json::to_vec(&gap).unwrap()));
    bench.give(Event::Ended(old, Err(refused("busy"))));
    assert_eq!(bench.updates.len(), 1);
    assert_eq!(bench.live(), [Watched::Display, Watched::Notices]);
    let new = bench.id(Watched::Display);
    bench.give(Event::Ended(new, Ok(())));
    assert_eq!(bench.wait(), 1_000, "with fresh pauses");
}

#[test]
fn live_words_that_stood_ten_seconds_start_their_pause_over() {
    let mut bench = watching(true);
    for (stood, pause) in [(0, 1_000), (9_999, 2_000), (10_000, 1_000)] {
        let id = bench.id(Watched::Display);
        bench.give(Event::Opened(id));
        bench.now += stood;
        bench.give(Event::Ended(id, Ok(())));
        assert_eq!(bench.wait(), pause, "after {stood} ms");
    }
}

#[test]
fn a_failure_of_the_live_words_is_logged_once_until_they_deliver() {
    let mut bench = watching(true);
    let failures = |bench: &Bench| {
        let line = "display: Chat Views is busy right now. The app tries again.";
        bench.log.iter().filter(|logged| *logged == line).count()
    };
    for _ in 0..3 {
        let id = bench.id(Watched::Display);
        bench.give(Event::Ended(id, Err(refused("busy"))));
        bench.wait();
    }
    assert_eq!(failures(&bench), 1);
    let id = bench.id(Watched::Display);
    let gap = json!({"seq": 1, "frame": {"kind": "display_gap"}});
    bench.give(Event::Notice(id, serde_json::to_vec(&gap).unwrap()));
    bench.give(Event::Ended(id, Err(refused("busy"))));
    assert_eq!(failures(&bench), 2);
}

/* ------------------------------------------------- the app's connection */

/// Every state the stored messages can be in, by what they go on with.
#[test]
fn connection_away_keeps_what_is_held_and_goes_on_from_it() {
    type Step = fn() -> Bench;
    type After = fn(&Bench);
    let page: After = Bench::assert_page;
    let watch: After = |bench| bench.assert_watch("m2");
    let resumed: After = |bench| bench.assert_watch("m3");
    let empty_watch: After = Bench::assert_empty_watch;
    let states: [(&str, Step, After); 14] = [
        ("Page", || Bench::hidden(None), page),
        (
            "a pause after a page",
            || {
                let mut bench = Bench::hidden(None);
                bench.reply(Err(refused("session_held_elsewhere")));
                bench
            },
            page,
        ),
        ("Resume", || Bench::hidden(held()), resumed),
        (
            "Resume, asked again",
            || {
                let mut bench = Bench::shown(held());
                bench.reply(Err(refused("observation_unstable")));
                bench
            },
            resumed,
        ),
        ("Watch", || watching(false), watch),
        (
            "Watch, open",
            || {
                let mut bench = watching(false);
                let id = bench.open();
                bench.give(Event::Notice(id, matched()));
                bench
            },
            watch,
        ),
        (
            "Watch, asked again while hidden",
            || {
                let mut bench = watching(false);
                bench.end(Err(refused("observation_unstable")));
                assert_eq!(bench.wake_at, None);
                bench
            },
            watch,
        ),
        (
            "a pause after a lost route",
            || {
                let mut bench = watching(false);
                bench.end(Err(Refusal::RouteDead("gone".into())));
                bench
            },
            watch,
        ),
        (
            "a pause for capacity",
            || {
                let mut bench = watching(true);
                bench.end(Err(refused("watch_capacity")));
                bench
            },
            watch,
        ),
        (
            "a pause after a refused watch",
            || {
                let mut bench = watching(false);
                bench.end(Err(refused("busy")));
                bench
            },
            page,
        ),
        ("EmptyWatch", watching_empty, empty_watch),
        (
            "a pause for capacity of an empty watch",
            || {
                let mut bench = watching_empty();
                bench.end(Err(refused("watch_capacity")));
                bench
            },
            empty_watch,
        ),
        (
            "EmptyPage",
            || {
                let mut bench = watching_empty();
                bench.now += 30_000;
                bench.give(Event::Shown(true));
                bench.end(Err(refused("watch_capacity")));
                bench.wait();
                assert!(call(bench.rows()).is_some());
                bench
            },
            empty_watch,
        ),
        (
            "AwaitEnd",
            || {
                let mut bench = Bench::hidden(None);
                bench.reply(result(json!({"messages": []})));
                assert!(bench.open.is_empty());
                bench
            },
            page,
        ),
    ];
    for (state, step, after) in states {
        eprintln!("{state}");
        let mut bench = step();
        let gone = bench.open.clone();
        bench.updates.clear();
        bench.give(Event::Connection(false));
        assert!(bench.updates.is_empty(), "{state}: said something failed");
        // What was open is done with.
        for request in &gone {
            match request {
                Request::Call { id, .. } => bench.give(Event::Reply(*id, holding())),
                Request::Watch { id, .. } => {
                    bench.give(Event::Notice(*id, matched()));
                    bench.give(Event::Ended(*id, Err(refused("busy"))));
                }
            }
        }
        bench.now += 1_000_000;
        bench.give(Event::Tick);
        bench.give(Event::Connection(false));
        assert!(bench.updates.is_empty(), "{state}");

        bench.give(Event::Connection(true));
        after(&bench);
        assert_eq!(bench.wake_at, None, "{state}: waits though it is back");
        let live = bench.live().len();
        assert_eq!(live, if bench.follow.shown { 2 } else { 0 }, "{state}");
        let open = bench.open.clone();
        bench.give(Event::Connection(true));
        assert_eq!(bench.open, open, "{state}: back twice");
        assert!(bench.updates.is_empty(), "{state}");
    }
}

#[test]
fn connection_back_starts_every_pause_and_every_count_of_tries_over() {
    let mut bench = watching(true);
    let unstable = || Err(refused("observation_unstable"));
    let away_and_back = |bench: &mut Bench| {
        bench.give(Event::Connection(false));
        bench.give(Event::Connection(true));
    };
    for _ in 0..2 {
        bench.end(unstable());
        assert_eq!(bench.wait(), 250);
        bench.end(unstable());
        away_and_back(&mut bench);
        bench.end(Err(refused("watch_capacity")));
        assert_eq!(bench.wait(), 5_000);
        bench.end(Err(Refusal::RouteDead("gone".into())));
        assert_eq!(bench.wait(), 1_000);
        let words = bench.id(Watched::Display);
        bench.give(Event::Ended(words, Ok(())));
        assert_eq!(bench.wait(), 1_000);
        away_and_back(&mut bench);
    }
}

#[test]
fn hidden_and_shown_while_the_connection_is_away() {
    // Hidden, and still so when it is back: said once.
    let mut bench = watching(true);
    bench.give(Event::Connection(false));
    bench.give(Event::Shown(false));
    assert!(bench.updates.is_empty());
    bench.give(Event::Connection(true));
    assert!(matches!(bench.updates[..], [Update::Unwatched]));
    assert_eq!(bench.live(), []);
    bench.assert_watch("m2");

    // Hidden and shown again: the watches open as after any other absence.
    let mut bench = watching(true);
    bench.give(Event::Connection(false));
    bench.give(Event::Shown(false));
    bench.give(Event::Shown(true));
    bench.give(Event::Connection(true));
    assert!(bench.updates.is_empty());
    assert_eq!(bench.live(), [Watched::Display, Watched::Notices]);

    // Shown for the first time.
    let mut bench = watching(false);
    bench.give(Event::Connection(false));
    bench.give(Event::Shown(true));
    bench.give(Event::Connection(true));
    assert_eq!(bench.live(), [Watched::Display, Watched::Notices]);
}

#[test]
fn who_runs_the_chat_counts_once_the_connection_is_back() {
    // From the very start.
    let mut bench = Bench::new(chat(), held());
    bench.give(Event::Connection(false));
    bench.give(Event::Shown(true));
    bench.give(Event::Readable(Readable::Ready));
    assert!(bench.updates.is_empty());
    bench.give(Event::Connection(true));
    assert!(matches!(
        bench.updates[..],
        [Update::Readable(Readable::Ready)]
    ));
    assert_eq!(bench.params()["claim"]["sinceMessageId"], "m3");
    assert_eq!(bench.live(), [Watched::Display, Watched::Notices]);

    // Another runner took the chat meanwhile.
    let mut bench = watching(true);
    bench.give(Event::Connection(false));
    bench.give(Event::Readable(Readable::Unsupported));
    bench.give(Event::Connection(true));
    assert!(bench.open.is_empty());
    assert!(matches!(
        bench.updates[..],
        [Update::Readable(Readable::Unsupported)]
    ));
}
