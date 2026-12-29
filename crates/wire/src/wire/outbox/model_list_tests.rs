//! A message refused, or given back, because the list of AI models can't be
//! used, in Occipital's recorded replies
//! (`fixtures/phone-reader-catalog-withdrawn-v1`), and with one member
//! changed where no recording has it.

use serde_json::{Value, json};
use subc_client_rs::CallError;

use super::*;
use crate::wire::unsent::CLOSED_WHILE_SENDING;

const WITHDRAWN: &str = "CortexKit no longer trusts its list of AI models.";
const UNCHECKED: &str = "Studio can\u{2019}t check the list of AI models right now.";
const BUSY: &str = "A service on this computer is starting or busy.";

const REFUSED: &str = fixture!("phone-reader-catalog-withdrawn-v1/01-send-refused-withdrawn.json");
const REFUSED_UNREADABLE: &str =
    fixture!("phone-reader-catalog-withdrawn-v1/02-send-refused-unreadable.json");
const REFUSED_NOT_READ: &str =
    fixture!("phone-reader-catalog-withdrawn-v1/03-send-refused-refresh-failed.json");
const GIVEN_BACK: &[u8] =
    fixture_bytes!("phone-reader-catalog-withdrawn-v1/04-page-unsent-withdrawn.json");
const GIVEN_BACK_NOT_READ: &[u8] =
    fixture_bytes!("phone-reader-catalog-withdrawn-v1/05-page-unsent-refresh-failed.json");

/// The recorded refusal without a cause, with `name` set to `value` in its
/// detail, for a case no recording has.
fn changed(name: &str, value: Value) -> String {
    let mut reply: Value = serde_json::from_str(REFUSED).unwrap();
    reply["detail"][name] = value;
    reply.to_string()
}

fn refusal(reply: &str) -> Result<Vec<u8>, CallError> {
    Err(CallError::Module(serde_json::from_str(reply).unwrap()))
}

fn answer(outbox: &mut Outbox, result: Result<Vec<u8>, CallError>) {
    let sent = outbox.sent[0].clone();
    outbox.apply_delivery(&sent.id, sent.recorded_delivery(result));
}

/// A message refused with `reply`, once its line says that
/// it waits.
fn waiting(reply: &str) -> Outbox {
    let mut outbox = Outbox {
        sent: vec![Sent::for_test("Ship it", SendState::Sending)],
        editing: Vec::new(),
    };
    answer(&mut outbox, refusal(reply));
    let wall = now_ms();
    outbox.due_retries_at(0., wall);
    outbox.due_retries_at(6., wall);
    outbox
}

/// How the first message stands at `wall` in a chat `serving` serves.
fn shown(outbox: &Outbox, serving: Option<&str>, wall: i64) -> Standing {
    standing_behind(
        &outbox.sent[0],
        (None, None),
        "Abel",
        Computers {
            moved_to: || None,
            serving,
            naming: Default::default(),
        },
        |_| "9:41".into(),
        (wall, || wall),
        Zone::Utc,
    )
}

/// The waiting message says what is wrong for each cause, under its own
/// title, with Try now and Delete. A cause this app doesn't know reads as
/// any message that waits does.
#[test]
fn a_waiting_message_says_what_is_wrong_with_the_model_list() {
    let unknown = changed("cause", json!("a_cause_of_next_year"));
    for (reply, line, reason) in [
        (REFUSED, "Waiting for the AI model list", WITHDRAWN),
        (
            REFUSED_UNREADABLE,
            "Waiting for the AI model list",
            UNCHECKED,
        ),
        (REFUSED_NOT_READ, "Waiting for the AI model list", UNCHECKED),
        (&unknown, "Waiting for Chat Views", BUSY),
    ] {
        let outbox = waiting(reply);
        let shown = shown(&outbox, Some("Studio"), now_ms());
        assert_eq!(shown.line, line, "{reply}");
        let until = " The app keeps trying to send this message until 9:41.";
        assert_eq!(shown.reason, Some(format!("{reason}{until}")), "{reply}");
        assert_eq!(shown.tone, Tone::Temporary);
        assert_eq!(
            shown.choices().collect::<Vec<_>>(),
            [Choice::TryNow, Choice::Delete],
            "{reply}"
        );
    }
}

/// A computer whose name the app doesn't know is this one for the app's own
/// chats and the other one for a paired computer's.
#[test]
fn a_waiting_message_names_the_computer_that_serves_its_chat() {
    let mut outbox = waiting(REFUSED_UNREADABLE);
    let reason = |outbox: &Outbox| shown(outbox, None, 0).reason.unwrap();
    assert!(reason(&outbox).starts_with("This computer can\u{2019}t check"));
    outbox.sent[0].computer = Some("paired-1".into());
    assert!(reason(&outbox).starts_with("The other computer can\u{2019}t check"));
}

/// Nothing but the person's Try now sends the message before thirty seconds
/// have passed: not a link that comes back, nor a window that becomes
/// active, nor a restart. Try now sends it at once, under its first id.
#[test]
fn a_message_waiting_for_the_model_list_goes_again_after_thirty_seconds() {
    for more in [
        REFUSED.to_string(),
        changed("cause", json!("a_cause_of_next_year")),
    ] {
        let mut outbox = waiting(&more);
        let wall = now_ms();
        outbox.retry_waiting_now();
        for now in [7., 29.9] {
            assert!(
                outbox.due_retries_at(now, wall).due.is_empty(),
                "it went again after {now} seconds"
            );
        }
        assert_eq!(outbox.due_retries_at(30., wall).due, ["client-1"]);

        let kept = waiting(&more).kept();
        let read: Vec<SavedMessage> =
            serde_json::from_str(&serde_json::to_string(&kept["a"]).unwrap()).unwrap();
        let mut restarted = Outbox::default();
        restarted.restore_kept("a", &read, CLOSED_WHILE_SENDING);
        restarted.due_retries_at(0., wall);
        restarted.retry_waiting_now();
        assert!(restarted.due_retries_at(29.9, wall).due.is_empty());
        assert_eq!(
            shown(&restarted, None, wall).line,
            shown(&outbox, None, wall).line,
            "a restart lost why it waits"
        );
        assert_eq!(restarted.due_retries_at(30., wall).due, ["client-1"]);

        let mut pressed = waiting(&more);
        assert_eq!(pressed.retry("client-1").as_deref(), Some("client-1"));
    }
}

/// A time the runner names is kept when it is longer than thirty seconds,
/// and Try now stays away until then; a shorter one is thirty seconds. For
/// this reason code the runner contract names no other time.
#[test]
fn a_time_named_beside_the_model_list_is_kept_and_at_least_thirty_seconds() {
    for (named, waits) in [(2_000, 30_000), (41_000, 41_000)] {
        let before = now_ms();
        let mut outbox = waiting(&changed("retryAfterMs", json!(named)));
        let until = outbox.sent[0].not_before.expect("the time it named");
        assert!((before + waits..=now_ms() + waits).contains(&until));
        let held = shown(&outbox, None, until - 1);
        assert_eq!(held.line, "Waiting for the AI model list");
        assert_eq!(held.choices().collect::<Vec<_>>(), [Choice::Delete]);
        assert!(outbox.retry("client-1").is_none());
        let end = waits as f64 / 1000.;
        assert!(outbox.due_retries_at(end, until - 1).due.is_empty());
        assert_eq!(outbox.due_retries_at(end + 0.01, until).due, ["client-1"]);
    }
}

/// A message its host took and then gave back says why for each cause, can
/// be sent again after thirty seconds as a new message, and never goes
/// again by itself.
#[test]
fn a_message_given_back_says_what_was_wrong_with_the_model_list() {
    let unchecked = "Studio couldn\u{2019}t check the list of AI models";
    for (recorded, cause, words) in [
        (
            GIVEN_BACK,
            None,
            "CortexKit no longer trusts its list of AI models",
        ),
        (GIVEN_BACK_NOT_READ, None, unchecked),
        (GIVEN_BACK, Some("trust_record_unreadable"), unchecked),
        (
            GIVEN_BACK,
            Some("model_list_replaced"),
            "The list of AI models changed, so this message wasn’t sent",
        ),
        (
            GIVEN_BACK,
            Some("a_cause_of_next_year"),
            "it was never delivered",
        ),
    ] {
        let mut entry = listed(recorded).remove(0);
        if cause.is_some() {
            entry.cause = cause.map(str::to_owned);
        }
        let (id, ended) = (entry.client_message_id.clone(), entry.ended_at_ms.unwrap());
        let mut sent = Sent::for_test("Ship it", SendState::Taken);
        sent.id = id.clone();
        let mut outbox = Outbox {
            sent: vec![sent],
            editing: Vec::new(),
        };
        let left = outbox.apply_queue_entry(&id, &entry, ended + 1_000);
        assert_eq!(left, Some(Duration::from_secs(29)), "{cause:?}");

        let held = shown(&outbox, Some("Studio"), ended + 1_000);
        assert_eq!(
            held.line,
            format!("Not sent: {words}. Send again from 9:41")
        );
        assert_eq!(held.choices().collect::<Vec<_>>(), [Choice::Discard]);

        let free = shown(&outbox, Some("Studio"), ended + 30_000);
        assert_eq!(
            free.line.trim_end_matches('.'),
            format!("Not sent: {words}")
        );
        assert_eq!(free.tone, Tone::Temporary);
        assert_eq!(
            free.choices().collect::<Vec<_>>(),
            [Choice::TryAgain, Choice::Discard]
        );
        assert!(outbox.due_retries_at(1e9, i64::MAX).due.is_empty());
        // The recorded end may be ahead of this computer's clock.
        outbox.sent[0].not_before = None;
        let again = outbox.retry(&id).expect("Send again");
        assert_ne!(again, id, "the ended send was repeated");
    }
}
