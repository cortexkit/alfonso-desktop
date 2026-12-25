//! What a quick chat's message takes from the answers to its steps. Only a
//! receipt that accepts the message under its own id empties the box; a
//! refusal for good ends that id, keeping the words for a new message; and
//! any other answer, or an upload's answer no session gives, stops the
//! message where it is, unconfirmed, with nothing more written.

use serde_json::json;

use super::sends::next_id;
use super::*;
use crate::source::quick_sessions::chats::Outcome;
use crate::source::quick_sessions::chats::send::SEND;

/// A change made to a recorded reply, turning it into the answer a case
/// tests.
type Change = fn(&mut Value);

/// Polls until window 1's box over `chat` says `outcome` of its message.
#[track_caller]
fn until_outcome(rig: &mut Rig, chat: &QuickChatKey, outcome: Outcome) {
    let chat = chat.clone();
    rig.until(&format!("{outcome:?}"), move |rig| {
        rig.host()
            .chats
            .draft(1, &chat)
            .is_some_and(|draft| draft.outcome.as_ref() == Some(&outcome))
    });
}

/// The `clientMessageId` of each message `sent` carried.
fn ids(sent: &[(String, Value, Option<Vec<u8>>)]) -> Vec<Value> {
    sent.iter()
        .map(|(_, params, _)| params["clientMessageId"].clone())
        .collect()
}

#[test]
fn a_message_that_never_reached_the_session_ends_its_id_and_keeps_its_words() {
    let Chat {
        mut rig, a, chat, ..
    } = opened(Runner::OpenCode, Archive::ChatV1);
    a.take_captured();
    next_id(&mut rig, "c-refused");
    let recorded = a
        .script
        .queue_reply(Archive::NotDelivered, "01-send-refused");
    type_words(&mut rig.rt, &chat, "Deploy it to staging.");
    settle_gate(&mut rig.rt);
    click_key(&mut rig.rt, SEND);
    until_outcome(
        &mut rig,
        &chat,
        Outcome::Refused(
            "The message didn\u{2019}t reach the session. Send sends the words again as a new \
             message."
                .into(),
        ),
    );
    let sent = writes(&a);
    assert_eq!(sent.len(), 1);
    assert_eq!(
        json!({"method": sent[0].0, "params": sent[0].1}),
        for_chat(recorded, &chat)
    );
    assert_eq!(
        box_words(&rig, &chat).as_deref(),
        Some("Deploy it to staging.")
    );
    assert!(rig.host().chats.pending(&chat).next().is_none());
    rig.settle();
    assert!(
        writes(&a).is_empty(),
        "a refused message went again by itself"
    );

    // A new press sends the words as a new message, under a new id.
    next_id(&mut rig, "quick-second");
    a.script.queue_reply(Archive::ChatV1, "opencode2-03-send");
    settle_gate(&mut rig.rt);
    return_in_box(&mut rig.rt, &chat);
    until_accepted(&mut rig, &chat, "the words accepted as a new message");
    let again = writes(&a);
    assert_eq!(ids(&again), [json!("quick-second")]);
    assert_eq!(again[0].1["text"], "Deploy it to staging.");
}

/// A receipt naming another message, one that says it took the message and
/// refused it, and one that can't be read: each leaves the message
/// unconfirmed, its words in the box and never sent again as they are.
#[test]
fn a_receipt_that_is_not_this_messages_acceptance_leaves_it_unconfirmed() {
    let cases: [(&str, Change); 3] = [
        ("another message's", |_| {}),
        ("a contradictory", |reply| {
            reply["result"]["code"] = json!("not_delivered");
        }),
        ("an unreadable", |reply| *reply = json!({"result": "taken"})),
    ];
    for (what, change) in cases {
        let Chat {
            mut rig, a, chat, ..
        } = opened(Runner::ModelRunner, Archive::ChatV1);
        a.take_captured();
        // The recorded receipt names `quick-second`; only the first case's
        // message goes under another id.
        let id = if what == "another message's" {
            "mine"
        } else {
            "quick-second"
        };
        next_id(&mut rig, id);
        a.script
            .queue_altered(Archive::ChatV1, "model-runner-03-send", change);
        a.script
            .queue_reply(Archive::ChatV1, "model-runner-03-send");
        type_words(&mut rig.rt, &chat, "And the second shelf?");
        settle_gate(&mut rig.rt);
        click_key(&mut rig.rt, SEND);
        until_outcome(&mut rig, &chat, Outcome::PossiblyReceived);
        assert_eq!(writes(&a).len(), 1, "{what} receipt");
        let draft = rig.host().chats.draft(1, &chat).unwrap();
        assert!(draft.possibly_received(), "{what} receipt");
        assert_eq!(
            box_words(&rig, &chat).as_deref(),
            Some("And the second shelf?"),
            "{what} receipt"
        );
        // Neither the poll nor a new press sends those very words again.
        rig.settle();
        settle_gate(&mut rig.rt);
        return_in_box(&mut rig.rt, &chat);
        rig.settle();
        assert!(writes(&a).is_empty(), "{what} receipt: sent again");
    }
}

/// A receipt that accepts the message under its own id empties the box,
/// whether the runner took it at once, held it, or had it already.
#[test]
fn held_and_duplicate_receipts_accept_the_message() {
    let cases: [(&str, Change); 2] = [
        ("held", |reply| reply["result"]["held"] = json!(true)),
        ("duplicate", |reply| {
            reply["result"]["duplicate"] = json!(true)
        }),
    ];
    for (what, change) in cases {
        let Chat {
            mut rig, a, chat, ..
        } = opened(Runner::ModelRunner, Archive::ChatV1);
        a.take_captured();
        next_id(&mut rig, "quick-second");
        a.script
            .queue_altered(Archive::ChatV1, "model-runner-03-send", change);
        type_words(&mut rig.rt, &chat, "And the second shelf?");
        settle_gate(&mut rig.rt);
        click_key(&mut rig.rt, SEND);
        until_accepted(&mut rig, &chat, &format!("a {what} receipt accepted"));
        assert_eq!(writes(&a).len(), 1, "{what}");
    }
}

/// An upload's answer no session gives: a chunk size of nought, an empty
/// upload id, more bytes held than the chunk sent reached, or an empty
/// attachment id. The message stops there, unconfirmed, with no further
/// step written.
#[test]
fn an_upload_answer_the_app_cannot_take_stops_the_message() {
    let cases: [(&str, &[&str], Change); 4] = [
        ("a chunk size of nought", &["upload.begin"], |reply| {
            reply["result"]["chunk_bytes"] = json!(0);
        }),
        ("an empty upload id", &["upload.begin"], |reply| {
            reply["result"]["upload_id"] = json!("");
        }),
        (
            "more held than the chunk sent",
            &["upload.begin", "upload.chunk"],
            |reply| reply["result"]["committed"] = json!(3593),
        ),
        (
            "an empty attachment id",
            &["upload.begin", "upload.chunk", "upload.finish"],
            |reply| reply["result"]["attachment_id"] = json!(""),
        ),
    ];
    for (at, (what, went, change)) in cases.into_iter().enumerate() {
        let Chat {
            mut rig, a, chat, ..
        } = opened(Runner::ModelRunner, Archive::ChatV2);
        a.take_captured();
        super::files::put_recorded_picture(&mut rig, &chat, Runner::ModelRunner);
        let steps = [
            "model-runner-06-upload-begin",
            "model-runner-07-upload-chunk",
            "model-runner-08-upload-finish",
        ];
        for (step, sample) in steps.into_iter().enumerate() {
            if step + 1 == went.len() {
                a.script.queue_altered(Archive::ChatV2, sample, change);
            } else {
                a.script.queue_reply(Archive::ChatV2, sample);
            }
        }
        a.script
            .queue_reply(Archive::ChatV2, "model-runner-09-send-picture");
        next_id(&mut rig, "quick-picture");
        type_words(&mut rig.rt, &chat, "What's on this picture?");
        settle_gate(&mut rig.rt);
        click_key(&mut rig.rt, SEND);
        until_outcome(&mut rig, &chat, Outcome::PossiblyReceived);
        rig.settle();
        let sent = writes(&a);
        let methods: Vec<&str> = sent.iter().map(|(method, _, _)| method.as_str()).collect();
        assert_eq!(methods, went, "case {at}: {what}");
        assert!(rig.host().chats.pending(&chat).next().is_none(), "{what}");
    }
}
