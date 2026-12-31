use alfonso_core::gate::Gate;
use alfonso_core::wire::conn::{PairedError, PairedFailure};
use alfonso_core::wire::outbox::{self, SendState};
use alfonso_core::wire::transcript::{self, Readable};
use rune::accesskit::Action;
use subc_client_rs::AppConfirmScreenReaderOutcome as Outcome;

use super::super::{chat_area, click, composer_stop, let_go, pass, press_and_hold, rect_of};
use super::*;
use crate::source::Data;
use crate::source::screen_reader::Recorder as Checks;

/// These tests hold the message themselves, so no file has to keep its new id.
async fn kept(_: String, _: Vec<alfonso_core::wire::outbox::Upload>) {}

/// The recorded uploads went out at once. Let the writer use the recording's
/// clock, not the time since the epoch as the age of the message.
async fn deliver_at_once(
    write: alfonso_core::wire::conn::Write,
    sent: outbox::Sent,
) -> outbox::Delivery {
    let at = sent.at;
    outbox::deliver_with_limit(write, sent, &Default::default(), || at, kept).await
}

mod resending;
mod restart_wait;
mod uploads;

#[tokio::test]
async fn a_local_only_change_is_rejected_before_it_reaches_the_link() {
    use alfonso_core::wire::{Op, call_options, conn::Write, maybe_sent};
    let workshop = Recorder::new();
    let write = Write::new(workshop.conn(WORKSHOP), Default::default());
    let error = write
        .call(Op::VaultSecretApprove, &json!({}), call_options())
        .await
        .unwrap_err();
    assert!(
        workshop.asked().is_empty(),
        "a local-only change reached the paired link"
    );
    assert!(matches!(error, subc_client_rs::CallError::NotSent(_)) && !maybe_sent(&error));
}

const SEND: &str = "session.enqueue_user_message";
const STOP: &str = "session.stop";
const PROMOTE: &str = "session.promote_send";
const CHANGE: &str = "runner_head.set_model";
const CHOICES: &str = "route.head_choices";
const TAKEN: &[u8] = br#"{"result":{"ok":true}}"#;
const WORDS: &str = "Are you there?";

fn linked(workshop: &Arc<Recorder>) -> Paired {
    let mut w = window_with(|s, agent| {
        place_elsewhere(
            s,
            agent,
            &[(WORKSHOP, WORKSHOP_BOX, Some(workshop))],
            (WORKSHOP_BOX, "Workshop"),
        );
    });
    let key = remote_home(&w.agent);
    w.until("the workshop's writable chat", |rt| {
        drawn(rt, REMOTE_WORDS) && rt.state.data.held_chat_list(&key).is_some()
    });
    w.rt.update(|s, _| *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s)));
    w
}

fn draft(w: &mut Paired) {
    let agent = w.agent.clone();
    w.rt.update(|s, _| s.chat_draft(crate::state::FIRST, &agent).insert(WORDS));
    w.until("a draft with a Send button", |rt| {
        rt.state
            .composer(&agent)
            .is_some_and(|chat| chat.draft.message() == WORDS)
            && rect_of(rt, "send").is_some()
    });
}

fn press(w: &mut Paired, key: &str) {
    let rect = rect_of(&w.rt, key).unwrap_or_else(|| panic!("{key} is not drawn"));
    click(&mut w.rt, rect);
}

fn writes(recorder: &Recorder, method: &str) -> Vec<Value> {
    recorder
        .asked()
        .into_iter()
        .filter_map(|asked| (asked.write && asked.method == method).then_some(asked.params))
        .collect()
}

fn assert_only_paired(w: &Paired, holder: &Recorder, method: &str) -> Value {
    assert!(
        writes(&w.here, method).is_empty(),
        "{method} reached this computer"
    );
    let result = writes(holder, method);
    assert_eq!(
        result.len(),
        1,
        "{method} must reach the paired link exactly once"
    );
    result[0].clone()
}

#[test]
fn a_message_goes_only_to_the_bound_holder() {
    let workshop = computer(&[&focus_agent()]);
    workshop.reply(SEND, TAKEN);
    let mut w = linked(&workshop);
    assert!(!drawn(&w.rt, "can’t act on it yet"));
    draft(&mut w);
    press(&mut w, "send");
    w.until("the message's receipt", |rt| {
        rt.state
            .data
            .outbox
            .sent
            .iter()
            .any(|sent| sent.state == SendState::Taken)
    });
    let sent = assert_only_paired(&w, &workshop, SEND);
    let (harness, session) = remote_home(&w.agent);
    assert_eq!(sent["harness"], harness);
    assert_eq!(sent["session"], session);
    assert!(sent.to_string().contains(WORDS));
}

/// How the chat stands that these messages go to: it can be read, and no turn runs.
const READY: Option<outbox::Stands> = Some(outbox::Stands {
    readable: Readable::Ready,
    takes_steer: false,
    in_turn: false,
});

/// The first message that a recorded reply lists as waiting or given back.
fn listed(reply: &[u8]) -> transcript::QueuedSend {
    crate::chat::scenes::queued(reply)
}

#[tokio::test]
async fn a_photo_alone_is_tried_as_an_attachment_before_the_chat_has_reported_its_limits() {
    use alfonso_core::attachments::Staged;
    use alfonso_core::wire::conn::Write;

    macro_rules! sample {
        ($name:literal) => {
            include_bytes!(concat!(
                "../../../fixtures/phone-uploads-files-need-text-v1/",
                $name,
                ".json"
            ))
            .as_slice()
        };
    }
    enum Answer {
        NeedsText,
        Held,
        Malformed,
        General,
    }
    let key = ("broca".into(), "s".into());
    for answer in [
        Answer::NeedsText,
        Answer::Held,
        Answer::Malformed,
        Answer::General,
    ] {
        let request: Value = serde_json::from_slice(if matches!(answer, Answer::Held) {
            sample!("03-send-no-text-held.request")
        } else {
            sample!("02-send-no-text-refused.request")
        })
        .unwrap();
        let expected = &request["params"];
        let part = &expected["parts"][0];
        let photo = Staged {
            name: part["filename"].as_str().unwrap().into(),
            mime: "image/jpeg".into(),
            bytes: vec![0; 41].into(),
        };
        // The recorded send names this photo by attachment id. Give the
        // simulated upload that id, with no runner description at begin.
        let mut begin: Value =
            serde_json::from_slice(sample!("01-begin-media_only-unknown")).unwrap();
        begin["result"]["upload_id"] = part["attachment_id"].clone();
        let mut finish = json_of(include_str!(
            "../../../fixtures/phone-uploads-held-v1/02-finish.json"
        ));
        finish["result"]["attachment_id"] = part["attachment_id"].clone();
        let workshop = Recorder::new();
        workshop
            .reply("upload.begin", bytes(&begin))
            .reply("upload.chunk", r#"{"result":{"committed":41}}"#)
            .reply("upload.finish", bytes(&finish));
        match answer {
            Answer::NeedsText => {
                workshop
                    .refuse_when(
                        SEND,
                        json!({"parts":expected["parts"]}),
                        sample!("02-send-no-text-refused"),
                    )
                    .reply(
                        "upload.place",
                        include_str!("../../../fixtures/phone-uploads-prompt-v3/07-place.json"),
                    )
                    .reply(SEND, TAKEN);
            }
            Answer::Held => {
                workshop.reply(SEND, sample!("03-send-no-text-held"));
            }
            Answer::Malformed => {
                workshop.refuse_when(SEND, json!({}), sample!("05-send-malformed-control"));
            }
            Answer::General => {
                // The old general code with exactly the new refusal's words
                // must not place a file. Only the code decides.
                let mut general: Value =
                    serde_json::from_slice(sample!("02-send-no-text-refused")).unwrap();
                general["code"] = json!("invalid_request");
                workshop.refuse_when(SEND, json!({}), &bytes(&general));
            }
        }
        let mut sent = outbox::new_sent("agent", &key, String::new(), vec![photo], 0, false, READY);
        let id = expected["clientMessageId"].as_str().unwrap();
        sent.id = id.into();
        let write = Write::new(workshop.conn(WORKSHOP), Default::default());
        let result = deliver_at_once(write, sent.clone()).await;
        let requests = writes(&workshop, SEND);
        assert_eq!(requests.first(), Some(expected));
        if matches!(answer, Answer::NeedsText) {
            assert_eq!(
                writes(&workshop, "upload.place"),
                [json!({"upload_id":part["attachment_id"]})]
            );
            assert_eq!(requests.len(), 2);
            assert_eq!(result.state, SendState::Taken);
            assert_ne!(result.id, id);
            assert_eq!(requests[1]["clientMessageId"], result.id);
            assert_eq!(
                requests[1]["text"],
                "Uploaded file: /path/to/project/.cortexkit/uploads/2026-01-01/photo.jpg"
            );
            assert!(requests[1].get("parts").is_none());
            continue;
        }
        assert_eq!(result.id, id);
        if matches!(answer, Answer::Held) {
            assert_eq!(result.state, SendState::Held);
            let mut pending = outbox::Outbox::default();
            pending.sent.push(sent);
            pending.apply_delivery(id, result);
            assert!(pending.retry(id).is_none());
            let entry = listed(sample!("04-details-unsent"));
            assert_eq!(entry.client_message_id, id);
            assert_eq!(entry.reason.as_deref(), Some("files_need_text"));
            assert_eq!(pending.apply_queue_entry(id, &entry, 0), None);
            let ended = pending.get(id).unwrap();
            assert!(matches!(ended.state, SendState::NotSent(_)));
            assert!(!ended.resends());
            assert_ne!(pending.retry(id).unwrap(), id);
        } else {
            assert!(matches!(result.state, SendState::HostRefused(_)));
        }
        assert_eq!(writes(&workshop, SEND).len(), 1);
        assert!(writes(&workshop, "upload.place").is_empty());
    }
}

#[test]
fn a_press_drawn_for_a_previous_binding_leaves_the_draft_untouched() {
    let workshop = computer(&[&focus_agent()]);
    let shed = computer(&[&focus_agent()]);
    let mut w = linked(&workshop);
    draft(&mut w);
    let agent = w.agent.clone();
    let shown = w.rt.state.data.chat_at(&agent);
    crate::gate::take_authorized();
    // Apply the binding change and the old control's action in one window
    // update, before the next draw can replace its captured destination.
    w.rt.update(|s, tx| {
        place_elsewhere(
            s,
            &agent,
            &[(SHED, SHED_BOX, Some(&shed))],
            (SHED_BOX, "Shed"),
        );
        s.data.decide_for_test(&agent);
        assert_ne!(s.data.chat_at(&agent), shown);
        assert!(
            !s.chat_send_bound(&agent, true, ("send", 2), (false, &shown), tx, |_, _| {}),
            "the stale press was admitted"
        );
    });
    assert!(w.rt.state.data.outbox.for_agent(&agent).next().is_none());
    assert_eq!(w.rt.state.composer(&agent).unwrap().draft.message(), WORDS);
    assert!(crate::gate::take_authorized().is_empty());
    for computer in [&workshop, &shed, &w.here] {
        assert!(writes(computer, SEND).is_empty());
    }
}

#[test]
fn retry_drawn_for_a_previous_binding_does_not_change_the_bubble() {
    let workshop = computer(&[&focus_agent()]);
    let shed = computer(&[&focus_agent()]);
    workshop.answer_when(
        SEND,
        json!({}),
        Err(PairedError::NotSent(PairedFailure::CannotBeReached)),
    );
    let mut w = linked(&workshop);
    draft(&mut w);
    press(&mut w, "send");
    let waits = |rt: &Runtime<App>| {
        rt.state
            .data
            .outbox
            .sent
            .last()
            .is_some_and(|sent| sent.resends())
    };
    w.until("the waiting message", waits);
    // Its Try now shows once it has waited six seconds, by when it went
    // again once by itself, to the same computer.
    w.rt.frame(6.);
    w.until("the second try's answer", |rt| {
        writes(&workshop, SEND).len() == 2 && waits(rt)
    });
    let agent = w.agent.clone();
    let shown = w.rt.state.data.chat_at(&agent);
    let sent =
        w.rt.state
            .data
            .outbox
            .for_agent(&agent)
            .next()
            .unwrap()
            .clone();
    let retry = format!("sent-retry-{}", sent.id);
    assert!(rect_of(&w.rt, &retry).is_some());
    crate::gate::take_authorized();
    w.rt.update(|s, tx| {
        place_elsewhere(
            s,
            &agent,
            &[(SHED, SHED_BOX, Some(&shed))],
            (SHED_BOX, "Shed"),
        );
        s.data.decide_for_test(&agent);
        s.sent_act(
            2,
            &agent,
            &sent.id,
            (crate::chat::items::Does::TryAgain, false, &shown),
            &retry,
            tx,
        );
    });
    assert_eq!(
        w.rt.state.data.outbox.get(&sent.id),
        Some(sent),
        "the stale press changed the bubble"
    );
    assert!(crate::gate::take_authorized().is_empty());
    assert!(writes(&w.here, SEND).is_empty());
    assert_eq!(writes(&workshop, SEND).len(), 2, "the stale press sent");
    assert!(writes(&shed, SEND).is_empty());
}

#[test]
fn a_lost_paired_reply_stays_uncertain_until_the_person_retries() {
    let workshop = computer(&[&focus_agent()]);
    workshop.answer_when(
        SEND,
        json!({}),
        Err(PairedError::Failed(PairedFailure::CannotBeReached)),
    );
    let mut w = linked(&workshop);
    // It is away for reads, too, so nobody can say whether the message came.
    workshop.answer_when(
        "session.chat_read",
        json!({}),
        Err(PairedError::Failed(PairedFailure::CannotBeReached)),
    );
    draft(&mut w);
    press(&mut w, "send");
    w.until("the uncertain bubble", |rt| {
        drawn(rt, "May not have arrived")
    });
    assert!(matches!(
        w.rt.state.data.outbox.sent.last().unwrap().state,
        SendState::Unknown(_)
    ));
    pass(&mut w.rt, 60.);
    assert_only_paired(&w, &workshop, SEND);
}

/// Where the computer can say that the message never came, it goes again by
/// itself, always as the same message, so that it can't be in the chat twice.
#[test]
fn a_message_the_paired_computer_never_saw_goes_again_as_the_same_one() {
    let workshop = computer(&[&focus_agent()]);
    workshop.answer_when(
        SEND,
        json!({}),
        Err(PairedError::Failed(PairedFailure::CannotBeReached)),
    );
    let mut w = linked(&workshop);
    draft(&mut w);
    press(&mut w, "send");
    w.until("the lost message asked for by its name", |_| {
        workshop.answered("session.chat_read") > 0
    });
    workshop.replace_reply_when(SEND, json!({}), TAKEN);
    pass(&mut w.rt, 12.);
    w.until("the message in the chat's list", |rt| {
        let chat = remote_home(&rt.state.windows.first().focus);
        let sent = &rt.state.data.outbox.sent;
        sent.iter().any(|sent| {
            let held = rt.state.data.held_chat_list(&chat).unwrap().held();
            held.entry(&sent.id).is_some()
        })
    });
    let sent = writes(&workshop, SEND);
    assert!(sent.len() > 1, "it never went again");
    assert!(sent.iter().all(|one| *one == sent[0]), "{sent:?}");
    pass(&mut w.rt, 60.);
    assert_eq!(
        writes(&workshop, SEND),
        sent,
        "it went again once it was there"
    );
}

/// A paired send that never left waits and goes again by itself, under
/// the same request, to the computer its press authorised.
#[test]
fn a_paired_send_that_did_not_run_retries_with_the_original_id() {
    let workshop = computer(&[&focus_agent()]);
    workshop.answer_when(
        SEND,
        json!({}),
        Err(PairedError::NotSent(PairedFailure::CannotBeReached)),
    );
    let mut w = linked(&workshop);
    draft(&mut w);
    press(&mut w, "send");
    w.until("the waiting message", |rt| {
        rt.state
            .data
            .outbox
            .sent
            .last()
            .is_some_and(|sent| sent.resends())
    });
    let sent = w.rt.state.data.outbox.sent.last().unwrap();
    assert!(matches!(sent.state, SendState::TryLater(_)));
    let first = assert_only_paired(&w, &workshop, SEND);
    assert_eq!(first["clientMessageId"], sent.id);
    workshop.replace_reply_when(SEND, json!({}), TAKEN);
    // Its wait is over: it goes again by itself.
    w.rt.frame(6.);
    w.until("the retry's receipt", |rt| {
        rt.state
            .data
            .outbox
            .sent
            .iter()
            .any(|sent| sent.state == SendState::Taken)
    });
    assert_eq!(
        writes(&workshop, SEND),
        [first.clone(), first],
        "the retry changed the request"
    );
    assert!(writes(&w.here, SEND).is_empty());
}

fn running(w: &Paired, holder: &Recorder) {
    let (_, session) = remote_home(&w.agent);
    let says = json!({
        "activity": {"state": "busy"},
        "lastRun": {"runId": "r1", "state": "active"},
        "sender": {"modes": ["steer"], "interrupt": true, "promote": true},
    });
    holder.chat_goes_on(&session, |chat| chat.stands(says));
}

#[test]
fn stop_goes_once_to_the_holder_of_the_displayed_session_and_run() {
    let workshop = computer(&[&focus_agent()]);
    workshop.reply(STOP, br#"{"result":{"state":"stopped"}}"#.as_slice());
    let mut w = linked(&workshop);
    running(&w, &workshop);
    w.until("Stop in the paired chat", |rt| {
        rect_of(rt, "stop").is_some()
    });
    let control = composer_stop(&w.rt);
    press_and_hold(&mut w.rt, control);
    pass(&mut w.rt, 3.3);
    let_go(&mut w.rt, control);
    w.until("the holder's Stop call", |_| workshop.answered(STOP) > 0);
    let sent = assert_only_paired(&w, &workshop, STOP);
    assert_eq!(sent["session"], remote_home(&w.agent).1);
    assert_eq!(sent["runId"], "r1");
}

/// A Stop that the computer refuses says why, and only another press sends one.
#[test]
fn a_stop_that_the_paired_computer_refuses_says_so_and_goes_once() {
    let workshop = computer(&[&focus_agent()]);
    let refused =
        include_bytes!("../../../fixtures/phone-reader-stop-v1/56-stop-broca.refusal.json");
    workshop.refuse_when(STOP, json!({}), refused);
    let mut w = linked(&workshop);
    running(&w, &workshop);
    w.until("Stop in the paired chat", |rt| {
        rect_of(rt, "stop").is_some()
    });
    let control = composer_stop(&w.rt);
    press_and_hold(&mut w.rt, control);
    pass(&mut w.rt, 3.3);
    let_go(&mut w.rt, control);
    w.until("the words that it wasn't stopped", |rt| {
        drawn(rt, "Not stopped: ")
    });
    w.idle();
    assert_only_paired(&w, &workshop, STOP);
}

/// Sends a message after the running turn over the paired computer, presses Send
/// now on it and waits until that is answered. Returns the message's id.
fn press_send_now(w: &mut Paired, workshop: &Recorder) -> String {
    let agent = w.agent.clone();
    w.rt.update(|s, _| s.show_alone(agent.clone()));
    running(w, workshop);
    draft(w);
    w.until("Send after this turn", |rt| {
        rect_of(rt, "send-after-turn").is_some()
    });
    press(w, "send-after-turn");
    w.until("the holder's queue receipt", |rt| {
        rt.state
            .data
            .outbox
            .for_agent(&agent)
            .any(|sent| sent.state == SendState::Taken)
    });
    let client =
        w.rt.state
            .data
            .outbox
            .for_agent(&agent)
            .next()
            .unwrap()
            .id
            .clone();
    let control = format!("sent-send-now-{client}");
    let chat = remote_home(&agent);
    w.until("the holder's promotable queue entry", |rt| {
        let held = rt.state.data.held_chat_list(&chat).unwrap().held();
        held.entry(&client).is_some()
    });
    w.rt.update(|s, tx| tx.scroll_to_bottom_instant(chat_area(s, 2)));
    w.until("Send now in the paired chat", |rt| {
        rect_of(rt, &control).is_some()
    });
    press(w, &control);
    w.until("the holder's Send now call", |_| {
        workshop.answered(PROMOTE) > 0
    });
    client
}

#[test]
fn send_now_goes_to_the_holder_that_queued_the_message() {
    let workshop = computer(&[&focus_agent()]);
    workshop.reply(SEND, TAKEN);
    workshop.reply(
        PROMOTE,
        include_bytes!("../../../fixtures/phone-reader-send-held-v1/05-send-now-held.json")
            .as_slice(),
    );
    let mut w = linked(&workshop);
    let client = press_send_now(&mut w, &workshop);
    w.idle();
    let sent = assert_only_paired(&w, &workshop, PROMOTE);
    assert_eq!(sent["session"], remote_home(&w.agent).1);
    assert_eq!(sent["clientMessageId"], client);
}

/// A Send now that the computer refuses says why on the message, which stays
/// queued, and it isn't sent again.
#[test]
fn a_send_now_that_the_paired_computer_refuses_says_so_and_goes_once() {
    let workshop = computer(&[&focus_agent()]);
    workshop.reply(SEND, TAKEN);
    let refused = include_bytes!("../../../fixtures/phone-reader-promote-v1/07-unsupported.json");
    workshop.refuse_when(PROMOTE, json!({}), refused);
    let mut w = linked(&workshop);
    let client = press_send_now(&mut w, &workshop);
    w.until("the words that it wasn't moved", |rt| {
        drawn(rt, "Not moved: ")
    });
    w.idle();
    let sent = assert_only_paired(&w, &workshop, PROMOTE);
    assert_eq!(sent["clientMessageId"], client);
    assert_only_paired(&w, &workshop, SEND);
}

#[test]
fn model_choices_and_the_change_go_to_the_paired_holder() {
    let agent = focus_agent();
    let workshop = computer(&[&agent]);
    let details = json_of(include_str!(
        "../../../fixtures/runner-head-set-model-v1/details-runner-head.json"
    ));
    workshop.replace_reply_when(
        "agent.details",
        json!({}),
        &bytes(&json!({"result": details["reply"]})),
    );
    let choices = json_of(include_str!(
        "../../../fixtures/route-head-choices-v1/with-tiers.json"
    ));
    workshop.reply(CHOICES, bytes(&choices["reply"]));
    let changed = json_of(include_str!(
        "../../../fixtures/runner-head-set-model-v1/changed.json"
    ));
    workshop.reply(CHANGE, bytes(&json!({"result": changed["reply"]})));
    let mut w = linked(&workshop);
    w.until("the holder's model details", |rt| {
        rt.state
            .data
            .details_of(&agent)
            .is_some_and(|details| details.head.is_some())
    });
    w.rt.update(|s, tx| crate::dialog::model::open(s, &agent, tx));
    let a_head = crate::dialog::model::choice_key("openai", "a-head");
    w.until("the holder's model choices", |rt| {
        rect_of(rt, &a_head).is_some()
    });
    press(&mut w, &a_head);
    press(&mut w, "change-model");
    w.until("the holder's model change", |_| {
        workshop.answered(CHANGE) > 0
    });
    assert_eq!(assert_only_paired(&w, &workshop, CHANGE)["agent_id"], agent);
    assert_eq!(workshop.answered(CHOICES), 1);
    assert!(!w.here.asked().iter().any(|asked| asked.method == CHOICES));
}

#[test]
fn model_moment_reads_costs_and_writes_the_chosen_basis_over_the_same_pairing() {
    const COSTS: &str = "runner_head.model_change_costs";
    let agent = focus_agent();
    let workshop = computer(&[&agent]);
    let details = json_of(include_str!(
        "../../../fixtures/runner-head-set-model-v1/details-runner-head.json"
    ));
    workshop.replace_reply_when(
        "agent.details",
        json!({}),
        &bytes(&json!({"result":details["reply"]})),
    );
    let choices = json_of(include_str!(
        "../../../fixtures/route-head-choices-v1/with-tiers.json"
    ));
    workshop.reply(CHOICES, bytes(&choices["reply"]));
    let changed = json_of(include_str!(
        "../../../fixtures/runner-head-set-model-v1/next-step.json"
    ));
    workshop.reply(CHANGE, bytes(&json!({"result":changed["reply"]})));
    workshop.reply(
        COSTS,
        bytes(&json!({"result":{
            "ask":true,"agent_id":agent,"run_id":"r1","basis":"only-this-pairing",
            "model":{"provider":"openai","model":"a-head"},
            "current":details["reply"]["runnerHeadModel"],
            "next_step":[{"code":"reasoning_lost"}],"next_run":[],
        }})),
    );
    let mut w = linked(&workshop);
    running(&w, &workshop);
    w.until("the holder's turn and model details", |rt| {
        rect_of(rt, "stop").is_some()
            && rt
                .state
                .data
                .details_of(&agent)
                .is_some_and(|details| details.head.is_some())
    });
    w.rt.update(|s, tx| crate::dialog::model::open(s, &agent, tx));
    let picked = crate::dialog::model::choice_key("openai", "a-head");
    w.until("the holder's model choices", |rt| {
        rect_of(rt, &picked).is_some()
    });
    press(&mut w, &picked);
    press(&mut w, "change-model");
    w.until("the holder's cost answer", |rt| {
        rect_of(rt, "model-time-now").is_some()
    });
    assert_eq!(workshop.answered(COSTS), 1);
    assert!(!w.here.asked().iter().any(|asked| asked.method == COSTS));
    assert_eq!(workshop.answered(CHANGE), 0);
    press(&mut w, "model-time-now");
    w.until("the holder's model change", |_| {
        workshop.answered(CHANGE) > 0
    });
    let sent = assert_only_paired(&w, &workshop, CHANGE);
    assert_eq!(sent["agent_id"], agent);
    assert_eq!(sent["model_from"], "next_step");
    assert_eq!(sent["model_basis"], "only-this-pairing");
}

/// The model dialog for the Alfonso the workshop holds, its first choice
/// picked, with this window's computer checks going to a recorded
/// connection (linked, on epoch 8), and a screen reader's press on Change
/// waiting for its check. The workshop answers the dialog's read and its
/// change from the pinned samples.
fn waiting_model_check() -> (Paired, Arc<Recorder>) {
    let agent = focus_agent();
    let workshop = computer(&[&agent]);
    let details = json_of(include_str!(
        "../../../fixtures/runner-head-set-model-v1/details-runner-head.json"
    ));
    workshop.replace_reply_when(
        "agent.details",
        json!({}),
        &bytes(&json!({"result": details["reply"]})),
    );
    let choices = json_of(include_str!(
        "../../../fixtures/route-head-choices-v1/with-tiers.json"
    ));
    workshop.reply(CHOICES, bytes(&choices["reply"]));
    let changed = json_of(include_str!(
        "../../../fixtures/runner-head-set-model-v1/changed.json"
    ));
    workshop.reply(CHANGE, bytes(&json!({"result": changed["reply"]})));
    let mut w = linked(&workshop);
    w.until("the holder's model details", |rt| {
        rt.state
            .data
            .details_of(&agent)
            .is_some_and(|details| details.head.is_some())
    });
    w.rt.update(|s, _| {
        s.data.sign_ins_transport_epoch = Some(8);
        s.screen_reader.recorded = Some(Checks::new(8));
    });
    w.rt.update(|s, tx| crate::dialog::model::open(s, &agent, tx));
    let a_head = crate::dialog::model::choice_key("openai", "a-head");
    w.until("the holder's model choices", |rt| {
        rect_of(rt, &a_head).is_some()
    });
    press(&mut w, &a_head);
    crate::gate::take_authorized();
    assert!(
        w.rt.accessibility_action("change-model", Action::Click, None),
        "Change is drawn"
    );
    w.rt.frame(0.);
    let name = &w.rt.state.agent(&agent).unwrap().name;
    let summary = format!("Change {name}’s model to a-head");
    assert_eq!(model_checks(&mut w), [summary]);
    (w, workshop)
}

fn checks(w: &mut Paired) -> &mut Checks {
    w.rt.state.screen_reader.recorded.as_mut().unwrap()
}

/// The words of each check asked.
fn model_checks(w: &mut Paired) -> Vec<String> {
    checks(w)
        .asks
        .iter()
        .map(|asked| asked.summary.clone())
        .collect()
}

/// Queues a change from the connection; the window's next poll takes every
/// change queued by then, one after another.
fn queue(w: &Paired, change: impl FnOnce(&mut Data) + Send + 'static) {
    w.rt.state.live.as_ref().unwrap().queue_for_test(change);
}

/// The computer check takes the keyboard while it asks and confirms; the
/// window then comes back and waits out the gate's dwell before it may
/// send. Whether the window still waited for the answer.
pub(super) fn confirm_check(w: &mut Paired) -> bool {
    w.rt.update(|s, tx| {
        s.windows.first_mut().gate.unsettle();
        crate::gate::focus(s, false, tx);
    });
    let now = crate::gate::now(&w.rt.state);
    let waiting = checks(w).asks[0].answer(Outcome::Confirmed { window_ms: 0 }, now);
    w.rt.frame(0.);
    w.rt.update(|s, tx| crate::gate::focus(s, true, tx));
    w.rt.frame(alfonso_core::gate::DWELL.as_secs_f64() + 0.1);
    w.rt.frame(0.);
    waiting
}

/// The check, confirmed, passes the gate once and sends the change once,
/// to the workshop alone.
fn assert_one_model_change(w: &mut Paired, workshop: &Recorder) {
    assert!(confirm_check(w), "the check no longer waited");
    w.until("the holder's model change", |_| {
        workshop.answered(CHANGE) > 0
    });
    assert_eq!(assert_only_paired(w, workshop, CHANGE)["agent_id"], w.agent);
    assert_eq!(crate::gate::take_authorized().len(), 1);
    assert_eq!(checks(w).admitted, [alfonso_core::gate::Press::Assistive]);
}

/// The check's answer finds nothing to send: no computer is sent a change
/// and the gate passes nothing.
fn assert_no_model_change(w: &mut Paired, computers: &[&Recorder]) {
    assert!(!confirm_check(w), "the check still waited");
    w.idle();
    for computer in computers.iter().copied().chain([&*w.here]) {
        assert!(writes(computer, CHANGE).is_empty(), "a change went out");
    }
    assert!(crate::gate::take_authorized().is_empty());
    assert!(checks(w).admitted.is_empty());
}

/// An Alfonso bound again while its check waits, to another computer or
/// away and back to the same one, is sent no change by the old check, on
/// any computer.
#[test]
fn a_model_check_sends_to_no_computer_once_its_alfonso_is_bound_again() {
    for back in [false, true] {
        let (mut w, workshop) = waiting_model_check();
        let shed = computer(&[&w.agent]);
        let agent = w.agent.clone();
        let first = w.rt.state.data.binding_number(&agent);
        w.rt.update(|s, _| {
            place_elsewhere(
                s,
                &agent,
                &[(SHED, SHED_BOX, Some(&shed))],
                (SHED_BOX, "Shed"),
            );
            if back {
                s.data.decide_for_test(&agent);
                place_elsewhere(
                    s,
                    &agent,
                    &[(WORKSHOP, WORKSHOP_BOX, Some(&workshop))],
                    (WORKSHOP_BOX, "Workshop"),
                );
            }
        });
        w.until("the new binding", |rt| {
            rt.state
                .data
                .binding_number(&agent)
                .is_some_and(|now| Some(now) != first)
        });
        assert_no_model_change(&mut w, &[&*workshop, &*shed]);
    }
}

/// The paired computer's link lost while the check waits ends it: nothing
/// is sent, here or there, even once the link is back before the answer.
#[test]
fn a_model_check_sends_nothing_once_the_paired_link_was_lost() {
    let (mut w, workshop) = waiting_model_check();
    let agent = w.agent.clone();
    w.hold_elsewhere(
        &agent,
        &[(WORKSHOP, WORKSHOP_BOX, None)],
        (WORKSHOP_BOX, "Workshop"),
    );
    w.until("the Alfonso waiting for its computer", |rt| {
        rt.state.data.away(&agent) == Some(Away::Waiting)
    });
    w.hold_elsewhere(
        &agent,
        &[(WORKSHOP, WORKSHOP_BOX, Some(&workshop))],
        (WORKSHOP_BOX, "Workshop"),
    );
    w.until("the workshop's link again", |rt| {
        rt.state.data.away(&agent) == Some(Away::Paired)
    });
    assert_no_model_change(&mut w, &[&*workshop]);
}

/// The fleet's name for the Alfonso changed and put back in one batch of
/// arrivals ends its check, though the window never shows the other name.
#[test]
fn a_model_check_ends_when_the_alfonsos_name_changes_even_if_it_changes_back() {
    let (mut w, workshop) = waiting_model_check();
    let agent = w.agent.clone();
    let name = w.rt.state.data.fleet.name(&agent).unwrap().to_owned();
    let (id, kept) = (agent.clone(), name.clone());
    queue(&w, move |data| {
        let entry = data.fleet.agents.get_mut(&id).unwrap();
        assert_eq!(entry.display_name, kept);
        entry.display_name = "Interim name".into();
    });
    let id = agent.clone();
    queue(&w, move |data| {
        data.fleet.agents.get_mut(&id).unwrap().display_name = name;
    });
    w.rt.frame(0.);
    assert_ne!(w.rt.state.data.fleet.name(&agent), Some("Interim name"));
    assert!(checks(&mut w).asks[0].cancelled(), "the check still waits");
    assert_no_model_change(&mut w, &[&*workshop]);
}

/// The harness the runner reports changed and put back in one batch of
/// arrivals, under the same runner, ends the check.
#[test]
fn a_model_check_ends_when_the_runner_harness_changes_even_if_it_changes_back() {
    let (mut w, workshop) = waiting_model_check();
    let agent = w.agent.clone();
    let harness = w.rt.state.data.details.by_agent[&agent]
        .runner_harness
        .clone();
    assert!(harness.is_some());
    let id = agent.clone();
    queue(&w, move |data| {
        data.details.by_agent.get_mut(&id).unwrap().runner_harness = Some("another-harness".into());
    });
    let id = agent.clone();
    queue(&w, move |data| {
        data.details.by_agent.get_mut(&id).unwrap().runner_harness = harness;
    });
    w.rt.frame(0.);
    assert!(checks(&mut w).asks[0].cancelled(), "the check still waits");
    assert_no_model_change(&mut w, &[&*workshop]);
}

/// The model the runner holds changed and put back in one batch of
/// arrivals ends the check.
#[test]
fn a_model_check_ends_when_the_runners_model_changes_even_if_it_changes_back() {
    let (mut w, workshop) = waiting_model_check();
    let agent = w.agent.clone();
    let id = agent.clone();
    queue(&w, move |data| {
        let head = data.details.by_agent.get_mut(&id).unwrap().head.as_mut();
        head.unwrap().1.variant = Some("high".into());
    });
    let id = agent.clone();
    queue(&w, move |data| {
        let head = data.details.by_agent.get_mut(&id).unwrap().head.as_mut();
        head.unwrap().1.variant = Some("medium".into());
    });
    w.rt.frame(0.);
    assert!(checks(&mut w).asks[0].cancelled(), "the check still waits");
    assert_no_model_change(&mut w, &[&*workshop]);
}

/// The same name and details landing again leave the check to send once.
#[test]
fn identical_replies_about_the_alfonso_leave_its_model_check_to_send_once() {
    let (mut w, workshop) = waiting_model_check();
    let id = w.agent.clone();
    queue(&w, move |data| {
        let entry = data.fleet.agents.remove(&id).unwrap();
        data.fleet.agents.insert(id.clone(), entry);
        let read = data.details.by_agent.remove(&id).unwrap();
        data.details.by_agent.insert(id, read);
    });
    w.rt.frame(0.);
    assert!(
        !checks(&mut w).asks[0].closed(),
        "the same replies ended it"
    );
    assert_one_model_change(&mut w, &workshop);
}

/// Another Alfonso's name changing leaves this Alfonso's check to send
/// once.
#[test]
fn another_alfonsos_change_leaves_the_model_check_to_send_once() {
    let (mut w, workshop) = waiting_model_check();
    let other =
        w.rt.state
            .model
            .agents
            .iter()
            .map(|agent| agent.id.clone())
            .find(|id| *id != w.agent)
            .unwrap();
    queue(&w, move |data| {
        data.fleet.agents.get_mut(&other).unwrap().display_name = "Another name".into();
    });
    w.rt.frame(0.);
    assert!(!checks(&mut w).asks[0].closed(), "another Alfonso ended it");
    assert_one_model_change(&mut w, &workshop);
}
