//! Tests of `crate::wire::rooms::shared_live` that need a page: its words, rows or controls.

use crate::wire::Op;
use crate::wire::decode;
use crate::wire::rooms::PendingSend;
use crate::wire::rooms::RoomFeed;
use crate::wire::rooms::RoomWrites;
use crate::wire::rooms::shared;
use crate::wire::rooms::shared::HubState;
use crate::wire::rooms::shared_live::*;
use serde_json::Value;
use serde_json::json;

fn desktop(sample: &str) -> Value {
    fixture("desktop-operator-v1", sample)
}

fn lifecycle(sample: &str) -> Value {
    read_sample("rooms-operator-v1.18/lifecycle", sample)
}

fn fixture(folder: &str, sample: &str) -> Value {
    read_sample(&format!("shared-rooms-replies-v1/{folder}"), sample)
}

fn read_sample(folder: &str, sample: &str) -> Value {
    let path = format!(
        "{}/../../fixtures/{folder}/{sample}.json",
        env!("CARGO_MANIFEST_DIR")
    );
    serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
}

fn wrapped(body: &Value) -> Vec<u8> {
    json!({ "result": body }).to_string().into_bytes()
}

fn bytes(body: &Value) -> Vec<u8> {
    body.to_string().into_bytes()
}

const ROOM: &str = "rm_shared_release";

const SEND: &str = "desk-offline";

fn hub_sample(name: &str) -> Value {
    let path = format!(
        "{}/../../fixtures/rooms-operator-hub-v1/{name}.json",
        env!("CARGO_MANIFEST_DIR")
    );
    serde_json::from_slice(&std::fs::read(&path).unwrap_or_else(|e| panic!("{path}: {e}"))).unwrap()
}

#[test]
fn hub_pending_create_and_post_resume_their_ordinary_words() {
    use crate::panes::room::shared::{creation_delivery, shared_post};
    let dismissals = Dismissals::default();
    for name in ["not_set_up", "unreachable", "moving"] {
        let mut saved = hub_sample(&format!("{name}-list"));
        let creation_line = |saved: &Value| {
            let body = decode::<Value>(&bytes(&saved["reply"])).unwrap();
            let creations = shared::pending_creations(&body).unwrap();
            creation_delivery(&creations[0], false, &dismissals)
                .unwrap()
                .line
        };
        assert_eq!(
            creation_line(&saved),
            "Waiting for your main computer",
            "{name}-list.json"
        );
        saved["reply"]["result"]["pending"][0]
            .as_object_mut()
            .unwrap()
            .remove("waiting");
        assert_eq!(
            creation_line(&saved),
            "Creating…",
            "{name}-list.json without waiting"
        );

        let mut saved = hub_sample(&format!("{name}-read"));
        let post_line = |saved: &Value| {
            let mut feed = RoomFeed::showing(ROOM, None);
            feed.apply_detail(
                &mut RoomWrites::default(),
                ROOM,
                Ok(decode_detail(&bytes(&saved["reply"])).unwrap()),
                None,
            );
            let key = format!("shared-{}", feed.shared_pending()[0].event_id);
            shared_post(&feed, &[], &key, &dismissals).unwrap().0.line
        };
        assert_eq!(
            post_line(&saved),
            "Waiting for your main computer",
            "{name}-read.json"
        );
        saved["reply"]["result"]["pending"][0]
            .as_object_mut()
            .unwrap()
            .remove("waiting");
        assert_eq!(
            post_line(&saved),
            "Sending…",
            "{name}-read.json without waiting"
        );
        saved["reply"]["result"]["pending"][0]["state"] = json!("rejected");
        saved["reply"]["result"]["pending"][0]["reason"] = json!("terminal");
        assert_eq!(
            post_line(&saved),
            "Couldn’t be sent",
            "hub outage must not hide rejection"
        );
    }
}

#[test]
fn hub_unknown_word_is_not_shown() {
    use crate::panes::room::shared::{hub_line, shared_post};
    let saved = hub_sample("unknown-state-fixture");
    let mut feed = RoomFeed::showing(ROOM, None);
    feed.apply_detail(
        &mut RoomWrites::default(),
        ROOM,
        Ok(decode_detail(&bytes(&saved["reply"])).unwrap()),
        None,
    );
    assert_eq!(feed.hub_state(), Some(&HubState::Other("fictional".into())));
    assert_eq!(
        hub_line(feed.hub_state().unwrap()),
        "Shared rooms are waiting for your main computer."
    );
    let key = format!("shared-{}", feed.shared_pending()[0].event_id);
    assert_eq!(
        shared_post(&feed, &[], &key, &Dismissals::default())
            .unwrap()
            .0
            .line,
        "Waiting for your main computer"
    );
}

#[test]
fn hub_invite_and_leave_wait_before_and_after_the_notice_lists_them() {
    use crate::panes::room::shared::membership_deliveries;
    let saved = hub_sample("moving-read");
    let mut writes = RoomWrites::default();
    let mut feed = RoomFeed::showing(ROOM, None);
    feed.apply_detail(
        &mut writes,
        ROOM,
        Ok(decode_detail(&bytes(&saved["reply"])).unwrap()),
        None,
    );
    writes.begin_send(
        &mut feed,
        Op::CoreRoomInvite,
        keyed_invite_params(ROOM, "Wren", "invite"),
    );
    writes.begin_send(
        &mut feed,
        Op::CoreRoomLeave,
        json!({ "roomId": ROOM, "sendId": "leave" }),
    );
    let lines = |feed: &RoomFeed, local: &[PendingSend]| {
        membership_deliveries(feed, local, ROOM, false, &Dismissals::default())
            .into_iter()
            .map(|status| status.line)
            .collect::<Vec<_>>()
    };
    let waiting = [
        "Inviting Wren · Waiting for your main computer",
        "Waiting for your main computer",
    ];
    assert_eq!(lines(&feed, writes.pending(ROOM)), waiting);
    let mut notice = hub_sample("moving-read-watch")["notice"].clone();
    notice["pending"] = json!([
        { "kind": "invite", "eventId": "invited", "createdAt": 1, "sendId": "invite",
          "invitee": { "displayName": "Wren" }, "state": "sending", "waiting": "moving" },
        { "kind": "leave", "eventId": "left", "createdAt": 2, "sendId": "leave",
          "state": "sending", "waiting": "moving" }
    ]);
    assert!(feed.apply_posts_watch(
        &mut writes,
        ROOM,
        shared::posts_watch_changes(&notice).unwrap()
    ));
    assert!(writes.pending(ROOM).is_empty());
    assert_eq!(lines(&feed, &[]), waiting);
    notice.as_object_mut().unwrap().remove("hub");
    for entry in notice["pending"].as_array_mut().unwrap() {
        entry.as_object_mut().unwrap().remove("waiting");
    }
    assert!(feed.apply_posts_watch(
        &mut writes,
        ROOM,
        shared::posts_watch_changes(&notice).unwrap()
    ));
    assert_eq!(lines(&feed, &[]), ["Inviting Wren…"]);
}

#[test]
fn post_draws_once_while_receipt_and_pending_arrive_in_either_order() {
    use crate::panes::room::{Row, shared::with_room_sending};
    let sent = desktop("rooms-post-shared-sending");
    let pending = desktop("rooms-read-shared-offline");
    let committed = desktop("rooms-read-shared-committed-a");
    for receipt_first in [true, false] {
        let mut writes = RoomWrites::default();
        let mut feed = RoomFeed::showing(ROOM, None);
        writes.begin_send(
            &mut feed,
            Op::CoreRoomPost,
            sent["request"]["params"].clone(),
        );
        let received = |writes: &mut RoomWrites, feed: &mut RoomFeed| {
            writes.apply_post_reply(
                feed,
                ROOM,
                SEND,
                post_outcome(Op::CoreRoomPost, Ok(bytes(&sent["reply"]))),
            )
        };
        if receipt_first {
            received(&mut writes, &mut feed);
            assert!(writes.pending(ROOM)[0].event_id.is_some());
        }
        feed.apply_detail(
            &mut writes,
            ROOM,
            Ok(decode_detail(&bytes(&pending["reply"])).unwrap()),
            None,
        );
        if !receipt_first {
            received(&mut writes, &mut feed);
        }
        let mut rows = Vec::new();
        with_room_sending(
            &mut rows,
            &feed,
            writes.pending(ROOM),
            ROOM,
            &Dismissals::default(),
            1800000004000,
            crate::clock::Zone::Local,
        );
        assert_eq!(
            rows.iter()
                .filter(|(_, row)| matches!(row, Row::Post(_)))
                .count(),
            1,
            "exactly one own post while pending"
        );
        assert!(
            writes.pending(ROOM).is_empty(),
            "the pending snapshot owns the post now"
        );
        feed.apply_detail(
            &mut writes,
            ROOM,
            Ok(decode_detail(&bytes(&committed["reply"])).unwrap()),
            Some(1),
        );
        rows.clear();
        with_room_sending(
            &mut rows,
            &feed,
            writes.pending(ROOM),
            ROOM,
            &Dismissals::default(),
            1800000004000,
            crate::clock::Zone::Local,
        );
        assert!(rows.is_empty(), "no footer copy after the event arrives");
        assert_eq!(
            feed.read
                .as_ref()
                .unwrap()
                .as_ref()
                .unwrap()
                .events
                .iter()
                .filter(|event| event.send_id.as_deref() == Some(SEND))
                .count(),
            1
        );
    }
}

#[test]
fn a_rejected_invite_receipt_never_says_the_invitation_was_done() {
    let saved = lifecycle("invite-rejected-retry");
    let room = saved["reply"]["roomId"].as_str().unwrap();
    let mut writes = RoomWrites::default();
    let mut feed = RoomFeed::showing(room, None);
    let op = Op::CoreRoomInvite;
    let params = keyed_invite_params(room, "Alma", "sent");
    assert_eq!(params["sendId"], "sent");
    let id = writes.begin_send(&mut feed, op, params.clone());
    writes.apply_mutation_reply(
        &mut feed,
        op,
        &id,
        room,
        "Added Alma.".into(),
        mutation_outcome(op, &params, Ok(wrapped(&saved["reply"]))),
    );
    assert!(
        feed.membership.is_none(),
        "the rejected invitation was not done"
    );
    let notices = crate::panes::room::shared::membership_deliveries(
        &feed,
        writes.pending(room),
        room,
        false,
        &Dismissals::default(),
    );
    assert_eq!(notices[0].line, "Alma couldn’t be added.");
    assert_eq!(notices[0].reason, Some("The room has closed."));
}
