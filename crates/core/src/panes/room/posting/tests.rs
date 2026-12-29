//! What posting shows and names, checked without a window.

use super::*;
use crate::wire::rooms::tests::sample_room;
use crate::wire::unsent::CLOSED_WHILE_SENDING;

#[test]
fn the_room_menu_offers_the_seat_action_then_adjourn_only_in_channels() {
    fn entries(room: &Room) -> Vec<(Op, &'static str)> {
        menu(room).map(|item| (item.op, item.label)).collect()
    }
    let mut room = sample_room();
    room.mode = "channel".into();
    room.can_post = true;
    assert_eq!(
        entries(&room),
        [
            (Op::CoreRoomLeave, "Leave the room"),
            (Op::CoreRoomAdjourn, "Adjourn the room…"),
        ]
    );
    room.can_post = false;
    assert_eq!(
        entries(&room),
        [
            (Op::CoreRoomJoin, "Join the room"),
            (Op::CoreRoomAdjourn, "Adjourn the room…"),
        ]
    );
    room.mode = "meeting".into();
    assert_eq!(entries(&room), [(Op::CoreRoomJoin, "Join the room")]);
}

#[test]
fn the_read_position_moves_only_when_the_person_can_see_the_newest_event() {
    let mut room = sample_room();
    room.unread = Some(2);
    assert!(reads_through(&room, true, false, false));
    assert!(
        !reads_through(&room, false, false, false),
        "the window is not active"
    );
    assert!(
        !reads_through(&room, true, true, false),
        "the room is scrolled back to earlier posts"
    );
    assert!(
        !reads_through(&room, true, false, true),
        "never while a script drives the window"
    );
    room.unread = Some(0);
    assert!(
        !reads_through(&room, true, false, false),
        "nothing is unread"
    );
    room.unread = None;
    assert!(
        !reads_through(&room, true, false, false),
        "this Prefrontal keeps no read position"
    );
}

#[test]
fn urgent_is_offered_in_a_channel_only_while_the_draft_addresses_someone() {
    let mut room = sample_room();
    room.mode = "channel".into();
    let handles = vec!["Colin".to_string()];
    assert_eq!(
        urgency(&room, "ship it", &handles),
        None,
        "addresses nobody"
    );
    assert_eq!(
        urgency(&room, "@Colin ship it", &handles),
        Some(Addressing::Members)
    );
    assert_eq!(
        urgency(&room, "@all ship it", &handles),
        Some(Addressing::Everyone)
    );
    assert!(goes_urgent(true, &room, "@all ship it", &handles));
    assert!(
        !goes_urgent(true, &room, "ship it", &handles),
        "a post that addresses nobody goes out urgent"
    );
    assert!(!goes_urgent(false, &room, "@all ship it", &handles));
    room.mode = "meeting".into();
    assert_eq!(urgency(&room, "@all ship it", &handles), None);
    assert!(!goes_urgent(true, &room, "@all ship it", &handles));
}

#[test]
fn a_retry_names_the_same_words_to_the_gate_as_the_first_press() {
    let mut feed = RoomFeed::default();
    let mut writes = crate::wire::rooms::RoomWrites::default();
    let params = crate::wire::rooms::post_params("rm_one", "Ship it", "send-1", 1_000, false);
    let id = writes.begin_send(&mut feed, Op::CoreRoomPost, params);
    let pending = writes
        .pending("rm_one")
        .iter()
        .find(|p| p.id == id)
        .unwrap();
    assert_eq!(retry_pending(pending), post("rm_one", "Ship it"));
    let params = crate::wire::rooms::signal_params("rm_one", AGREE, Some(4), "send-2");
    let id = writes.begin_send(&mut feed, Op::CoreRoomSignal, params);
    let pending = writes
        .pending("rm_one")
        .iter()
        .find(|p| p.id == id)
        .unwrap();
    assert_eq!(retry_pending(pending), agree("rm_one", 4));
    assert_ne!(
        retry_pending(pending),
        agree("rm_one", 5),
        "an agreement with one post authorises none with another"
    );
    assert_eq!(pending_row(pending), Kept::Agree("Agree"));
}

#[test]
fn a_kept_send_says_how_far_it_got_and_offers_try_again_only_when_it_may_not_have_arrived() {
    let sending = sending_status(&SendState::Sending);
    assert_eq!(
        (sending.line.as_str(), sending.tone),
        ("Sending\u{2026}", Tone::Quiet)
    );
    assert!(!sending.retry);
    let unknown = sending_status(&SendState::Unknown("lost reply".into()));
    assert_eq!(unknown.line, "May not have arrived: lost reply");
    assert_eq!(unknown.tone, Tone::Warn);
    assert!(unknown.retry);
    let refused = sending_status(&SendState::NotSent("Not allowed".into()));
    assert_eq!(refused.line, "Not sent: Not allowed");
    assert_eq!(refused.tone, Tone::Danger);
    assert!(!refused.retry);
}

#[test]
fn an_agreement_that_wasnt_sent_says_so_over_the_message_box() {
    let mut feed = RoomFeed::default();
    feed.room = Some("rm_one".into());
    assert_eq!(not_agreed(&feed), None);
    feed.unsignalled = Some("Not allowed".into());
    assert_eq!(
        not_agreed(&feed).as_deref(),
        Some("Not agreed: Not allowed")
    );
    feed.unsignalled = Some(crate::wire::rooms::NOT_A_POST.into());
    assert_eq!(
        not_agreed(&feed).as_deref(),
        Some("You can only agree with a post.")
    );
}

/// A stored post by `who` ("You" for the person) numbered `seq`, or one on
/// its way when `seq` is zero.
fn held_post(seq: u64, who: &str) -> Row {
    Row::Post(Box::new(Post {
        seq,
        who: Who {
            name: who.into(),
            agent: None,
            key: who.into(),
            mine: who == "You",
        },
        first: true,
        last: true,
        written_on: None,
        at: None,
        text: format!("post {seq}"),
        quote: None,
        verified: Vec::new(),
        urgent: false,
        reactions: Vec::new(),
        notes: Vec::new(),
        agreed: false,
        sending: (seq == 0).then(|| "send-1".to_string()),
    }))
}

#[test]
fn the_agree_key_takes_the_post_pointed_at_then_opened_then_reached_then_the_newest_by_someone_else()
 {
    let rows = vec![
        held_post(3, "Alma"),
        held_post(4, "Mae"),
        held_post(5, "You"),
        held_post(0, "You"),
    ];
    let target = |pointed, opened, reached| {
        agree_target(&rows, pointed, opened, reached).map(|post| post.seq)
    };
    assert_eq!(target(None, None, None), Some(4), "not the person's own");
    assert_eq!(target(None, None, Some("post-3")), Some(3));
    assert_eq!(target(None, Some(5), Some("post-3")), Some(5));
    assert_eq!(target(Some(3), Some(5), Some("post-4")), Some(3));
    // A number the rows don't hold, or a post on its way, is passed over.
    assert_eq!(target(Some(99), None, Some("sending-send-1")), Some(4));
    assert_eq!(agree_target(&rows[2..], None, None, None), None);
}

#[test]
fn the_second_press_of_the_agree_key_keeps_to_the_post_the_first_one_named() {
    assert_eq!(agree_again(4), "Press A again to agree with #4");
    assert!(agrees_with_named(4, None), "the pointer is on no post");
    assert!(agrees_with_named(4, Some(4)));
    assert!(!agrees_with_named(4, Some(5)), "the pointer went on");
}

#[test]
fn a_post_reads_as_agreed_once_the_persons_agreement_is_held_or_kept() {
    let mut feed = RoomFeed::default();
    feed.room = Some("rm_one".into());
    let mut writes = crate::wire::rooms::RoomWrites::default();
    let Row::Post(mut post) = held_post(4, "Mae") else {
        unreachable!()
    };
    assert!(!agreed(&post, writes.pending("rm_one")));
    let params = crate::wire::rooms::signal_params("rm_one", AGREE, Some(5), "send-2");
    writes.begin_send(&mut feed, Op::CoreRoomSignal, params);
    assert!(
        !agreed(&post, writes.pending("rm_one")),
        "an agreement on its way to another post"
    );
    let params = crate::wire::rooms::signal_params("rm_one", AGREE, Some(4), "send-3");
    writes.begin_send(&mut feed, Op::CoreRoomSignal, params);
    assert!(agreed(&post, writes.pending("rm_one")));
    post.agreed = true;
    assert!(agreed(&post, &[]));
}

#[test]
fn posts_offer_agree_only_while_the_person_may_post_in_a_running_room() {
    let mut room = sample_room();
    room.can_post = true;
    for (state, offered) in [("active", true), ("convened", true), ("adjourned", false)] {
        room.state = state.into();
        assert_eq!(offers_agree(&room), offered, "{state}");
    }
    room.state = "active".into();
    room.can_post = false;
    assert!(!offers_agree(&room));
}

/// The room `rm_one` shown, with one post of `words` on its way.
fn one_post(words: &str) -> (RoomFeed, crate::wire::rooms::RoomWrites, String) {
    let mut feed = RoomFeed::default();
    feed.room = Some("rm_one".into());
    let mut writes = crate::wire::rooms::RoomWrites::default();
    let params = crate::wire::rooms::post_params("rm_one", words, "send-1", 1_000, false);
    let id = writes.begin_send(&mut feed, Op::CoreRoomPost, params);
    (feed, writes, id)
}

fn kept(writes: &crate::wire::rooms::RoomWrites) -> &PendingSend {
    &writes.pending("rm_one")[0]
}

fn busy(retry_after_ms: Option<u64>) -> subc_client_rs::CallError {
    let mut detail = serde_json::json!({"class": "transient"});
    if let Some(ms) = retry_after_ms {
        detail["retryAfterMs"] = ms.into();
    }
    subc_client_rs::CallError::Module(
        subc_protocol::ErrorBody::new("busy", "Busy").with_detail(detail),
    )
}

/// A post the module refused stays among the posts, under a brick-red
/// mark that names why, and is never sent again: its menu offers Edit and
/// Delete.
#[test]
fn a_refused_post_stays_marked_and_never_goes_again() {
    let (mut feed, mut writes, id) = one_post("Refused words");
    let refused = crate::wire::rooms::post_outcome(
        Op::CoreRoomPost,
        Err(subc_client_rs::CallError::Module(
            subc_protocol::ErrorBody::new("denied", "Not allowed"),
        )),
    );
    writes.apply_post_reply(&mut feed, "rm_one", &id, refused);
    let mark = post_mark(kept(&writes)).expect("the refused post is kept, marked");
    assert_eq!(mark.line, COULDNT_BE_SENT);
    assert_eq!(mark.tone, Tone::Danger);
    assert_eq!(mark.tip, "this computer refused the post");
    assert!(mark.label.contains("this computer refused the post"));
    assert_eq!(mark.press, MarkPress::Menu);
    assert_eq!(mark.menu, [PostAction::Edit, PostAction::Delete]);
    assert!(!kept(&writes).may_retry());
    assert!(writes.retry("rm_one", &id).is_none());
    let retries = writes.due_retries(0.);
    assert!(retries.due.is_empty() && retries.next.is_none());
    assert!(writes.due_retries(3_600.).due.is_empty());
}

/// A post the module couldn't take for now reads as on its way for six
/// seconds, then its amber mark says it waits; it goes again by itself
/// every five seconds under the same request, and a press tries now.
#[test]
fn a_waiting_post_goes_again_every_five_seconds_and_shows_its_mark_after_six() {
    let (mut feed, mut writes, id) = one_post("Hello room");
    let first = kept(&writes).params.clone();
    let never_sent =
        subc_client_rs::CallError::from(subc_protocol::FrameBuildError::BodyExceedsMax {
            body_len: 2,
            max: 1,
        });
    let failed = crate::wire::rooms::post_outcome(Op::CoreRoomPost, Err(never_sent));
    writes.apply_post_reply(&mut feed, "rm_one", &id, failed.clone());
    assert_eq!(post_mark(kept(&writes)), None, "marked before six seconds");
    assert_eq!(sending_status(&kept(&writes).state).line, SENDING);
    let start = writes.due_retries(100.);
    assert!(start.due.is_empty());
    assert_eq!(start.next, Some(105.), "the first try waits five seconds");
    let again = writes.due_retries(105.);
    assert_eq!(again.due.len(), 1);
    assert_eq!(again.due[0].2, first, "a try changed the request");
    assert_eq!(again.next, Some(106.), "the mark is due at six seconds");
    writes.apply_post_reply(&mut feed, "rm_one", &id, failed.clone());
    let marked = writes.due_retries(106.);
    assert!(marked.marked);
    let mark = post_mark(kept(&writes)).expect("marked after six seconds");
    assert_eq!(mark.line, "Can\u{2019}t reach Agent Coordination");
    assert_eq!(mark.tone, Tone::Warn);
    assert_eq!(mark.press, MarkPress::TryNow);
    assert_eq!(mark.menu, [PostAction::CopyText, PostAction::Delete]);
    assert_eq!(marked.next, Some(111.));
    // A try on its way keeps the mark, so it doesn't flicker every five
    // seconds.
    assert_eq!(writes.due_retries(111.).due.len(), 1);
    assert!(post_mark(kept(&writes)).is_some());
    writes.apply_post_reply(&mut feed, "rm_one", &id, failed);
    // The person's press sends it at once, under the same request.
    let (_, params) = writes.retry("rm_one", &id).expect("Try now");
    assert_eq!(params, first);
    // The link coming back sends a waiting post at once too.
    writes.apply_post_reply(
        &mut feed,
        "rm_one",
        &id,
        crate::wire::rooms::post_outcome(Op::CoreRoomPost, Err(busy(None))),
    );
    assert!(writes.due_retries(112.).due.is_empty());
    writes.retry_waiting_now();
    assert_eq!(writes.due_retries(112.).due.len(), 1);
}

/// While a room's first post waits, a later one waits behind it, also a new one,
/// whose press tries the first at once. A post in another room goes.
#[test]
fn the_posts_of_a_room_go_in_the_order_they_were_written() {
    let (mut feed, mut writes, first) = one_post("Do a");
    let later = |writes: &mut crate::wire::rooms::RoomWrites, feed: &mut RoomFeed, room, id| {
        let params = crate::wire::rooms::post_params(room, "No, b", id, 1_001, false);
        writes.begin_send(feed, Op::CoreRoomPost, params)
    };
    let refused = || crate::wire::rooms::post_outcome(Op::CoreRoomPost, Err(busy(None)));
    let ids = |due: crate::wire::rooms::Retries| -> Vec<String> {
        due.due.into_iter().map(|(id, ..)| id).collect()
    };
    let second = later(&mut writes, &mut feed, "rm_one", "send-2");
    assert!(!writes.stand_behind("rm_one", &second), "nothing waits yet");
    writes.apply_post_reply(&mut feed, "rm_one", &second, refused());
    writes.due_retries(0.);
    writes.apply_post_reply(&mut feed, "rm_one", &first, refused());
    writes.due_retries(3.);
    // The second one's own wait ends first; the first one still goes first.
    assert!(ids(writes.due_retries(6.)).is_empty());
    assert_eq!(ids(writes.due_retries(8.)), [first.as_str()]);
    writes.apply_post_reply(&mut feed, "rm_one", &first, refused());
    writes.due_retries(9.);

    let third = later(&mut writes, &mut feed, "rm_one", "send-3");
    assert!(writes.stand_behind("rm_one", &third));
    let elsewhere = later(&mut writes, &mut feed, "rm_two", "send-4");
    assert!(!writes.stand_behind("rm_two", &elsewhere));
    for (id, next) in [(&first, 10.), (&second, 11.), (&third, 12.)] {
        assert_eq!(ids(writes.due_retries(next)), [id.as_str()]);
        assert!(ids(writes.due_retries(next + 0.5)).is_empty());
        writes.discard("rm_one", id);
    }
}

/// A busy module that says how long to wait is left that long, and at
/// least thirty seconds; its post waits for it rather than for a link.
#[test]
fn a_busy_module_is_left_as_long_as_it_asks_and_at_least_thirty_seconds() {
    for (asked, waits) in [(45_000, 45.), (1_000, 30.)] {
        let (mut feed, mut writes, id) = one_post("Busy");
        let failed = crate::wire::rooms::post_outcome(Op::CoreRoomPost, Err(busy(Some(asked))));
        writes.apply_post_reply(&mut feed, "rm_one", &id, failed);
        assert_eq!(
            writes.due_retries(0.).next,
            Some(6.),
            "the mark comes first"
        );
        assert_eq!(writes.due_retries(6.).next, Some(waits), "asked {asked} ms");
        assert_eq!(
            post_mark(kept(&writes)).unwrap().line,
            "Waiting for Agent Coordination"
        );
    }
}

/// A post whose answer was lost waits and goes again by itself, under the
/// same request: Prefrontal keys a post by its sendId, so a repeat returns
/// the first receipt and never posts twice. It has no mark that says it
/// may have arrived.
#[test]
fn a_post_whose_answer_was_lost_goes_again_by_itself_under_its_send_id() {
    let (mut feed, mut writes, id) = one_post("Maybe arrived");
    let first = kept(&writes).params.clone();
    let lost = subc_client_rs::CallError::OutcomeUnknown("lost reply".into());
    let result = crate::wire::rooms::post_outcome(Op::CoreRoomPost, Err(lost));
    writes.apply_post_reply(&mut feed, "rm_one", &id, result);
    assert!(
        matches!(kept(&writes).state, SendState::TryLater(_)),
        "a post whose answer was lost doesn't wait: {:?}",
        kept(&writes).state
    );
    assert_eq!(sending_status(&kept(&writes).state).line, SENDING);
    let start = writes.due_retries(0.);
    assert!(start.due.is_empty());
    assert_eq!(start.next, Some(5.));
    let again = writes.due_retries(5.);
    assert_eq!(again.due.len(), 1, "it didn't go again by itself");
    assert_eq!(again.due[0].2, first, "it went under a new request");
    writes.apply_post_reply(
        &mut feed,
        "rm_one",
        &id,
        crate::wire::rooms::post_outcome(
            Op::CoreRoomPost,
            Err(subc_client_rs::CallError::OutcomeUnknown(
                "lost again".into(),
            )),
        ),
    );
    writes.due_retries(6.);
    let mark = post_mark(kept(&writes)).expect("marked after six seconds");
    assert_eq!(mark.line, "Can\u{2019}t reach Agent Coordination");
    assert_eq!(mark.press, MarkPress::TryNow);
    assert_eq!(mark.menu, [PostAction::CopyText, PostAction::Delete]);
}

/// What the drafts file keeps brings each post back as it was, except one
/// cut off on its way, or kept by an older app as one whose answer was
/// lost: those wait and go again by themselves under their sendId. A post
/// the module took is not kept.
#[test]
fn kept_posts_come_back_after_a_restart_and_one_cut_off_on_its_way_goes_again() {
    let (mut feed, mut writes, id) = one_post("Cut off");
    let params = crate::wire::rooms::post_params("rm_one", "Waits", "send-2", 1_001, false);
    let waiting = writes.begin_send(&mut feed, Op::CoreRoomPost, params);
    writes.apply_post_reply(
        &mut feed,
        "rm_one",
        &waiting,
        crate::wire::rooms::post_outcome(Op::CoreRoomPost, Err(busy(None))),
    );
    let params = crate::wire::rooms::post_params("rm_one", "Taken", "send-3", 1_002, false);
    let taken = writes.begin_send(&mut feed, Op::CoreRoomPost, params);
    let receipt = serde_json::json!({"result": {
        "roomId": "rm_one", "eventId": "e1", "state": "committed"
    }});
    let reply =
        crate::wire::rooms::post_outcome(Op::CoreRoomPost, Ok(receipt.to_string().into_bytes()));
    writes.apply_post_reply(&mut feed, "rm_one", &taken, reply);
    let saved = writes.saved_posts();
    let text = serde_json::to_string(&saved).unwrap();
    let mut read: std::collections::BTreeMap<String, Vec<crate::wire::rooms::SavedPost>> =
        serde_json::from_str(&text).unwrap();
    assert_eq!(read, saved);
    assert_eq!(read["rm_one"].len(), 2, "the taken post was kept");
    let mut older = read["rm_one"][1].clone();
    older.params["sendId"] = "send-4".into();
    older.state = crate::wire::rooms::SavedState::Unknown;
    read.get_mut("rm_one").unwrap().push(older);

    let mut restarted = crate::wire::rooms::RoomWrites::default();
    restarted.restore("rm_one", &read["rm_one"], CLOSED_WHILE_SENDING);
    let posts = restarted.pending("rm_one");
    assert_eq!(posts[0].id, id);
    assert_eq!(
        posts[0].state,
        SendState::TryLater(CLOSED_WHILE_SENDING.into()),
        "one cut off on its way doesn't wait"
    );
    assert_eq!(posts[1].id, waiting);
    assert!(matches!(posts[1].state, SendState::TryLater(_)));
    assert!(matches!(posts[2].state, SendState::TryLater(_)));
    let retries = restarted.due_retries(0.);
    assert_eq!(retries.next, Some(5.));
    // Each goes again, once the one before it has gone.
    for (kept, at) in [(id.as_str(), 5.), (waiting.as_str(), 6.), ("send-4", 7.)] {
        let retries = restarted.due_retries(at);
        let ids: Vec<_> = retries.due.iter().map(|(id, _, _)| id.as_str()).collect();
        assert_eq!(ids, [kept], "a kept post didn't go again in its turn");
        restarted.discard("rm_one", kept);
    }
}
