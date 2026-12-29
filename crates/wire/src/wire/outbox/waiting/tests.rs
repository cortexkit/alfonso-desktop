//! How a chat message Occipital didn't take stands, waits and goes again,
//! checked with clocks the test moves.

use serde_json::json;
use subc_client_rs::CallError;

use super::super::{Choice, Delivery, Outbox, SendState, Sent, Standing, Upload, standing};
use crate::attachments::Staged;
use crate::wire::unsent::{
    CLOSED_WHILE_SENDING, COULDNT_BE_SENT, MAY_NOT_HAVE_ARRIVED, POSTS_TWICE, SENDING, TRY_NOW,
};

/// A send that never left this computer, as the client reports one.
fn never_sent() -> CallError {
    CallError::from(subc_protocol::FrameBuildError::BodyExceedsMax {
        body_len: 2,
        max: 1,
    })
}

/// Occipital's refusal `code`, with `detail`.
fn refusal(code: &str, detail: serde_json::Value) -> CallError {
    let mut body = subc_protocol::ErrorBody::new(code, "refused");
    body.detail = Some(detail);
    CallError::Module(body)
}

fn one(state: SendState) -> Outbox {
    Outbox {
        sent: vec![Sent::for_test("Ship it", state)],
        editing: Vec::new(),
    }
}

/// The first message's send ending with `result`, read as a real reply is.
fn answer(outbox: &mut Outbox, result: Result<Vec<u8>, CallError>) {
    let sent = outbox.sent[0].clone();
    outbox.apply_delivery(&sent.id, sent.recorded_delivery(result));
}

/// How the first message stands, read at Unix millisecond `wall`.
fn shown_at(outbox: &Outbox, wall: i64) -> Standing {
    standing(
        &outbox.sent[0],
        None,
        || Some("Abel"),
        || None,
        |_| "9:41".into(),
        (wall, || wall),
        crate::clock::Zone::Local,
    )
}

fn shown(outbox: &Outbox) -> Standing {
    shown_at(outbox, 0)
}

/// A message that never left goes again by itself every five seconds,
/// under the id it first went under, reads as on its way for six seconds
/// and then says it can't reach Occipital, with Try now on its line.
#[test]
fn a_message_that_cant_reach_occipital_goes_again_every_five_seconds_under_its_id() {
    let mut outbox = one(SendState::Sending);
    let delivery = outbox.sent[0].recorded_delivery(Err(never_sent()));
    assert!(
        matches!(delivery.state, SendState::TryLater(_)),
        "{:?}",
        delivery.state
    );
    assert!(delivery.unreachable);
    outbox.apply_delivery("client-1", delivery);
    let first = outbox.due_retries_at(0., 0);
    assert!(first.due.is_empty());
    assert_eq!(first.next, Some(5.));
    assert_eq!(shown(&outbox).line, SENDING, "it read as waiting at once");
    assert!(
        outbox.due_retries_at(4.9, 0).due.is_empty(),
        "it went again before five seconds"
    );
    let second = outbox.due_retries_at(5., 0);
    assert_eq!(
        second.due,
        ["client-1"],
        "it didn't go again at five seconds"
    );
    assert_eq!(outbox.sent[0].state, SendState::Sending);
    assert!(outbox.sent[0].ready, "it isn't ready to be handed on");

    answer(&mut outbox, Err(never_sent()));
    let marked = outbox.due_retries_at(6., 0);
    assert!(marked.marked, "its line didn't change at six seconds");
    let line = shown(&outbox);
    assert_eq!(line.line, "Can\u{2019}t reach Chat Views");
    assert_eq!(
        line.choices().collect::<Vec<_>>(),
        [Choice::TryNow, Choice::Delete]
    );
    assert_eq!(line.press, Some(Choice::TryNow));
    assert_eq!(line.tip.as_deref(), Some(TRY_NOW));

    assert!(outbox.due_retries_at(10.9, 0).due.is_empty());
    assert_eq!(outbox.due_retries_at(11., 0).due, ["client-1"]);
    // A try on its way keeps the line it had.
    assert_eq!(shown(&outbox).line, "Can\u{2019}t reach Chat Views");

    // The link comes back: it goes at once, not at its next try.
    answer(&mut outbox, Err(never_sent()));
    outbox.due_retries_at(12., 0);
    outbox.retry_waiting_now();
    assert_eq!(outbox.due_retries_at(12.5, 0).due, ["client-1"]);

    // Taken: it waits no more.
    answer(
        &mut outbox,
        Ok(json!({"result": {"ok": true}}).to_string().into_bytes()),
    );
    assert_eq!(outbox.sent[0].state, SendState::Taken);
    assert!(outbox.due_retries_at(100., 0).due.is_empty());
    assert_eq!(outbox.due_retries_at(100., 0).next, None);
}

/// A busy runner is waited for, under the chat's waiting words; a wait the
/// runner names is kept, and never less than thirty seconds. A refusal
/// with a code the app doesn't know never waits, whatever its class.
#[test]
fn a_busy_runner_is_left_as_long_as_it_asks_and_at_least_thirty_seconds() {
    let mut outbox = one(SendState::Sending);
    answer(
        &mut outbox,
        Err(refusal(
            "service_restarting",
            json!({"class": "transient", "retryAfterMs": 2_000}),
        )),
    );
    assert!(
        !outbox.sent[0].resends(),
        "a refusal the app can't place waits"
    );
    let mut outbox = one(SendState::Sending);
    answer(
        &mut outbox,
        Err(refusal(
            "runner_refused",
            json!({"class": "transient", "retryAfterMs": 2_000}),
        )),
    );
    assert!(outbox.sent[0].resends(), "a busy runner isn't waited for");
    let until = outbox.sent[0].not_before.expect("the wait it asked for");
    outbox.due_retries_at(0., until);
    for now in [6., 29.9] {
        assert!(
            outbox.due_retries_at(now, until).due.is_empty(),
            "it went again before thirty seconds"
        );
    }
    assert_eq!(shown_at(&outbox, until).line, "Waiting for Chat Views");
    assert_eq!(outbox.due_retries_at(30., until).due, ["client-1"]);

    // The runner's accounts at their limit for 41 s: the line keeps the
    // chat's words and its time, offers no Try now meanwhile, and the
    // message goes again by itself once the time has come.
    let mut outbox = one(SendState::Sending);
    answer(
        &mut outbox,
        Err(refusal(
            "runner_refused",
            json!({"class": "transient", "runnerCode": "account_limit_exhausted",
                   "retryAfterMs": 41_000}),
        )),
    );
    let until = outbox.sent[0].not_before.expect("the accounts' wait");
    outbox.due_retries_at(0., until - 41_000);
    outbox.due_retries_at(6., until - 35_000);
    let line = shown_at(&outbox, until - 35_000);
    assert_eq!(
        line.line,
        "Not sent: this Fonso\u{2019}s model accounts are at their limit. Send again from 9:41"
    );
    assert_eq!(line.choices().collect::<Vec<_>>(), [Choice::Delete]);
    assert_eq!(line.press, None);
    assert!(
        outbox.due_retries_at(41., until - 1).due.is_empty(),
        "it went before the runner's time"
    );
    assert_eq!(outbox.due_retries_at(41.5, until).due, ["client-1"]);
}

/// A locked vault opens when the person unlocks it, so a message whose chat
/// can't be opened until then never ends as not sent, and says what it waits
/// for. Coming back to a window tries at once, whatever time was named.
#[test]
fn a_message_waits_for_a_locked_vault_without_an_end() {
    let locked = json!({"class": "transient", "cause": "key_unavailable", "retryAfterMs": 300_000});
    let mut outbox = one(SendState::Sending);
    answer(&mut outbox, Err(refusal("runner_refused", locked.clone())));
    let start = super::now_ms();
    outbox.due_retries_at(0., start);
    outbox.due_retries_at(6., start + 6_000);
    let shown = shown_at(&outbox, start + 6_000);
    assert_eq!(shown.line, "Waiting for the Credential Vault");
    assert!(shown.reason.as_deref().unwrap().ends_with("once it opens."));
    let offered: Vec<_> = shown.choices().collect();
    assert!(
        offered.contains(&Choice::TryNow),
        "the person can try it sooner: {offered:?}"
    );
    // Hours later it still waits, also after the app was closed in between.
    let later = start + 5 * 3_600_000;
    let kept = outbox.kept();
    let mut outbox = Outbox::default();
    for (agent, saved) in &kept {
        outbox.restore_kept(agent, saved, CLOSED_WHILE_SENDING);
    }
    outbox.due_retries_at(0., later);
    assert!(outbox.sent[0].resends());
    outbox.retry_waiting_now();
    assert_eq!(outbox.due_retries_at(1., later).due, ["client-1"]);
    // Any other refusal after that counts from then on.
    answer(
        &mut outbox,
        Err(refusal("runner_refused", json!({"class": "transient"}))),
    );
    assert!(outbox.sent[0].keeps_trying().is_some());
    assert_ne!(
        shown_at(&outbox, later).line,
        "Waiting for the Credential Vault"
    );
}

/// So does one whose chat isn't back from the backup yet, and it says what the
/// runner waits for. What never changes by itself ends as not sent.
#[test]
fn a_message_waits_for_a_chat_that_comes_back_from_the_backup() {
    let mut outbox = one(SendState::Sending);
    let restoring = json!({"class": "transient", "runnerCode": "session_restoring",
        "cause": "needs_folder", "path": "/home/robin/bakehouse"});
    answer(&mut outbox, Err(refusal("runner_refused", restoring)));
    let start = super::now_ms();
    outbox.due_retries_at(0., start);
    let a_day = start + 24 * 3_600_000;
    outbox.due_retries_at(6., a_day);
    let shown = shown_at(&outbox, a_day);
    assert_eq!(shown.line, "Waiting for this chat to come back");
    assert_eq!(
        shown.reason.as_deref(),
        Some(
            "This chat comes back once its folder is chosen on this computer. It was \
             /home/robin/bakehouse."
        )
    );
    assert!(shown.choices().any(|choice| choice == Choice::TryNow));
    for (detail, words) in [
        (
            json!({"class": "final", "runnerCode": "session_not_backed_up"}),
            "chat\u{2019}s messages are missing on this computer, and the backup doesn\u{2019}t \
             hold them",
        ),
        (
            json!({"class": "final", "runnerCode": "session_restoring", "cause": "needs_owner"}),
            "chat can be read here, but nobody on this computer answers for its account yet",
        ),
    ] {
        let mut outbox = one(SendState::Sending);
        answer(&mut outbox, Err(refusal("runner_refused", detail)));
        assert!(!outbox.sent[0].resends());
        let shown = shown_at(&outbox, start);
        let said = format!("{} {}", shown.line, shown.reason.unwrap_or_default());
        assert!(said.contains(words), "{said}");
    }
}

/// A chat whose last reply is paused takes no message until the reply goes on
/// or is stopped, and the message says what the pause waits for.
#[test]
fn a_message_behind_a_paused_reply_says_what_the_pause_waits_for() {
    for (cause, words) in [
        (
            Some("auth_required"),
            "until its sign-in or key works again",
        ),
        (Some("account_limit"), "until a model account has room"),
        (Some("spend_limit"), "A spending limit pauses"),
        (Some("spend_check"), "spending"),
        (Some("tool_held"), "waits for an approval"),
        (Some("restart"), "goes on after a restart"),
        (Some("brand_new"), "last reply is paused"),
        (None, "last reply is paused"),
    ] {
        let mut outbox = one(SendState::Sending);
        let mut detail = json!({"class": "transient", "runnerCode": "run_paused"});
        if let Some(cause) = cause {
            detail["cause"] = cause.into();
        }
        answer(&mut outbox, Err(refusal("runner_refused", detail)));
        assert!(outbox.sent[0].resends(), "{cause:?}: it is given up");
        let start = super::now_ms();
        outbox.due_retries_at(0., start);
        outbox.due_retries_at(6., start);
        let shown = shown_at(&outbox, start);
        let said = format!("{} {}", shown.line, shown.reason.unwrap_or_default());
        assert!(said.contains(words), "{cause:?}: {said}");
        // A message behind a paused reply follows that reply's deadline.
        let without_end = !matches!(cause, Some("restart" | "brand_new") | None);
        outbox.due_retries_at(7., start + 24 * 3_600_000);
        assert_eq!(
            outbox.sent[0].resends(),
            without_end,
            "{cause:?} a day later"
        );
        assert_eq!(
            said.contains("Waiting for the reply before it"),
            without_end
        );
    }
}

/// The time an account's refusal named belongs to the model it was about. With
/// another model, and after a new sign-in, the message tries once.
#[test]
fn a_new_model_or_sign_in_ends_the_wait_for_the_old_ones_account() {
    let at_limit = || {
        let mut outbox = one(SendState::Sending);
        answer(
            &mut outbox,
            Err(refusal(
                "runner_refused",
                json!({"class": "transient", "runnerCode": "account_limit_exhausted",
                       "retryAfterMs": 10_800_000}),
            )),
        );
        outbox
    };
    let mut outbox = at_limit();
    let agents = outbox.wait_for_accounts();
    let [agent] = agents.as_slice() else {
        panic!("one Fonso waits: {agents:?}");
    };
    assert!(
        !outbox.model_is(agent, "claude"),
        "what it had when it was refused"
    );
    assert!(!outbox.model_is(agent, "claude"));
    assert!(!outbox.model_is("another", "gpt"));
    assert!(outbox.due_retries_at(60., super::now_ms()).due.is_empty());
    assert!(outbox.model_is(agent, "gpt"));
    assert_eq!(
        outbox.due_retries_at(61., super::now_ms()).due,
        ["client-1"]
    );
    let mut outbox = at_limit();
    outbox.due_retries_at(0., super::now_ms());
    assert!(outbox.accounts_changed());
    assert_eq!(outbox.due_retries_at(1., super::now_ms()).due, ["client-1"]);
}

/// A message refused for a reason waiting won't change couldn't be sent: it
/// never goes again, says why on its own line, and offers Edit and Delete.
#[test]
fn a_refused_message_never_goes_again_and_offers_edit_and_delete() {
    for (code, detail) in [
        ("task_paused", json!({})),
        ("enqueue_not_authorized", json!({})),
    ] {
        let mut outbox = one(SendState::Sending);
        answer(&mut outbox, Err(refusal(code, detail)));
        assert!(!outbox.sent[0].resends(), "{code}: it waits");
        for now in [0., 6., 60., 600.] {
            let retries = outbox.due_retries_at(now, 0);
            assert!(retries.due.is_empty(), "{code}: it went again");
            assert_eq!(retries.next, None);
        }
        let line = shown(&outbox);
        assert_eq!(line.line, COULDNT_BE_SENT, "{code}");
        assert!(line.choices().all(|choice| choice != Choice::TryAgain));
        assert_eq!(line.press, None);
    }
    let mut outbox = one(SendState::Sending);
    answer(&mut outbox, Err(refusal("task_paused", json!({}))));
    let line = shown(&outbox);
    assert_eq!(line.reason.as_deref(), Some("This Fonso is paused."));
    assert_eq!(
        line.choices().collect::<Vec<_>>(),
        [Choice::Edit, Choice::Delete]
    );
}

/// A message whose answer was lost may have arrived: it goes again only on
/// the person's Send again, and a try of it that then fails can't prove the
/// first didn't arrive, so it still may have, and doesn't wait.
#[test]
fn a_message_that_may_have_arrived_goes_again_only_on_a_press() {
    let mut outbox = one(SendState::Sending);
    answer(&mut outbox, Err(CallError::OutcomeUnknown("lost".into())));
    let line = shown(&outbox);
    assert_eq!(line.line, MAY_NOT_HAVE_ARRIVED);
    assert_eq!(line.reason.as_deref(), Some(POSTS_TWICE));
    assert_eq!(
        line.choices().collect::<Vec<_>>(),
        [Choice::TryAgain, Choice::Delete]
    );
    assert_eq!(line.press, Some(Choice::TryAgain));
    assert_eq!(line.tip.as_deref(), Some(POSTS_TWICE));
    assert!(outbox.due_retries_at(600., 0).due.is_empty());

    assert_eq!(outbox.retry("client-1").as_deref(), Some("client-1"));
    answer(&mut outbox, Err(never_sent()));
    assert!(
        matches!(outbox.sent[0].state, SendState::Unknown(_)),
        "{:?}",
        outbox.sent[0].state
    );
    assert!(!outbox.sent[0].resends());
}

/// A send over for good under its id, such as one the runner turned away
/// when its turn came, never goes again by itself: Occipital would answer
/// a repeat with the old ending.
#[test]
fn a_send_over_for_good_under_its_id_never_goes_again_by_itself() {
    let mut outbox = one(SendState::Sending);
    outbox.apply_delivery(
        "client-1",
        Delivery {
            state: SendState::TryLater("the turn it was meant for ended first".into()),
            refusal: None,
            uploads: Vec::new(),
            id: "client-1".into(),
            wait: None,
            renew: true,
            holder_changed: false,
            unreachable: false,
            for_now: None,
        },
    );
    assert!(!outbox.sent[0].resends());
    assert!(outbox.due_retries_at(600., 0).due.is_empty());
    assert_eq!(
        shown(&outbox).choices().collect::<Vec<_>>(),
        [Choice::TryAgain, Choice::Discard]
    );
}

/// An upload step that couldn't reach its module waits too: the next try
/// goes on from what the module holds.
#[test]
fn an_upload_that_couldnt_reach_occipital_waits() {
    let failed = crate::wire::upload::described(
        crate::wire::Op::OccipitalSendMessage,
        "plan.md",
        &never_sent(),
    );
    assert_eq!(failed.waits, Some(true));
    let refused = crate::wire::upload::described(
        crate::wire::Op::OccipitalSendMessage,
        "plan.md",
        &refusal("too_large", json!({})),
    );
    assert_eq!(refused.waits, None);
}

/// Every message its chat doesn't have yet survives the drafts file with its
/// words, files and how far their uploads got. One on its way when the app
/// closed comes back as one that may have arrived; one that waited waits
/// again; a refused one stays refused; and one that Occipital took is still
/// taken, since it can be refused later, and never goes again by itself.
#[test]
fn kept_messages_come_back_after_a_restart_and_one_cut_off_on_its_way_may_have_arrived() {
    let mut on_its_way = Sent::for_test("With a file", SendState::Sending);
    on_its_way.id = "on-its-way".into();
    on_its_way.files = vec![Staged {
        name: "plan.md".into(),
        mime: "text/markdown".into(),
        bytes: std::sync::Arc::from(b"# Plan".to_vec()),
    }];
    on_its_way.uploads = vec![Upload::Done("/p/plan.md".into())];
    let mut waiting = Sent::for_test("Waits", SendState::Sending);
    waiting.id = "waits".into();
    let mut refused = Sent::for_test("Refused", SendState::Sending);
    refused.id = "refused".into();
    let mut taken = Sent::for_test("Taken", SendState::Taken);
    taken.id = "taken".into();
    let mut outbox = Outbox {
        sent: vec![on_its_way, waiting, refused, taken],
        editing: Vec::new(),
    };
    let waits = outbox.sent[1].recorded_delivery(Err(never_sent()));
    outbox.apply_delivery("waits", waits);
    let refusal = outbox.sent[2].recorded_delivery(Err(refusal("task_paused", json!({}))));
    outbox.apply_delivery("refused", refusal);

    let kept = outbox.kept();
    let text = serde_json::to_string(&kept["a"]).unwrap();
    let read: Vec<super::super::SavedMessage> = serde_json::from_str(&text).unwrap();
    assert_eq!(read.len(), 4, "a message was lost before its chat had it");

    let mut restarted = Outbox::default();
    restarted.restore_kept("a", &read, CLOSED_WHILE_SENDING);
    let ids: Vec<_> = restarted.sent.iter().map(|sent| sent.id.as_str()).collect();
    assert_eq!(ids, ["on-its-way", "waits", "refused", "taken"]);
    let [cut, waits, refused, taken] = &restarted.sent[..] else {
        unreachable!()
    };
    assert_eq!(
        cut.state,
        SendState::Unknown(CLOSED_WHILE_SENDING.into()),
        "one cut off on its way came back as sent or waiting"
    );
    assert_eq!(cut.files, outbox.sent[0].files);
    assert_eq!(cut.uploads, [Upload::Done("/p/plan.md".into())]);
    assert_eq!(cut.harness, "opencode");
    assert_eq!(cut.session, "ses_a");
    assert!(waits.resends(), "one that waited doesn't wait again");
    assert!(matches!(refused.state, SendState::NotSent(_)));
    assert!(!refused.resends());
    assert_eq!(taken.state, SendState::Taken);
    assert!(!taken.resends());
    let again = restarted.due_retries_at(0., 0);
    assert!(again.due.is_empty());
    assert_eq!(restarted.due_retries_at(5., 0).due, ["waits"]);
}

/// The app may put only a message that waits on a newer link: one that may
/// have arrived, or was refused, keeps the link its press was made on.
#[test]
fn only_a_waiting_message_goes_on_over_a_newer_link() {
    let to_workshop = |id: &str, state| {
        let mut sent = Sent::for_test("Waits", state).to_computer(Some("workshop"), Some(3));
        sent.id = id.into();
        sent
    };
    let mut outbox = Outbox {
        sent: vec![
            to_workshop("waits", SendState::Sending),
            to_workshop("lost", SendState::Unknown("no answer".into())),
            to_workshop("refused", SendState::NotSent("paused".into())),
        ],
        editing: Vec::new(),
    };
    outbox.unreached("waits", "there is no link".into());
    for (id, goes) in [("waits", true), ("lost", false), ("refused", false)] {
        assert_eq!(outbox.resend_over(id, Some(8)), goes, "{id}");
        let sent = outbox.get(id).unwrap();
        assert_eq!(sent.binding, Some(if goes { 8 } else { 3 }), "{id}");
        assert_eq!(sent.computer.as_deref(), Some("workshop"));
    }
}
