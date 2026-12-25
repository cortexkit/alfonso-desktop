//! Recorded room replies for screenshots and window tests. These scenes fill
//! the same read state as the live driver and never press a write control.

use alfonso_core::wire::rooms;
use serde_json::{Value, json};

use crate::{App, Component, pane_alone};

pub(crate) const OFFLINE: &str = include_str!(
    "../fixtures/shared-rooms-replies-v1/desktop-operator-v1/rooms-read-shared-offline.json"
);
pub(crate) const REJECTED: &str = include_str!(
    "../fixtures/shared-rooms-replies-v1/desktop-operator-v1/rooms-read-rejected-post.json"
);
pub(crate) const DAMAGED: &str =
    include_str!("../fixtures/shared-rooms-replies-v1/room-repair-v1/gapped-read.json");
const DAMAGE_LIST: &str =
    include_str!("../fixtures/shared-rooms-replies-v1/room-repair-v1/gapped-list.json");
const CREATING: &str = include_str!(
    "../fixtures/shared-rooms-replies-v1/rooms-operator-v1/lifecycle/list-create-sending.json"
);
const CREATE_REFUSED: &str = include_str!(
    "../fixtures/shared-rooms-replies-v1/rooms-operator-v1/lifecycle/list-create-rejected.json"
);
const MEMBERSHIP_REFUSED: &str = include_str!(
    "../fixtures/shared-rooms-replies-v1/rooms-operator-v1/lifecycle/read-lifecycle-rejected.json"
);
pub(crate) const HUB_LIST: &str =
    include_str!("../fixtures/rooms-operator-hub-v1/not_set_up-list.json");
pub(crate) const HUB_READ: &str =
    include_str!("../fixtures/rooms-operator-hub-v1/unreachable-read.json");
#[cfg(test)]
pub(crate) const HUB_HEALTHY: &str =
    include_str!("../fixtures/rooms-operator-hub-v1/healthy-read.json");
const HUB_MOVING: &str = include_str!("../fixtures/rooms-operator-hub-v1/moving-read.json");
const HUB_UNKNOWN: &str =
    include_str!("../fixtures/rooms-operator-hub-v1/unknown-state-fixture.json");

fn sample(text: &str) -> Value {
    serde_json::from_str(text).expect("pinned room exchange")
}

fn read_body(vector: &Value) -> &Value {
    vector["reply"].get("result").unwrap_or(&vector["reply"])
}

fn wrap(body: &Value) -> Vec<u8> {
    serde_json::to_vec(&json!({ "result": body })).unwrap()
}

fn list(s: &mut App, body: &Value) {
    s.data
        .apply_room_list(rooms::decode_list(&wrap(body)).expect("pinned room list"));
}

pub(crate) fn read(s: &mut App, saved: &str) -> String {
    let vector = sample(saved);
    let reply = read_body(&vector);
    let snapshot = &reply["snapshot"];
    let id = snapshot["room"]["roomId"]
        .as_str()
        .expect("pinned room id")
        .to_owned();
    if !s.data.rooms.rows.contains_key(&id) {
        let mut row = json!({
            "room": snapshot["room"],
            "headSeq": snapshot["headSeq"],
            "canPost": reply["canPost"],
            "unreadCount": 0,
        });
        if let Some(fault) = snapshot["room"].get("hubFault") {
            row["hubFault"] = fault.clone();
        }
        list(s, &json!({ "rooms": [row] }));
    }
    let room = s.data.rooms.rows[&id].clone();
    let (feed, writes) = s.data.sample_room_feed(&id);
    if feed.room.as_deref() != Some(&id) {
        feed.begin_follow(writes, &room);
    }
    feed.apply_detail(
        writes,
        &id,
        Ok(rooms::decode_detail(&wrap(reply)).expect("pinned room read")),
        None,
    );
    *s.data.room_rows_version += 1;
    s.windows.scene_mut().panes.room_list.pick(id.clone());
    id
}

pub fn sending(s: &mut App) {
    read(s, OFFLINE);
    pane_alone(s, Component::Room);
}
pub fn rejected(s: &mut App) {
    read(s, REJECTED);
    pane_alone(s, Component::Room);
}

pub fn removal_failed(s: &mut App) {
    let room = read(s, REJECTED);
    let key = rooms::Dismissal::new(&room, Some("refused-post")).unwrap();
    s.data.room_dismissals.begin(&key);
    s.data.finish_room_dismissal(
        &key,
        Err(alfonso_core::panes::room::posting::NOT_CONNECTED.into()),
    );
    pane_alone(s, Component::Room);
}

pub fn creating(s: &mut App) {
    list(s, read_body(&sample(CREATING)));
    s.windows
        .scene_mut()
        .panes
        .room_list
        .pick("<empty-room-id>".into());
    s.show_view_keyed("Rooms");
}

pub fn creation_refused(s: &mut App) {
    list(s, read_body(&sample(CREATE_REFUSED)));
    s.show_view_keyed("Rooms");
}

pub fn membership_refused(s: &mut App) {
    read(s, MEMBERSHIP_REFUSED);
    s.show_view_keyed("Rooms");
}

pub fn damaged(s: &mut App) {
    list(s, read_body(&sample(DAMAGE_LIST)));
    read(s, DAMAGED);
    s.show_view_keyed("Rooms");
}

pub fn repair_question(s: &mut App) {
    damaged(s);
    crate::panes::room_posts::scene_repair_question(s, "rm_damaged_owner");
}

fn repair_outcome(s: &mut App, text: &str) {
    damaged(s);
    let exchange = sample(text);
    let result = if let Some(error) = exchange.get("error") {
        Err(subc_client_rs::CallError::Module(
            serde_json::from_value(error.clone()).unwrap(),
        ))
    } else {
        Ok(wrap(read_body(&exchange)))
    };
    // A scene presents the answer in the sample room, without making a call.
    let room = "rm_damaged_owner";
    assert!(
        s.data
            .update_room_feed(room, |feed, writes| writes.begin_repair(feed, room))
    );
    s.data
        .finish_room_repair(room, rooms::repair_outcome(result));
}

pub fn repaired(s: &mut App) {
    repair_outcome(
        s,
        include_str!("../fixtures/shared-rooms-replies-v1/room-repair-v1/kept-local.json"),
    );
}
pub fn rebuilding(s: &mut App) {
    repair_outcome(
        s,
        include_str!("../fixtures/shared-rooms-replies-v1/room-repair-v1/rebuilding-copy.json"),
    );
}
pub fn healthy(s: &mut App) {
    repair_outcome(
        s,
        include_str!("../fixtures/shared-rooms-replies-v1/room-repair-v1/healthy-refusal.json"),
    );
}
pub fn in_progress(s: &mut App) {
    repair_outcome(
        s,
        include_str!("../fixtures/shared-rooms-replies-v1/room-repair-v1/in-progress.json"),
    );
}

pub fn inviting(s: &mut App) {
    let room = read(s, MEMBERSHIP_REFUSED);
    let saved = sample(include_str!(
        "../fixtures/shared-rooms-replies-v1/rooms-operator-v1/lifecycle/invite.json"
    ));
    let op = alfonso_core::wire::Op::CoreRoomInvite;
    let mut reply = saved["reply"].clone();
    reply["roomId"] = json!(room);
    let params = rooms::keyed_invite_params(&room, "Scout", "inviting-scout");
    let id = s.data.begin_room_send(op, params.clone());
    s.data.finish_room_mutation(
        op,
        &id,
        &room,
        String::new(),
        rooms::mutation_outcome(op, &params, Ok(wrap(&reply))),
    );
    s.show_view_keyed("Rooms");
}

pub fn long(s: &mut App) {
    let long = "AnUnusuallyLongUnbrokenNameThatMustNotPushTheRoomControlsOutsideThePane";
    let mut creation = sample(CREATE_REFUSED);
    creation["reply"]["pending"][0]["title"] = json!(long);
    let mut refusal = sample(MEMBERSHIP_REFUSED);
    refusal["reply"]["pending"][0]["invitee"]["displayName"] = json!(long);
    refusal["reply"]["snapshot"]["room"]["title"] = json!(long);
    let room = read(s, &refusal.to_string());
    let selected = s.data.rooms.rows[&room].clone();
    list(s, &creation["reply"]);
    s.data.rooms.rows.insert(room.clone(), selected);
    let key = rooms::Dismissal::new(&room, Some("invite-refused")).unwrap();
    s.data.room_dismissals.begin(&key);
    s.data.finish_room_dismissal(
        &key,
        Err(alfonso_core::panes::room::posting::NOT_CONNECTED.into()),
    );
    s.show_view_keyed("Rooms");
}

pub fn hub_list(s: &mut App) {
    let saved = sample(HUB_LIST);
    let mut body = read_body(&saved).clone();
    body["rooms"][0]["room"]["title"] = json!("Local rehearsal notes");
    list(s, &body);
    s.windows
        .scene_mut()
        .panes
        .room_list
        .pick(body["pending"][0]["roomId"].as_str().unwrap().into());
    s.show_view_keyed("Rooms");
}

fn hub_posts(s: &mut App, saved: &str) -> String {
    let mut saved = sample(saved);
    let body = &mut saved["reply"]["result"];
    body["snapshot"]["members"][0]["displayName"] = json!("Rowan");
    let room = body["snapshot"]["room"]["roomId"].clone();
    let mut second = body["pending"][0].clone();
    second["eventId"] = json!("second-waiting-post");
    second["sendId"] = json!("second-waiting-send");
    second["text"] = json!("I’ll bring the release notes to the review.");
    body["pending"].as_array_mut().unwrap().push(second);
    body["events"].as_array_mut().unwrap().push(json!({
        "seq": 2, "roomId": room, "kind": "post", "createdAt": 1800000000000_i64,
        "author": { "harness": "ck-operator", "sessionId": "operator" },
        "body": { "text": "I put the checklist by the door." }
    }));
    body["servedSeq"] = json!(2);
    body["snapshot"]["headSeq"] = json!(2);
    let id = read(s, &saved.to_string());
    s.data.rooms.rows.get_mut(&id).unwrap().member_count = Some(1);
    id
}

pub fn hub_room(s: &mut App) {
    hub_posts(s, HUB_READ);
    s.show_view_keyed("Rooms");
}

pub fn hub_moving(s: &mut App) {
    let mut saved = sample(HUB_MOVING);
    saved["reply"]["result"]["pending"]
        .as_array_mut()
        .unwrap()
        .push(json!({
            "eventId": "waiting-invitation", "kind": "invite", "createdAt": 1800000000000_i64,
            "state": "sending", "waiting": "moving", "invitee": {"displayName": "Wren"}
        }));
    hub_posts(s, &saved.to_string());
    s.show_view_keyed("Rooms");
}

pub fn hub_unknown(s: &mut App) {
    let mut saved = sample(HUB_UNKNOWN);
    saved["reply"]["result"]["snapshot"]["members"][0]["displayName"] = json!("Rowan");
    let mut rooms = read_body(&sample(HUB_LIST)).clone();
    rooms["hub"] = read_body(&saved)["hub"].clone();
    rooms["pending"][0]["waiting"] = rooms["hub"]["state"].clone();
    rooms["rooms"][0]["room"]["title"] = json!("Local rehearsal notes");
    list(s, &rooms);
    read(s, &saved.to_string());
    s.show_view_keyed("Rooms");
}

pub fn hub_dialog(s: &mut App) {
    if let Some(agent) = s.model.agents.first() {
        s.show_alone(agent.id.clone());
    }
    let room = hub_posts(s, HUB_READ);
    crate::dialog::room::scenes::stage(s, &room, None, None, None);
}
