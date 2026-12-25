use super::*;

fn room() -> Room {
    Room {
        id: "rehearsal".into(),
        title: "Friday rehearsal".into(),
        mode: "channel".into(),
        state: "active".into(),
        member_count: Some(11),
        can_post: true,
        head_seq: 99,
        updated_at: None,
        unread: None,
        mentions: None,
        hub_fault: None,
    }
}

fn opened(at: Option<u64>) -> Open {
    Open {
        room: room().id,
        at,
        woke: Some(Woke {
            line: "Woke Clio at 09:20".into(),
        }),
        fallback: None,
    }
}

#[test]
fn room_dialog_header_names_its_kind_and_known_count() {
    let mut row = room();
    assert_eq!(detail(&row), "Channel · 11 members");
    row.mode = "meeting".into();
    row.state = "convened".into();
    row.member_count = Some(1);
    assert_eq!(detail(&row), "Meeting · 1 member");
    row.member_count = None;
    assert_eq!(detail(&row), "Meeting · — members");
}

#[test]
fn room_dialog_rings_only_the_requested_post_until_the_reader_moves() {
    let open = opened(Some(95));
    assert_eq!(open.ring(false), Some(95));
    assert_eq!(open.ring(true), None);
    assert_eq!(opened(None).ring(false), None);
    assert_eq!(open.wake_line(95).as_deref(), Some("Woke Clio at 09:20"));
    assert!(open.wake_line(96).is_none());
}

#[test]
fn room_dialog_handoff_preserves_the_requested_post_and_requires_a_listed_room() {
    let mut rooms = Rooms::default();
    let open = opened(Some(95));
    assert_eq!(open.in_rooms(&rooms), None);
    let row = room();
    rooms.rows.insert(row.id.clone(), row);
    assert_eq!(open.in_rooms(&rooms), Some(("rehearsal", Some(95))));
    assert_eq!(opened(None).in_rooms(&rooms), Some(("rehearsal", None)));
}

#[test]
fn room_dialog_fallback_is_for_failed_room_reads_not_a_read_still_out() {
    let mut rooms = Rooms::default();
    let mut feed = RoomFeed::default();
    assert_eq!(unreadable(&rooms, false, &feed, false), None);
    rooms.failed = Some("No connection".into());
    assert_eq!(
        unreadable(&rooms, false, &feed, false),
        Some("No connection")
    );
    rooms.read = true;
    assert_eq!(
        unreadable(&rooms, false, &feed, false),
        Some(super::super::UNREADABLE_ROOM)
    );
    assert_eq!(unreadable(&rooms, true, &feed, false), None);
    feed.read = Some(Err("The read was refused".into()));
    assert_eq!(
        unreadable(&rooms, true, &feed, false),
        Some("The read was refused")
    );
}
