//! Later messages in a quick session's chat: each one press, through the
//! input gate once, sent as the runners' recordings send it, over the
//! chat's own computer's link, and nothing sent again on its own.

use serde_json::json;

use super::super::form;
use super::*;
use crate::source::quick_sessions::chats::send::{SEND, operation};
use crate::source::quick_sessions::chats::{self, Step};

/// Gives the chat's next message or stop the id `id`, as a recording names
/// it, so what goes out can be compared with the recording byte for byte.
pub(in super::super) fn next_id(rig: &mut Rig, id: &str) {
    let id = id.to_owned();
    rig.rt.update(move |s, _| {
        s.data.quick_sessions.chats.next_ids.push_back(id);
    });
}

#[test]
fn a_later_message_goes_out_once_as_recorded_and_its_answer_empties_the_box() {
    for runner in RUNNERS {
        let Chat {
            mut rig, a, chat, ..
        } = opened(runner, Archive::ChatV1);
        a.take_captured();
        next_id(&mut rig, "quick-second");
        let recorded = a
            .script
            .queue_reply(Archive::ChatV1, &runner.sample("03-send"));
        type_words(&mut rig.rt, &chat, "And the second shelf?");
        settle_gate(&mut rig.rt);
        crate::gate::take_authorized();
        click_key(&mut rig.rt, SEND);
        until_accepted(&mut rig, &chat, "the message accepted");
        let sent = writes(&a);
        assert_eq!(sent.len(), 1, "{runner:?}: one write");
        assert_eq!(
            json!({"method": sent[0].0, "params": sent[0].1}),
            for_chat(recorded, &chat),
            "{runner:?}"
        );
        // One press, one authorization, naming this chat's whole key.
        let words = alfonso_core::drafts::Draft {
            text: "And the second shelf?".into(),
            ..Default::default()
        };
        assert_eq!(
            crate::gate::take_authorized(),
            [operation(&chat, &words, &[])]
        );
        // Nothing goes again, whatever the window does next.
        rig.settle();
        click_key(&mut rig.rt, SEND);
        rig.settle();
        assert!(writes(&a).is_empty(), "{runner:?}: sent again");
    }
}

#[test]
fn a_refused_later_message_keeps_its_words_and_says_why() {
    for runner in RUNNERS {
        let Chat {
            mut rig, a, chat, ..
        } = opened(runner, Archive::ChatV1);
        a.take_captured();
        next_id(&mut rig, "quick-unlisted");
        let recorded = a
            .script
            .queue_reply(Archive::ChatV1, &runner.sample("05-send-not-granted"));
        type_words(&mut rig.rt, &chat, "Is anyone there?");
        settle_gate(&mut rig.rt);
        click_key(&mut rig.rt, SEND);
        rig.until("the refusal said", |rig| {
            element(&rig.rt, crate::chat::quick::NOTE).is_some()
        });
        let sent = writes(&a);
        assert_eq!(sent.len(), 1);
        assert_eq!(
            json!({"method": sent[0].0, "params": sent[0].1}),
            for_chat(recorded, &chat)
        );
        assert_eq!(box_words(&rig, &chat).as_deref(), Some("Is anyone there?"));
        assert!(drawn_text(
            &rig.rt,
            "Not sent: This session\u{2019}s runner refused the message."
        ));
        assert!(rig.host().chats.pending(&chat).next().is_none());
        rig.settle();
        assert!(writes(&a).is_empty(), "a refused message went again");
    }
}

/// No Fonso has a quick session's model. The box names what the runner says is gone,
/// and the session's own computer.
#[test]
fn a_message_refused_for_the_sessions_model_says_what_is_gone_and_where() {
    let named = json!({"provider": "anthropic", "model": "claude-opus-5-6"});
    for (studio_is_named, code, detail, words) in [
        (
            true,
            "provider_not_signed_in",
            named.clone(),
            "Not sent: No key or sign-in for Anthropic is left on Studio.",
        ),
        (
            true,
            "model_unknown",
            named.clone(),
            "Not sent: Claude Opus 5.6 isn\u{2019}t available on Studio any more.",
        ),
        (
            false,
            "model_unknown",
            named,
            "Not sent: Claude Opus 5.6 isn\u{2019}t available on the other computer any more.",
        ),
        (
            true,
            "provider_not_signed_in",
            json!({}),
            "Not sent: No key or sign-in is left for this session\u{2019}s model.",
        ),
        (
            true,
            "model_unknown",
            json!({}),
            "Not sent: This session\u{2019}s model isn\u{2019}t available any more.",
        ),
    ] {
        let Chat {
            mut rig, a, chat, ..
        } = opened(Runner::ModelRunner, Archive::ChatV1);
        if studio_is_named {
            rig.rt.update(|s, _| form::name_computers(s));
        }
        let mut detail = detail;
        detail["class"] = json!("permanent");
        detail["runnerCode"] = json!(code);
        a.script.queue_refused(
            "session.enqueue_user_message",
            json!({"code": "runner_refused", "message": "for the log", "detail": detail}),
        );
        type_words(&mut rig.rt, &chat, "Is anyone there?");
        settle_gate(&mut rig.rt);
        click_key(&mut rig.rt, SEND);
        rig.until("the refusal said", |rig| {
            element(&rig.rt, crate::chat::quick::NOTE).is_some()
        });
        assert!(drawn_text(&rig.rt, words), "{words}");
    }
}

/// Return in the box sends, as the person's Input setting says, through the
/// same gate and the same one write.
#[test]
fn return_in_the_box_sends_the_message_once() {
    let Chat {
        mut rig, a, chat, ..
    } = opened(Runner::ModelRunner, Archive::ChatV1);
    a.take_captured();
    next_id(&mut rig, "quick-second");
    let recorded = a
        .script
        .queue_reply(Archive::ChatV1, "model-runner-03-send");
    type_words(&mut rig.rt, &chat, "And the second shelf?");
    settle_gate(&mut rig.rt);
    crate::screen_tests::physical_return(&mut rig.rt);
    until_accepted(&mut rig, &chat, "the message accepted");
    let sent = writes(&a);
    assert_eq!(sent.len(), 1);
    assert_eq!(
        json!({"method": sent[0].0, "params": sent[0].1}),
        for_chat(recorded, &chat)
    );
}

/// A window a script drives writes nothing: its press passes no gate.
#[test]
fn a_look_only_window_sends_nothing() {
    let Chat {
        mut rig, a, chat, ..
    } = opened(Runner::ModelRunner, Archive::ChatV1);
    a.take_captured();
    a.script
        .queue_reply(Archive::ChatV1, "model-runner-03-send");
    type_words(&mut rig.rt, &chat, "And the second shelf?");
    settle_gate(&mut rig.rt);
    rig.rt.update(|s, _| s.windows.first_mut().gate.look_only());
    click_key(&mut rig.rt, SEND);
    crate::screen_tests::physical_return(&mut rig.rt);
    rig.settle();
    assert!(writes(&a).is_empty(), "a look-only window wrote");
    assert!(rig.host().chats.pending(&chat).next().is_none());
    assert_eq!(
        box_words(&rig, &chat).as_deref(),
        Some("And the second shelf?")
    );
}

/// A chat whose details don't let a message start a turn sends nothing, by
/// pointer or by key.
#[test]
fn a_send_mode_the_chat_does_not_offer_sends_nothing() {
    let Chat {
        mut rig, a, chat, ..
    } = opened(Runner::ModelRunner, Archive::ChatV1);
    a.take_captured();
    a.script
        .queue_reply(Archive::ChatV1, "model-runner-03-send");
    let only_steer = chat.clone();
    rig.rt.update(move |s, _| {
        s.data.quick_sessions.chats.set_details(
            &only_steer,
            chats::details::Details {
                sender: Some(alfonso_core::wire::transcript::Sender {
                    interrupt: true,
                    stop_all: None,
                    modes: vec!["steer".into()],
                    promote: false,
                    take_back: false,
                    retry_unsent: None,
                }),
                attachments: None,
            },
        );
    });
    type_words(&mut rig.rt, &chat, "And the second shelf?");
    settle_gate(&mut rig.rt);
    click_key(&mut rig.rt, SEND);
    crate::screen_tests::physical_return(&mut rig.rt);
    rig.settle();
    assert!(writes(&a).is_empty(), "an unoffered mode was sent");
    assert!(rig.host().chats.pending(&chat).next().is_none());
}

/// A message whose one step never left is not sent: the words stay, and
/// only a new press sends them, as the same message under the same id.
/// The earlier press's continuation, on the same link and binding, can
/// neither hand off a step nor settle the new press's attempt.
#[test]
fn an_unsent_message_goes_again_only_by_a_new_press_and_its_old_press_does_nothing() {
    let Chat {
        mut rig, a, chat, ..
    } = opened(Runner::ModelRunner, Archive::ChatV1);
    a.take_captured();
    next_id(&mut rig, "quick-second");
    type_words(&mut rig.rt, &chat, "And the second shelf?");
    settle_gate(&mut rig.rt);
    // Nothing answers the send: it never left.
    click_key(&mut rig.rt, SEND);
    rig.until("the message not sent", |rig| {
        rig.host()
            .chats
            .draft(1, &chat)
            .is_some_and(|draft| draft.outcome == Some(chats::Outcome::NotSent))
    });
    let first = writes(&a);
    assert_eq!(first.len(), 1);
    let old = rig
        .host()
        .chats
        .pending(&chat)
        .next()
        .unwrap()
        .attempt
        .clone();
    rig.settle();
    assert!(
        writes(&a).is_empty(),
        "an unsent message went again by itself"
    );

    // A new press: the same message, the same id, the same words.
    let recorded = a
        .script
        .queue_reply(Archive::ChatV1, "model-runner-03-send");
    settle_gate(&mut rig.rt);
    rig.rt.update(|s, _| {
        assert!(
            chats::dispatch_step(s, &old, &Step::Send).is_none(),
            "a step of the old press went before the new press"
        );
    });
    return_in_box(&mut rig.rt, &chat);
    until_accepted(&mut rig, &chat, "the message accepted");
    let second = writes(&a);
    assert_eq!(second.len(), 1);
    assert_eq!(second[0].1, first[0].1, "the retry changed the message");
    assert_eq!(
        json!({"method": second[0].0, "params": second[0].1}),
        for_chat(recorded, &chat)
    );
    // The old press's continuation arrives late, on the same binding.
    rig.rt.update(|s, _| {
        assert!(chats::dispatch_step(s, &old, &Step::Send).is_none());
        assert!(!s.data.quick_sessions.chats.answered(&old, true));
    });
    rig.settle();
    assert!(writes(&a).is_empty());
}

/// The new press is the only one: after it, the same words get no other
/// attempt, and a changed draft is a message of its own.
#[test]
fn a_changed_draft_after_a_send_is_a_new_message() {
    let Chat {
        mut rig, a, chat, ..
    } = opened(Runner::ModelRunner, Archive::ChatV1);
    a.take_captured();
    // Each message goes under the id its recorded receipt names, so each
    // receipt accepts its own message.
    next_id(&mut rig, "quick-second");
    next_id(&mut rig, "quick-picture");
    a.script
        .queue_reply(Archive::ChatV1, "model-runner-03-send");
    a.script
        .queue_reply(Archive::ChatV2, "model-runner-09-send-picture");
    type_words(&mut rig.rt, &chat, "One");
    settle_gate(&mut rig.rt);
    click_key(&mut rig.rt, SEND);
    until_accepted(&mut rig, &chat, "the first accepted");
    type_words(&mut rig.rt, &chat, "Two");
    settle_gate(&mut rig.rt);
    return_in_box(&mut rig.rt, &chat);
    until_accepted(&mut rig, &chat, "the second accepted");
    let sent = writes(&a);
    let ids: Vec<_> = sent
        .iter()
        .map(|(_, params, _)| params["clientMessageId"].clone())
        .collect();
    assert_eq!(ids, [json!("quick-second"), json!("quick-picture")]);
}
