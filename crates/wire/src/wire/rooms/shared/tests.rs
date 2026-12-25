use serde_json::json;

use super::*;

fn exchange(text: &str) -> Value {
    serde_json::from_str(text).unwrap()
}

#[test]
fn unknown_state_is_on_its_way() {
    let read =
        receipt(&json!({ "roomId": "room", "eventId": "event", "state": "queued" })).unwrap();
    assert_eq!(read.state, WriteState::Other("queued".into()));
    assert!(read.is_on_its_way(), "an unknown state is still on its way");
}

#[test]
fn state_without_event_id_is_not_a_receipt() {
    assert_eq!(
        receipt(&json!({ "roomId": "room", "state": "active" })),
        Err("missing text field eventId".into())
    );
    assert_eq!(
        receipt(&json!({ "roomId": "room", "eventId": "event" })),
        Err("missing text field state".into())
    );
}

#[test]
fn unknown_reason_keeps_its_code() {
    let read = receipt(&json!({
        "roomId": "room", "eventId": "event", "state": "rejected", "reason": "new_reason"
    }))
    .unwrap();
    assert!(!read.is_on_its_way());
    let WriteState::Rejected(reason) = read.state else {
        panic!("rejection with a code expected: {:?}", read.state);
    };
    assert_eq!(reason, RejectionReason::Other("new_reason".into()));
    assert_eq!(reason.code(), "new_reason");
}

#[test]
fn known_rejection_codes_have_distinct_reasons() {
    use RejectionReason::*;
    for (code, reason) in [
        ("already_exists", AlreadyExists),
        ("terminal", Terminal),
        ("unknown_member", UnknownMember),
        ("forbidden", Forbidden),
        ("invalid_state", InvalidState),
        ("invalid_request", InvalidRequest),
        ("rate_limited", RateLimited),
        ("stale_lease", StaleLease),
        ("member_limit", MemberLimit),
        ("validation", Validation),
        ("driver_cap_exceeded", DriverCapExceeded),
        ("wrong_kind", WrongKind),
        ("payload_too_large", PayloadTooLarge),
        ("not_found", NotFound),
        ("room_repaired", RoomRepaired),
    ] {
        assert_eq!(RejectionReason::of(code), reason);
        assert_eq!(reason.code(), code);
    }
}

fn sample(folder: &str, name: &str) -> Value {
    let path = format!(
        "{}/../../fixtures/{folder}/{name}.json",
        env!("CARGO_MANIFEST_DIR")
    );
    serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
}

fn live_result(sample: &Value) -> Value {
    // The desktop client's success frame wraps the reply in `result`.
    crate::wire::decode(&serde_json::to_vec(&sample["reply"]).unwrap()).unwrap()
}

fn refusal(sample: &Value) -> CallError {
    CallError::Module(serde_json::from_value(sample["error"].clone()).unwrap())
}

const DESKTOP: &str = "shared-rooms-replies-v1/desktop-operator-v1";
const LIFECYCLE: &str = "rooms-operator-v1.18/lifecycle";
const REPAIR: &str = "shared-rooms-replies-v1/room-repair-v1";
const SHARED_ROOM: &str = "rm_shared_release";
const OFFLINE_POST: &str = "ev:17:rm_shared_release:32:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa:1:l:1:2";
const REJECTED_POST: &str = "ev:17:rm_shared_release:32:bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb:1:l:1:4";
const LIFECYCLE_ORIGIN: &str = "32:0123456789abcdef0123456789abcdef:1:l:1";

#[test]
fn post_and_its_keyed_retry_share_a_receipt_id() {
    for (name, state, ongoing) in [
        ("rooms-post-shared-sending", WriteState::Sending, true),
        (
            "rooms-post-shared-resend-committed",
            WriteState::Committed,
            false,
        ),
    ] {
        let read = receipt(&live_result(&sample(DESKTOP, name))).unwrap();
        assert_eq!(read.is_on_its_way(), ongoing, "{name}");
        assert_eq!(
            read,
            Receipt {
                room_id: SHARED_ROOM.into(),
                event_id: OFFLINE_POST.into(),
                state
            },
            "{name}"
        );
    }
}

#[test]
fn lifecycle_writes_and_keyed_retries_return_receipts() {
    use RejectionReason::{AlreadyExists, Terminal};
    use WriteState::{Committed, Rejected, Sending};

    for (name, room, slot, state) in [
        ("create", "<empty-room-id>", 1, Sending),
        ("create-retry", "<empty-room-id>", 1, Sending),
        ("create-committed", "<empty-room-id>", 1, Committed),
        ("create-invitees", "<invited-room-id>", 2, Sending),
        ("forged-creator", "<forged-room-id>", 3, Sending),
        (
            "create-rejected-retry",
            "<refused-room-id>",
            6,
            Rejected(AlreadyExists),
        ),
        ("invite", "<empty-room-id>", 4, Sending),
        ("invite-retry", "<empty-room-id>", 4, Sending),
        (
            "invite-rejected-retry",
            "<forged-room-id>",
            8,
            Rejected(Terminal),
        ),
        ("leave", "<invited-room-id>", 5, Sending),
        ("leave-retry", "<invited-room-id>", 5, Sending),
        (
            "leave-rejected-retry",
            "<forged-room-id>",
            9,
            Rejected(Terminal),
        ),
    ] {
        let saved = sample(LIFECYCLE, name);
        let read = receipt(saved.get("reply").unwrap()).unwrap();
        assert_eq!(
            read,
            Receipt {
                room_id: room.into(),
                event_id: format!("ev:19:{room}:{LIFECYCLE_ORIGIN}:{slot}"),
                state,
            },
            "{name}"
        );
    }
}

#[test]
fn the_room_list_reads_pending_creations() {
    use WriteState::{Rejected, Sending};
    for (name, room, slot, title, state, send_id) in [
        (
            "list-create-sending",
            "<empty-room-id>",
            1,
            "Fleet",
            Sending,
            "create-phone-1",
        ),
        (
            "list-create-rejected",
            "<refused-room-id>",
            6,
            "Room with rejected create",
            Rejected(RejectionReason::AlreadyExists),
            "create-refused",
        ),
    ] {
        let saved = sample(LIFECYCLE, name);
        assert_eq!(
            pending_creations(saved.get("reply").unwrap()).unwrap(),
            [PendingCreation {
                room_id: room.into(),
                event_id: format!("ev:19:{room}:{LIFECYCLE_ORIGIN}:{slot}"),
                title: title.into(),
                kind: "channel".into(),
                state,
                send_id: Some(send_id.into()),
                waiting: None,
            }],
            "{name}"
        );
    }
}

#[test]
fn the_list_watch_reports_the_whole_pending_snapshot() {
    for (name, state) in [
        ("watch-create-sending", WriteState::Sending),
        (
            "watch-create-rejected",
            WriteState::Rejected(RejectionReason::AlreadyExists),
        ),
    ] {
        let saved = sample(LIFECYCLE, name);
        assert_eq!(
            pending_creations(saved.get("notice").unwrap()).unwrap(),
            [PendingCreation {
                room_id: "<watch-rejected-room-id>".into(),
                event_id: "<watch-create-event-id>".into(),
                title: "Pending room".into(),
                kind: "channel".into(),
                state,
                send_id: Some("phone-create".into()),
                waiting: None,
            }],
            "{name}"
        );
    }
    let committed = sample(LIFECYCLE, "watch-create-committed");
    assert!(
        pending_creations(committed.get("notice").unwrap())
            .unwrap()
            .is_empty()
    );
}

fn rejected_post() -> PendingWrite {
    PendingWrite {
        event_id: REJECTED_POST.into(),
        created_at: 1_800_000_004_000,
        kind: PendingWriteKind::Post("Rate-limited operator post".into()),
        state: WriteState::Rejected(RejectionReason::RateLimited),
        send_id: Some("refused-post".into()),
        waiting: None,
    }
}

#[test]
fn reads_include_own_unfinished_and_rejected_posts() {
    let sending = live_result(&sample(DESKTOP, "rooms-read-shared-offline"));
    assert_eq!(
        room_read_extras(&sending).unwrap().pending,
        [PendingWrite {
            event_id: OFFLINE_POST.into(),
            created_at: 1_800_000_004_000,
            kind: PendingWriteKind::Post("From desktop while offline".into()),
            state: WriteState::Sending,
            send_id: Some("desk-offline".into()),
            waiting: None,
        }]
    );
    let rejected = live_result(&sample(DESKTOP, "rooms-read-rejected-post"));
    assert_eq!(
        room_read_extras(&rejected).unwrap().pending,
        [rejected_post()]
    );
}

#[test]
fn committed_posts_are_events_not_pending_writes() {
    for name in [
        "rooms-read-shared-committed-a",
        "rooms-read-shared-committed-b",
    ] {
        let committed = live_result(&sample(DESKTOP, name));
        let read = room_read_extras(&committed).unwrap();
        assert!(read.pending.is_empty(), "{name}");
        assert_eq!(
            read.event_ids,
            BTreeMap::from([
                (
                    2,
                    "ev:17:rm_shared_release:32:bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb:1:l:1:1".into()
                ),
                (4, OFFLINE_POST.into()),
            ]),
            "{name}"
        );
    }
}

#[test]
fn marking_a_shared_room_read_is_not_a_receipt() {
    let result = live_result(&sample(DESKTOP, "rooms-mark-shared-read-offline"));
    assert!(receipt(&result).is_err());
    assert_eq!(super::super::read_counts(&result), Ok((0, 0)));
}

#[test]
fn a_read_lists_rejected_invitations_and_leaves() {
    let saved = sample(LIFECYCLE, "read-lifecycle-rejected");
    assert_eq!(
        room_read_extras(saved.get("reply").unwrap())
            .unwrap()
            .pending,
        [
            PendingWrite {
                event_id: format!("ev:19:<forged-room-id>:{LIFECYCLE_ORIGIN}:8"),
                created_at: 1_800_000_004_000,
                kind: PendingWriteKind::Invite(Some(Invitee {
                    agent_id: Some("<scout-agent-id>".into()),
                    display_name: Some("Scout".into()),
                })),
                state: WriteState::Rejected(RejectionReason::Terminal),
                send_id: Some("invite-refused".into()),
                waiting: None,
            },
            PendingWrite {
                event_id: format!("ev:19:<forged-room-id>:{LIFECYCLE_ORIGIN}:9"),
                created_at: 1_800_000_004_000,
                kind: PendingWriteKind::Leave,
                state: WriteState::Rejected(RejectionReason::Terminal),
                send_id: Some("leave-refused".into()),
                waiting: None,
            },
        ]
    );
}

/// Prefrontal leaves out `sendId`, `invitee` and each of the invitee's two
/// members when it has no value for them, and entries recorded before it sent
/// them carry none. Such an entry is read whole, with those members absent.
#[test]
fn an_entry_without_a_send_id_or_an_invitee_is_still_read() {
    let body = json!({ "pending": [
        { "kind": "invite", "eventId": "bare", "createdAt": 1, "state": "sending" },
        { "kind": "invite", "eventId": "named", "createdAt": 2, "state": "sending",
          "invitee": { "displayName": "Scout" } },
        { "kind": "invite", "eventId": "empty", "createdAt": 3, "state": "sending",
          "invitee": {} }
    ] });
    let read = room_read_extras(&body).unwrap().pending;
    let kinds: Vec<_> = read.iter().map(|entry| entry.kind.clone()).collect();
    assert_eq!(
        kinds,
        [
            PendingWriteKind::Invite(None),
            PendingWriteKind::Invite(Some(Invitee {
                agent_id: None,
                display_name: Some("Scout".into()),
            })),
            PendingWriteKind::Invite(Some(Invitee::default())),
        ]
    );
    assert!(read.iter().all(|entry| entry.send_id.is_none()));

    let list = json!({ "rooms": [], "pending": [{
        "kind": "channel", "roomId": "room", "eventId": "event", "title": "Fleet",
        "state": "sending"
    }] });
    let [creation]: [PendingCreation; 1] = pending_creations(&list).unwrap().try_into().unwrap();
    assert_eq!(creation.send_id, None);
}

/// These two members only add to an entry. One that cannot be read must not
/// take the person's own write out of the room with it.
#[test]
fn an_unreadable_send_id_or_invitee_leaves_the_entry_in_place() {
    let body = json!({ "pending": [
        { "kind": "post", "eventId": "post", "createdAt": 1, "state": "sending",
          "text": "Hello", "sendId": null },
        { "kind": "invite", "eventId": "invite", "createdAt": 2, "state": "sending",
          "sendId": 7, "invitee": "Scout" }
    ] });
    assert_eq!(
        room_read_extras(&body).unwrap().pending,
        [
            PendingWrite {
                event_id: "post".into(),
                created_at: 1,
                kind: PendingWriteKind::Post("Hello".into()),
                state: WriteState::Sending,
                send_id: None,
                waiting: None,
            },
            PendingWrite {
                event_id: "invite".into(),
                created_at: 2,
                kind: PendingWriteKind::Invite(None),
                state: WriteState::Sending,
                send_id: None,
                waiting: None,
            },
        ]
    );
}

#[test]
fn posts_watch_reports_pending_even_without_new_events() {
    let saved = sample(DESKTOP, "rooms-posts-watch-pending");
    assert_eq!(
        posts_watch_changes(saved.get("notice").unwrap()).unwrap(),
        PostsWatchChanges {
            served_seq: 5,
            can_post: true,
            can_ack: true,
            events: vec![],
            pending: vec![rejected_post()],
            hub: None,
        }
    );
}

#[test]
fn posts_watch_decodes_events_when_the_notice_carries_them() {
    let notice = json!({
        "kind": "changes", "servedSeq": 8, "canPost": false, "canAck": true,
        "events": [{"seq": 8, "eventId": "event-8", "kind": "leave"}],
    });
    let read = posts_watch_changes(&notice).unwrap();
    assert!(read.pending.is_empty());
    assert_eq!(read.served_seq, 8);
    let [change] = read.events.as_slice() else {
        panic!("expected one event, got {:?}", read.events);
    };
    assert_eq!(change.event_id.as_deref(), Some("event-8"));
    assert_eq!(change.event.seq, 8);
    assert_eq!(change.event.what, super::super::Happening::Left(None));
}

#[test]
fn absent_pending_is_empty() {
    let list = sample(LIFECYCLE, "list");
    assert_eq!(pending_creations(list.get("reply").unwrap()), Ok(vec![]));
    let list = live_result(&sample(DESKTOP, "rooms-list-for-user"));
    assert_eq!(pending_creations(&list), Ok(vec![]));

    let read = sample(LIFECYCLE, "read");
    assert!(
        room_read_extras(read.get("reply").unwrap())
            .unwrap()
            .pending
            .is_empty()
    );
}

#[test]
fn unknown_pending_write_kind_is_kept() {
    let body = json!({ "pending": [{
        "kind": "new_write", "eventId": "new-event", "createdAt": 2, "state": "sending"
    }] });
    assert_eq!(
        room_read_extras(&body).unwrap().pending,
        [PendingWrite {
            event_id: "new-event".into(),
            created_at: 2,
            kind: PendingWriteKind::Other("new_write".into()),
            state: WriteState::Sending,
            send_id: None,
            waiting: None,
        }]
    );
}

#[test]
fn an_unreadable_pending_entry_does_not_hide_the_others() {
    let body = json!({ "pending": [
        { "kind": "leave", "eventId": "first", "createdAt": 1, "state": "sending" },
        { "kind": "post", "eventId": "broken", "createdAt": 1, "state": "sending" },
        { "kind": "invite", "eventId": "last", "createdAt": 1, "state": "sending" }
    ] });
    let read = room_read_extras(&body).unwrap();
    let ids: Vec<_> = read
        .pending
        .iter()
        .map(|entry| entry.event_id.as_str())
        .collect();
    assert_eq!(ids, ["first", "last"]);
}

#[test]
fn list_rows_distinguish_gapped_from_healthy() {
    let list = sample(REPAIR, "gapped-list");
    let faults: Vec<_> = list["reply"]["rooms"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| {
            (
                row["room"]["roomId"].as_str().unwrap(),
                list_row_fault(row).unwrap(),
            )
        })
        .collect();
    assert_eq!(
        faults,
        [
            ("rm_damaged_copy", Some(HubFault::Gapped)),
            ("rm_damaged_owner", Some(HubFault::Gapped)),
            ("rm_healthy", None),
        ]
    );
}

#[test]
fn a_room_read_reports_the_copys_fault() {
    for (name, fault) in [
        ("collided-read", HubFault::Collided),
        ("gapped-read", HubFault::Gapped),
    ] {
        let read = sample(REPAIR, name);
        assert_eq!(
            room_read_extras(read.get("reply").unwrap())
                .unwrap()
                .hub_fault,
            Some(fault),
            "{name}"
        );
    }
}

#[test]
fn an_unknown_hub_fault_is_still_a_fault() {
    let room = json!({"hubFault": "new_fault"});
    assert_eq!(
        list_row_fault(&room),
        Ok(Some(HubFault::Other("new_fault".into())))
    );
    let read = room_read_extras(&json!({"snapshot": { "room": room }})).unwrap();
    assert_eq!(read.hub_fault, Some(HubFault::Other("new_fault".into())));
}

#[test]
fn repair_answers_identify_outcomes_and_refusal_codes() {
    for (name, outcome) in [
        (
            "kept-local",
            RepairOutcome::KeptLocal {
                room_id: "rm_damaged_owner".into(),
            },
        ),
        (
            "rebuilding-copy",
            RepairOutcome::RebuildingCopy {
                room_id: "rm_damaged_copy".into(),
            },
        ),
    ] {
        let saved = sample(REPAIR, name);
        assert_eq!(
            repair_reply(Ok(saved.get("reply").unwrap())),
            Ok(outcome),
            "{name}"
        );
    }
    for (name, outcome) in [
        ("healthy-refusal", RepairOutcome::HealthyRefusal),
        ("in-progress", RepairOutcome::InProgress),
        ("operator-required", RepairOutcome::OperatorRequired),
    ] {
        let mut saved = sample(REPAIR, name);
        assert_eq!(
            repair_reply(Err(&refusal(&saved))),
            Ok(outcome.clone()),
            "{name}"
        );
        saved["error"]["message"] = json!("different wording");
        assert_eq!(repair_reply(Err(&refusal(&saved))), Ok(outcome), "{name}");
    }
}

#[test]
fn creation_pending_is_distinct_from_other_refusals() {
    let pending = refusal(&sample(LIFECYCLE, "room-create-pending"));
    assert!(
        is_room_create_pending(&pending),
        "room_create_pending identifies a pending room"
    );
    let other = refusal(&sample(LIFECYCLE, "adjourned-refusal"));
    assert!(
        !is_room_create_pending(&other),
        "a different code is not creation pending"
    );
}

fn hub_sample(name: &str) -> Value {
    let path = format!(
        "{}/../../fixtures/rooms-operator-hub-v1/{name}.json",
        env!("CARGO_MANIFEST_DIR")
    );
    serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
}

#[test]
fn every_reply_and_notice_names_the_hub_state_and_the_waiting_write() {
    for (word, state) in [
        ("not_set_up", HubState::NotSetUp),
        ("unreachable", HubState::Unreachable),
        ("moving", HubState::Moving),
    ] {
        let list = live_result(&hub_sample(&format!("{word}-list")));
        let list_watch = hub_sample(&format!("{word}-list-watch"))["notice"].clone();
        for (what, body) in [("list", &list), ("list watch", &list_watch)] {
            assert_eq!(hub_state(body), Ok(Some(state.clone())), "{word} {what}");
            let [creation]: [PendingCreation; 1] =
                pending_creations(body).unwrap().try_into().unwrap();
            assert_eq!(creation.state, WriteState::Sending, "{word} {what}");
            assert_eq!(creation.waiting, Some(state.clone()), "{word} {what}");
        }
        // The list's own rows still read: the hub's state is beside them.
        let rows = list["rooms"].as_array().unwrap();
        assert!(!rows.is_empty(), "{word} list has rows");
        for row in rows {
            assert_eq!(list_row_fault(row), Ok(None), "{word} list row");
        }

        let read = live_result(&hub_sample(&format!("{word}-read")));
        assert_eq!(hub_state(&read), Ok(Some(state.clone())), "{word} read");
        let [post]: [PendingWrite; 1] =
            room_read_extras(&read).unwrap().pending.try_into().unwrap();
        assert_eq!(post.state, WriteState::Sending, "{word} read");
        assert_eq!(post.waiting, Some(state.clone()), "{word} read");

        let notice = hub_sample(&format!("{word}-read-watch"))["notice"].clone();
        assert_eq!(hub_state(&notice), Ok(Some(state.clone())), "{word} watch");
        let changes = posts_watch_changes(&notice).unwrap();
        assert!(changes.events.is_empty(), "{word} watch serves no event");
        let [post]: [PendingWrite; 1] = changes.pending.try_into().unwrap();
        assert_eq!(post.waiting, Some(state.clone()), "{word} watch");

        // The two entries Prefrontal also records by themselves.
        let creation = json!({ "pending": [hub_sample(&format!("{word}-pending-create"))] });
        assert_eq!(
            pending_creations(&creation).unwrap()[0].waiting,
            Some(state.clone()),
            "{word} pending create"
        );
        let post = json!({ "pending": [hub_sample(&format!("{word}-pending-post"))] });
        assert_eq!(
            room_read_extras(&post).unwrap().pending[0].waiting,
            Some(state),
            "{word} pending post"
        );
    }
}

#[test]
fn a_working_hub_is_an_absent_hub_and_its_write_waits_on_nothing() {
    let read = live_result(&hub_sample("healthy-read"));
    assert_eq!(hub_state(&read), Ok(None));
    let [post]: [PendingWrite; 1] = room_read_extras(&read).unwrap().pending.try_into().unwrap();
    assert_eq!(post.state, WriteState::Sending);
    assert_eq!(post.waiting, None);
}

#[test]
fn an_unknown_hub_state_word_is_kept_and_still_means_waiting() {
    let read = live_result(&hub_sample("unknown-state-fixture"));
    let other = HubState::Other("fictional".into());
    assert_eq!(hub_state(&read), Ok(Some(other.clone())));
    let [post]: [PendingWrite; 1] = room_read_extras(&read).unwrap().pending.try_into().unwrap();
    assert!(post.state.is_on_its_way());
    assert_eq!(post.waiting, Some(other));
}

#[test]
fn a_hub_without_a_state_word_is_an_error_not_a_working_hub() {
    assert!(hub_state(&json!({ "hub": {} })).is_err());
    assert!(hub_state(&json!({ "hub": null })).is_err());
}

#[test]
fn the_list_and_room_readers_read_a_reply_that_names_the_hub_state() {
    // The hub's state rides beside the rows and the events. The readers of
    // those must go on reading every row and event when it is there.
    //
    // The samples' one member has no display name, which the room reader
    // reports as a member it can't read whether or not the hub works. So the
    // measure is the read of the same room with a working hub.
    let healthy = serde_json::to_vec(&hub_sample("healthy-read")["reply"]).unwrap();
    let (healthy, healthy_unreadable) = super::super::decode_read(&healthy).unwrap();
    for word in ["not_set_up", "unreachable", "moving"] {
        let list = hub_sample(&format!("{word}-list"));
        let expected = list["reply"]["result"]["rooms"].as_array().unwrap().len();
        let bytes = serde_json::to_vec(&list["reply"]).unwrap();
        let crate::wire::snapshot::Update::All { rows, .. } = super::super::full(&bytes).unwrap()
        else {
            panic!("{word}: a whole list expected")
        };
        assert_eq!(rows.len(), expected, "{word}: every list row reads");

        let read = hub_sample(&format!("{word}-read"));
        let events = read["reply"]["result"]["events"].as_array().unwrap().len();
        let bytes = serde_json::to_vec(&read["reply"]).unwrap();
        let (room, unreadable) = super::super::decode_read(&bytes).unwrap();
        assert_eq!(room.events.len(), events, "{word}: every event reads");
        assert_eq!(room.members, healthy.members, "{word}: the same members");
        assert_eq!(
            unreadable.len(),
            healthy_unreadable.len(),
            "{word}: {unreadable:?}"
        );
    }
}

/// Prefrontal's own record of a posts-watch notice that brings one post,
/// as it reads with shared rooms merged in.
#[test]
fn posts_watch_decodes_prefrontals_recorded_notice() {
    let notice = exchange(fixture!(
        "phone-watch-vectors-v1/rooms.posts_watch/changes.json"
    ));
    let read = posts_watch_changes(&notice).unwrap();
    assert_eq!(
        (read.served_seq, read.can_post, read.can_ack),
        (2, true, true)
    );
    assert!(read.pending.is_empty());
    assert_eq!(read.hub, None);
    let [change] = read.events.as_slice() else {
        panic!("expected one event, got {:?}", read.events);
    };
    assert_eq!(change.event_id.as_deref(), Some("local-ev:8:rm_posts:1:2"));
    assert_eq!(change.event.seq, 2);
}
