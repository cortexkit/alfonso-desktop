//! Scenes of the Rooms place: the room list, a room's posts and members,
//! the room message box and its quotes and agreements, read from pinned
//! samples with no connection. Kept apart from `lib.rs` so that file stays
//! under its size limit.

use super::*;

/// Replays the room list and the picked room's member snapshot without a connection.
pub(crate) fn live_rooms_readings(s: &mut App) {
    room_readings(s);
    s.model.source = alfonso_core::model::Source::Live;
    s.model.now = 1_800_000_046_000;
}

pub(crate) fn room_search_scene(s: &mut App, query: &str) {
    use alfonso_core::wire::snapshot::Update;
    use views::{Axis, Child, Extent, Node};

    live_rooms_readings(s);
    let mut rooms: Vec<_> = s.data.rooms.rows.values().cloned().collect();
    let samples: Vec<_> = rooms
        .iter()
        .filter(|room| room.state == "active" && !room.title.starts_with("Fleet"))
        .cloned()
        .collect();
    for i in rooms.len()..174 {
        let mut room = samples[i % samples.len()].clone();
        room.id = format!("sample-room-{i}");
        room.updated_at = Some(1_799_900_000_000 - (i as i64) * 3_600_000);
        room.unread = None;
        room.mentions = None;
        rooms.push(room);
    }
    s.data.apply_rooms(Update::All {
        rows: rooms,
        at: None,
    });
    s.pick_theme(alfonso_core::appearance::Theme::Light);
    s.windows
        .scene_mut()
        .panes
        .room_list
        .sample_search(2, query);
    pane_outside(s, Component::RoomList);
    s.set_shown_root(Node::Split {
        axis: Axis::Row,
        children: vec![Child {
            node: Node::pane(2, Component::RoomList),
            size: Extent::Px(420. + 2. * shell::PANE_INSET),
        }],
    });
}

/// Shows a three-digit membership beside its title in a measured pane.
pub(crate) fn narrow_members_scene(s: &mut App, width: f32) {
    use views::{Axis, Child, Extent, Node};

    live_rooms_readings(s);
    let read = s
        .sample_picked_room_feed()
        .read
        .as_mut()
        .unwrap()
        .as_mut()
        .unwrap();
    let sample = read.members[0].clone();
    read.members = (0..128)
        .map(|index| {
            let mut member = sample.clone();
            member.name = format!("Member {}", index + 1);
            member.identity.harness = "test".into();
            member.entered = index < 127;
            member
        })
        .collect();
    pane_alone(s, Component::RoomMembers);
    let root = s.windows.scene().view.root.clone();
    s.set_shown_root(Node::Split {
        axis: Axis::Row,
        children: vec![Child {
            node: root,
            size: Extent::Px(width + 2. * shell::PANE_INSET),
        }],
    });
}

pub(crate) fn room_readings(s: &mut App) {
    use alfonso_core::wire::rooms;
    use serde_json::{Value, json};

    let vector = |text| serde_json::from_str::<Value>(text).expect("pinned room reply");
    let list = vector(include_str!(
        "../fixtures/rooms-operator-v1/lifecycle/list.json"
    ));
    let mut rows = list["reply"]["rooms"]
        .as_array()
        .expect("pinned room list")
        .clone();
    rows.push(vector(include_str!(
        "../fixtures/rooms-operator-read-v1/rooms-list-unread.json"
    )));
    // The ended-room recording contains its room and head inside the read's
    // snapshot, not in a list reply. It gives no unread count for that room.
    let ended = vector(include_str!(
        "../fixtures/rooms-operator-v1/adjourned-channel-read.json"
    ));
    rows.push(json!({
        "room": ended["snapshot"]["room"],
        "headSeq": ended["snapshot"]["headSeq"],
        "canPost": ended["canPost"],
    }));
    let bytes = serde_json::to_vec(&json!({"result": {"rooms": rows}})).expect("room list body");
    s.data
        .apply_rooms((rooms::source().full)(&bytes).expect("pinned rooms"));

    let members = vector(include_str!(
        "../fixtures/shared-rooms-replies-v1/rooms-operator-v1/lifecycle/read.json"
    ));
    let body = &members["reply"];
    let id = body["snapshot"]["room"]["roomId"]
        .as_str()
        .expect("pinned room id");
    let selected = s.data.rooms.rows[id].clone();
    let bytes = serde_json::to_vec(&json!({"result": body})).expect("room read body");
    let (feed, writes) = s.data.sample_room_feed(id);
    feed.begin_follow(writes, &selected);
    feed.apply_follow(writes, id, rooms::decode_read(&bytes), None);
    assert!(matches!(feed.read, Some(Ok(_))), "pinned room read");
    s.windows.scene_mut().panes.room_list.pick(id.to_string());
}

/// Replays a room with posts and the person's verified words, without connecting.
pub(crate) fn live_room_posts_readings(s: &mut App) {
    room_posts_readings(s);
    s.model.source = alfonso_core::model::Source::Live;
    s.model.now = 1_700_000_004_000;
}

/// A room long enough to read earlier posts in a tall window.
pub(crate) fn room_newest_sample(s: &mut App) {
    use alfonso_core::wire::rooms::Happening;

    room_posts_readings(s);
    name_room_scene_alfonsos(s);
    pane_alone(s, Component::Room);
    let read = s
        .sample_picked_room_feed()
        .read
        .as_mut()
        .unwrap()
        .as_mut()
        .unwrap();
    let examples = read.events.clone();
    let words = [
        "The north trail is clear as far as the old overlook.",
        "I left a copy of the annotated route with the welcome desk.",
        "The lakeside signs use the blue arrows. The map needs to show the same colour.",
        "Thursday’s walk starts at the upper gate. Meet by the visitor map.",
    ];
    read.events = (0..32)
        .map(|at| {
            let mut event = examples[at % examples.len()].clone();
            event.seq = at as u64 + 1;
            event.what = Happening::Post {
                text: words[(at + at / words.len()) % words.len()].into(),
                reply_to: None,
                urgent: false,
                verified_words: Vec::new(),
            };
            event
        })
        .collect();
    read.served = 32;
    *s.data.room_rows_version += 1;
}

/// The top of a room whose earlier posts couldn't be read.
pub(crate) fn room_earlier_failed(s: &mut App) {
    room_newest_sample(s);
    let feed = s.sample_picked_room_feed();
    let read = feed.read.as_mut().unwrap().as_mut().unwrap();
    read.events.drain(..28);
    feed.older_failed = Some("Agent Coordination can\u{2019}t be reached right now.".into());
    *s.data.room_rows_version += 1;
}

pub(crate) fn room_posts_readings(s: &mut App) {
    use alfonso_core::wire::rooms;
    use serde_json::{Value, json};

    room_readings(s);
    let vector: Value = serde_json::from_str(include_str!(
        "../fixtures/room-verified-words-v1/rooms-read-for-user.json"
    ))
    .expect("pinned room history");
    let reply = &vector["reply"];
    let body = &reply["result"];
    let snapshot = &body["snapshot"];
    let list = json!({
        "room": snapshot["room"],
        "headSeq": snapshot["headSeq"],
        "canPost": body["canPost"],
    });
    let bytes = serde_json::to_vec(&json!({"result": {"rooms": [list]}})).expect("room list body");
    let alfonso_core::wire::snapshot::Update::All { mut rows, .. } =
        (rooms::source().full)(&bytes).expect("room from pinned snapshot")
    else {
        unreachable!("a list read returns all its rooms");
    };
    let picked = rows.pop().expect("pinned room");
    let id = picked.id.clone();
    let (feed, writes) = s.data.sample_room_feed(&id);
    feed.begin_follow(writes, &picked);
    let bytes = serde_json::to_vec(reply).expect("room read body");
    feed.apply_follow(writes, &id, rooms::decode_read(&bytes), None);
    assert!(matches!(feed.read, Some(Ok(_))), "pinned room posts");
    s.data.rooms.rows.insert(id.clone(), picked);
    *s.data.room_rows_version += 1;
    s.windows.scene_mut().panes.room_list.pick(id);
}

/// Draws the room controls over the recorded Rooms place, without a connection.
pub(crate) fn room_actions_scene(s: &mut App) {
    room_posts_readings(s);
    name_room_scene_alfonsos(s);
    s.show_view_keyed("Rooms");
}

/// Gives the room pictures and window tests fictional names to draw.
pub(crate) fn name_room_scene_alfonsos(s: &mut App) {
    let names = [
        "Finch", "Hazel", "Juniper", "Lark", "Maple", "Moth", "Otter", "Poppy", "Reed", "Wren",
    ];
    for (at, agent) in s.model.agents.iter_mut().enumerate() {
        agent.name = names
            .get(at)
            .map_or_else(|| format!("Fonso {}", at + 1), |name| (*name).into());
    }
}

/// Gives the message-box pictures invented names, not names from a live room.
pub(crate) fn composer_scene_names(s: &mut App, long: bool) {
    let first = if long {
        "Juniper-SupercalifragilisticCartographySynchronizerAcrossTheNorthernPass"
    } else {
        "Juniper"
    };
    for (index, agent) in s.model.agents.iter_mut().enumerate() {
        agent.name = match index {
            0 => first.into(),
            1 => "Junco".into(),
            2 => "Junebug".into(),
            _ => format!("Trail scout {index}"),
        };
    }
}

pub(crate) fn room_composer_scene(
    s: &mut App,
    query: Option<&str>,
    parts: &[(&str, &str)],
    after: &str,
    long: bool,
) {
    use composer_mentions::BoxAt;

    live_room_posts_readings(s);
    s.show_view_keyed("Rooms");
    composer_scene_names(s, long);
    s.model.source = alfonso_core::model::Source::Sample;
    let held = s.windows.scene().panes.room_list.held();
    let room = held.expect("the replayed room").to_string();
    if long {
        s.data.rooms.rows.get_mut(&room).unwrap().title =
            "SupercalifragilisticCartographySynchronizationAcrossTheNorthernPass".into();
    }
    let (feed, _) = s.data.sample_room_feed(&room);
    let member = feed
        .read
        .as_mut()
        .unwrap()
        .as_mut()
        .unwrap()
        .members
        .first_mut()
        .unwrap();
    member.agent = s.model.agents.first().map(|agent| agent.id.clone());
    if let Some(agent) = s.model.agents.first() {
        member.name = agent.name.clone();
    }
    let pane = s
        .windows
        .scene()
        .view
        .root
        .panes()
        .into_iter()
        .find(|(_, component)| *component == Component::Room)
        .expect("the Room pane")
        .0;
    panes::room_posts::quote_scene(s, &room, parts, after);
    composer_mentions::scene(s, BoxAt::Room { pane, room }, query);
}

/// The replayed room with a passage quoted over its message box.
pub(crate) fn room_quote_scene(s: &mut App) {
    room_composer_scene(
        s,
        None,
        &[(
            "",
            "The blue trail is open again. The ranger has replaced the old sign at the footbridge, but the path still narrows before the ridge.",
        )],
        "",
        false,
    );
}

/// [`room_quote_scene`] after the person, and then Junco, another member,
/// agreed with the room's first post, as the read after it shows them.
pub(crate) fn room_agreed_scene(s: &mut App) {
    use alfonso_core::wire::rooms::{Happening, Identity, RoomEvent};

    room_quote_scene(s);
    let room = s
        .windows
        .scene()
        .panes
        .room_list
        .held()
        .unwrap()
        .to_string();
    let junco = s.model.agents.get(1).map(|agent| agent.id.clone());
    let read = s
        .data
        .sample_room_feed(&room)
        .0
        .read
        .as_mut()
        .unwrap()
        .as_mut()
        .unwrap();
    let mut member = read.members[0].clone();
    member.identity.session = "junco".into();
    member.name = "Junco".into();
    member.agent = junco;
    read.members.push(member.clone());
    let first = read.events[0].clone();
    for (harness, session) in [
        ("ck-operator".to_string(), "operator".to_string()),
        (member.identity.harness, member.identity.session),
    ] {
        let seq = read.served + 1;
        read.events.push(RoomEvent {
            seq,
            send_id: None,
            at: first.at,
            author: Some(Identity { harness, session }.into()),
            written_on: None,
            what: Happening::Signal {
                kind: alfonso_core::panes::room::posting::AGREE.into(),
                target: Some(first.seq),
                note: None,
            },
            deliver: None,
        });
        read.served = seq;
    }
    *s.data.room_rows_version += 1;
}
