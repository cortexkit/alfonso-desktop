//! How long the app tries a message again by itself that Occipital or the
//! runner keeps refusing for now, on clocks the test moves.

use serde_json::{Value, json};
use subc_client_rs::CallError;

use super::*;
use crate::wire::unsent::CLOSED_WHILE_SENDING;

/// When the message is first refused, in Unix milliseconds: 14:22 on
/// 14 November 2023.
const T0: i64 = 1_699_971_720_000;
const SECOND: i64 = 1_000;
const MINUTE: i64 = 60 * SECOND;
const END: i64 = T0 + 10 * MINUTE;

const WITHDRAWN: &str =
    fixture!("phone-reader-catalog-withdrawn-v1/01-send-refused-withdrawn.json");
const UNREADABLE: &str =
    fixture!("phone-reader-catalog-withdrawn-v1/02-send-refused-unreadable.json");

type Answer = Result<Vec<u8>, CallError>;

fn refused(detail: Value) -> Answer {
    let mut body = subc_protocol::ErrorBody::new("runner_refused", "refused");
    body.detail = Some(detail);
    Err(CallError::Module(body))
}

fn recorded(reply: &str) -> Answer {
    Err(CallError::Module(serde_json::from_str(reply).unwrap()))
}

/// A runner or a service that is busy and names no time.
fn busy() -> Answer {
    refused(json!({"class": "transient"}))
}

fn busy_for(wait: i64) -> Answer {
    refused(json!({"class": "transient", "retryAfterMs": wait}))
}

/// The send never left: the service can't be reached.
fn unreachable() -> Answer {
    Err(CallError::from(
        subc_protocol::FrameBuildError::BodyExceedsMax {
            body_len: 2,
            max: 1,
        },
    ))
}

fn taken() -> Answer {
    Ok(br#"{"result":{"ok":true}}"#.to_vec())
}

/// One message, and the time on both clocks the outbox goes by.
struct Chat {
    outbox: Outbox,
    now: i64,
}

impl Chat {
    /// A message whose first try is answered with `first` at [`T0`].
    fn new(first: Answer) -> Self {
        let mut chat = Self {
            outbox: Outbox {
                sent: vec![Sent::for_test("Ship it", SendState::Sending)],
                editing: Vec::new(),
            },
            now: T0,
        };
        chat.answer(first);
        chat
    }

    fn answer(&mut self, answer: Answer) {
        let sent = self.outbox.sent[0].clone();
        assert_eq!(sent.state, SendState::Sending, "nothing was on its way");
        let delivery = sent.recorded_delivery(answer);
        self.outbox.apply_delivery_at(&sent.id, delivery, self.now);
    }

    fn poll(&mut self) -> Retries {
        self.outbox
            .due_retries_at((self.now - T0) as f64 / 1000., self.now)
    }

    /// Moves to `until` a second at a time, answering each try the app makes
    /// by itself with `answer`, a second after it left. When each left.
    fn run(&mut self, until: i64, mut answer: impl FnMut() -> Answer) -> Vec<i64> {
        let mut tries = Vec::new();
        while self.now < until {
            let due = self.poll().due;
            if !due.is_empty() {
                assert_eq!(due, ["client-1"], "a try went under another id");
                tries.push(self.now);
            }
            self.now += SECOND;
            if !due.is_empty() {
                self.answer(answer());
            }
        }
        tries
    }

    /// The app closes, the clock moves to `at`, and the app opens again.
    fn reopen(&mut self, at: i64) {
        let kept = serde_json::to_string(&self.outbox.kept()["a"]).unwrap();
        let read: Vec<SavedMessage> = serde_json::from_str(&kept).unwrap();
        self.outbox = Outbox::default();
        self.outbox.restore_kept("a", &read, CLOSED_WHILE_SENDING);
        self.now = at;
    }

    fn waits(&self) -> bool {
        self.outbox.sent[0].resends()
    }

    fn shown(&self) -> Standing {
        standing_behind(
            &self.outbox.sent[0],
            (None, None),
            "Abel",
            Computers {
                moved_to: || None,
                serving: Some("Studio"),
                naming: Default::default(),
            },
            |at| crate::model::written_at(at, self.now, Zone::Utc),
            (self.now, || self.now),
            Zone::Utc,
        )
    }

    /// It reads as not sent, with Send again, and nothing sends it.
    #[track_caller]
    fn assert_ended(&mut self, line: &str) {
        assert!(!self.waits(), "the app still tries it by itself");
        let shown = self.shown();
        assert_eq!(shown.line, line);
        assert_eq!(shown.reason, None);
        assert_eq!(
            shown.choices().collect::<Vec<_>>(),
            [Choice::TryAgain, Choice::Discard]
        );
        let (now, outbox) = (self.now, &mut self.outbox);
        outbox.retry_waiting_now();
        let later = outbox.due_retries_at(1e9, now + 1_000 * MINUTE);
        assert_eq!(later, Retries::default(), "it was tried again");
    }
}

/// Tried every thirty seconds, for the last time before ten minutes are
/// over; at ten minutes it is not sent, without another try. The window is
/// woken for that end.
#[test]
fn a_message_refused_for_ten_minutes_is_not_sent_and_not_tried_again() {
    let mut chat = Chat::new(recorded(WITHDRAWN));
    let tries = chat.run(END - SECOND, || recorded(WITHDRAWN));
    // Each answer takes a second, so the tries are 31 seconds apart.
    assert_eq!(tries.len(), 19, "{tries:?}");
    assert_eq!(tries[0], T0 + 30 * SECOND);
    assert_eq!(tries[18], T0 + (18 * 31 + 30) * SECOND);
    assert!(chat.waits());
    let last = chat.poll();
    assert!(last.due.is_empty());
    assert_eq!(last.next, Some(600.), "nothing wakes the window at the end");

    chat.now = END;
    let end = chat.poll();
    assert!(end.due.is_empty(), "it was tried at the end");
    assert!(end.marked, "the end doesn't draw the chat again");
    chat.assert_ended("Not sent: CortexKit no longer trusts its list of AI models.");
}

/// A try that left before the end may still be taken after it, and one
/// refused after it ends the message at once.
#[test]
fn the_last_try_counts_however_late_its_answer_comes() {
    for (answer, ended) in [(taken(), false), (recorded(UNREADABLE), true)] {
        let mut chat = Chat::new(recorded(UNREADABLE));
        chat.run(T0 + (18 * 31 + 30) * SECOND, || recorded(UNREADABLE));
        assert_eq!(chat.poll().due, ["client-1"], "the last try didn't leave");
        chat.now = END + 5 * SECOND;
        assert!(chat.poll().due.is_empty());
        assert_eq!(chat.outbox.sent[0].state, SendState::Sending);
        chat.answer(answer);
        if ended {
            chat.assert_ended("Not sent: Studio couldn\u{2019}t check the list of AI models.");
        } else {
            assert_eq!(chat.outbox.sent[0].state, SendState::Taken);
            assert_eq!(chat.outbox.sent[0].id, "client-1");
        }
    }
}

/// The end is ten minutes after the first refusal, whatever is refused
/// later and whenever the person tries it now.
#[test]
fn a_later_refusal_doesnt_move_the_end() {
    let until = |chat: &Chat| chat.shown().reason.unwrap();
    let mut chat = Chat::new(busy());
    chat.run(T0 + 7 * SECOND, busy);
    let first = until(&chat);
    assert!(first.ends_with(" until 14:32."), "{first}");
    chat.run(T0 + 5 * MINUTE, busy);
    assert_eq!(until(&chat), first);
    // The person's own try, refused for another reason.
    assert_eq!(chat.outbox.retry("client-1").as_deref(), Some("client-1"));
    chat.answer(recorded(WITHDRAWN));
    assert!(until(&chat).ends_with(" until 14:32."));
    chat.run(END + SECOND, busy);
    chat.assert_ended("Not sent: a service on this computer is starting or busy");
}

/// The ten minutes go on while the app is closed. Opened after the end, it
/// doesn't try the message; opened before it, it tries until the same end.
#[test]
fn the_ten_minutes_count_while_the_app_is_closed() {
    let mut chat = Chat::new(recorded(WITHDRAWN));
    chat.reopen(END + MINUTE);
    let first = chat.poll();
    assert!(first.due.is_empty(), "it was tried after the end");
    chat.assert_ended("Not sent: CortexKit no longer trusts its list of AI models.");
    // Closed and opened once more, it still isn't tried.
    chat.reopen(END + 2 * MINUTE);
    chat.assert_ended("Not sent: CortexKit no longer trusts its list of AI models.");

    let mut chat = Chat::new(recorded(WITHDRAWN));
    chat.reopen(T0 + 8 * MINUTE);
    assert_eq!(
        chat.outbox.sent[0].keeps_trying().map(|(_, end)| end),
        Some(END)
    );
    chat.outbox
        .due_retries_at(((8 * MINUTE) / SECOND) as f64, chat.now);
    let tries = chat.run(END + SECOND, || recorded(WITHDRAWN));
    assert_eq!(tries[0], T0 + 8 * MINUTE + 30 * SECOND);
    assert!(tries.last().unwrap() < &END);
    chat.assert_ended("Not sent: CortexKit no longer trusts its list of AI models.");
}

/// A named time is waited out first, and the ten minutes start after it. A
/// later one moves the end only when it lies past it.
#[test]
fn a_named_time_is_waited_out_before_the_ten_minutes_start() {
    let end = |chat: &Chat| chat.outbox.sent[0].keeps_trying().map(|(_, end)| end);
    // The runner asks for forty minutes, longer than the app tries itself.
    let mut chat = Chat::new(busy_for(40 * MINUTE));
    assert_eq!(end(&chat), Some(T0 + 50 * MINUTE));
    let tries = chat.run(T0 + 49 * MINUTE, busy);
    assert_eq!(tries[0], T0 + 40 * MINUTE, "the named time wasn't kept");
    assert_eq!(end(&chat), Some(T0 + 50 * MINUTE));

    // Shorter than thirty seconds is thirty seconds.
    let mut chat = Chat::new(busy_for(2 * SECOND));
    assert_eq!(end(&chat), Some(END + 30 * SECOND));
    // Named again within the ten minutes: the end stays.
    chat.run(T0 + 5 * MINUTE, || busy_for(45 * SECOND));
    assert_eq!(end(&chat), Some(END + 30 * SECOND));
    // Named past the end: waited out, with ten minutes after it.
    let left = chat.now;
    chat.run(left + 2 * MINUTE, || busy_for(60 * MINUTE));
    let moved = end(&chat).unwrap();
    assert!(moved > left + 70 * MINUTE, "it ends before the named time");
    chat.run(T0 + 60 * MINUTE, busy);
    assert!(chat.waits());
}

/// The runner names thirty seconds at every refusal, as it does while an
/// account is busy. Each answer comes a second after its try, so the last
/// one names a time just past the end: the end stays, the line names it and
/// not that time, and the message is not sent once it comes.
#[test]
fn a_short_time_named_at_every_refusal_doesnt_move_the_end() {
    let end = END + 30 * SECOND;
    let mut chat = Chat::new(busy_for(30 * SECOND));
    chat.run(end - 9 * SECOND, || busy_for(30 * SECOND));
    let sent = &chat.outbox.sent[0];
    assert_eq!(sent.keeps_trying().map(|(_, end)| end), Some(end));
    assert!(sent.not_before.unwrap() > end, "{:?}", sent.not_before);
    let shown = chat.shown();
    assert!(!shown.line.contains("Send again from"), "{}", shown.line);
    let reason = shown.reason.as_deref().unwrap();
    assert!(reason.ends_with(" until 14:32."), "{reason}");
    assert_eq!(shown.choices().collect::<Vec<_>>(), [Choice::Delete]);

    chat.run(end, || panic!("it was tried after the end"));
    assert!(chat.waits());
    chat.now = end;
    assert!(chat.poll().marked);
    chat.assert_ended("Not sent: a service on this computer is starting or busy");
}

/// A message that can't reach the service waits without an end, also one
/// whose module is only starting.
#[test]
fn a_message_that_cant_reach_the_service_never_ends() {
    let mut chat = Chat::new(unreachable());
    let tries = chat.run(T0 + 60 * MINUTE, unreachable);
    assert!(
        chat.waits(),
        "the message ended while nothing was reachable"
    );
    assert!(tries.len() > 500, "{}", tries.len());
    assert_eq!(chat.shown().line, "Can\u{2019}t reach Chat Views");
    assert_eq!(chat.shown().reason, None);

    let mut starting = Chat::new(unreachable());
    starting.outbox.sent[0].state = SendState::Sending;
    let mut delivery = starting.outbox.sent[0].recorded_delivery(unreachable());
    delivery.unreachable = false;
    starting
        .outbox
        .apply_delivery_at("client-1", delivery, starting.now);
    starting.now = END + MINUTE;
    starting.poll();
    assert!(starting.waits(), "a module that was starting ended it");
}

/// The link goes down after the first refusal and stays down past the end:
/// the message waits for it, and the next refusal then ends it.
#[test]
fn a_lost_link_keeps_the_message_waiting_past_the_end() {
    let mut chat = Chat::new(recorded(WITHDRAWN));
    chat.run(END + 5 * MINUTE, unreachable);
    assert!(chat.waits(), "it ended while the service was out of reach");
    assert_eq!(chat.shown().line, "Can\u{2019}t reach Chat Views");
    assert_eq!(chat.shown().reason, None);
    chat.reopen(END + 6 * MINUTE);
    chat.poll();
    assert!(chat.waits(), "a restart ended it out of reach");

    // The link comes back.
    chat.outbox.retry_waiting_now();
    assert_eq!(chat.poll().due, ["client-1"]);
    chat.answer(recorded(WITHDRAWN));
    chat.assert_ended("Not sent: CortexKit no longer trusts its list of AI models.");
}

/// Send again on a message that ended sends it under its first id and
/// starts another ten minutes.
#[test]
fn send_again_after_the_end_keeps_the_id_and_starts_ten_more_minutes() {
    let mut chat = Chat::new(busy());
    chat.run(END + MINUTE, busy);
    assert!(!chat.waits());
    let pressed = chat.now;
    assert_eq!(chat.outbox.retry("client-1").as_deref(), Some("client-1"));
    chat.answer(busy());
    assert_eq!(
        chat.outbox.sent[0].keeps_trying().map(|(_, end)| end),
        Some(pressed + 10 * MINUTE)
    );
}

/// What a waiting message says for each refusal that names no time, with
/// the day beside a time on another day.
#[test]
fn a_waiting_message_says_until_when_the_app_keeps_trying() {
    const UNTIL: &str = "The app keeps trying to send this message until 14:32.";
    let account = |code: &str| refused(json!({"class": "transient", "runnerCode": code}));
    let expired = || {
        Err(CallError::Module(subc_protocol::ErrorBody::new(
            "upload_expired",
            "expired",
        )))
    };
    for (answer, line, why) in [
        (
            recorded(WITHDRAWN),
            "Waiting for the AI model list",
            "CortexKit no longer trusts its list of AI models.",
        ),
        (
            recorded(UNREADABLE),
            "Waiting for the AI model list",
            "Studio can\u{2019}t check the list of AI models right now.",
        ),
        (
            busy(),
            "Waiting for Chat Views",
            "A service on this computer is starting or busy.",
        ),
        (
            account("account_limit_exhausted"),
            "Waiting for an account",
            "This Fonso\u{2019}s model accounts are at their limit.",
        ),
        (
            account("account_selection_refused"),
            "Waiting for an account",
            "No model account could be chosen for this Fonso just now.",
        ),
        (
            account("concurrency_full"),
            "Waiting for an account",
            "This Fonso\u{2019}s model account is busy with other replies.",
        ),
        (
            expired(),
            "Waiting for Chat Views",
            "A file waited too long to be sent.",
        ),
    ] {
        let mut chat = Chat::new(answer);
        chat.run(T0 + 7 * SECOND, || panic!("too early"));
        let shown = chat.shown();
        assert_eq!(shown.line, line);
        assert_eq!(shown.reason, Some(format!("{why} {UNTIL}")));
        assert_eq!(
            shown.choices().collect::<Vec<_>>(),
            [Choice::TryNow, Choice::Delete],
            "{why}"
        );
        // The same after a restart, once it has waited a moment again.
        chat.reopen(chat.now);
        chat.outbox.due_retries_at(0., chat.now);
        chat.outbox.due_retries_at(6., chat.now);
        let again = chat.shown();
        assert_eq!((again.line, again.reason), (shown.line, shown.reason));
        // A try on its way keeps the words it had.
        chat.now = T0 + 30 * SECOND;
        assert_eq!(chat.poll().due, ["client-1"]);
        assert_eq!(chat.shown().reason, Some(format!("{why} {UNTIL}")));
        // Read on the day before.
        chat.now -= 24 * 60 * MINUTE;
        let reason = chat.shown().reason.unwrap();
        assert!(reason.ends_with(" until 14 Nov 14:32."), "{reason}");
    }
}

/// A file's upload that Occipital itself refuses for now counts like any
/// other refusal, with the time it names. One that never reached it doesn't.
#[test]
fn an_upload_refused_for_now_is_told_from_one_that_never_arrived() {
    let described = |error: &CallError| {
        crate::wire::upload::described(Op::OccipitalUploadBegin, "plan.md", error)
    };
    let refusal = described(&busy().unwrap_err());
    assert_eq!(refusal.waits, Some(false));
    assert_eq!(refusal.for_now, Some(ForNow::default()));
    let timed = described(&busy_for(41_000).unwrap_err());
    assert_eq!(
        timed.for_now.and_then(|refused| refused.named),
        Some(Duration::from_secs(41))
    );
    let lost = described(&unreachable().unwrap_err());
    assert_eq!((lost.waits, lost.for_now), (Some(true), None));
    let settled = described(&refused(json!({"class": "terminal"})).unwrap_err());
    assert_eq!((settled.waits, settled.for_now), (None, None));
}
