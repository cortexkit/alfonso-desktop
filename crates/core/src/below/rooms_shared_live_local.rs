//! Tests of `crate::wire::rooms::shared_live` that need a page: its words, rows or controls.

use crate::panes::room::Row;
use crate::panes::room::posting;
use crate::panes::room::shared::with_room_sending;
use crate::wire::Op;
use crate::wire::outbox::SendState;
use crate::wire::rooms::Happening;
use crate::wire::rooms::Room;
use crate::wire::rooms::RoomFeed;
use crate::wire::rooms::RoomRead;
use crate::wire::rooms::RoomWrites;
use crate::wire::rooms::room_action_params;
use crate::wire::rooms::shared;
use crate::wire::rooms::shared::PostsWatchChanges;
use crate::wire::rooms::shared_live::*;
use crate::wire::rooms::signal_params;
use serde_json::Value;
use serde_json::json;
use subc_client_rs::CallError;

fn fixture(path: &str) -> Value {
    serde_json::from_slice(
        &std::fs::read(format!(
            "{}/../../fixtures/{path}.json",
            env!("CARGO_MANIFEST_DIR")
        ))
        .unwrap(),
    )
    .unwrap()
}

fn sample(path: &str) -> Value {
    fixture(&format!("shared-rooms-replies-v1/{path}"))
}

fn lifecycle(name: &str) -> Value {
    fixture(&format!("rooms-operator-v1.18/lifecycle/{name}"))
}

fn wrapped(value: &Value) -> Vec<u8> {
    serde_json::to_vec(&json!({ "result": value })).unwrap()
}

fn ready_feed(room: &str) -> (RoomFeed, Room) {
    let mut row =
        sample("desktop-operator-v1/rooms-list-for-user")["reply"]["result"]["rooms"][0].clone();
    row["room"]["roomId"] = json!(room);
    let row = crate::wire::rooms::row(row).unwrap();
    let feed = RoomFeed::showing(
        room,
        Some(RoomRead {
            served: row.head_seq,
            members: Vec::new(),
            events: Vec::new(),
            can_post: true,
        }),
    );
    (feed, row)
}

fn room_id(saved: &Value) -> &str {
    saved["reply"]["roomId"].as_str().unwrap()
}

fn read(feed: &RoomFeed) -> &RoomRead {
    feed.read.as_ref().unwrap().as_ref().unwrap()
}

fn post_watch(saved: &Value) -> PostsWatchChanges {
    // Made-up follow-up: the captured operator post event, with this receipt's
    // identifiers and request text. No sendId is needed to match the receipt.
    let mut event = sample("desktop-operator-v1/rooms-read-shared-committed-a")["reply"]["result"]
        ["events"][1]
        .clone();
    event["roomId"] = saved["reply"]["roomId"].clone();
    event["eventId"] = saved["reply"]["eventId"].clone();
    event["body"]["text"] = saved["request"]["params"]["text"].clone();
    event["body"]["sendId"] = Value::Null;
    shared::posts_watch_changes(&json!({
        "kind": "changes", "events": [event], "servedSeq": 4, "canPost": true, "canAck": true,
    }))
    .unwrap()
}

fn apply_mutation(
    writes: &mut RoomWrites,
    feed: &mut RoomFeed,
    saved: &Value,
    op: Op,
    done: &str,
) -> bool {
    let params = saved["request"]["params"].clone();
    let room = params["roomId"].as_str().unwrap().to_string();
    let id = writes.begin_send(feed, op, params.clone());
    writes.apply_mutation_reply(
        feed,
        op,
        &id,
        &room,
        done.into(),
        mutation_outcome(op, &params, Ok(wrapped(&saved["reply"]))),
    )
}

fn remote_invite(name: &str) -> Value {
    sample(&format!("rooms-operator-v1/invite/remote-{name}"))
}

/// A refusal Prefrontal could send, built here because no sample records
/// this code for this write.
fn refused_with(code: &str) -> CallError {
    CallError::Module(
        serde_json::from_value(json!({ "code": code, "message": "made up" })).unwrap(),
    )
}

/// Applies a refusal to a write with `params` just begun in `room`, and
/// returns whether the list must resync.
fn apply_refusal(
    writes: &mut RoomWrites,
    feed: &mut RoomFeed,
    room: &str,
    op: Op,
    params: Value,
    done: &str,
    error: CallError,
) -> bool {
    let id = writes.begin_send(feed, op, params.clone());
    writes.apply_mutation_reply(
        feed,
        op,
        &id,
        room,
        done.into(),
        mutation_outcome(op, &params, Err(error)),
    )
}

#[test]
fn a_shared_committed_receipt_ends_the_room_post_wait() {
    let saved = lifecycle("committed-post");
    let room = room_id(&saved);
    let mut writes = RoomWrites::default();
    let (mut feed, _) = ready_feed(room);
    let id = writes.begin_send(
        &mut feed,
        Op::CoreRoomPost,
        saved["request"]["params"].clone(),
    );
    writes.apply_post_reply(
        &mut feed,
        room,
        &id,
        post_outcome(Op::CoreRoomPost, Ok(wrapped(&saved["reply"]))),
    );
    assert_eq!(
        writes.pending(room)[0].state,
        SendState::Taken,
        "committed is not on its way"
    );
    let mut provisional = Vec::new();
    with_room_sending(
        &mut provisional,
        &feed,
        writes.pending(room),
        room,
        &Dismissals::default(),
        1,
        crate::clock::Zone::Local,
    );
    assert!(matches!(&provisional[..], [(_, Row::Post(_))]));
}

#[test]
fn the_shared_room_post_event_replaces_its_provisional_post_in_either_order() {
    let saved = lifecycle("committed-post");
    let room = room_id(&saved);
    for receipt_first in [true, false] {
        let mut writes = RoomWrites::default();
        let (mut feed, _) = ready_feed(room);
        let id = writes.begin_send(
            &mut feed,
            Op::CoreRoomPost,
            saved["request"]["params"].clone(),
        );
        let received = |writes: &mut RoomWrites, feed: &mut RoomFeed| {
            writes.apply_post_reply(
                feed,
                room,
                &id,
                post_outcome(Op::CoreRoomPost, Ok(wrapped(&saved["reply"]))),
            );
        };
        if receipt_first {
            received(&mut writes, &mut feed);
        }
        assert!(feed.apply_posts_watch(&mut writes, room, post_watch(&saved)));
        if !receipt_first {
            received(&mut writes, &mut feed);
        }
        let mut provisional = Vec::new();
        with_room_sending(
            &mut provisional,
            &feed,
            writes.pending(room),
            room,
            &Dismissals::default(),
            1,
            crate::clock::Zone::Local,
        );
        assert!(
            provisional.is_empty(),
            "the provisional post must not remain beside its event"
        );
        assert_eq!(read(&feed).events.len(), 1);
    }
}

#[test]
fn a_new_session_with_no_new_posts_keeps_the_invitation_and_join_names() {
    use crate::panes::room::{rows_of, system_line};
    use crate::wire::snapshot::{Notice, Update, notice};

    let list = remote_invite("seat-list-watch");
    let source = crate::wire::rooms::source();
    let (change, errors) = notice(
        &serde_json::to_vec(&list["notice"]).unwrap(),
        source.key,
        source.row,
    )
    .unwrap();
    assert!(errors.is_empty());
    let Notice::Changes(Update::Changes {
        changed,
        removed,
        ids: Some(ids),
        ..
    }) = change
    else {
        panic!("expected a membership notice");
    };
    assert!(changed.is_empty() && removed.is_empty());
    let posts = remote_invite("seat-posts-watch");
    assert_eq!(ids, ["rm_remote_seat_watch"]);
    assert_eq!(posts["request"]["params"], posts_watch_params(&ids[0], 3));
    assert_eq!(posts["notice"]["kind"], "resync");
    assert_eq!(posts["notice"]["servedSeq"], 3);

    // The producer replaces the room id with <shared-room-id> in reads,
    // but leaves rm_remote_seat_watch in the watch frames.
    let (_, mut room) = ready_feed("<shared-room-id>");
    room.head_seq = 3;
    let mut feed = RoomFeed::default();
    let mut writes = RoomWrites::default();
    for (name, session, since) in [
        ("member-pending", "<scout-agent-id>", None),
        ("member-seated-since", "ses_remote_holder", Some(3)),
        ("member-seated", "ses_remote_holder", None),
    ] {
        if since.is_none() {
            feed = RoomFeed::default();
        }
        let saved = remote_invite(name);
        let (after, params) = feed
            .refresh_request(&writes, &room, since.is_some())
            .unwrap();
        assert_eq!(after, since);
        assert_eq!(params, saved["request"]["params"]);
        let detail = decode_detail(&wrapped(&saved["reply"])).unwrap();
        assert!(detail.unreadable.is_empty());
        assert_eq!(detail.read.events.is_empty(), since.is_some());
        feed.begin_follow(&mut writes, &room);
        feed.apply_detail(&mut writes, &room.id, Ok(detail), after);
        assert_eq!(feed.watch_cursor(), Some(3));
        let held = read(&feed);
        assert_eq!(held.members.len(), 2);
        let scout = held.members.iter().find(|m| m.name == "Scout").unwrap();
        assert_eq!(scout.agent.as_deref(), Some("<scout-agent-id>"));
        assert_eq!(scout.identity.session, session);
        assert!(scout.entered);
        let lines: Vec<_> = rows_of(
            held,
            1_800_000_000_000,
            &|_| None,
            crate::clock::Zone::Local,
        )
        .into_iter()
        .filter_map(|(_, row)| match row {
            Row::Events {
                kind,
                authors,
                targets,
                reasons,
            } => Some(system_line(&kind, &authors, &targets, &reasons)),
            _ => None,
        })
        .collect();
        assert_eq!(
            lines,
            ["You joined", "You invited Scout", "Scout joined"],
            "{name}"
        );
    }
}

#[test]
fn a_leave_by_someone_with_no_seat_says_they_are_no_longer_in_the_room() {
    for code in ["already_exists", "unknown_member"] {
        let room = "rm_repeat";
        let op = Op::CoreRoomLeave;
        let mut writes = RoomWrites::default();
        let (mut feed, _) = ready_feed(room);
        assert!(apply_refusal(
            &mut writes,
            &mut feed,
            room,
            op,
            room_action_params(room, "send-1"),
            posting::act(op, room).done,
            refused_with(code)
        ));
        // Not the line of a leave that happened now: the person may have
        // left long ago, or been removed.
        assert_eq!(
            feed.acted.as_deref(),
            Some("You're no longer in this room."),
            "{code}"
        );
        assert_eq!(
            feed.acted.as_deref(),
            Some(crate::panes::room::shared::reason_line(
                &crate::wire::rooms::shared::RejectionReason::UnknownMember,
                crate::panes::room::shared::Write::Leave { meeting: false }
            )),
            "the words a shared room's rejected leave uses"
        );
        assert!(writes.pending(room).is_empty(), "{code}");
    }
}

#[test]
fn a_refused_join_by_someone_already_in_the_room_keeps_its_line() {
    let room = "rm_repeat";
    let op = Op::CoreRoomJoin;
    let mut writes = RoomWrites::default();
    let (mut feed, _) = ready_feed(room);
    assert!(apply_refusal(
        &mut writes,
        &mut feed,
        room,
        op,
        room_action_params(room, "send-1"),
        posting::act(op, room).done,
        refused_with("already_exists")
    ));
    assert_eq!(feed.acted.as_deref(), Some("You joined the room."));
}

#[test]
fn repeated_membership_receipts_refresh_both_views_without_an_event() {
    for (op, name, line) in [
        (
            Op::CoreRoomJoin,
            "committed-join-already-present",
            "You joined the room.",
        ),
        (
            Op::CoreRoomLeave,
            "committed-leave-after-leaving",
            "You're no longer in this room.",
        ),
    ] {
        let saved = lifecycle(name);
        let room = room_id(&saved);
        let mut writes = RoomWrites::default();
        let (mut feed, row) = ready_feed(room);
        assert_eq!(saved["request"]["method"], op.name());
        let refresh = apply_mutation(
            &mut writes,
            &mut feed,
            &saved,
            op,
            posting::act(op, room).done,
        );
        assert!(refresh, "{op:?} needs a new list even without an event");
        if op == Op::CoreRoomJoin {
            assert_eq!(feed.acted.as_deref(), Some(line));
            assert!(writes.pending(room).is_empty());
        } else {
            assert_eq!(feed.acted, None);
            assert_eq!(leave_notice(&feed, &writes, room).line, line);
        }
        assert!(feed.refresh_request(&writes, &row, false).is_some());
        assert!(read(&feed).events.is_empty());
    }
}

fn leave_notice(
    feed: &RoomFeed,
    writes: &RoomWrites,
    room: &str,
) -> crate::panes::room::shared::Delivery {
    let notices = crate::panes::room::shared::membership_deliveries(
        feed,
        writes.pending(room),
        room,
        false,
        &Dismissals::default(),
    );
    assert_eq!(notices.len(), 1);
    notices.into_iter().next().unwrap()
}

#[test]
fn a_repeated_leave_has_one_dismissible_notice_in_either_arrival_order() {
    let saved = lifecycle("committed-leave-after-leaving");
    let room = room_id(&saved);
    let params = &saved["request"]["params"];
    let send_id = params["sendId"].as_str();
    let op = Op::CoreRoomLeave;
    for watch_first in [true, false] {
        let mut writes = RoomWrites::default();
        let (mut feed, _) = ready_feed(room);
        let id = writes.begin_send(&mut feed, op, params.clone());
        for watch in [watch_first, !watch_first] {
            if watch {
                // Replay a watch notice carrying the same rejected leave as the receipt.
                let change = shared::posts_watch_changes(&json!({
                    "kind":"changes", "events":[], "servedSeq":4, "canPost":false, "canAck":false,
                    "pending":[{"eventId":saved["reply"]["eventId"], "createdAt":1, "kind":"leave", "sendId":send_id,
                                "state":"rejected", "reason":"unknown_member"}]
                })).unwrap();
                assert!(feed.apply_posts_watch(&mut writes, room, change));
            } else {
                assert!(writes.apply_mutation_reply(
                    &mut feed,
                    op,
                    &id,
                    room,
                    "Left".into(),
                    mutation_outcome(op, params, Ok(wrapped(&saved["reply"])))
                ));
            }
            assert_eq!(feed.acted, None);
            let notice = leave_notice(&feed, &writes, room);
            assert_eq!(notice.line, "You're no longer in this room.");
            assert_eq!(notice.reason, None);
            assert_eq!(notice.dismiss, Dismissal::new(room, send_id));
        }
        assert!(writes.pending(room).is_empty());
    }
}

#[test]
fn the_room_adjourn_receipt_and_its_repeat_close_the_room_only_after_the_read() {
    let saved = lifecycle("adjourn");
    let repeat = lifecycle("adjourn-retry");
    let room = room_id(&saved);
    let mut writes = RoomWrites::default();
    let (mut feed, row) = ready_feed(room);
    let op = Op::CoreRoomAdjourn;
    let done = posting::act(op, room).done;
    assert_eq!(
        mutation_outcome(
            op,
            &saved["request"]["params"],
            Ok(wrapped(&saved["reply"]))
        ),
        mutation_outcome(
            op,
            &repeat["request"]["params"],
            Ok(wrapped(&repeat["reply"]))
        )
    );
    apply_mutation(&mut writes, &mut feed, &saved, op, done);
    assert!(
        read(&feed).can_post,
        "receipt alone does not change permissions"
    );
    assert_eq!(feed.acted.as_deref(), Some(done));
    assert!(feed.refresh_request(&writes, &row, false).is_some());
    // Made-up follow-up based on the recorded adjourned-channel read.
    let mut body = sample("rooms-operator-v1/adjourned-channel-read");
    body["events"][1]["eventId"] = saved["reply"]["eventId"].clone();
    feed.begin_follow(&mut writes, &row);
    feed.apply_detail(
        &mut writes,
        room,
        decode_detail(&wrapped(&body)).map_err(DetailError::Failed),
        Some(1),
    );
    assert!(!read(&feed).can_post);
}

#[test]
fn the_room_leave_receipt_waits_for_the_read_to_change_presence() {
    let saved = lifecycle("committed-leave");
    let room = room_id(&saved);
    let mut writes = RoomWrites::default();
    let (mut feed, row) = ready_feed(room);
    let op = Op::CoreRoomLeave;
    let done = posting::act(op, room).done;
    apply_mutation(&mut writes, &mut feed, &saved, op, done);
    assert!(read(&feed).can_post);
    assert_eq!(feed.acted.as_deref(), Some(done));
    assert!(feed.refresh_request(&writes, &row, false).is_some());
    // Made-up follow-up: the operator can no longer post, and the read carries
    // the leave event named in the receipt.
    let mut body = sample("rooms-operator-v1/channel-read");
    body["events"][0]["eventId"] = saved["reply"]["eventId"].clone();
    body["events"][0]["kind"] = json!("leave");
    body["canPost"] = json!(false);
    feed.begin_follow(&mut writes, &row);
    feed.apply_detail(
        &mut writes,
        room,
        decode_detail(&wrapped(&body)).map_err(DetailError::Failed),
        Some(1),
    );
    assert!(!read(&feed).can_post);
}

#[test]
fn a_room_join_receipt_leaves_posting_permission_to_the_read() {
    let saved = lifecycle("committed-join");
    let room = room_id(&saved);
    let op = Op::CoreRoomJoin;
    let params = &saved["request"]["params"];
    assert_eq!(saved["request"]["method"], op.name());
    assert_eq!(
        room_action_params(room, params["sendId"].as_str().unwrap()),
        *params
    );

    let mut writes = RoomWrites::default();
    let (mut feed, row) = ready_feed(room);
    feed.read.as_mut().unwrap().as_mut().unwrap().can_post = false;
    apply_mutation(
        &mut writes,
        &mut feed,
        &saved,
        op,
        posting::act(op, room).done,
    );
    assert_eq!(feed.acted.as_deref(), Some("You joined the room."));
    assert!(
        !read(&feed).can_post,
        "the receipt does not grant permission itself"
    );
    assert!(feed.refresh_request(&writes, &row, false).is_some());

    // Made-up follow-up using the recorded enter event and snapshot shape.
    // The join receipt supplies the ID; its subsequent read was not captured.
    let mut body = lifecycle("read")["reply"].clone();
    let mut entered = body["events"][0].clone();
    entered["roomId"] = json!(room);
    entered["eventId"] = saved["reply"]["eventId"].clone();
    entered["seq"] = json!(6);
    body["events"] = json!([entered]);
    body["servedSeq"] = json!(6);
    feed.begin_follow(&mut writes, &row);
    feed.apply_detail(
        &mut writes,
        room,
        decode_detail(&wrapped(&body)).map_err(DetailError::Failed),
        Some(1),
    );
    assert!(read(&feed).can_post);
    assert!(matches!(read(&feed).events[0].what, Happening::Entered));
}

#[test]
fn a_room_agree_receipt_is_committed_and_the_matching_signal_ends_the_wait() {
    let saved = lifecycle("committed-signal-agree");
    let room = room_id(&saved);
    let op = Op::CoreRoomSignal;
    let params = &saved["request"]["params"];
    assert_eq!(saved["request"]["method"], op.name());
    assert_eq!(
        signal_params(
            room,
            posting::AGREE,
            None,
            params["sendId"].as_str().unwrap()
        ),
        *params
    );

    let mut writes = RoomWrites::default();
    let (mut feed, row) = ready_feed(room);
    let id = writes.begin_send(&mut feed, op, params.clone());
    writes.apply_post_reply(
        &mut feed,
        room,
        &id,
        post_outcome(Op::CoreRoomPost, Ok(wrapped(&saved["reply"]))),
    );
    assert_eq!(
        writes.pending(room)[0].event_id.as_deref(),
        saved["reply"]["eventId"].as_str()
    );
    assert_eq!(writes.pending(room)[0].state, SendState::Taken);
    assert!(
        read(&feed).events.is_empty(),
        "a receipt is not a reaction row"
    );

    // Made-up follow-up from the recorded detail shape, adding the signal
    // named by the actual producer receipt.
    let mut body = lifecycle("read")["reply"].clone();
    let mut signal = body["events"][0].clone();
    signal["roomId"] = json!(room);
    signal["eventId"] = saved["reply"]["eventId"].clone();
    signal["seq"] = json!(7);
    signal["kind"] = json!("signal");
    signal["body"] = json!({"kind": "ACK_AGREE", "beatSeq": 2});
    body["events"] = json!([signal]);
    body["servedSeq"] = json!(7);
    assert!(feed.refresh_request(&writes, &row, false).is_some());
    feed.begin_follow(&mut writes, &row);
    feed.apply_detail(
        &mut writes,
        room,
        decode_detail(&wrapped(&body)).map_err(DetailError::Failed),
        Some(1),
    );
    assert!(
        writes.pending(room).is_empty(),
        "the named signal replaces the provisional agreement"
    );
    assert!(
        matches!(&read(&feed).events[0].what, Happening::Signal { kind, target: None, .. } if kind == posting::AGREE),
        "a signal with only a beat names no post"
    );
}

#[test]
fn an_agreement_on_a_post_ends_its_wait_when_the_read_shows_it_on_that_post() {
    let saved = lifecycle("committed-signal-agree-on-post");
    let room = room_id(&saved);
    let params = &saved["request"]["params"];
    let mut writes = RoomWrites::default();
    let (mut feed, row) = ready_feed(room);
    let id = writes.begin_send(&mut feed, Op::CoreRoomSignal, params.clone());
    assert_eq!(
        posting::retry_pending(&writes.pending(room)[0]),
        posting::agree(room, 2),
        "the press that sent it authorised an agreement with post 2"
    );
    writes.apply_post_reply(
        &mut feed,
        room,
        &id,
        post_outcome(Op::CoreRoomSignal, Ok(wrapped(&saved["reply"]))),
    );
    assert_eq!(writes.pending(room)[0].state, SendState::Taken);

    // The read Prefrontal recorded after it, wrapped as a live reply is.
    let body = lifecycle("committed-signal-agree-timeline")["reply"].clone();
    assert!(feed.refresh_request(&writes, &row, false).is_some());
    feed.begin_follow(&mut writes, &row);
    feed.apply_detail(
        &mut writes,
        room,
        decode_detail(&wrapped(&body)).map_err(DetailError::Failed),
        Some(1),
    );
    assert!(writes.pending(room).is_empty(), "the signal ended the wait");
    assert!(matches!(
        &read(&feed).events[0].what,
        Happening::Signal { kind, target: Some(2), .. } if kind == posting::AGREE
    ));
}

#[test]
fn a_refused_agreement_says_why_over_the_message_box_and_never_goes_again() {
    // Prefrontal's refusal of a number that names no post; and a refusal
    // from a Prefrontal older than agreements on posts, which doesn't know
    // `seq` (made up: such a Prefrontal names no code for it).
    let not_a_post = lifecycle("committed-signal-agree-bad-target");
    let older = subc_client_rs::CallError::Module(subc_protocol::ErrorBody::new(
        "invalid_params",
        "unknown field `seq`",
    ));
    for (error, line) in [
        (
            subc_client_rs::CallError::Module(
                serde_json::from_value(not_a_post["error"].clone()).unwrap(),
            ),
            "You can only agree with a post.",
        ),
        (older, "This computer refused it."),
    ] {
        let room = not_a_post["request"]["params"]["roomId"].as_str().unwrap();
        let mut writes = RoomWrites::default();
        let (mut feed, _) = ready_feed(room);
        let id = writes.begin_send(
            &mut feed,
            Op::CoreRoomSignal,
            not_a_post["request"]["params"].clone(),
        );
        writes.apply_post_reply(
            &mut feed,
            room,
            &id,
            post_outcome(Op::CoreRoomSignal, Err(error)),
        );
        assert_eq!(posting::not_agreed(&feed).as_deref(), Some(line));
        assert!(
            writes.pending(room).is_empty(),
            "a refused agreement is kept for no retry"
        );
        assert!(writes.due_retries(f64::MAX).due.is_empty());
    }
}
