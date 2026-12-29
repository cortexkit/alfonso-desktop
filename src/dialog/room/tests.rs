use alfonso_core::{gate::Gate, panes::room::posting, wire::Op};
use rune::{Key, KeyEvent, Mods, Runtime};
use serde_json::{Value, json};

use super::{PANE, SURFACE, Woke, open, opened, scenes};
use crate::{
    App,
    panes::room_posts as posts,
    screen_tests::{click, rect_of, window_of},
};
use scenes::{LONG, SHORT};

fn wait(rt: &mut Runtime<App>, what: &str, shown: impl Fn(&Runtime<App>) -> bool) {
    for _ in 0..20 {
        if shown(rt) {
            return;
        }
        rt.frame(0.);
    }
    assert!(shown(rt), "did not reach {what}");
}

fn key(rt: &mut Runtime<App>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    rt.frame(0.);
}

fn text(rt: &Runtime<App>, needle: &str) -> bool {
    rt.elements().iter().any(|e| {
        !e.exiting && e.visible[3] > 1. && e.text.as_ref().is_some_and(|t| t.contains(needle))
    })
}

fn visible(rt: &Runtime<App>, key: &str) -> bool {
    rt.elements()
        .iter()
        .any(|e| !e.exiting && e.visible[3] > 1. && e.key.as_deref() == Some(key))
}

fn ring(rt: &Runtime<App>, seq: u64) -> bool {
    let label = format!("Opened post {seq}");
    rt.elements()
        .iter()
        .any(|e| !e.exiting && e.visible[3] > 1. && e.label.as_deref() == Some(label.as_str()))
}

fn key_in(rt: &Runtime<App>, scope: &str) -> bool {
    let Some([x, y, w, h]) = rect_of(rt, scope) else {
        return false;
    };
    rt.elements().iter().any(|element| {
        let [left, top, _, _] = element.rect;
        element.focused && !element.exiting && left >= x && top >= y && left < x + w && top < y + h
    })
}

fn prepare(rt: &mut Runtime<App>, room: &'static str, first: u64, last: u64, at: Option<u64>) {
    rt.update(move |s, tx| {
        scenes::seed(s, room, first, last, true);
        open(s, room, at, None, None, tx);
    });
}

#[test]
fn room_dialog_lands_on_a_held_post_and_only_rings_it_until_the_reader_moves() {
    let mut rt = window_of((1000., 700.));
    rt.update(|s, tx| {
        scenes::seed(s, LONG, 1, 96, true);
        let woke = Woke {
            line: "Woke Clio at 09:20".into(),
        };
        open(s, LONG, Some(44), Some(woke), None, tx);
    });
    wait(&mut rt, "post 44 ringed and in sight", |rt| {
        ring(rt, 44) && visible(rt, "room-number-44")
    });
    assert!(text(&rt, "Woke Clio at "));
    assert!(text(&rt, "Channel · 11 members"));
    let before = posts::scroll_position(&rt.state, PANE).unwrap();
    key(&mut rt, Key::Down);
    wait(&mut rt, "a later scroll position", |rt| {
        posts::scroll_position(&rt.state, PANE).unwrap() > before
    });
    assert!(
        visible(&rt, "room-number-44"),
        "the marked row left the viewport, so its ring cannot be checked"
    );
    assert!(
        !ring(&rt, 44),
        "the opened post stayed ringed after the reader moved"
    );
}

fn wire_post(room: &str, seq: u64, agent: (&str, &str), words: &str, send_id: &Value) -> Value {
    json!({
        "seq": seq, "roomId": room, "kind": "post",
        "author": { "harness": agent.0, "sessionId": agent.1 },
        "createdAt": 1_800_000_000_000_i64,
        "body": { "text": words, "sendId": send_id }
    })
}

fn older_calls(
    mut pages: impl Iterator<Item = std::ops::RangeInclusive<u64>> + 'static,
    omit: Option<u64>,
) -> posts::Calls {
    posts::Calls {
        post_authorizations: Vec::new(),
        sent: Vec::new(),
        reply: Box::new(move |op| {
            assert_eq!(op, Op::CoreRoomRead);
            let page = pages
                .next()
                .expect("one recorded reply for each older page");
            let through = *page.end();
            let events: Vec<_> = page
                .filter(|seq| Some(*seq) != omit)
                .map(|seq| {
                    wire_post(
                        LONG,
                        seq,
                        ("opencode", "scout"),
                        &format!("Read from the earlier page: {seq}"),
                        &Value::Null,
                    )
                })
                .collect();
            Ok(
                json!({ "result": { "events": events, "servedSeq": through, "canPost": true } })
                    .to_string()
                    .into_bytes(),
            )
        }),
    }
}

#[test]
fn room_dialog_reads_older_pages_to_land_on_the_requested_post() {
    let mut rt = window_of((1000., 700.));
    rt.update(|s, _| s.room_older_calls = Some(older_calls([61..=110, 11..=60].into_iter(), None)));
    prepare(&mut rt, LONG, 111, 130, Some(52));
    wait(&mut rt, "post 52 ringed after older-page reads", |rt| {
        ring(rt, 52) && visible(rt, "room-number-52")
    });
    let calls = &rt.state.room_older_calls.as_ref().unwrap().sent;
    let since = calls
        .iter()
        .map(|(op, request)| {
            assert_eq!(*op, Op::CoreRoomRead);
            let params = &serde_json::from_slice::<Value>(request).unwrap()["params"];
            assert_eq!(params["roomId"], LONG);
            params["sinceSeq"].as_u64().unwrap()
        })
        .collect::<Vec<_>>();
    assert_eq!(since, [60, 10]);
}

/// A link to an old post goes on by itself after a page that failed: the
/// window wakes for the next try, though nothing else happens in it.
#[test]
fn room_dialog_reads_on_after_an_older_page_failed() {
    let mut rt = window_of((1000., 700.));
    let mut calls = older_calls([61..=110, 11..=60].into_iter(), None);
    let mut pages = calls.reply;
    let mut answers = false;
    calls.reply = Box::new(move |op| {
        if std::mem::replace(&mut answers, true) {
            return pages(op);
        }
        let refusal = json!({ "code": "store_error", "message": "no" });
        Err(subc_client_rs::CallError::Module(
            serde_json::from_value(refusal).unwrap(),
        ))
    });
    rt.update(|s, _| s.room_older_calls = Some(calls));
    prepare(&mut rt, LONG, 111, 130, Some(52));
    let sent = |rt: &Runtime<App>| rt.state.room_older_calls.as_ref().unwrap().sent.len();
    wait(&mut rt, "the page that failed", |rt| sent(rt) == 1);
    rt.frame(0.);
    assert_eq!(sent(&rt), 1, "the next try waits");
    let due = rt.wake_deadline().expect("a wake for the next try");
    assert!(due - rt.state.gate_clock <= 1., "within a second");
    std::thread::sleep(std::time::Duration::from_millis(1010));
    wait(&mut rt, "post 52 ringed after the next try", |rt| {
        ring(rt, 52) && visible(rt, "room-number-52")
    });
    assert_eq!(sent(&rt), 3);
}

#[test]
fn room_dialog_says_when_a_post_cannot_be_found_after_paging() {
    let mut rt = window_of((1000., 700.));
    rt.update(|s, _| s.room_older_calls = Some(older_calls(std::iter::once(1..=20), Some(4))));
    prepare(&mut rt, LONG, 21, 40, Some(4));
    wait(&mut rt, "the missing post notice", |rt| {
        text(rt, "#4 isn’t a post in this room.")
    });
    assert_eq!(rt.state.room_older_calls.as_ref().unwrap().sent.len(), 1);
    assert!(!ring(&rt, 4));
}

#[test]
fn room_dialog_without_a_post_opens_at_the_newest() {
    let mut rt = window_of((900., 700.));
    prepare(&mut rt, LONG, 1, 66, None);
    wait(&mut rt, "the newest post", |rt| {
        visible(rt, "room-number-66")
    });
    assert!(!visible(&rt, "room-number-1"));
    assert!(!ring(&rt, 66));
}

#[test]
fn room_dialog_does_not_change_the_rooms_place_pick() {
    let mut rt = window_of((1000., 700.));
    rt.update(|s, tx| {
        scenes::seed(s, SHORT, 1, 3, true);
        scenes::seed(s, LONG, 1, 50, true);
        s.show_view_keyed("Rooms");
        s.windows.first_mut().panes.room_list.pick(SHORT.into());
        open(s, LONG, Some(20), None, None, tx);
    });
    wait(&mut rt, "another room at its post", |rt| ring(rt, 20));
    assert_eq!(
        rt.state.windows.first().panes.room_list.held(),
        Some(SHORT),
        "opening the dialog changed the Rooms place's picked room"
    );
    assert!(text(&rt, "Friday rehearsal"));
    assert!(text(&rt, "Rehearsal notes: the gallery and the programme"));
}

fn pick_rooms_view(rt: &mut Runtime<App>, id: &'static str, count: u64) -> u64 {
    rt.update(move |s, _| {
        scenes::seed(s, id, 1, count, true);
        s.model.source = alfonso_core::model::Source::Live;
        s.show_view_keyed("Rooms");
        s.windows.first_mut().panes.room_list.pick(id.into());
    });
    wait(rt, "the picked room pane", |rt| {
        rt.state
            .room_posts_shown(crate::state::FIRST)
            .first()
            .is_some_and(|pane| rect_of(rt, &posts::box_key(*pane)).is_some())
    });
    rt.state.room_posts_shown(crate::state::FIRST)[0]
}

#[test]
fn room_dialog_and_place_share_the_draft_but_keep_their_own_scroll_and_keyboard() {
    let mut rt = window_of((1150., 750.));
    let place = pick_rooms_view(&mut rt, LONG, 75);
    wait(&mut rt, "the newest post in the place", |rt| {
        visible(rt, "room-number-75")
    });
    rt.update(move |_, tx| tx.focus(posts::words_key(place, LONG), false));
    wait(&mut rt, "the place's message box focus", |rt| {
        key_in(rt, &posts::box_key(place))
    });
    key(&mut rt, Key::Text("A shared draft".into()));
    let before = posts::scroll_position(&rt.state, place).unwrap();
    rt.update(|s, tx| open(s, LONG, Some(23), None, None, tx));
    wait(&mut rt, "the dialog at a different scroll position", |rt| {
        ring(rt, 23)
    });
    assert_eq!(
        posts::scroll_position(&rt.state, place),
        Some(before),
        "opening the dialog scrolled the place"
    );
    assert_ne!(posts::scroll_position(&rt.state, PANE), Some(before));
    key(&mut rt, Key::Text("r".into()));
    wait(&mut rt, "the dialog's message box focus", |rt| {
        key_in(rt, &posts::box_key(PANE))
    });
    key(&mut rt, Key::Text(" continued".into()));
    assert_eq!(
        posts::mention_field(&rt.state, LONG).unwrap().text,
        "A shared draft continued"
    );
    key(&mut rt, Key::Escape);
    wait(&mut rt, "focus back on the dialog", |rt| {
        opened(&rt.state, crate::state::FIRST).is_some()
            && rt
                .elements()
                .iter()
                .any(|e| e.focused && e.key.as_deref() == Some(SURFACE))
    });
    key(&mut rt, Key::Escape);
    wait(&mut rt, "the place's message box focus restored", |rt| {
        opened(&rt.state, crate::state::FIRST).is_none() && key_in(rt, &posts::box_key(place))
    });
    assert_eq!(posts::scroll_position(&rt.state, place), Some(before));
    assert_eq!(
        posts::mention_field(&rt.state, LONG).unwrap().text,
        "A shared draft continued"
    );
}

fn send_calls(words: &'static str) -> posts::Calls {
    posts::Calls {
        sent: Vec::new(),
        post_authorizations: Vec::new(),
        reply: Box::new(move |op| {
            assert_eq!(op, Op::CoreRoomPost);
            let event = wire_post(SHORT, 4, ("ck-operator", "operator"), words, &Value::Null);
            Ok(json!({ "result": { "ok": true, "events": [event] } })
                .to_string()
                .into_bytes())
        }),
    }
}

fn type_post(rt: &mut Runtime<App>, words: &str) {
    key(rt, Key::Text("r".into()));
    wait(rt, "the room dialog's message box", |rt| {
        key_in(rt, &posts::box_key(PANE))
    });
    key(rt, Key::Text(words.into()));
    crate::screen_tests::physical_return(rt);
}

#[test]
fn room_dialog_post_uses_the_pane_gate_operation_once_and_appears_in_both_hosts() {
    let mut rt = window_of((1150., 750.));
    pick_rooms_view(&mut rt, SHORT, 3);
    let words = "The door sign is ready";
    rt.update(move |s, tx| {
        s.room_calls = Some(send_calls(words));
        *s.windows.get_mut(tx.window_key()).gate = Gate::settled(crate::gate::now(s));
        open(s, SHORT, None, None, None, tx);
    });
    wait(&mut rt, "the post box on the dialog", |rt| {
        rect_of(rt, &posts::box_key(PANE)).is_some()
    });
    let _ = crate::gate::take_authorized();
    type_post(&mut rt, words);
    wait(&mut rt, "the posted words in both hosts", |rt| {
        rt.elements()
            .iter()
            .filter(|e| !e.exiting && e.visible[3] > 1. && e.text.as_deref() == Some(words))
            .count()
            == 2
    });
    rt.repeat_key(KeyEvent {
        key: Key::Enter,
        mods: Mods::default(),
    });
    rt.frame(0.);
    let calls = rt.state.room_calls.as_ref().unwrap();
    assert_eq!(
        calls.post_authorizations,
        [posting::post(SHORT, words)],
        "the dialog asked the gate for a different operation"
    );
    assert_eq!(
        calls.sent.len(),
        1,
        "one dialog press did not send exactly once"
    );
    assert_eq!(calls.sent[0].0, Op::CoreRoomPost);
    assert_eq!(
        crate::gate::take_authorized(),
        [posting::post(SHORT, words)]
    );
    let request: Value = serde_json::from_slice(&calls.sent[0].1).unwrap();
    assert_eq!(request["params"]["roomId"], SHORT);
    assert_eq!(request["params"]["text"], words);
}

#[test]
fn room_dialog_writes_to_its_room_not_the_rooms_place_pick() {
    let mut rt = window_of((1000., 700.));
    pick_rooms_view(&mut rt, LONG, 3);
    rt.update(|s, tx| {
        scenes::seed(s, SHORT, 1, 3, true);
        s.room_calls = Some(send_calls("For the short room only"));
        *s.windows.get_mut(tx.window_key()).gate = Gate::settled(crate::gate::now(s));
        open(s, SHORT, None, None, None, tx);
    });
    wait(&mut rt, "the other room's post box", |rt| {
        rect_of(rt, &posts::box_key(PANE)).is_some()
    });
    type_post(&mut rt, "For the short room only");
    wait(&mut rt, "the sent room post", |rt| {
        text(rt, "For the short room only")
    });
    let calls = rt.state.room_calls.as_ref().unwrap();
    assert_eq!(
        calls.post_authorizations,
        [posting::post(SHORT, "For the short room only")]
    );
    assert_eq!(calls.sent.len(), 1);
    let request: Value = serde_json::from_slice(&calls.sent[0].1).unwrap();
    assert_eq!(request["params"]["roomId"], SHORT);
    assert_eq!(rt.state.windows.first().panes.room_list.held(), Some(LONG));
}

#[test]
fn room_dialog_does_not_send_from_a_scripted_window() {
    let mut rt = window_of((900., 700.));
    rt.update(|s, tx| {
        scenes::seed(s, SHORT, 1, 3, true);
        s.room_calls = Some(send_calls("This stays a draft"));
        s.windows.get_mut(tx.window_key()).gate.look_only();
        open(s, SHORT, None, None, None, tx);
    });
    wait(&mut rt, "the scripted room's post box", |rt| {
        rect_of(rt, &posts::box_key(PANE)).is_some()
    });
    type_post(&mut rt, "This stays a draft");
    let button = rect_of(&rt, "room-send").expect("the typed draft offers Post");
    click(&mut rt, button);
    let calls = rt.state.room_calls.as_ref().unwrap();
    assert!(calls.sent.is_empty(), "the script sent to a room");
    assert_eq!(
        posts::mention_field(&rt.state, SHORT).unwrap().text,
        "This stays a draft"
    );
}

#[test]
fn room_dialog_open_in_rooms_picks_the_room_and_lands_at_its_post() {
    let mut rt = window_of((1200., 750.));
    rt.update(|s, _| s.model.source = alfonso_core::model::Source::Live);
    prepare(&mut rt, LONG, 1, 65, Some(22));
    wait(&mut rt, "the dialog at post 22", |rt| ring(rt, 22));
    let control =
        rect_of(&rt, "room-dialog-open-in-rooms").expect("a listed room has Open in Rooms");
    click(&mut rt, control);
    wait(&mut rt, "the room opened in Rooms at post 22", |rt| {
        opened(&rt.state, crate::state::FIRST).is_none()
            && rt.state.view_of(crate::state::FIRST).title() == "Rooms"
            && visible(rt, "room-number-22")
    });
    assert_eq!(rt.state.windows.first().panes.room_list.held(), Some(LONG));
}

#[test]
fn room_dialog_escape_leaves_the_box_first_then_restores_chat_focus() {
    let mut rt = window_of((1100., 750.));
    rt.update(|s, _| s.show_view_keyed("Focus"));
    let (chat, _) = rt
        .state
        .view_of(crate::state::FIRST)
        .root
        .panes()
        .into_iter()
        .find(|(_, kind)| kind.is_chat())
        .unwrap();
    let chat = crate::holder::pane_key(chat);
    let from = chat.clone();
    rt.update(move |_, tx| tx.focus(from.clone(), false));
    wait(&mut rt, "focus on the underlying chat", |rt| {
        key_in(rt, &chat)
    });
    prepare(&mut rt, SHORT, 1, 4, None);
    wait(&mut rt, "the room's box", |rt| {
        rect_of(rt, &posts::box_key(PANE)).is_some()
    });
    key(&mut rt, Key::Text("r".into()));
    wait(&mut rt, "focus in the room's box", |rt| {
        key_in(rt, &posts::box_key(PANE))
    });
    key(&mut rt, Key::Escape);
    wait(&mut rt, "focus on the open dialog outside its box", |rt| {
        opened(&rt.state, crate::state::FIRST).is_some() && !key_in(rt, &posts::box_key(PANE))
    });
    key(&mut rt, Key::Escape);
    wait(&mut rt, "the chat focus restored after closing", |rt| {
        opened(&rt.state, crate::state::FIRST).is_none() && key_in(rt, &chat)
    });
}

#[test]
fn room_dialog_history_back_and_forward_reopen_the_same_post() {
    let mut rt = window_of((1000., 700.));
    rt.frame(0.);
    rt.update(|s, _| s.note_place());
    prepare(&mut rt, LONG, 1, 60, Some(19));
    wait(&mut rt, "the opened post and Back", |rt| {
        ring(rt, 19) && rt.state.can_go(crate::state::FIRST, false)
    });
    rt.update(|s, tx| s.go(false, tx));
    wait(&mut rt, "the previous window view", |rt| {
        opened(&rt.state, crate::state::FIRST).is_none()
            && rt.state.can_go(crate::state::FIRST, true)
    });
    // A dialog-only feed is not cached while closed. Simulate its new reply
    // when Forward opens the same reading again.
    rt.update(|s, tx| {
        s.go(true, tx);
        scenes::seed(s, LONG, 1, 60, true);
    });
    wait(&mut rt, "the same post after Forward", |rt| ring(rt, 19));
    let request = &opened(&rt.state, crate::state::FIRST).unwrap().request;
    assert_eq!((request.room.as_str(), request.at), (LONG, Some(19)));
}

#[test]
fn room_dialog_close_releases_its_watch_but_keeps_a_hidden_places_feed() {
    let mut rt = window_of((1000., 700.));
    rt.update(|s, tx| {
        scenes::seed(s, SHORT, 1, 3, true);
        s.windows.first_mut().panes.room_list.pick(SHORT.into());
        s.show_view_keyed("Focus");
        scenes::seed(s, LONG, 1, 40, true);
        open(s, LONG, None, None, None, tx);
    });
    wait(&mut rt, "the dialog follows its own room", |rt| {
        rt.state.data.watches_room(LONG)
    });
    assert!(!rt.state.data.watches_room(SHORT));
    key(&mut rt, Key::Escape);
    wait(&mut rt, "the dialog-only watch released", |rt| {
        !rt.state.data.watches_room(LONG) && rt.state.data.room_feed(LONG).room.is_none()
    });
    assert!(rt.state.data.room_feed(SHORT).read.is_some());
    rt.update(|s, tx| open(s, SHORT, None, None, None, tx));
    wait(
        &mut rt,
        "the shared held room followed by the visible dialog",
        |rt| rt.state.data.watches_room(SHORT),
    );
    key(&mut rt, Key::Escape);
    wait(&mut rt, "the hidden place keeps only the read", |rt| {
        !rt.state.data.watches_room(SHORT)
    });
    assert!(rt.state.data.room_feed(SHORT).read.is_some());
}

#[test]
fn room_dialog_does_not_move_the_read_position_until_the_newest_post_is_in_sight() {
    let mut rt = window_of((1100., 750.));
    rt.update(|s, tx| {
        scenes::seed(s, LONG, 1, 67, true);
        s.data.rooms.rows.get_mut(LONG).unwrap().unread = Some(5);
        s.room_calls = Some(posts::Calls {
            sent: Vec::new(),
            post_authorizations: Vec::new(),
            reply: Box::new(|_| Ok(Vec::new())),
        });
        *s.windows.get_mut(tx.window_key()).gate = Gate::settled(crate::gate::now(s));
        *s.windows.get_mut(tx.window_key()).window_active = true;
        open(s, LONG, Some(19), None, None, tx);
    });
    wait(&mut rt, "the older post in sight", |rt| ring(rt, 19));
    assert!(
        rt.state.room_calls.as_ref().unwrap().sent.is_empty(),
        "opening an older post marked the newest read"
    );
    key(&mut rt, Key::End);
    // End glides to the newest post, so the wait gives the glide's frames
    // their time.
    let reached = |rt: &Runtime<App>| {
        visible(rt, "room-number-67") && !rt.state.room_calls.as_ref().unwrap().sent.is_empty()
    };
    for _ in 0..90 {
        if reached(&rt) {
            break;
        }
        rt.frame(1. / 60.);
    }
    assert!(
        reached(&rt),
        "did not reach the newest post and its read position"
    );
    let calls = &rt.state.room_calls.as_ref().unwrap().sent;
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, Op::CoreRoomMarkRead);
    let request: Value = serde_json::from_slice(&calls[0].1).unwrap();
    assert_eq!(request["params"]["roomId"], LONG);
    assert_eq!(request["params"]["throughSeq"], 67);
}

#[test]
fn room_dialog_unreadable_shows_the_pane_failure_with_or_without_the_card_text() {
    for listed in [true, false] {
        for fallback in [
            None,
            Some("**A note from the rehearsal:** the gallery moved."),
        ] {
            let mut rt = window_of((900., 700.));
            rt.update(move |s, tx| {
                s.data.rooms.read = true;
                if listed {
                    scenes::seed(s, SHORT, 1, 3, false);
                    s.data.sample_room_feed(SHORT).0.read =
                        Some(Err("The room read was refused.".into()));
                }
                open(s, SHORT, Some(2), None, fallback.map(str::to_owned), tx);
            });
            let note = if listed {
                "The room read was refused."
            } else {
                alfonso_core::panes::room::UNREADABLE_ROOM
            };
            wait(&mut rt, "the ordinary room failure", |rt| text(rt, note));
            assert_eq!(rect_of(&rt, "room-dialog-open-in-rooms").is_some(), listed);
            assert_eq!(
                rect_of(&rt, "room-dialog-fallback").is_some(),
                fallback.is_some()
            );
            assert_eq!(text(&rt, "the gallery moved."), fallback.is_some());
        }
    }
}

#[test]
fn room_dialog_uses_the_shared_quote_and_mention_controls() {
    let mut rt = window_of((900., 700.));
    prepare(&mut rt, SHORT, 1, 4, None);
    wait(&mut rt, "the room dialog composer", |rt| {
        rect_of(rt, &posts::box_key(PANE)).is_some()
    });
    key(&mut rt, Key::Text("q".into()));
    wait(&mut rt, "the quoted post and the box holding focus", |rt| {
        rect_of(rt, "room-quote-0").is_some() && key_in(rt, &posts::box_key(PANE))
    });
    key(&mut rt, Key::Text("@har".into()));
    wait(&mut rt, "mention suggestions within the dialog", |rt| {
        visible(rt, "mention-list")
    });
    key(&mut rt, Key::Enter);
    wait(
        &mut rt,
        "Harbor completed without submitting the post",
        |rt| posts::mention_field(&rt.state, SHORT).is_some_and(|draft| draft.text == "@Harbor "),
    );
    assert!(rect_of(&rt, "room-quote-0").is_some());
    assert!(text(&rt, "Urgent"));
}

/// The keys the dialog's foot names.
fn foot(rt: &Runtime<App>) -> String {
    let foot = rect_of(rt, "dialog-hints").expect("the dialog's keys");
    let inside =
        |e: &rune::ElementInfo| e.rect[1] >= foot[1] - 1. && e.path.contains("dialog-hints");
    let elements = rt.elements().into_iter().filter(inside);
    let words: Vec<_> = elements.filter_map(|e| e.text).collect();
    words.join(" ")
}

/// The click that opened the dialog was made elsewhere, so its letters are
/// commands, as its foot says. After a click in it they are typed into its
/// message box, and the foot names only the keys that still act.
#[test]
fn letters_in_a_room_dialog_are_typed_only_after_a_click_in_it() {
    let mut rt = window_of((1400., 900.));
    // As a click on a link leaves the window.
    rt.update(|s, tx| s.pointer_leads(tx.window_key(), true));
    prepare(&mut rt, SHORT, 1, 4, None);
    wait(&mut rt, "the room dialog composer", |rt| {
        rect_of(rt, &posts::box_key(PANE)).is_some()
    });
    assert!(foot(&rt).contains("Quote"), "{}", foot(&rt));
    key(&mut rt, Key::Text("q".into()));
    wait(&mut rt, "the quoted post", |rt| {
        rect_of(rt, "room-quote-0").is_some()
    });

    let mut rt = window_of((1400., 900.));
    prepare(&mut rt, SHORT, 1, 4, None);
    let card = format!("room-card-{PANE}-post-2");
    wait(&mut rt, "a post", |rt| rect_of(rt, &card).is_some());
    let card = rect_of(&rt, &card).unwrap();
    click(&mut rt, card);
    rt.frame(0.);
    let keys = foot(&rt);
    let kept = keys.contains("Write") && keys.contains("Earlier and later");
    assert!(kept, "{keys}");
    for typed in ["Agree", "Quote", "Pick a link", "Fold"] {
        assert!(!keys.contains(typed), "{typed} in {keys}");
    }
    for letter in "as I ask, jokes for me".chars() {
        key(&mut rt, Key::Text(letter.into()));
    }
    let written = posts::mention_field(&rt.state, SHORT).expect("a draft");
    assert_eq!(written.text, "as I ask, jokes for me");
    assert!(written.quotes.is_empty());
    assert!(key_in(&rt, &posts::box_key(PANE)));
}

/// A connection that takes every room write.
fn taking_calls() -> posts::Calls {
    posts::Calls {
        sent: Vec::new(),
        post_authorizations: Vec::new(),
        reply: Box::new(|_| {
            Ok(
                json!({"result": {"roomId": SHORT, "eventId": "event-1", "state": "committed"}})
                    .to_string()
                    .into_bytes(),
            )
        }),
    }
}

/// Puts the pointer on post `seq` in the room dialog, which shows the
/// post's Agree.
fn point_in_dialog(rt: &mut Runtime<App>, seq: u64) {
    let card = format!("room-card-{PANE}-post-{seq}");
    wait(rt, "the post in the dialog", |rt| {
        rect_of(rt, &card).is_some()
    });
    let [x, y, w, h] = rect_of(rt, &card).unwrap();
    rt.pointer_move(x + w * 0.3, y + h / 2.);
    let agree = format!("room-agree-{PANE}-{seq}");
    wait(rt, "the post's Agree", |rt| rect_of(rt, &agree).is_some());
}

/// The checks asked so far, by their words.
fn checks_asked(rt: &mut Runtime<App>) -> Vec<String> {
    let recorded = rt.state.screen_reader.recorded.as_mut().unwrap();
    recorded
        .asks
        .iter()
        .map(|asked| asked.summary.clone())
        .collect()
}

/// Each agreement that went, as its room and post.
fn agreed(rt: &Runtime<App>) -> Vec<(Value, Value)> {
    let calls = rt.state.room_calls.as_ref().unwrap();
    calls
        .sent
        .iter()
        .filter(|(op, _)| *op == Op::CoreRoomSignal)
        .map(|(_, bytes)| {
            let request: Value = serde_json::from_slice(bytes).unwrap();
            (
                request["params"]["roomId"].clone(),
                request["params"]["seq"].clone(),
            )
        })
        .collect()
}

// Agree in a room dialog, pressed by a screen reader, asks one computer
// check, and closing the dialog ends it: a later confirmation finds no
// check, and nothing passes the gate or goes. Opened again, a fresh press
// asks again and agrees once with the post in the dialog's room, and `a`
// with no physical key behind it asks too before agreeing with another.
#[test]
fn closing_a_room_dialog_ends_its_agree_check_and_a_fresh_press_agrees_once() {
    use crate::source::screen_reader::Recorder;
    use subc_client_rs::AppConfirmScreenReaderOutcome as Outcome;
    const AGREE: &str = "Agree with the selected room post";
    let confirm = |rt: &mut Runtime<App>, at: usize| {
        let now = crate::gate::now(&rt.state);
        let recorded = rt.state.screen_reader.recorded.as_mut().unwrap();
        let waiting = recorded.asks[at].answer(Outcome::Confirmed { window_ms: 0 }, now);
        rt.frame(0.);
        waiting
    };
    let admitted = |rt: &mut Runtime<App>| {
        std::mem::take(&mut rt.state.screen_reader.recorded.as_mut().unwrap().admitted)
    };
    let mut rt = window_of((1000., 700.));
    rt.update(|s, tx| {
        scenes::seed(s, SHORT, 1, 3, true);
        s.room_calls = Some(taking_calls());
        *s.windows.get_mut(tx.window_key()).gate = Gate::settled(crate::gate::now(s));
        *s.data.link = alfonso_core::wire::Link::Connected {
            modules: 4,
            ready: 4,
        };
        s.data.sign_ins_transport_epoch = Some(8);
        s.screen_reader.recorded = Some(Recorder::new(8));
        open(s, SHORT, None, None, None, tx);
    });
    point_in_dialog(&mut rt, 2);
    crate::gate::take_attempted();
    crate::gate::take_authorized();
    let agree = format!("room-agree-{PANE}-2");
    assert!(rt.accessibility_action(&agree, rune::accesskit::Action::Click, None));
    rt.frame(0.);
    assert_eq!(checks_asked(&mut rt), [AGREE]);

    rt.update(crate::dialog::close);
    rt.frame(0.);
    wait(&mut rt, "the dialog closed", |rt| {
        opened(&rt.state, crate::state::FIRST).is_none()
    });
    assert!(
        rt.state.screen_reader.recorded.as_ref().unwrap().asks[0].cancelled(),
        "closing the dialog left its check waiting"
    );
    assert!(!confirm(&mut rt, 0), "the closed dialog took the answer");
    assert_eq!(crate::gate::take_attempted(), []);
    assert_eq!(admitted(&mut rt), []);
    assert_eq!(agreed(&rt), [], "the closed dialog agreed");

    // Closing the dialog let its room's posts go, as no other pane shows
    // them; opening it again reads them again.
    rt.update(|s, tx| {
        scenes::seed(s, SHORT, 1, 3, true);
        open(s, SHORT, None, None, None, tx);
    });
    point_in_dialog(&mut rt, 2);
    assert!(rt.accessibility_action(&agree, rune::accesskit::Action::Click, None));
    rt.frame(0.);
    assert_eq!(checks_asked(&mut rt), [AGREE, AGREE]);
    assert_eq!(agreed(&rt), [], "agreed before the answer");
    assert!(confirm(&mut rt, 1), "the fresh check had ended");
    assert_eq!(crate::gate::take_authorized(), [posting::agree(SHORT, 2)]);
    assert_eq!(admitted(&mut rt), [alfonso_core::gate::Press::Assistive]);
    assert_eq!(agreed(&rt), [(json!(SHORT), json!(2))]);

    point_in_dialog(&mut rt, 3);
    rt.update(|_, tx| tx.focus(SURFACE.to_string(), true));
    rt.frame(0.);
    key(&mut rt, Key::Text("a".into()));
    assert_eq!(checks_asked(&mut rt), [AGREE, AGREE], "`a` asked at once");
    key(&mut rt, Key::Text("a".into()));
    assert_eq!(checks_asked(&mut rt), [AGREE, AGREE, AGREE]);
    assert_eq!(agreed(&rt).len(), 1, "`a` agreed before the answer");
    assert!(confirm(&mut rt, 2), "the check on `a` had ended");
    assert_eq!(crate::gate::take_authorized(), [posting::agree(SHORT, 3)]);
    assert_eq!(
        agreed(&rt),
        [(json!(SHORT), json!(2)), (json!(SHORT), json!(3))]
    );
    let recorded = rt.state.screen_reader.recorded.as_ref().unwrap();
    assert!(recorded.spoken.is_empty(), "{:?}", recorded.spoken);
}
