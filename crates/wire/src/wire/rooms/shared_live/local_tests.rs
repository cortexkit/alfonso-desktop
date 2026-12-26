use super::*;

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
    let row = super::super::row(row).unwrap();
    let feed = RoomFeed {
        room: Some(room.into()),
        read: Some(Ok(RoomRead {
            served: row.head_seq,
            members: Vec::new(),
            events: Vec::new(),
            can_post: true,
        })),
        ..RoomFeed::default()
    };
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

#[test]
fn a_committed_room_post_receipt_is_applied_after_leaving_the_room() {
    let saved = lifecycle("committed-post");
    let room = room_id(&saved);
    let (mut feed, mut row) = ready_feed(room);
    let mut writes = RoomWrites::default();
    let id = writes.begin_send(
        &mut feed,
        Op::CoreRoomPost,
        saved["request"]["params"].clone(),
    );
    row.id = "other-room".into();
    feed.begin_follow(&mut writes, &row);

    writes.apply_post_reply(
        &mut feed,
        room,
        &id,
        post_outcome(Op::CoreRoomPost, Ok(wrapped(&saved["reply"]))),
    );

    let [pending] = writes.pending(room) else {
        panic!("the late receipt lost its original room's post");
    };
    assert_eq!(pending.id, id);
    assert_eq!(pending.state, SendState::Taken);
    assert_eq!(
        pending.event_id.as_deref(),
        saved["reply"]["eventId"].as_str()
    );
    assert!(writes.pending(&row.id).is_empty());
    assert!(!feed.write_refresh_queued(&row.id));
}

/// `room` with the post of `saved` in it, written at `written` and taken while
/// no pane showed the room, and then read afresh as `page`.
fn read_after_a_taken_post(saved: &Value, written: i64, page: &Value) -> (RoomFeed, RoomWrites) {
    let room = room_id(saved);
    let mut writes = RoomWrites::default();
    let (mut elsewhere, _) = ready_feed("other-room");
    let mut params = saved["request"]["params"].clone();
    params["now"] = json!(written);
    let id = writes.begin_send(&mut elsewhere, Op::CoreRoomPost, params);
    writes.apply_post_reply(
        &mut elsewhere,
        room,
        &id,
        post_outcome(Op::CoreRoomPost, Ok(wrapped(&saved["reply"]))),
    );
    assert_eq!(writes.pending(room)[0].state, SendState::Taken);
    let (mut feed, _) = ready_feed(room);
    let detail = decode_detail(&wrapped(page)).unwrap();
    feed.apply_detail(&mut writes, room, Ok(detail), None);
    (feed, writes)
}

#[test]
fn a_taken_post_older_than_the_rooms_newest_events_is_let_go() {
    let saved = lifecycle("committed-post");
    let page = sample("rooms-operator-v1/channel-read");
    let page = page.get("reply").unwrap_or(&page);
    let oldest = decode_detail(&wrapped(page)).unwrap().read.events[0].at;
    let oldest = oldest.expect("the sample says when");
    let (_, writes) = read_after_a_taken_post(&saved, oldest - 1, page);
    assert!(writes.pending(room_id(&saved)).is_empty());
    // One made later should be among them, and may still be on its way.
    let (_, writes) = read_after_a_taken_post(&saved, oldest + 1, page);
    assert_eq!(writes.pending(room_id(&saved)).len(), 1);
}

#[test]
fn an_earlier_page_that_holds_a_taken_post_stands_in_for_it() {
    let saved = lifecycle("committed-post");
    let page = sample("rooms-operator-v1/channel-read");
    let mut page = page.get("reply").unwrap_or(&page).clone();
    let (mut feed, mut writes) = read_after_a_taken_post(&saved, i64::MAX, &page);
    let room = room_id(&saved);
    assert_eq!(writes.pending(room).len(), 1);
    page["events"][0]["eventId"] = saved["reply"]["eventId"].clone();
    let earlier = decode_detail(&wrapped(&page)).unwrap();
    feed.apply_older(&mut writes, room, Ok(earlier));
    assert!(writes.pending(room).is_empty());
}

#[test]
fn a_room_receipt_needs_one_new_detail_read_unless_its_watch_event_is_already_known() {
    let saved = lifecycle("committed-post");
    let room = room_id(&saved);
    for (event_first, reading) in [(true, false), (false, true), (false, false)] {
        let mut writes = RoomWrites::default();
        let (mut feed, row) = ready_feed(room);
        let id = writes.begin_send(
            &mut feed,
            Op::CoreRoomPost,
            saved["request"]["params"].clone(),
        );
        if event_first {
            feed.apply_posts_watch(&mut writes, room, post_watch(&saved));
        }
        if reading {
            feed.begin_follow(&mut writes, &row);
        }
        writes.apply_post_reply(
            &mut feed,
            room,
            &id,
            post_outcome(Op::CoreRoomPost, Ok(wrapped(&saved["reply"]))),
        );
        assert_eq!(feed.write_refresh_queued(room), !event_first);
        assert_eq!(
            feed.refresh_request(&writes, &row, false).is_some(),
            !event_first && !reading
        );
        if event_first {
            continue;
        }
        if reading {
            let held = read(&feed).clone();
            feed.apply_follow(
                &mut writes,
                room,
                Ok((held, Vec::new())),
                Some(row.head_seq),
            );
            assert!(
                feed.refresh_request(&writes, &row, false).is_some(),
                "the older read cannot satisfy the receipt"
            );
        }
        feed.begin_follow(&mut writes, &row);
        assert!(feed.write_refresh_in_flight());
        assert!(!feed.write_refresh_queued(room));
        assert!(
            feed.refresh_request(&writes, &row, true).is_none(),
            "no parallel read for another trigger"
        );
        let held = read(&feed).clone();
        feed.apply_follow(
            &mut writes,
            room,
            Ok((held, Vec::new())),
            Some(row.head_seq),
        );
        assert!(
            feed.refresh_request(&writes, &row, false).is_none(),
            "no second read for the same receipt"
        );
    }
}

#[test]
fn desktop_plain_urgent_and_stored_name_room_posts_read_committed_receipts() {
    for (path, desktop) in [
        ("desktop-operator-v1/rooms-post-as-person", true),
        ("rooms-operator-v1/post-urgent", false),
        ("desktop-operator-v1/rooms-post-as-person-stored-name", true),
    ] {
        let saved = sample(path);
        let (body, bytes) = if desktop {
            (
                &saved["reply"]["result"],
                serde_json::to_vec(&saved["reply"]).unwrap(),
            )
        } else {
            (&saved["reply"], wrapped(&saved["reply"]))
        };
        let Ok(receipt) = post_outcome(Op::CoreRoomPost, Ok(bytes)) else {
            panic!("{path} did not decode as a receipt");
        };
        assert_eq!(receipt.state, WriteState::Committed);
        assert_eq!(receipt.room_id, saved["request"]["params"]["roomId"]);
        assert_eq!(receipt.event_id, body["eventId"]);
    }
    let stored = sample("rooms-operator-v1/post-stored-name");
    assert!(
        stored["rendered_text"]
            .as_str()
            .unwrap()
            .lines()
            .any(|line| line.starts_with("Robin [human]\t"))
    );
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

#[test]
fn the_shared_room_invite_lists_the_member_only_when_a_detail_read_does() {
    let saved = lifecycle("committed-invite");
    let room = room_id(&saved);
    let mut writes = RoomWrites::default();
    let (mut feed, row) = ready_feed(room);
    assert!(!apply_mutation(
        &mut writes,
        &mut feed,
        &saved,
        Op::CoreRoomInvite,
        "Added Scout."
    ));
    assert!(
        read(&feed).members.is_empty(),
        "a receipt alone cannot add Scout"
    );
    assert!(feed.refresh_request(&writes, &row, false).is_some());
    feed.begin_follow(&mut writes, &row);
    // Made-up follow-up, based on the recorded read that includes Scout.
    let mut body = lifecycle("read")["reply"].clone();
    body["events"][1]["eventId"] = saved["reply"]["eventId"].clone();
    feed.apply_detail(
        &mut writes,
        room,
        decode_detail(&wrapped(&body)).map_err(DetailError::Failed),
        Some(1),
    );
    assert!(
        read(&feed)
            .members
            .iter()
            .any(|member| member.name == "Scout" && member.entered)
    );
    assert!(feed.refresh_request(&writes, &row, false).is_none());
}

fn remote_invite(name: &str) -> Value {
    sample(&format!("rooms-operator-v1/invite/remote-{name}"))
}

#[test]
fn remote_invite_refusals_distinguish_a_local_room_from_an_unavailable_member() {
    // The recorded requests can also be refused. Neither code proves that
    // the other computer is offline or that the invitation was sent.
    for (kind, expected) in [
        ("agent-name", "Scout can’t be invited right now."),
        ("agent-id", "This Fonso can’t be invited right now."),
    ] {
        let saved = remote_invite(kind);
        let params = &saved["request"]["params"];
        for (code, line) in [
            ("remote_invite_unavailable", expected),
            (
                "remote_invite_requires_shared_room",
                "You can only invite Fonsos from other computers to a shared room.",
            ),
        ] {
            assert_eq!(
                mutation_outcome(Op::CoreRoomInvite, params, Err(refused_with(code))),
                Err(NotDone::Refused(line.into()))
            );
        }
    }
}

#[test]
fn inviting_by_name_or_id_waits_for_the_shared_room() {
    for kind in ["agent-name", "agent-id"] {
        let saved = remote_invite(kind);
        let answer = mutation_outcome(
            Op::CoreRoomInvite,
            &saved["request"]["params"],
            Ok(wrapped(&saved["reply"])),
        );
        let Ok(MutationReply::Receipt(receipt)) = answer else {
            panic!("expected a receipt for {kind}");
        };
        assert!(receipt.is_on_its_way());
        assert_eq!(receipt.room_id, "<shared-room-id>");
        assert_eq!(receipt.event_id, "<invite-event-id>");
    }
}

fn invite_refusal(sample_name: &str) -> CallError {
    let saved = sample(&format!("rooms-operator-v1/invite/{sample_name}"));
    CallError::Module(serde_json::from_value(saved["error"].clone()).unwrap())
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
fn an_invite_of_someone_already_seated_says_so_where_an_invite_reports() {
    // The recorded answer to the same invite sent again.
    let error = invite_refusal("already-member");
    assert_eq!(
        mutation_outcome(Op::CoreRoomInvite, &json!({}), Err(error)),
        Ok(MutationReply::AlreadyInRequestedState),
    );

    let room = "rm_repeat";
    let mut writes = RoomWrites::default();
    let (mut feed, row) = ready_feed(room);
    let resync = apply_refusal(
        &mut writes,
        &mut feed,
        room,
        Op::CoreRoomInvite,
        keyed_invite_params(room, "Scout", "send-1"),
        "Added Scout.",
        invite_refusal("already-member"),
    );
    assert!(resync, "no event follows, so the list is read again");
    assert_eq!(
        feed.membership.as_deref(),
        Some("Scout is already a member."),
        "true whether an earlier try seated Scout or Scout was there before"
    );
    assert_eq!(feed.acted, None);
    assert!(
        writes.pending(room).is_empty(),
        "nothing is left to try again"
    );
    assert!(
        feed.refresh_request(&writes, &row, false).is_some(),
        "the members come from a read, not from the refusal"
    );
}

fn rejected_membership(op: Op, room: &str, reason: &str) -> MutationReply {
    let params = json!({"roomId": "channel", "sendId": "repeat"});
    let receipt = json!({
        "roomId": room, "eventId": "unapplied", "state": "rejected", "reason": reason,
    });
    mutation_outcome(op, &params, Ok(wrapped(&receipt))).unwrap()
}

#[test]
fn other_receipt_rejections_do_not_confirm_membership() {
    for (op, receipt_room, reason) in [
        (Op::CoreRoomJoin, "elsewhere", "already_exists"),
        (Op::CoreRoomLeave, "elsewhere", "unknown_member"),
        (Op::CoreRoomJoin, "channel", "forbidden"),
        (Op::CoreRoomLeave, "channel", "already_exists"),
        (Op::CoreRoomInvite, "channel", "already_exists"),
        (Op::CoreRoomRemove, "channel", "unknown_member"),
    ] {
        let mut writes = RoomWrites::default();
        let (mut feed, _) = ready_feed("channel");
        let params = json!({"roomId": "channel", "sendId": "repeat"});
        let id = writes.begin_send(&mut feed, op, params);
        assert!(!writes.apply_mutation_reply(
            &mut feed,
            op,
            &id,
            "channel",
            "Done".into(),
            Ok(rejected_membership(op, receipt_room, reason)),
        ));
        assert_eq!(feed.acted, None);
        assert_eq!(feed.membership, None);
    }
}

/// A recorded refusal with the request that drew it.
fn refused(sample_path: &str) -> (Value, CallError) {
    let saved = sample(sample_path);
    let error = CallError::Module(serde_json::from_value(saved["error"].clone()).unwrap());
    (saved["request"]["params"].clone(), error)
}

#[test]
fn a_person_who_may_not_change_the_room_is_refused_by_name() {
    // The recorded invite into, and removal from, a meeting the person is
    // not in: nothing was done.
    for (op, sample_path, line) in [
        (
            Op::CoreRoomInvite,
            "rooms-operator-v1/invite/not-a-member",
            "Scout can\u{2019}t be added to this room.",
        ),
        (
            Op::CoreRoomRemove,
            "rooms-operator-v1/remove/caller-not-a-member",
            "Scout can\u{2019}t be removed from this room.",
        ),
    ] {
        let (params, error) = refused(sample_path);
        assert_eq!(
            mutation_outcome(op, &params, Err(error)),
            Err(NotDone::Refused(line.into())),
            "{sample_path}"
        );
    }
    // A write that names nobody keeps the general sentence.
    assert_eq!(
        mutation_outcome(
            Op::CoreRoomRemove,
            &json!({}),
            Err(refused_with("forbidden"))
        ),
        Err(NotDone::Refused(
            "You can\u{2019}t change who is in this room.".into()
        )),
    );
    // A Prefrontal from before the codes were split answers the invite with
    // `unknown_member`.
    assert_eq!(
        mutation_outcome(
            Op::CoreRoomInvite,
            &keyed_invite_params("rm", "Scout", "send-1"),
            Err(refused_with("unknown_member"))
        ),
        Err(NotDone::Refused(
            "You can add members only to a meeting you\u{2019}re in.".into()
        )),
    );
    // A join is never already done by having no seat.
    assert!(matches!(
        mutation_outcome(
            Op::CoreRoomJoin,
            &json!({}),
            Err(refused_with("unknown_member"))
        ),
        Err(NotDone::Refused(_))
    ));
}

#[test]
fn a_removal_of_someone_who_is_not_a_member_says_they_are_gone() {
    // The recorded answer to the same removal sent again without its id.
    let (params, error) = refused("rooms-operator-v1/remove/not-a-member");
    let room = params["roomId"].as_str().unwrap().to_owned();
    let op = Op::CoreRoomRemove;
    assert_eq!(
        mutation_outcome(
            op,
            &params,
            Err(refused("rooms-operator-v1/remove/not-a-member").1)
        ),
        Ok(MutationReply::AlreadyInRequestedState),
    );
    let mut writes = RoomWrites::default();
    let (mut feed, row) = ready_feed(&room);
    let mut keyed = params.clone();
    keyed["sendId"] = json!("send-1");
    assert!(apply_refusal(
        &mut writes,
        &mut feed,
        &room,
        op,
        keyed,
        "Removed Scout.",
        error
    ));
    assert_eq!(
        feed.membership.as_deref(),
        Some("Scout isn\u{2019}t in this room anymore."),
        "true whether an earlier try removed Scout or someone else did"
    );
    assert_eq!(feed.acted, None);
    assert!(writes.pending(&room).is_empty());
    assert!(feed.refresh_request(&writes, &row, false).is_some());
}

#[test]
fn a_room_invite_name_unknown_uses_the_existing_sentence() {
    let error = invite_refusal("unknown-agent");
    assert_eq!(
        mutation_outcome(Op::CoreRoomInvite, &json!({}), Err(error)),
        Err(NotDone::Refused(
            "Agent Coordination knows no Fonso by that name.".into()
        )),
    );
}

#[test]
fn the_room_remove_keyed_repeat_returns_the_same_receipt_and_removes_once() {
    let first = sample("rooms-operator-v1/remove/success");
    let repeat = sample("rooms-operator-v1/remove/repeat-send-id");
    let op = Op::CoreRoomRemove;
    let room = room_id(&first);
    assert_eq!(first["request"], repeat["request"]);
    assert_eq!(
        mutation_outcome(
            op,
            &first["request"]["params"],
            Ok(wrapped(&first["reply"]))
        ),
        mutation_outcome(
            op,
            &repeat["request"]["params"],
            Ok(wrapped(&repeat["reply"]))
        ),
    );
    let mut writes = RoomWrites::default();
    let (mut feed, row) = ready_feed(room);
    let invited = lifecycle("read");
    feed.apply_detail(
        &mut writes,
        room,
        decode_detail(&wrapped(&invited["reply"])).map_err(DetailError::Failed),
        None,
    );
    assert!(
        read(&feed)
            .members
            .iter()
            .any(|member| member.name == "Scout")
    );
    apply_mutation(&mut writes, &mut feed, &first, op, "Removed Scout.");
    apply_mutation(&mut writes, &mut feed, &repeat, op, "Removed Scout.");
    assert!(
        read(&feed)
            .members
            .iter()
            .any(|member| member.name == "Scout")
    );
    // Made-up follow-up with Scout absent and the one removal event.
    let mut body = sample("rooms-operator-v1/channel-read");
    let removed = &mut body["events"][0];
    removed["eventId"] = first["reply"]["eventId"].clone();
    removed["kind"] = json!("leave");
    removed["seq"] = json!(6);
    removed["body"] = json!({ "reason": "removed_by_operator" });
    body["servedSeq"] = json!(6);
    feed.begin_follow(&mut writes, &row);
    feed.apply_detail(
        &mut writes,
        room,
        decode_detail(&wrapped(&body)).map_err(DetailError::Failed),
        Some(3),
    );
    assert!(
        read(&feed)
            .members
            .iter()
            .all(|member| member.name != "Scout")
    );
    assert_eq!(read(&feed).events.iter().filter(|event| matches!(&event.what, Happening::Left(Some(reason)) if reason == "removed_by_operator")).count(), 1);
    assert!(feed.refresh_request(&writes, &row, false).is_none());
}

#[test]
fn room_read_keeps_optional_event_ids_from_local_and_repair_samples() {
    for path in [
        "rooms-operator-v1/channel-read",
        "rooms-operator-v1/meeting-read",
        "room-repair-v1/gapped-read",
        "room-repair-v1/collided-read",
    ] {
        let sample = sample(path);
        let mut body = sample.get("reply").unwrap_or(&sample).clone();
        let detail = decode_detail(&wrapped(&body)).unwrap();
        let events = body["events"].as_array_mut().unwrap();
        assert!(!events.is_empty());
        for event in events {
            let sequence = event["seq"].as_u64().unwrap();
            assert_eq!(detail.extras.event_ids[&sequence], event["eventId"]);
            event.as_object_mut().unwrap().remove("eventId");
        }
        let older = decode_detail(&wrapped(&body)).unwrap();
        assert!(older.extras.event_ids.is_empty());
        assert_eq!(older.read, detail.read);
    }
}

#[test]
fn what_others_posted_before_the_persons_post_still_arrives() {
    let saved = sample("desktop-operator-v1/rooms-post-shared-resend-committed");
    let room = saved["reply"]["result"]["roomId"].as_str().unwrap();
    let (mut feed, row) = ready_feed(room);
    let mut writes = RoomWrites::default();
    let id = writes.begin_send(
        &mut feed,
        Op::CoreRoomPost,
        saved["request"]["params"].clone(),
    );
    let bytes = serde_json::to_vec(&saved["reply"]).unwrap();
    writes.apply_post_reply(
        &mut feed,
        room,
        &id,
        post_outcome(Op::CoreRoomPost, Ok(bytes)),
    );
    assert_eq!(
        read(&feed).served,
        1,
        "a receipt must not advance the read cursor"
    );
    assert!(read(&feed).events.is_empty());

    let saved = sample("desktop-operator-v1/rooms-read-shared-committed-a");
    let bytes = serde_json::to_vec(&saved["reply"]).unwrap();
    feed.begin_follow(&mut writes, &row);
    feed.apply_detail(
        &mut writes,
        room,
        decode_detail(&bytes).map_err(DetailError::Failed),
        Some(1),
    );
    assert_eq!(
        read(&feed)
            .events
            .iter()
            .map(|event| event.seq)
            .collect::<Vec<_>>(),
        [2, 4]
    );
    assert!(writes.pending(room).is_empty());
}

#[test]
fn a_room_write_rejects_the_former_success_body() {
    // Prefrontal used to send events and a snapshot. Without a receipt the
    // app has no event ID to match with its pending write, so it must not
    // treat the answer as success.
    let old = wrapped(&json!({
        "ok": true, "events": [], "snapshot": {"room": {"roomId": "rm_desktop_channel"}}
    }));
    let reply = post_outcome(Op::CoreRoomPost, Ok(old));
    assert!(
        matches!(&reply, Err(EventFailure::Unknown(reason)) if reason.starts_with("a reply this app cannot read:")),
        "the former room write body must be unreadable, not successful: {reply:?}"
    );
}
