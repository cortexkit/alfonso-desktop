use super::*;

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
fn hub_samples_cover_each_state_in_list_read_and_both_watches() {
    use crate::wire::snapshot::{self, Notice};
    for (name, state) in [
        ("not_set_up", HubState::NotSetUp),
        ("unreachable", HubState::Unreachable),
        ("moving", HubState::Moving),
    ] {
        let mut hub = None;
        let mut apply = |update: ListUpdate| {
            if let Some(next) = update.hub_update() {
                hub.clone_from(next);
            }
            hub.clone()
        };
        let saved = hub_sample(&format!("{name}-list"));
        let body = bytes(&saved["reply"]);
        let update = decode_list(&body).unwrap();
        assert_eq!(apply(update), Some(state.clone()), "{name}-list.json");
        let failed = list_update(Update::Failed("unavailable".into()), None).unwrap();
        assert_eq!(apply(failed), Some(state.clone()), "list read failed");

        let mut saved = hub_sample(&format!("{name}-list-watch"));
        let notice = |body: &Value| {
            let body = bytes(body);
            let (Notice::Changes(update), _) = snapshot::notice(&body, "roomId", row).unwrap()
            else {
                panic!("{name}-list-watch.json did not yield changes")
            };
            list_update(update, Some(&body)).unwrap()
        };
        assert_eq!(
            apply(notice(&saved["notice"])),
            Some(state.clone()),
            "{name}-list-watch.json"
        );
        saved["notice"].as_object_mut().unwrap().remove("hub");
        assert_eq!(
            apply(notice(&saved["notice"])),
            None,
            "recovered list watch"
        );

        let saved = hub_sample(&format!("{name}-read"));
        let mut writes = RoomWrites::default();
        let mut feed = RoomFeed {
            room: Some(ROOM.into()),
            ..Default::default()
        };
        feed.apply_detail(
            &mut writes,
            ROOM,
            Ok(decode_detail(&bytes(&saved["reply"])).unwrap()),
            None,
        );
        assert_eq!(feed.hub_state(), Some(&state), "{name}-read.json");
        feed.apply_detail(
            &mut writes,
            ROOM,
            Err(DetailError::Failed("unavailable".into())),
            None,
        );
        assert_eq!(feed.hub_state(), Some(&state), "room read failed");
        let recovered = hub_sample("healthy-read");
        feed.apply_detail(
            &mut writes,
            ROOM,
            Ok(decode_detail(&bytes(&recovered["reply"])).unwrap()),
            None,
        );
        assert_eq!(feed.hub_state(), None, "healthy-read.json");

        let mut saved = hub_sample(&format!("{name}-read-watch"));
        let change = shared::posts_watch_changes(&saved["notice"]).unwrap();
        assert!(feed.apply_posts_watch(&mut writes, ROOM, change.clone()));
        assert_eq!(feed.hub_state(), Some(&state), "{name}-read-watch.json");
        assert!(!feed.apply_posts_watch(&mut writes, ROOM, change));
        saved["notice"].as_object_mut().unwrap().remove("hub");
        let change = shared::posts_watch_changes(&saved["notice"]).unwrap();
        assert!(feed.apply_posts_watch(&mut writes, ROOM, change));
        assert_eq!(
            feed.hub_state(),
            None,
            "recovered posts watch must clear the hub state"
        );
    }
}

#[test]
fn held_receipt_is_removed_by_event_id_without_a_send_id_echo() {
    let sent = desktop("rooms-post-shared-sending");
    let mut committed = desktop("rooms-read-shared-committed-a");
    committed["reply"]["result"]["events"][1]["body"]
        .as_object_mut()
        .unwrap()
        .remove("sendId");
    let mut writes = RoomWrites::default();
    let mut feed = RoomFeed {
        room: Some(ROOM.into()),
        ..Default::default()
    };
    writes.begin_send(
        &mut feed,
        Op::CoreRoomPost,
        post_params(ROOM, "some other text", SEND, 1, false),
    );
    writes.apply_post_reply(
        &mut feed,
        ROOM,
        SEND,
        post_outcome(Op::CoreRoomPost, Ok(bytes(&sent["reply"]))),
    );
    assert_eq!(writes.pending(ROOM).len(), 1);
    feed.apply_detail(
        &mut writes,
        ROOM,
        Ok(decode_detail(&bytes(&committed["reply"])).unwrap()),
        None,
    );
    assert!(
        writes.pending(ROOM).is_empty(),
        "receipt and event share an eventId"
    );
}

#[test]
fn a_shared_post_settles_by_send_id_when_the_reader_omits_its_receipt_id() {
    let sent = desktop("rooms-post-shared-sending");
    let mut committed = desktop("rooms-read-shared-committed-a");
    committed["reply"]["result"]["events"][1]
        .as_object_mut()
        .unwrap()
        .remove("eventId");
    let mut writes = RoomWrites::default();
    let mut feed = RoomFeed {
        room: Some(ROOM.into()),
        ..RoomFeed::default()
    };
    writes.begin_send(
        &mut feed,
        Op::CoreRoomPost,
        post_params(ROOM, "some other text", SEND, 1, false),
    );
    writes.apply_post_reply(
        &mut feed,
        ROOM,
        SEND,
        post_outcome(Op::CoreRoomPost, Ok(bytes(&sent["reply"]))),
    );
    assert_eq!(writes.pending(ROOM).len(), 1);
    feed.apply_detail(
        &mut writes,
        ROOM,
        Ok(decode_detail(&bytes(&committed["reply"])).unwrap()),
        None,
    );
    assert!(writes.pending(ROOM).is_empty());
}

#[test]
fn a_receipt_with_a_new_state_keeps_the_post_on_its_way() {
    let mut sent = desktop("rooms-post-shared-sending");
    sent["reply"]["result"]["state"] = json!("awaiting_order");
    let mut writes = RoomWrites::default();
    let mut feed = RoomFeed {
        room: Some(ROOM.into()),
        ..Default::default()
    };
    writes.begin_send(
        &mut feed,
        Op::CoreRoomPost,
        sent["request"]["params"].clone(),
    );
    writes.apply_post_reply(
        &mut feed,
        ROOM,
        SEND,
        post_outcome(Op::CoreRoomPost, Ok(bytes(&sent["reply"]))),
    );
    assert!(
        writes.pending(ROOM)[0]
            .receipt_state()
            .is_some_and(WriteState::is_on_its_way)
    );
    assert_eq!(writes.pending(ROOM)[0].state, SendState::Held);
}

#[test]
fn a_pending_only_watch_wakes_the_room_but_identical_notice_does_not() {
    let saved = desktop("rooms-posts-watch-pending");
    assert_eq!(posts_watch_params(ROOM, 5), saved["params"]);
    let change = shared::posts_watch_changes(&saved["notice"]).unwrap();
    let mut writes = RoomWrites::default();
    let mut feed = RoomFeed {
        room: Some(ROOM.into()),
        read: Some(Ok(RoomRead {
            events: Vec::new(),
            members: Vec::new(),
            can_post: true,
            served: 5,
        })),
        ..Default::default()
    };
    assert!(feed.apply_posts_watch(&mut writes, ROOM, change.clone()));
    assert!(!feed.apply_posts_watch(&mut writes, ROOM, change));
    assert_eq!(
        feed.shared_pending()[0].send_id.as_deref(),
        Some("refused-post")
    );
    assert!(feed.apply_posts_watch(&mut writes, ROOM, shared::posts_watch_changes(&json!({ "kind": "changes", "events": [], "servedSeq": 5, "canPost": true, "canAck": true })).unwrap()));
    assert!(feed.shared_pending().is_empty());
}

#[test]
fn multiple_creates_keep_their_own_reserved_rows_until_list_has_them() {
    let mut rooms = Rooms::default();
    let mut creates = Creations::default();
    for (sample, title) in [("create", "First"), ("create-invitees", "Second")] {
        let saved = lifecycle(sample);
        let Ok(receipt) = creation_outcome(Ok(wrapped(&saved["reply"]))) else {
            panic!("{sample} did not yield a receipt")
        };
        creates.accepted(&rooms, receipt, title.into(), sample.into());
    }
    assert_eq!(
        creates
            .entries(&rooms)
            .map(|entry| entry.title.as_str())
            .collect::<Vec<_>>(),
        ["Second", "First"]
    );
    let saved = lifecycle("watch-create-committed");
    let notice = bytes(&saved["notice"]);
    let (super::super::super::snapshot::Notice::Changes(update), warnings) =
        super::super::super::snapshot::notice(&notice, "roomId", row).unwrap()
    else {
        panic!("a list change")
    };
    assert!(warnings.is_empty());
    let update = list_update(update, Some(&notice)).unwrap();
    assert_eq!(update.pending, Some(Vec::new()));
    rooms.apply(update.rooms);
    let pending = lifecycle("watch-create-rejected");
    let pending = shared::pending_creations(&pending["notice"]).unwrap();
    assert!(creates.observe(&rooms, pending.clone()));
    assert!(!creates.observe(&rooms, pending));
    assert_eq!(creates.entries(&rooms).count(), 3);
    assert!(rooms.rows.contains_key("<watch-committed-room-id>"));
    assert!(creates.observe(&rooms, vec![]));
    assert!(!creates.observe(&rooms, vec![]));
}

#[test]
fn dismiss_stays_hidden_in_old_reads_and_only_the_person_can_try_again() {
    let key = Dismissal::new(ROOM, Some("refused-post")).unwrap();
    let mut dismissals = Dismissals::default();
    assert!(dismissals.begin(&key));
    assert!(dismissals.hidden(&key));
    assert!(!dismissals.begin(&key));
    dismissals.finished(&key, Err("No answer".into()));
    assert!(!dismissals.hidden(&key));
    assert_eq!(dismissals.failure(&key), Some("No answer"));
    assert!(dismissals.begin(&key));
    dismissals.finished(&key, Ok(()));
    assert!(!dismissals.observed(|_| true, |_| true));
    assert!(dismissals.hidden(&key));
    assert!(dismissals.observed(|_| true, |_| false));
    assert!(!dismissals.hidden(&key));
}

fn both_routes(name: &str) -> [(Value, bool); 2] {
    [(desktop(name), true), (lifecycle(name), false)]
}

fn response(saved: &Value, desktop: bool) -> Vec<u8> {
    if desktop {
        bytes(&saved["reply"])
    } else {
        wrapped(&saved["reply"])
    }
}

fn non_success(saved: &Value, desktop: bool) -> CallError {
    CallError::Module(
        serde_json::from_value(saved[if desktop { "reply" } else { "error" }].clone()).unwrap(),
    )
}

#[test]
fn tagged_dismissals_succeed_for_a_post_a_create_and_an_already_gone_entry() {
    for suffix in ["post", "create", "gone", "invalid-params"] {
        for (saved, desktop) in both_routes(&format!("rooms-dismiss-rejected-{suffix}")) {
            assert_eq!(
                saved["request"]["method"],
                Op::CoreRoomDismissRejected.name()
            );
            let params = &saved["request"]["params"];
            if suffix == "invalid-params" {
                assert!(params["sendId"].is_number());
                assert!(dismissal_outcome(Err(non_success(&saved, desktop))).is_err());
            } else {
                let room = params["roomId"].as_str().unwrap();
                let send_id = params["sendId"].as_str();
                assert_eq!(Dismissal::new(room, send_id).unwrap().params(), *params);
                let body = response(&saved, desktop);
                assert_eq!(
                    decode::<Value>(&body).unwrap()["dismissed"],
                    suffix != "gone"
                );
                assert_eq!(dismissal_outcome(Ok(body)), Ok(()));
            }
        }
    }
}

#[test]
fn tagged_reads_and_watches_drop_the_dismissal_without_an_event() {
    for (saved, desktop) in both_routes("rooms-list-after-dismiss") {
        let body = response(&saved, desktop);
        let update = list_update(full(&body).unwrap(), Some(&body)).unwrap();
        assert_eq!(update.pending, Some(Vec::new()));
        let mut rooms = Rooms::default();
        rooms.apply(update.rooms);
        assert!(rooms.rows.contains_key(ROOM));
    }
    for (saved, _) in both_routes("rooms-watch-after-dismiss") {
        let body = bytes(&saved["notice"]);
        let (super::super::super::snapshot::Notice::Changes(update), _) =
            super::super::super::snapshot::notice(&body, "roomId", row).unwrap()
        else {
            panic!("a rooms watch change")
        };
        assert!(
            matches!(&update, Update::Changes { changed, removed, .. } if changed.is_empty() && removed.is_empty())
        );
        assert_eq!(
            list_update(update, Some(&body)).unwrap().pending,
            Some(Vec::new())
        );
    }
    for (saved, _) in both_routes("rooms-posts-watch-after-dismiss") {
        let change = shared::posts_watch_changes(&saved["notice"]).unwrap();
        assert!(change.pending.is_empty());
        assert!(change.events.is_empty());
    }
}

#[test]
fn tagged_not_found_is_creation_only_when_the_list_holds_its_pending_entry() {
    for (saved, desktop) in both_routes("rooms-read-create-pending") {
        let error = non_success(&saved, desktop);
        assert!(matches!(
            DetailError::from_call(&error).for_pending_creation(false),
            DetailError::NotFound(_)
        ));
        assert_eq!(
            DetailError::from_call(&error).for_pending_creation(true),
            DetailError::Creating
        );
    }
    let pending_mark = lifecycle("room-create-pending");
    assert_eq!(
        mark_outcome(Err(non_success(&pending_mark, false))),
        Ok(None)
    );
}

#[test]
fn a_rebuilding_copy_keeps_its_history_and_kept_local_clears_the_damage() {
    let saved = fixture("room-repair-v1", "gapped-read");
    let mut writes = RoomWrites::default();
    let mut feed = RoomFeed {
        room: Some("rm_damaged_owner".into()),
        ..Default::default()
    };
    let room = "rm_damaged_owner";
    feed.apply_detail(
        &mut writes,
        room,
        Ok(decode_detail(&wrapped(&saved["reply"])).unwrap()),
        None,
    );
    let original = feed.read.clone();
    assert!(feed.hub_fault().is_some());
    assert!(writes.begin_repair(&feed, room));
    writes.repaired(
        &mut feed,
        room,
        Ok(RepairOutcome::RebuildingCopy {
            room_id: room.into(),
        }),
    );
    feed.apply_detail(
        &mut writes,
        room,
        Err(DetailError::NotFound("No room".into())),
        None,
    );
    assert_eq!(
        feed.read, original,
        "a temporarily missing copy must keep its old history"
    );
    assert!(
        writes
            .repair_status(room)
            .is_some_and(RepairStatus::rebuilding)
    );

    let saved = fixture("room-repair-v1", "kept-local");
    let mut writes = RoomWrites::default();
    let mut feed = RoomFeed {
        room: Some(room.into()),
        ..Default::default()
    };
    feed.apply_detail(
        &mut writes,
        room,
        Ok(decode_detail(&wrapped(&fixture("room-repair-v1", "gapped-read")["reply"])).unwrap()),
        None,
    );
    assert!(writes.begin_repair(&feed, room));
    writes.repaired(
        &mut feed,
        room,
        repair_outcome(Ok(wrapped(&saved["reply"]))),
    );
    assert!(
        feed.hub_fault().is_none(),
        "a kept-local reply clears the damage before the next read"
    );
    assert_eq!(
        feed.read, original,
        "a repair receipt isn't a replacement snapshot"
    );
}
