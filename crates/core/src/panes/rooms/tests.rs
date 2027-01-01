use super::*;
use crate::wire::rooms::Identity;
use crate::wire::snapshot::Update;

fn room(id: &str, state: &str, updated_at: Option<i64>, head_seq: u64) -> Room {
    Room {
        id: id.into(),
        title: id.into(),
        mode: "channel".into(),
        state: state.into(),
        member_count: Some(2),
        can_post: state == "active",
        head_seq,
        updated_at,
        unread: None,
        mentions: None,
        hub_fault: None,
    }
}

fn rooms(list: Vec<Room>) -> Rooms {
    let mut rooms = Rooms::default();
    rooms.apply(Update::All {
        rows: list,
        at: None,
    });
    rooms
}

#[test]
fn channels_then_meetings_then_ended_rooms_each_newest_first() {
    let mut meeting = room("meeting", "convened", Some(7), 1);
    meeting.mode = "meeting".into();
    let held = rooms(vec![
        room("old-open", "active", Some(1), 1),
        room("closed", "adjourned", Some(9), 1),
        meeting,
        room("new-open", "active", Some(5), 1),
        room("undated", "active", None, 1),
    ]);
    let order = |show_ended| -> Vec<String> {
        ordered(&held, show_ended)
            .into_iter()
            .map(|r| r.id.clone())
            .collect()
    };
    assert_eq!(
        order(true),
        ["new-open", "old-open", "undated", "meeting", "closed"]
    );
    // Folded away, the ended rooms are not in the list's order.
    assert_eq!(order(false), ["new-open", "old-open", "undated", "meeting"]);
}

#[test]
fn rooms_that_share_a_title_and_time_always_sort_by_id() {
    let tied = |id| {
        let mut row = room(id, "active", Some(1), 1);
        row.title = "Rehearsal".into();
        row
    };
    assert!(
        room_order(&tied("a"), &tied("b")).is_lt(),
        "tied rooms must be ordered by id"
    );
    for ids in [["c", "a", "b"], ["b", "c", "a"]] {
        let held = rooms(ids.into_iter().map(tied).collect());
        let got = ordered(&held, false)
            .into_iter()
            .map(|row| row.id.as_str())
            .collect::<Vec<_>>();
        assert_eq!(got, ["a", "b", "c"]);
    }
}

#[test]
fn cores_count_decides_what_is_unread_and_the_desktops_record_only_without_one() {
    let mut held = rooms(vec![room("a", "active", Some(1), 5)]);
    let mut seen = SeenRooms::default();
    seen.meet(&held);
    let row = held.rows.get_mut("a").unwrap();
    row.head_seq = 6;
    assert!(
        unread(row, &seen),
        "without counts, activity the desktop has not shown is unread"
    );
    row.unread = Some(0);
    assert!(
        !unread(row, &seen),
        "Prefrontal says nothing is unread, whatever the desktop shows"
    );
    row.unread = Some(2);
    seen.open(row);
    assert!(
        unread(row, &seen),
        "Prefrontal still counts it unread after the desktop showed it"
    );
}

#[test]
fn a_room_is_new_only_after_activity_the_desktop_has_not_shown() {
    let mut seen = SeenRooms::default();
    let mut held = rooms(vec![room("a", "active", Some(1), 4)]);
    // Met for the first time: what came before is not new.
    seen.meet(&held);
    assert!(!seen.is_new(&held.rows["a"]));
    // Something happens in the room.
    held = rooms(vec![room("a", "active", Some(2), 6)]);
    seen.meet(&held);
    assert!(seen.is_new(&held.rows["a"]));
    // Opening it marks it seen again.
    seen.open(&held.rows["a"]);
    assert!(!seen.is_new(&held.rows["a"]));
}

#[test]
fn the_members_caption_counts_members_and_says_who_is_in_only_when_some_are_not() {
    assert_eq!(members_caption(30, 30, 170.), "30");
    assert_eq!(members_caption(34, 30, 250.), "34 \u{b7} 30 in the room");
}

#[test]
fn the_members_caption_shortens_below_the_width_for_a_long_count() {
    assert_eq!(
        members_caption(128, 127, MEMBERS_LONG_COUNT_AT - 1.),
        "128 · 127 in"
    );
    assert_eq!(
        members_caption(128, 127, MEMBERS_LONG_COUNT_AT),
        "128 · 127 in the room"
    );
}

fn id(session: &str) -> Identity {
    let harness = if session == "operator" {
        PERSON
    } else {
        "opencode"
    };
    Identity {
        harness: harness.into(),
        session: session.into(),
    }
}

#[test]
fn members_that_share_a_name_and_presence_always_sort_by_identity() {
    let member = |(harness, session): (&str, &str)| Member {
        identity: Identity {
            harness: harness.into(),
            session: session.into(),
        },
        name: "Scout".into(),
        agent: None,
        role: "member".into(),
        entered: true,
    };
    let [a, b, c] = [("first", "a"), ("first", "b"), ("second", "a")];
    for identities in [[c, b, a], [b, a, c]] {
        let mut feed = RoomFeed::default();
        feed.read = Some(Ok(crate::wire::rooms::RoomRead {
            events: vec![],
            members: identities.into_iter().map(member).collect(),
            can_post: true,
            served: 0,
        }));
        assert_eq!(member_order(Some(&feed)), [member(a), member(b), member(c)]);
    }
}

#[test]
fn only_an_agent_that_is_not_the_chair_can_be_removed() {
    let member = |session: &str, agent: Option<&str>, role: &str| Member {
        identity: id(session),
        name: session.into(),
        agent: agent.map(str::to_string),
        role: role.into(),
        entered: true,
    };
    assert!(removable(&member("scout", Some("agent_scout"), "member")));
    assert!(
        !removable(&member("host", Some("agent_host"), "chair")),
        "Prefrontal refuses the chair"
    );
    assert!(
        !removable(&member("operator", None, "human")),
        "the person cannot remove themselves"
    );
    assert!(
        !removable(&member("visitor", None, "member")),
        "only a Fonso can be removed"
    );
}

#[test]
fn the_picker_leaves_out_seated_alfonsos_even_when_they_are_out_of_the_room() {
    let model = Model::sample(0);
    let seated = &model.agents[0];
    let mut feed = RoomFeed::default();
    feed.room = Some("the-room".into());
    feed.read = Some(Ok(crate::wire::rooms::RoomRead {
        events: vec![],
        members: vec![Member {
            identity: id("session"),
            agent: Some(seated.id.clone()),
            name: "Different display name".into(),
            role: "member".into(),
            entered: false,
        }],
        can_post: true,
        served: 0,
    }));
    let candidates = invitees(&feed, &model).unwrap();
    assert_eq!(candidates.len(), model.agents.len() - 1);
    for (row, agent) in candidates.iter().zip(&model.agents[1..]) {
        assert_eq!(row.agent.id, agent.id);
        assert_eq!(row.label, format!("Add {}", agent.name));
    }
    assert!(invitees(&RoomFeed::default(), &model).is_none());
}

#[test]
fn a_proposal_names_the_room_and_alfonso_but_can_be_dropped_without_sending() {
    let mut feed = RoomFeed::default();
    feed.room = Some("room-one".into());
    feed.membership = Some("A previous outcome".into());
    propose_invitee(&mut feed, "Scout");
    assert_eq!(feed.membership, None);
    let (room, name) = proposed_invite(&feed).unwrap();
    assert_eq!(
        invite_operation(room, name),
        Operation {
            kind: "rooms.invite",
            target: "room-one/Scout".into(),
            choice: "invite".into()
        },
    );
    assert_eq!(
        remove_operation(room, name),
        Operation {
            kind: "rooms.remove",
            target: "room-one/Scout".into(),
            choice: "remove".into()
        },
    );
    cancel_invite(&mut feed);
    assert_eq!(proposed_invite(&feed), None);
}

#[test]
fn proposing_and_dropping_each_count_a_new_proposal_even_for_the_same_alfonso() {
    let mut feed = RoomFeed::default();
    feed.room = Some("room-one".into());
    assert_eq!(feed.proposal, 0);
    propose_invitee(&mut feed, "Scout");
    let first = feed.proposal;
    assert_ne!(first, 0, "a proposal is counted");
    cancel_invite(&mut feed);
    let dropped = feed.proposal;
    assert_ne!(dropped, first, "a drop is counted");
    propose_invitee(&mut feed, "Scout");
    assert_eq!(feed.inviting.as_deref(), Some("Scout"));
    assert!(
        feed.proposal != first && feed.proposal != dropped,
        "proposing the same Alfonso again is a new proposal"
    );
}

/// A room the person may post in, listing `members`, with `name` proposed.
fn proposed(members: Vec<Member>, name: &str) -> RoomFeed {
    let mut feed = RoomFeed::default();
    feed.room = Some("room-one".into());
    feed.read = Some(Ok(crate::wire::rooms::RoomRead {
        events: vec![],
        members,
        can_post: true,
        served: 0,
    }));
    propose_invitee(&mut feed, name);
    feed
}

#[test]
fn an_invitation_names_one_unseated_alfonso_in_a_room_that_still_takes_one() {
    let mut model = Model::sample(0);
    let finch = model.agents[1].clone();
    let feed = proposed(vec![], &finch.name);
    assert_eq!(
        invitation(&feed, &model),
        Some(Invitation {
            room: "room-one".into(),
            name: finch.name.clone(),
            agent: finch.id.clone(),
            proposal: feed.proposal,
        })
    );

    let mut closed = proposed(vec![], &finch.name);
    if let Some(Ok(read)) = closed.read.as_mut() {
        read.can_post = false;
    }
    assert_eq!(invitation(&closed, &model), None, "the room takes no one");

    let seated = proposed(
        vec![Member {
            identity: id("finch"),
            name: "Another name".into(),
            agent: Some(finch.id.clone()),
            role: "member".into(),
            entered: false,
        }],
        &finch.name,
    );
    assert_eq!(invitation(&seated, &model), None, "already in the room");

    let mut none = proposed(vec![], "Nobody by this name");
    assert_eq!(invitation(&none, &model), None, "no Alfonso has the name");
    cancel_invite(&mut none);
    assert_eq!(invitation(&none, &model), None, "nothing proposed");

    model.agents[2].name = finch.name.clone();
    assert_eq!(
        invitation(&feed, &model),
        None,
        "two Alfonsos have the name"
    );
}

/// A fleet that was read, listing `agents` as (id, name) pairs.
fn fleet(agents: &[(&str, &str)]) -> Fleet {
    let mut fleet = Fleet::default();
    fleet.replace(
        agents
            .iter()
            .map(|(id, name)| {
                serde_json::from_value(serde_json::json!({
                    "agentId": id,
                    "displayName": name,
                    "labels": [],
                    "role": "assistant",
                    "tag": "",
                }))
                .expect("a fleet identity")
            })
            .collect(),
    );
    fleet
}

#[test]
fn the_fleet_agrees_while_it_lists_the_invited_alfonso_alone_under_the_name() {
    let seated = Member {
        identity: id("seated"),
        name: "Finch".into(),
        agent: Some("agent_seated".into()),
        role: "member".into(),
        entered: true,
    };
    let feed = proposed(vec![seated], "Finch");
    let invite = Invitation {
        room: "room-one".into(),
        name: "Finch".into(),
        agent: "agent_finch".into(),
        proposal: feed.proposal,
    };
    let agrees = |agents: &[(&str, &str)]| fleet_agrees(&feed, &invite, &fleet(agents));
    assert!(agrees(&[
        ("agent_finch", "Finch"),
        ("agent_hazel", "Hazel")
    ]));
    assert!(
        fleet_agrees(&feed, &invite, &Fleet::default()),
        "a fleet never read, as in a design sample, leaves it to the model"
    );
    assert!(
        !agrees(&[("agent_hazel", "Hazel")]),
        "a fleet that was read and leaves the Alfonso out"
    );
    assert!(!agrees(&[]), "a fleet that was read and is empty");
    assert!(
        agrees(&[("agent_finch", "Finch"), ("agent_seated", "Finch")]),
        "the other Finch is already in the room"
    );
    assert!(!agrees(&[("agent_finch", "Finch Two")]), "renamed");
    assert!(
        !agrees(&[("agent_finch", "Finch"), ("agent_hazel", "Finch")]),
        "another Alfonso took the name"
    );
}

#[test]
fn an_invitation_is_compared_in_place_with_the_proposal_it_was() {
    let model = Model::sample(0);
    let finch = model.agents[1].clone();
    let mut feed = proposed(vec![], &finch.name);
    let invite = invitation(&feed, &model).expect("an invitation");
    assert!(invites(&feed, &model, &invite));
    cancel_invite(&mut feed);
    propose_invitee(&mut feed, &finch.name);
    assert_eq!(feed.inviting.as_deref(), Some(finch.name.as_str()));
    assert!(
        !invites(&feed, &model, &invite),
        "the same Alfonso proposed again is another proposal"
    );
    let mut other = invite.clone();
    other.agent = "another-agent".into();
    other.proposal = feed.proposal;
    assert!(!invites(&feed, &model, &other));
    other.agent = invite.agent.clone();
    assert!(invites(&feed, &model, &other));
}

#[test]
fn a_member_is_found_in_place_by_its_row_and_compared_without_its_presence() {
    let member = |session: &str, role: &str, entered: bool| Member {
        identity: id(session),
        name: session.into(),
        agent: (session != "operator").then(|| format!("agent_{session}")),
        role: role.into(),
        entered,
    };
    let mut twin = member("ada", "member", true);
    twin.identity.session = "ada".into();
    twin.agent = Some("agent_twin".into());
    let feed = proposed(
        vec![
            member("wren", "member", false),
            twin.clone(),
            member("operator", "human", true),
            member("host", "chair", true),
            member("ada", "member", true),
        ],
        "Scout",
    );
    let order = member_order(Some(&feed));
    for (at, listed) in order.iter().enumerate() {
        assert_eq!(row_of(&feed, listed), Some(at), "{listed:?}");
    }
    // The two Adas tie on every key the order uses: the one listed first
    // keeps the first row.
    assert_eq!(
        row_of(&feed, &twin),
        row_of(&feed, &member("ada", "member", true)).map(|at| at - 1)
    );
    assert_eq!(row_of(&feed, &member("nobody", "member", true)), None);
    assert_eq!(row_of(&RoomFeed::default(), &twin), None);

    let ada = member("ada", "member", true);
    assert!(same_member(&ada, &member("ada", "member", false)));
    assert!(lists_removable(&feed, &member("ada", "member", false)));
    let mut renamed = ada.clone();
    renamed.name = "Ada Two".into();
    assert!(!same_member(&ada, &renamed));
    assert!(!lists_removable(&feed, &renamed));
    let mut other = ada.clone();
    other.identity.session = "ada-elsewhere".into();
    assert!(!lists_removable(&feed, &other));
    assert!(!lists_removable(&feed, &member("host", "chair", true)));
    assert!(!lists_removable(&feed, &member("operator", "human", true)));
}

#[test]
fn rooms_distinguish_unanswered_failed_empty_and_retained_reads() {
    let mut store = Rooms::default();
    let seen = SeenRooms::default();
    let view = |store: &Rooms| {
        list(
            store,
            &seen,
            None,
            false,
            [300., 200.],
            0,
            crate::clock::Zone::Local,
        )
    };
    let reason = "Agent Coordination didn’t answer in time.";
    assert!(matches!(view(&store), List::Notice(words) if words == "Reading…"));
    store.apply(Update::Failed(reason.into()));
    assert!(
        matches!(view(&store), List::Notice(words) if words == reason),
        "an initial failure must show its own sentence"
    );
    assert!(matches!(
        view(&rooms(vec![])),
        List::Cards {
            empty: Some(empty),
            ..
        } if empty == crate::panes::empty::Empty::new(
            "No rooms yet",
            "Rooms you and your Fonsos share show here.",
            "No rooms.",
        )
    ));
    store.apply(Update::All {
        rows: vec![room("channel", "active", None, 0)],
        at: None,
    });
    store.apply(Update::Failed(reason.into()));
    assert!(
        matches!(view(&store), List::Cards { sections, empty: None } if sections[0].cards[0].title == "channel")
    );
}

#[test]
fn the_room_pick_can_move_from_a_folded_or_removed_room() {
    let store = rooms(vec![
        room("a", "active", Some(2), 3),
        room("b", "active", Some(1), 4),
        room("c", "adjourned", Some(3), 5),
    ]);
    assert_eq!(picked(&store, None).map(|r| r.id.as_str()), Some("a"));
    assert!(picked(&store, Some("missing")).is_none());
    for hidden in ["c", "missing"] {
        assert_eq!(
            step_room(&store, false, Some(hidden), 1).map(|r| r.id.as_str()),
            Some("a")
        );
        assert_eq!(
            step_room(&store, false, Some(hidden), -1).map(|r| r.id.as_str()),
            Some("b")
        );
    }
    assert_eq!(
        step_room(&store, true, None, isize::MAX).map(|r| r.id.as_str()),
        Some("c")
    );
}

#[test]
fn rooms_search_requires_each_word_without_reordering_sections_or_cards() {
    let titled = |id, title: &str, state, time, mode: &str| {
        let mut row = room(id, state, Some(time), 1);
        row.title = title.into();
        row.mode = mode.into();
        row
    };
    let store = rooms(vec![
        titled("old", "#Café Plan", "active", 1, "channel"),
        titled("new", "#Planning Décafé", "active", 2, "channel"),
        titled("skip", "Café", "active", 3, "channel"),
        titled("meet", "Plan Café", "convened", 5, "meeting"),
        titled("over", "Café Plan", "adjourned", 6, "meeting"),
    ]);
    let query = "  #PLAN Cafe\u{301}  ";
    let view = |query| {
        list_matching(
            &store,
            &SeenRooms::default(),
            Some("old"),
            (false, query),
            [420., 500.],
            0,
            Zone::Local,
        )
    };
    let List::Cards { sections, .. } = view(query) else {
        panic!("the rooms match both words");
    };
    let captions: Vec<_> = sections
        .iter()
        .map(|section| section.caption.as_str())
        .collect();
    assert_eq!(captions, ["Channels · 2", "Meetings · 1", "Ended · 1"]);
    assert_eq!(sections[0].cards[0].id, "new");
    assert_eq!(sections[0].cards[1].id, "old");
    assert!(sections[0].cards[1].selected);
    assert_eq!(sections[2].cards[0].id, "over");
    assert!(sections[2].toggle.is_none());
    let List::Cards { sections, .. } = view("") else {
        panic!("clearing restores the room list");
    };
    assert!(sections[2].cards.is_empty());
    assert!(!sections[2].toggle.as_ref().unwrap().expanded);
    assert!(
        matches!(view("Plan Stage"), List::NoMatch(line) if line == "No rooms match “Plan Stage”.")
    );

    let step = |at, by| step_match(&store, false, query, at, by).map(|row| row.id.as_str());
    assert_eq!(step(None, 1), Some("new"));
    assert_eq!(step(Some("new"), 1), Some("old"));
    assert_eq!(step(Some("old"), 1), Some("meet"));
    assert_eq!(step(Some("meet"), 1), Some("over"));
    assert_eq!(step(Some("over"), -1), Some("meet"));
}
