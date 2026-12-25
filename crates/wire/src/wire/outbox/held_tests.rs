use super::*;
use crate::wire::residence::Activity;
use crate::wire::transcript::{HoldWindow, Page, Sender, Transcript, Update, page};

const FIRST_RECEIPT: &[u8] = fixture_bytes!("phone-reader-send-held-v1/01-send-held.json");
const FIRST_PAGE: &[u8] = fixture_bytes!("phone-reader-send-held-v1/02-page-held.json");
const SECOND_RECEIPT: &[u8] = fixture_bytes!("phone-reader-send-held-v1/03-send-behind.json");
const SECOND_PAGE: &[u8] = fixture_bytes!("phone-reader-send-held-v1/04-page-two-held.json");
const NOT_QUEUED: &[u8] = fixture_bytes!("phone-reader-send-held-v1/05-send-now-held.json");
const TAKEN_PAGE: &[u8] = fixture_bytes!("phone-reader-send-held-v1/06-page-taken.json");
const STEER_RECEIPT: &[u8] = fixture_bytes!("phone-reader-send-held-v1/07-send-steer-held.json");
const STEER_PAGE: &[u8] = fixture_bytes!("phone-reader-send-held-v1/08-page-steer-held.json");
const GAVE_UP_PAGE: &[u8] = fixture_bytes!("phone-reader-send-held-v1/09-page-given-up.json");
const FIRST_AT: i64 = 1_795_640_000_000;
const GIVE_UP_AT: i64 = 1_795_640_660_000;

struct Chat {
    key: Key,
    all: Transcripts,
    outbox: Outbox,
    sends: Vec<String>,
}

impl Chat {
    fn new() -> Self {
        let key = ("broca".into(), "ses_head".into());
        let mut all = Transcripts::default();
        all.apply_test(&key, Update::Readable(Readable::Ready));
        Self {
            key,
            all,
            outbox: Outbox::default(),
            sends: Vec::new(),
        }
    }

    fn enqueue(&mut self, id: &str, text: &str, steer: bool, at: i64) {
        let mut sent = Sent::for_test(text, SendState::Sending);
        sent.id = id.into();
        (sent.harness, sent.session) = self.key.clone();
        sent.steer = steer;
        sent.into_turn = steer;
        sent.at = at;
        self.outbox.sent.push(sent);
    }

    // Record at the send boundary: just like the front end, dispatch only
    // for a new send or when Outbox::retry releases an id after a press.
    fn dispatch(&mut self, id: &str) -> Sent {
        let sent = self.outbox.get(id).unwrap();
        let (op, params) = params(&sent, id, &sent.uploads);
        assert_eq!(op.name(), "session.enqueue_user_message");
        self.sends
            .push(params["clientMessageId"].as_str().unwrap().into());
        sent
    }

    fn send(&mut self, id: &str, result: Result<Vec<u8>, CallError>) {
        let sent = self.dispatch(id);
        self.outbox.apply_delivery(
            id,
            Delivery {
                refusal: None,
                wait: account_wait(&result),
                renew: final_refusal(&result),
                holder_changed: false,
                unreachable: false,
                for_now: None,
                state: outcome(result),
                uploads: sent.uploads,
                id: sent.id,
            },
        );
        self.reconcile(sent.at);
    }

    fn press_try_again(&mut self, id: &str) {
        if let Some(send_as) = self.outbox.retry(id) {
            self.dispatch(&send_as);
        }
    }

    fn reconcile(&mut self, now: i64) {
        let arrived = self.outbox.arrived(&self.all);
        self.outbox.drop_ids(&arrived);
        for (id, entry) in self.outbox.queue_updates(&self.all) {
            assert_eq!(self.outbox.apply_queue_entry(&id, &entry, now), None);
        }
    }

    fn newest(&mut self, bytes: &[u8], now: i64) {
        let page = page(bytes).unwrap();
        assert_eq!(page.sender, None);
        assert_eq!(page.last_run, None);
        assert_eq!(page.activity, None);
        self.all.apply_test(&self.key, Update::Page(page));
        // The sample page omits the running turn and sender permissions.
        // Supply the facts a live chat also reads: it is in a turn and
        // the app's sender is allowed to steer and promote.
        self.all
            .apply_test(&self.key, Update::Activity(Activity::Busy));
        self.all.apply_test(
            &self.key,
            Update::Sender(Sender {
                modes: vec!["steer".into()],
                promote: true,
                ..Sender::default()
            }),
        );
        self.reconcile(now);
    }

    fn transcript(&self) -> &Transcript {
        self.all.of(&self.key).unwrap()
    }

    fn standing(&self, id: &str) -> Standing {
        let sent = self.outbox.get(id).unwrap();
        let behind = behind(&sent, self.transcript(), "Abel");
        standing(
            &sent,
            behind.as_ref(),
            || Some("Abel"),
            || None,
            |_| "12:00".into(),
            (0, || 0),
            crate::clock::Zone::Local,
        )
    }
}

fn assert_queue(chat: &Chat, expected: &[(&str, Option<i64>)]) {
    let rows = &chat.transcript().queued;
    assert_eq!(rows.len(), expected.len());
    for (row, (id, since)) in rows.iter().zip(expected) {
        assert_eq!(
            (row.client_message_id.as_str(), row.state.as_str()),
            (*id, "queued")
        );
        assert_eq!(
            row.held,
            since.map(|since_ms| HoldWindow {
                since_ms,
                until_ms: since_ms + 600_000,
            })
        );
        assert_eq!(
            chat.outbox.get(id).unwrap().state,
            if since.is_some() {
                SendState::Held
            } else {
                SendState::Taken
            },
        );
        assert_eq!(chat.standing(id).send_now, since.is_none());
    }
}

fn assert_held_receipt(bytes: &[u8], id: &str) {
    let receipt = super::super::decode::<Receipt>(bytes).unwrap();
    assert!(receipt.ok && receipt.held);
    let body: Value = serde_json::from_slice(bytes).unwrap();
    assert_eq!(body["result"]["clientMessageId"], id);
}

#[test]
fn held_sends_wait_in_order_then_become_runner_queued() {
    let mut chat = Chat::new();
    chat.enqueue("c-first", "Is the release ready?", false, FIRST_AT);
    assert_held_receipt(FIRST_RECEIPT, "c-first");
    chat.send("c-first", Ok(FIRST_RECEIPT.to_vec()));
    assert_eq!(chat.outbox.get("c-first").unwrap().state, SendState::Held);

    chat.newest(FIRST_PAGE, FIRST_AT);
    assert_queue(&chat, &[("c-first", Some(FIRST_AT))]);
    assert!(chat.transcript().promotable().is_empty());
    assert_eq!(chat.sends, ["c-first"]);

    let second_at = FIRST_AT + 2_000;
    chat.enqueue("c-second", "And tag it when it is.", false, second_at);
    assert_held_receipt(SECOND_RECEIPT, "c-second");
    chat.send("c-second", Ok(SECOND_RECEIPT.to_vec()));
    assert_eq!(chat.outbox.get("c-second").unwrap().state, SendState::Held);

    chat.newest(SECOND_PAGE, second_at);
    assert_queue(
        &chat,
        &[("c-first", Some(FIRST_AT)), ("c-second", Some(second_at))],
    );
    assert!(chat.transcript().promotable().is_empty());
    assert_eq!(chat.sends, ["c-first", "c-second"]);

    chat.newest(TAKEN_PAGE, second_at + 1_000);
    assert_queue(&chat, &[("c-first", None), ("c-second", None)]);
    assert_eq!(chat.transcript().promotable(), ["c-first", "c-second"]);
    assert_eq!(chat.sends, ["c-first", "c-second"]);
}

#[test]
fn held_message_offers_no_send_now_even_with_stale_queue_context() {
    let mut chat = Chat::new();
    chat.enqueue("c-first", "Is the release ready?", false, FIRST_AT);
    chat.send("c-first", Ok(FIRST_RECEIPT.to_vec()));
    chat.newest(FIRST_PAGE, FIRST_AT);
    let sent = chat.outbox.get("c-first").unwrap();
    let stale = Behind {
        name: "Abel".into(),
        send_now: true,
    };
    assert!(
        !offers_send_now(&sent, &stale),
        "a held message cannot offer Send now"
    );
    assert_eq!(chat.outbox.begin_promote("c-first"), None);
    let shown = chat.standing("c-first");
    let sending = standing(
        &Sent::for_test(&sent.text, SendState::Sending),
        None,
        || panic!("Sending has no name"),
        || panic!("Sending has no computer"),
        |_| panic!("Sending has no time"),
        (0, || 0),
        crate::clock::Zone::Local,
    );
    assert_eq!(shown, sending);
}

#[test]
fn held_message_never_dispatches_again_on_retry() {
    let mut chat = Chat::new();
    chat.enqueue("c-first", "Is the release ready?", false, FIRST_AT);
    chat.send("c-first", Ok(FIRST_RECEIPT.to_vec()));
    chat.press_try_again("c-first");
    assert_eq!(
        chat.sends,
        ["c-first"],
        "Try again dispatched a held clientMessageId"
    );

    chat.newest(FIRST_PAGE, FIRST_AT);
    chat.press_try_again("c-first");
    assert_eq!(chat.sends, ["c-first"]);
}

#[test]
fn held_page_prevents_retry_when_the_receipt_was_lost() {
    let mut chat = Chat::new();
    chat.enqueue("c-first", "Is the release ready?", false, FIRST_AT);
    chat.newest(FIRST_PAGE, FIRST_AT);
    chat.send(
        "c-first",
        Err(CallError::OutcomeUnknown("lost reply".into())),
    );
    assert_eq!(chat.outbox.get("c-first").unwrap().state, SendState::Held);
    assert!(!chat.standing("c-first").try_again);
    chat.press_try_again("c-first");
    assert_eq!(chat.sends, ["c-first"]);
}

#[test]
fn held_send_now_not_queued_keeps_the_existing_sent_standing() {
    let mut chat = Chat::new();
    chat.enqueue("c-first", "Is the release ready?", false, FIRST_AT);
    chat.newest(TAKEN_PAGE, FIRST_AT + 3_000);
    chat.outbox.set_state("c-first", SendState::Taken);
    assert!(chat.standing("c-first").send_now);
    assert!(chat.outbox.begin_promote("c-first").is_some());
    let result = promote_outcome(Ok(NOT_QUEUED.to_vec()));
    assert!(matches!(result, Ok(Promoted::NotQueued)));
    chat.outbox.promoted("c-first", result);
    let sent = chat.outbox.get("c-first").unwrap();
    assert_eq!(sent.state, SendState::Taken);
    assert_eq!(sent.promote, Promote::Done(Promoted::NotQueued));
    let shown = chat.standing("c-first");
    assert_eq!(shown.line, "Sent \u{b7} 12:00");
    assert!(!shown.send_now && !shown.try_again);
    assert!(chat.sends.is_empty());
}

#[test]
fn held_steer_gives_up_and_only_sends_again_as_a_new_message() {
    let mut chat = Chat::new();
    let words = "Skip the staging step.";
    chat.enqueue("c-steer", words, true, FIRST_AT + 60_000);
    assert_held_receipt(STEER_RECEIPT, "c-steer");
    chat.send("c-steer", Ok(STEER_RECEIPT.to_vec()));
    assert_eq!(chat.outbox.get("c-steer").unwrap().state, SendState::Held);

    chat.newest(STEER_PAGE, FIRST_AT + 60_000);
    let queued = &chat.transcript().queued;
    assert_eq!(
        queued
            .iter()
            .map(|row| row.client_message_id.as_str())
            .collect::<Vec<_>>(),
        ["c-first", "c-second", "c-steer"]
    );
    assert_eq!(
        queued[2].held,
        Some(HoldWindow {
            since_ms: FIRST_AT + 60_000,
            until_ms: GIVE_UP_AT
        })
    );
    assert_eq!(chat.outbox.get("c-steer").unwrap().state, SendState::Held);
    assert!(!chat.standing("c-steer").send_now);
    assert_eq!(chat.sends, ["c-steer"]);

    chat.newest(GAVE_UP_PAGE, GIVE_UP_AT);
    let ended = &chat.transcript().queued[2];
    assert!(ended.unsent());
    assert_eq!(ended.client_message_id, "c-steer");
    assert_eq!(ended.reason.as_deref(), Some("runner_unavailable"));
    assert_eq!(ended.ended_at_ms, Some(GIVE_UP_AT));
    assert!(ended.held.is_none());
    let sent = chat.outbox.get("c-steer").unwrap();
    assert_eq!(sent.state, SendState::RunnerUnavailable);
    assert_eq!(sent.text, words);
    let shown = chat.standing("c-steer");
    assert_eq!(shown.line, "Didn\u{2019}t reach Abel");
    assert_eq!(
        shown.reason.as_deref(),
        Some("Abel was restarting and didn\u{2019}t come back in time.")
    );
    assert_eq!(shown.tone, Tone::Danger);
    assert!(shown.try_again && shown.edit);
    assert_eq!(
        shown.choices().map(Choice::label).collect::<Vec<_>>(),
        ["Send again", "Edit", "Delete"],
        "the message that went undelivered during a restart offers Send again"
    );
    assert!(!shown.discard && !shown.send_now && !shown.floats);
    assert_eq!(chat.sends, ["c-steer"], "ending the hold sends nothing");
    chat.press_try_again("c-steer");
    assert_eq!(chat.sends.len(), 2);
    assert_ne!(chat.sends[1], "c-steer");
    let retried = chat.outbox.get(&chat.sends[1]).unwrap();
    assert_eq!(retried.text, words);
    assert!(retried.steer);
}

#[test]
fn held_fields_absent_on_old_replies_keep_the_runner_queued_state() {
    let body = fixture_bytes!("phone-reader-queued-sends-v1/04-send-first.json");
    let receipt = super::super::decode::<Receipt>(body).unwrap();
    assert!(receipt.ok && !receipt.held);
    assert_eq!(outcome(Ok(body.to_vec())), SendState::Taken);
    let Page { queued, .. } = page(fixture_bytes!(
        "phone-reader-queued-sends-v1/06-newest-page-while-queued.json"
    ))
    .unwrap();
    let first = &queued[0];
    assert_eq!(
        first.client_message_id,
        "22d44c9a-187c-499c-bf40-b48958157e80"
    );
    assert!(first.runner_queued());
    assert!(first.held.is_none());
}
