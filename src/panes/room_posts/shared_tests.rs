use super::*;
use alfonso_core::gate::Gate;
use alfonso_core::wire::{Op, rooms as wire};
use rune::Runtime;
use serde_json::{Value, json};
use subc_client_rs::CallError;

use crate::screen_tests::{click, rect_of, settle, top_of, window_of};
use crate::shared_room_scenes as scenes;

const POSTED: &str = "From desktop while offline";
const ROOM: &str = "rm_shared_release";
const POST: &str = include_str!(
    "../../../fixtures/shared-rooms-replies-v1/desktop-operator-v1/rooms-post-shared-sending.json"
);
const COMMITTED: &str = include_str!(
    "../../../fixtures/shared-rooms-replies-v1/desktop-operator-v1/rooms-read-shared-committed-a.json"
);
const DISMISS: &str = include_str!(
    "../../../fixtures/shared-rooms-replies-v1/desktop-operator-v1/rooms-dismiss-rejected-post.json"
);
const REPAIR: &str =
    include_str!("../../../fixtures/shared-rooms-replies-v1/room-repair-v1/kept-local.json");

fn vector(saved: &str) -> Value {
    serde_json::from_str(saved).unwrap()
}
fn result(value: &Value) -> Vec<u8> {
    json!({ "result": value }).to_string().into_bytes()
}

fn window(
    scene: fn(&mut App),
    reply: impl FnMut(Op) -> Result<Vec<u8>, CallError> + 'static,
) -> Runtime<App> {
    window_in((1280., 820.), scene, reply)
}

/// [`window`], `size` large.
fn window_in(
    size: (f32, f32),
    scene: fn(&mut App),
    reply: impl FnMut(Op) -> Result<Vec<u8>, CallError> + 'static,
) -> Runtime<App> {
    let mut rt = window_of(size);
    rt.update(move |s, _| {
        scene(s);
        s.model.source = alfonso_core::model::Source::Live;
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        s.room_calls = Some(Calls {
            sent: Vec::new(),
            reply: Box::new(reply),
            post_authorizations: Vec::new(),
        });
    });
    settle(&mut rt, 4);
    rt
}

fn count(rt: &Runtime<App>, text: &str) -> usize {
    rt.elements()
        .iter()
        .filter(|el| !el.exiting && el.text.as_deref() == Some(text))
        .count()
}

fn press(rt: &mut Runtime<App>, key: &str) {
    let rect = rect_of(rt, key).unwrap_or_else(|| panic!("missing control {key}"));
    click(rt, rect);
    settle(rt, 3);
}

fn no_call(_: Op) -> Result<Vec<u8>, CallError> {
    panic!("nothing should be sent")
}

const LIST_HUB: &str = "No main computer is set up yet. Shared rooms wait for one.";
const ROOM_HUB: &str =
    "This computer can’t reach your main computer. Shared rooms wait until it can.";

fn room_pane(rt: &Runtime<App>) -> u64 {
    rt.state
        .view_of(crate::state::FIRST)
        .root
        .panes()
        .into_iter()
        .find(|(_, part)| *part == Component::Room)
        .expect("Room pane")
        .0
}

#[test]
fn hub_list_sentence_sits_above_pending_creations_and_shows_for_an_empty_list() {
    let mut rt = window(scenes::hub_list, no_call);
    assert!(top_of(&rt, LIST_HUB).unwrap() < top_of(&rt, "Hub move plan").unwrap());
    assert!(count(&rt, "Waiting for your main computer") > 0);
    let mut blank = vector(scenes::HUB_LIST);
    let body = &mut blank["reply"]["result"];
    body["rooms"] = json!([]);
    body["pending"] = json!([]);
    rt.update(|s, _| {
        s.data
            .apply_room_list(wire::decode_list(&result(body)).unwrap())
    });
    settle(&mut rt, 3);
    assert!(top_of(&rt, LIST_HUB).unwrap() < top_of(&rt, "No rooms yet").unwrap());
    rt.update(|s, _| {
        s.data.apply_room_list(wire::ListUpdate {
            rooms: alfonso_core::wire::snapshot::Update::Failed("unavailable".into()),
            pending: None,
            hub: None,
        })
    });
    settle(&mut rt, 3);
    assert_eq!(
        count(&rt, LIST_HUB),
        1,
        "a failed list read must not clear the sentence"
    );
    body.as_object_mut().unwrap().remove("hub");
    rt.update(|s, _| {
        s.data
            .apply_room_list(wire::decode_list(&result(body)).unwrap())
    });
    settle(&mut rt, 3);
    assert_eq!(count(&rt, LIST_HUB), 0);
}

#[test]
fn hub_local_room_does_not_inherit_the_lists_outage() {
    const LOCAL: &str = "rm_local_hub_state";
    let mut rt = window(
        |s| {
            scenes::hub_list(s);
            crate::dialog::room::scenes::seed(s, LOCAL, 1, 3, true);
            scenes::read(s, scenes::HUB_READ);
        },
        no_call,
    );
    assert_eq!(count(&rt, LIST_HUB), 1);
    assert_eq!(count(&rt, ROOM_HUB), 1);
    let pane = room_pane(&rt);
    rt.update(|s, _| {
        s.windows.first_mut().panes.room_list.pick(LOCAL.into());
        s.data.begin_room_send(
            Op::CoreRoomPost,
            json!({
                "roomId": LOCAL, "sendId": "local-post", "text": "Local note"
            }),
        );
    });
    settle(&mut rt, 4);
    assert!(rect_of(&rt, &box_key(pane)).is_some());
    assert_eq!(
        count(&rt, LIST_HUB),
        1,
        "the local room must not repeat the list's outage"
    );
    assert_eq!(count(&rt, ROOM_HUB), 0);
    assert_eq!(count(&rt, "Sending…"), 1);
    assert_eq!(
        count(&rt, "Waiting for your main computer"),
        1,
        "only the list's pending create waits"
    );
}

#[test]
fn hub_sentence_sits_directly_above_the_box_and_one_press_sends_once() {
    let mut rt = window(scenes::hub_room, |op| {
        assert_eq!(op, Op::CoreRoomPost);
        Ok(vector(POST)["reply"].to_string().into_bytes())
    });
    let pane = room_pane(&rt);
    let box_top = rect_of(&rt, &box_key(pane)).unwrap()[1];
    assert!(top_of(&rt, ROOM_HUB).unwrap() < box_top);
    assert_eq!(count(&rt, "Waiting for your main computer"), 2);
    let words = "The review notes are ready";
    press(&mut rt, &words_key(pane, ROOM));
    rt.key(rune::KeyEvent {
        key: rune::Key::Text(words.into()),
        mods: rune::Mods::default(),
    });
    rt.frame(0.);
    assert_eq!(mention_field(&rt.state, ROOM).unwrap().text, words);
    let _ = crate::gate::take_authorized();
    crate::screen_tests::physical_return(&mut rt);
    settle(&mut rt, 4);
    let sends = rt.state.room_calls.as_ref().unwrap();
    assert_eq!(sends.post_authorizations, [posting::post(ROOM, words)]);
    assert_eq!(sends.sent.len(), 1, "one press admitted exactly one post");
    assert_eq!(crate::gate::take_authorized(), [posting::post(ROOM, words)]);
    assert_eq!(count(&rt, "Waiting for your main computer"), 3);
    assert_eq!(count(&rt, ROOM_HUB), 1);
}

#[test]
fn hub_room_dialog_reads_the_same_sentence_above_its_box() {
    let rt = window(scenes::hub_dialog, no_call);
    let box_top = rect_of(&rt, &box_key(crate::dialog::room::PANE)).unwrap()[1];
    assert_eq!(count(&rt, ROOM_HUB), 1);
    assert!(top_of(&rt, ROOM_HUB).unwrap() < box_top);
}

#[test]
fn shared_post_draws_once_as_it_moves_from_pending_to_events_in_either_receipt_order() {
    let wire = vector(POST);
    let mut clean = vector(scenes::OFFLINE);
    clean["reply"]["result"]
        .as_object_mut()
        .unwrap()
        .remove("pending");
    for receipt_first in [true, false] {
        let mut rt = window(scenes::sending, no_call);
        rt.update(|s, _| {
            scenes::read(s, &clean.to_string());
            s.data
                .begin_room_send(Op::CoreRoomPost, wire["request"]["params"].clone());
            *s.data.room_rows_version += 1;
            if receipt_first {
                s.data.finish_room_send(
                    ROOM,
                    "desk-offline",
                    wire::post_outcome(
                        Op::CoreRoomPost,
                        Ok(wire["reply"].to_string().into_bytes()),
                    ),
                );
            }
        });
        settle(&mut rt, 3);
        assert_eq!(count(&rt, POSTED), 1);
        rt.update(|s, _| {
            scenes::read(s, scenes::OFFLINE);
            if !receipt_first {
                s.data.finish_room_send(
                    ROOM,
                    "desk-offline",
                    wire::post_outcome(
                        Op::CoreRoomPost,
                        Ok(wire["reply"].to_string().into_bytes()),
                    ),
                );
            }
        });
        settle(&mut rt, 3);
        assert_eq!(
            count(&rt, POSTED),
            1,
            "pending and receipt must draw just one post"
        );
        assert!(top_of(&rt, "Sending…").is_some());
        rt.update(|s, _| {
            scenes::read(s, COMMITTED);
        });
        settle(&mut rt, 3);
        assert_eq!(
            count(&rt, POSTED),
            1,
            "the posted event moved into place only once"
        );
        assert!(top_of(&rt, "Sending…").is_none());
    }
}

#[test]
fn an_echoed_event_id_replaces_the_provisional_post_even_without_send_id() {
    let mut rt = window(scenes::sending, no_call);
    rt.update(|s, _| {
        let mut clean = vector(scenes::OFFLINE);
        clean["reply"]["result"]
            .as_object_mut()
            .unwrap()
            .remove("pending");
        scenes::read(s, &clean.to_string());
        let wire = vector(POST);
        s.data
            .begin_room_send(Op::CoreRoomPost, wire["request"]["params"].clone());
        s.data.finish_room_send(
            ROOM,
            "desk-offline",
            wire::post_outcome(Op::CoreRoomPost, Ok(wire["reply"].to_string().into_bytes())),
        );
        *s.data.room_rows_version += 1;
    });
    settle(&mut rt, 3);
    assert_eq!(count(&rt, POSTED), 1);
    rt.update(|s, _| {
        let mut committed = vector(COMMITTED);
        committed["reply"]["result"]["events"][1]["body"]
            .as_object_mut()
            .unwrap()
            .remove("sendId");
        scenes::read(s, &committed.to_string());
    });
    settle(&mut rt, 3);
    assert_eq!(
        count(&rt, POSTED),
        1,
        "the receipt and its event must not draw two posts"
    );
}

#[test]
fn a_new_receipt_state_still_draws_sending() {
    let mut rt = window(scenes::sending, no_call);
    rt.update(|s, _| {
        let mut clean = vector(scenes::OFFLINE);
        clean["reply"]["result"]
            .as_object_mut()
            .unwrap()
            .remove("pending");
        scenes::read(s, &clean.to_string());
        let mut wire = vector(POST);
        wire["reply"]["result"]["state"] = json!("awaiting_hub");
        s.data
            .begin_room_send(Op::CoreRoomPost, wire["request"]["params"].clone());
        s.data.finish_room_send(
            ROOM,
            "desk-offline",
            wire::post_outcome(Op::CoreRoomPost, Ok(wire["reply"].to_string().into_bytes())),
        );
        *s.data.room_rows_version += 1;
    });
    settle(&mut rt, 3);
    assert!(
        top_of(&rt, "Sending…").is_some(),
        "an unknown receipt state is still on its way"
    );
    assert!(top_of(&rt, "Couldn't be sent").is_none());
}

#[test]
fn edit_keeps_the_draft_and_only_dismisses_delete_stays_removed_after_an_old_read() {
    for edit in [true, false] {
        let mut rt = window(scenes::rejected, |op| {
            assert_eq!(
                op,
                Op::CoreRoomDismissRejected,
                "the control must not send a post"
            );
            Ok(vector(DISMISS)["reply"].to_string().into_bytes())
        });
        let pane = rt.state.room_posts_shown(crate::state::FIRST)[0];
        let edit_key = format!("room-post-edit-{pane}-refused-post");
        let delete_key = format!("room-post-remove-{pane}-refused-post");
        assert!(rect_of(&rt, &edit_key).is_some());
        assert!(rect_of(&rt, &delete_key).is_some());
        rt.update(|s, _| {
            super::send::edit(s, ROOM, |draft| draft.insert("Keep this draft"));
        });
        settle(&mut rt, 3);
        press(&mut rt, if edit { &edit_key } else { &delete_key });
        assert_eq!(rt.state.room_calls.as_ref().unwrap().sent.len(), 1);
        let expected = if edit {
            "Keep this draft\nRate-limited operator post"
        } else {
            "Keep this draft"
        };
        assert_eq!(
            rt.state.panes.room_posts.drafts.of(ROOM).unwrap().text,
            expected
        );
        rt.update(|s, _| {
            scenes::read(s, scenes::REJECTED);
        });
        settle(&mut rt, 3);
        assert!(
            rect_of(&rt, &delete_key).is_none(),
            "an old pending snapshot must not resurrect the dismissed post"
        );
        if !edit {
            assert!(
                top_of(&rt, "Rate-limited operator post").is_none(),
                "Delete must remove the post, not just its controls"
            );
        }
        assert_eq!(
            rt.state.room_calls.as_ref().unwrap().sent.len(),
            1,
            "redrawing a refused row must not send anything"
        );
    }
}

#[test]
fn repair_sends_nothing_before_confirmation_then_one_request_and_takes_no_text() {
    let mut rt = window(scenes::damaged, |op| {
        assert_eq!(op, Op::CoreRoomRepair);
        Ok(result(&vector(REPAIR)["reply"]))
    });
    let pane = rt.state.room_posts_shown(crate::state::FIRST)[0];
    assert!(
        rect_of(&rt, &words_key(pane, "rm_damaged_owner")).is_none(),
        "damage turns off the message box"
    );
    press(&mut rt, &format!("room-ask-repair-{pane}"));
    assert!(
        rt.state.room_calls.as_ref().unwrap().sent.is_empty(),
        "opening Repair's question must send nothing"
    );
    assert!(top_of(&rt, rules::shared::REPAIR_QUESTION).is_some());
    press(&mut rt, &format!("room-confirm-repair-{pane}"));
    let sent = &rt.state.room_calls.as_ref().unwrap().sent;
    assert_eq!(sent.len(), 1);
    assert_eq!(
        serde_json::from_slice::<Value>(&sent[0].1).unwrap(),
        vector(REPAIR)["request"]
    );
    assert!(top_of(&rt, "Repaired. This room now lives only on this computer.").is_some());
}

#[test]
fn repair_and_delete_are_read_only_while_a_script_drives_the_window() {
    let mut rt = window(scenes::damaged, no_call);
    rt.update(|s, _| s.windows.first_mut().gate.look_only());
    let pane = rt.state.room_posts_shown(crate::state::FIRST)[0];
    press(&mut rt, &format!("room-ask-repair-{pane}"));
    press(&mut rt, &format!("room-confirm-repair-{pane}"));
    rt.update(|s, _| scenes::rejected(s));
    settle(&mut rt, 3);
    let pane = rt.state.room_posts_shown(crate::state::FIRST)[0];
    press(&mut rt, &format!("room-post-remove-{pane}-refused-post"));
    assert!(rt.state.room_calls.as_ref().unwrap().sent.is_empty());
}

mod checks;
mod tab;
