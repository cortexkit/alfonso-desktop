//! The room takes posts: every way it sends, through the input gate, and
//! what each outcome shows. The connection is replaced by [`Calls`], so a
//! test sees each request that would go out and chooses its answer.

use alfonso_core::gate::Gate;
use alfonso_core::wire::{Op, unsent};
use rune::{Key, KeyEvent, Mods, PhysicalInput, PhysicalKeyCode, Runtime, TextEdit};
use serde_json::{Value, json};

use super::waiting::mark_key;
use super::*;
use crate::screen_tests::{click, rect_of, settle, top_of, window_of};

/// The room the replayed readings pick.
const ROOM: &str = "rm_verified_words";

/// How the stand-in connection answers every request.
#[derive(Clone, Copy)]
enum Answer {
    /// Prefrontal took it.
    Taken,
    /// Prefrontal refused it.
    Refused,
    /// The answer was lost on the way back, so it may have arrived.
    Lost,
    /// The request never left: Prefrontal couldn't be reached.
    Unreachable,
    /// Prefrontal was busy, and asked to be left this many milliseconds.
    Busy(u64),
}

/// A window showing the replayed room alone, its connection replaced by
/// one that answers `answer`, and the window settled for the gate. Returns
/// the window and the Room pane's id.
fn room_window(answer: Answer) -> (Runtime<App>, u64) {
    let mut rt = window_of((900., 700.));
    rt.update(move |s, _| {
        crate::live_room_posts_readings(s);
        crate::pane_alone(s, Component::Room);
        let mut event = 0;
        s.room_calls = Some(Calls {
            sent: Vec::new(),
            post_authorizations: Vec::new(),
            reply: Box::new(move |_| match answer {
                Answer::Taken => {
                    event += 1;
                    Ok(json!({"result": {
                        "roomId": ROOM, "eventId": format!("event-{event}"), "state": "committed"
                    }})
                    .to_string()
                    .into_bytes())
                }
                Answer::Refused => {
                    let exchange: Value = serde_json::from_str(include_str!(
                        "../../../fixtures/shared-rooms-replies-v1/desktop-operator-v1/refused-module-principal-rooms-post.json"
                    ))
                    .unwrap();
                    Err(subc_client_rs::CallError::Module(
                        serde_json::from_value(exchange["reply"].clone()).unwrap(),
                    ))
                }
                Answer::Lost => Err(subc_client_rs::CallError::OutcomeUnknown(
                    "lost reply".into(),
                )),
                Answer::Unreachable => Err(unreachable()),
                Answer::Busy(millis) => Err(busy(millis)),
            }),
        });
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
    });
    settle(&mut rt, 4);
    let pane = rt.state.room_posts_shown(crate::state::FIRST)[0];
    (rt, pane)
}

/// A call that never left: the client proves it was never forwarded.
fn unreachable() -> subc_client_rs::CallError {
    subc_client_rs::CallError::from(subc_protocol::FrameBuildError::BodyExceedsMax {
        body_len: 2,
        max: 1,
    })
}

/// Prefrontal's refusal of a write while it is busy, asking to be left
/// `millis` milliseconds.
fn busy(millis: u64) -> subc_client_rs::CallError {
    subc_client_rs::CallError::Module(
        subc_protocol::ErrorBody::new("busy", "Busy")
            .with_detail(json!({"class": "transient", "retryAfterMs": millis})),
    )
}

/// Every request that would have gone out, as its operation and the JSON
/// of its body.
fn sent(rt: &Runtime<App>) -> Vec<(Op, Value)> {
    rt.state
        .room_calls
        .as_ref()
        .unwrap()
        .sent
        .iter()
        .map(|(op, bytes)| (*op, serde_json::from_slice(bytes).unwrap()))
        .collect()
}

/// The raw bytes of each request.
fn sent_bytes(rt: &Runtime<App>) -> Vec<Vec<u8>> {
    let calls = rt.state.room_calls.as_ref().unwrap();
    calls.sent.iter().map(|(_, bytes)| bytes.clone()).collect()
}

/// What the message box holds for `room`.
fn draft(rt: &Runtime<App>, room: &str) -> String {
    let drafts = &rt.state.panes.room_posts.drafts;
    drafts
        .of(room)
        .map(|draft| draft.text.clone())
        .unwrap_or_default()
}

fn key(rt: &mut Runtime<App>, key: Key, mods: Mods) {
    rt.key(KeyEvent { key, mods });
    rt.frame(0.);
    settle(rt, 2);
}

/// Puts the keyboard in pane `pane`'s message box and types `words` there.
fn write(rt: &mut Runtime<App>, pane: u64, words: &str) {
    rt.update(move |_, tx| tx.focus(box_key(pane), false));
    settle(rt, 2);
    key(rt, Key::Text(words.into()), Mods::default());
}

fn enter(rt: &mut Runtime<App>) {
    crate::screen_tests::physical_return(rt);
    settle(rt, 2);
}

mod post_check;
mod screenshots;

#[test]
fn copied_room_image_replaces_the_selection_with_its_path_and_never_posts() {
    let (mut rt, pane) = room_window(Answer::Taken);
    write(&mut rt, pane, "See here now");
    rt.update(|s, _| send::edit(s, ROOM, |edit| edit.set_selection(8, 4)));
    settle(&mut rt, 2);
    let path = std::env::temp_dir().join("Photo 1.PNG");
    let photo =
        rune::ClipboardImage::from_png(alfonso_core::attachments::sample_png(16, 16)).unwrap();
    rt.paste_content(
        rune::ClipboardContent::new("Photo 1.PNG")
            .with_image(photo)
            .with_files([path.clone()]),
    );
    settle(&mut rt, 3);
    assert_eq!(draft(&rt, ROOM), format!("See `{}` now", path.display()));
    assert!(sent(&rt).is_empty());
    assert!(keyboard_in_box(&rt, pane));
    key(
        &mut rt,
        Key::Command('z'),
        Mods {
            cmd: true,
            ..Mods::default()
        },
    );
    assert_eq!(draft(&rt, ROOM), "See here now");
}

#[test]
fn copied_room_images_go_before_the_quote_when_that_field_has_focus() {
    let (mut rt, pane) = room_window(Answer::Taken);
    q(&mut rt, pane);
    key(&mut rt, Key::Up, Mods::default());
    let paths = ["Photo 1.jpg", "Photo 2.heic"].map(|name| std::env::temp_dir().join(name));
    rt.paste_content(rune::ClipboardContent::new("").with_files(paths.clone()));
    settle(&mut rt, 3);
    let saved = rt.state.panes.room_posts.drafts.draft(ROOM).unwrap();
    assert_eq!(
        saved.quotes[0].before,
        format!("`{}` `{}` ", paths[0].display(), paths[1].display())
    );
    assert!(saved.text.is_empty());
    assert!(sent(&rt).is_empty());
}

#[test]
fn room_text_paste_and_names_still_follow_the_caret() {
    let (mut rt, pane) = names_room();
    write(&mut rt, pane, "Ask ");
    rt.paste_content(rune::ClipboardContent::new("@Ha"));
    settle(&mut rt, 3);
    assert_eq!(offered_names(&rt), ["Harbor"]);
    let path = std::env::temp_dir().join("My picture.webp");
    rt.paste_content(rune::ClipboardContent::new("").with_files([path.clone()]));
    settle(&mut rt, 3);
    assert_eq!(draft(&rt, ROOM), format!("Ask @Ha `{}` ", path.display()));
    assert!(rect_of(&rt, "mention-list").is_none());
    assert!(sent(&rt).is_empty());
}

/// The key `key` with the physical key `code` behind it, down and then up,
/// as the person's own keyboard sends it. Agree's `a` and Return on a
/// post's mark are pressed this way where a test expects them to write at
/// once: a key with no physical key behind it may come from a program
/// rather than the person, and the computer check confirms such a press
/// before anything is sent.
fn physical(rt: &mut Runtime<App>, code: PhysicalKeyCode, key: Key) {
    let base = match &key {
        Key::Text(letter) => letter.chars().next(),
        _ => None,
    };
    for pressed in [true, false] {
        rt.physical_key_input(
            PhysicalInput::Key {
                key: code,
                mods: Mods::default(),
                text: None,
                consumed_mods: Mods::default(),
                pressed,
                repeat: false,
            },
            KeyEvent {
                key: key.clone(),
                mods: Mods::default(),
            },
            base,
        );
        rt.frame(0.);
    }
    settle(rt, 2);
}

/// One press of the person's own `a`, its physical key behind it.
fn physical_a(rt: &mut Runtime<App>) {
    physical(rt, PhysicalKeyCode::KeyA, Key::Text("a".into()));
}

/// The number of the post the message box asks to press A again for.
fn named(rt: &Runtime<App>, pane: u64) -> Option<u64> {
    rect_of(rt, &format!("room-agree-again-{pane}"))?;
    let asked = (0..99).find(|&seq| top_of(rt, &posting::agree_again(seq)).is_some());
    Some(asked.expect("the words name a post"))
}

/// A mentionable room member with a distinctive prefix, and two Alfonsos
/// outside the room. No names from a live fleet go into the test.
fn names_room() -> (Runtime<App>, u64) {
    let (mut rt, pane) = room_window(Answer::Taken);
    rt.update(|s, _| {
        s.model.agents.truncate(2);
        for (agent, name) in s.model.agents.iter_mut().zip(["Juniper", "Linden"]) {
            agent.name = name.into();
        }
        let read = s
            .sample_picked_room_feed()
            .read
            .as_mut()
            .unwrap()
            .as_mut()
            .unwrap();
        let mut extra = read.members[0].clone();
        extra.name = "Harbor".into();
        extra.identity.session = "harbor".into();
        extra.agent = None;
        read.members.push(extra);
    });
    settle(&mut rt, 2);
    (rt, pane)
}

fn offered_names(rt: &Runtime<App>) -> Vec<String> {
    rt.elements()
        .into_iter()
        .filter(|e| {
            !e.exiting
                && e.key
                    .as_deref()
                    .is_some_and(|key| key.starts_with("mention-name-"))
        })
        .map(|e| e.label.unwrap().split(',').next().unwrap().to_string())
        .collect()
}

#[test]
fn a_room_guests_mention_row_draws_and_speaks_only_the_name() {
    let (mut rt, pane) = names_room();
    write(&mut rt, pane, "@Harbor");
    let row = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some("mention-name-0"))
        .unwrap();
    assert!(
        crate::screen_tests::top_of(&rt, "Everyone in this room").is_none(),
        "the guest's row draws a second line"
    );
    assert_eq!(row.label.as_deref(), Some("Harbor"));
}

#[test]
fn outside_only_room_mentions_draw_no_empty_heading() {
    let (mut rt, pane) = names_room();
    write(&mut rt, pane, "@Juni");
    assert_eq!(offered_names(&rt), ["Juniper"]);
    assert!(crate::screen_tests::top_of(&rt, "NOT IN THIS ROOM").is_some());
    assert!(
        crate::screen_tests::top_of(&rt, "IN THIS ROOM").is_none(),
        "the empty inside-room heading was drawn"
    );
    key(&mut rt, Key::Down, Mods::default());
    enter(&mut rt);
    assert_eq!(draft(&rt, ROOM), "@Juniper ");
}

fn q(rt: &mut Runtime<App>, pane: u64) {
    rt.update(move |_, tx| tx.focus(crate::holder::pane_key(pane), true));
    settle(rt, 2);
    key(rt, Key::Text("q".into()), Mods::default());
}

#[test]
fn a_room_at_a_word_start_offers_its_members_everyone_and_the_outside_fleet() {
    let (mut rt, pane) = names_room();
    let mut ordered = vec!["Harbor".to_string(), "Host".into(), "all".into()];
    ordered.extend(
        crate::rail::order(&rt.state.model, None)
            .iter()
            .map(|a| a.name.clone()),
    );
    write(&mut rt, pane, "Hello @");
    assert_eq!(offered_names(&rt), ordered);
    let inside = top_of(&rt, "IN THIS ROOM").unwrap();
    let outside = top_of(&rt, "NOT IN THIS ROOM").unwrap();
    assert!(inside < top_of(&rt, "Harbor").unwrap());
    assert!(top_of(&rt, "all").unwrap() < outside);
    assert!(outside < top_of(&rt, "Juniper").unwrap());

    key(&mut rt, Key::Text("ha".into()), Mods::default());
    assert_eq!(offered_names(&rt), ["Harbor"]);
    // A name nobody has keeps the list, which says so and offers no one.
    key(&mut rt, Key::Text("z".into()), Mods::default());
    assert!(rect_of(&rt, "mention-list").is_some());
    assert!(offered_names(&rt).is_empty());
    assert!(top_of(&rt, "No name starts with \u{201c}haz\u{201d}.").is_some());
    assert!(top_of(&rt, "IN THIS ROOM").is_none());
    key(&mut rt, Key::Text(" x@".into()), Mods::default());
    assert!(
        rect_of(&rt, "mention-list").is_none(),
        "an @ inside a word opened the list"
    );
}

#[test]
fn the_room_names_wrap_and_return_picks_at_the_caret_without_posting() {
    let (mut rt, pane) = names_room();
    write(&mut rt, pane, "@");
    let count = offered_names(&rt).len();
    let reached = |rt: &Runtime<App>| {
        rt.elements()
            .into_iter()
            .find(|e| {
                e.key
                    .as_deref()
                    .is_some_and(|key| key.starts_with("mention-name-"))
                    && e.item_selected
            })
            .and_then(|e| e.key)
            .unwrap()
    };
    assert_eq!(reached(&rt), "mention-name-0");
    key(&mut rt, Key::Up, Mods::default());
    assert_eq!(reached(&rt), format!("mention-name-{}", count - 1));
    key(&mut rt, Key::Down, Mods::default());
    assert_eq!(reached(&rt), "mention-name-0");
    key(&mut rt, Key::Down, Mods::default());
    enter(&mut rt);
    assert!(sent(&rt).is_empty(), "Return posted instead of picking");
    let edit = send::shown(&rt.state, ROOM).unwrap();
    assert_eq!((&*edit.text, edit.focus, edit.anchor), ("@Host ", 6, 6));
    assert_eq!(edit.pills().next().map(|(range, _)| range), Some(0..5));
    assert!(rect_of(&rt, "mention-list").is_none());
    assert!(keyboard_in_box(&rt, pane));
    key(&mut rt, Key::Left, Mods::default());
    assert!(
        rect_of(&rt, "mention-list").is_none(),
        "a picked chip reopened the list"
    );
}

#[test]
fn tab_picks_a_room_name_without_posting_or_leaving_the_box() {
    let (mut rt, pane) = names_room();
    write(&mut rt, pane, "Ask @ha");
    key(&mut rt, Key::Tab, Mods::default());
    assert_eq!(draft(&rt, ROOM), "Ask @Harbor ");
    assert!(rect_of(&rt, "mention-list").is_none());
    assert!(keyboard_in_box(&rt, pane));
    assert!(sent(&rt).is_empty());
}

#[test]
fn escape_first_keeps_the_room_query_and_then_leaves_the_box() {
    let (mut rt, pane) = names_room();
    write(&mut rt, pane, "@ha");
    assert!(rect_of(&rt, "mention-list").is_some());
    key(&mut rt, Key::Escape, Mods::default());
    assert!(rect_of(&rt, "mention-list").is_none());
    assert_eq!(draft(&rt, ROOM), "@ha");
    assert!(keyboard_in_box(&rt, pane));
    key(&mut rt, Key::Escape, Mods::default());
    assert_eq!(keyboard_at(&rt).unwrap().0, crate::holder::pane_key(pane));
    assert_eq!(draft(&rt, ROOM), "@ha");
}

#[test]
fn picking_a_room_member_offers_urgent_and_posts_the_name_as_text() {
    let (mut rt, pane) = names_room();
    write(&mut rt, pane, "@ha");
    assert!(rect_of(&rt, "room-urgent").is_none());
    let name = rect_of(&rt, "mention-name-0").unwrap();
    click(&mut rt, name);
    settle(&mut rt, 2);
    assert!(rect_of(&rt, "room-urgent").is_some());
    assert!(sent(&rt).is_empty());
    key(&mut rt, Key::Text("please read".into()), Mods::default());
    enter(&mut rt);
    assert_eq!(sent(&rt)[0].1["params"]["text"], "@Harbor please read");
}

#[test]
fn urgent_keeps_the_list_open_and_return_picks_a_complete_name_until_escape_dismisses() {
    let (mut rt, pane) = names_room();
    write(&mut rt, pane, "@Harbor");
    assert!(rect_of(&rt, "mention-list").is_some());
    let urgent = rect_of(&rt, "room-urgent").unwrap();
    click(&mut rt, urgent);
    settle(&mut rt, 2);
    assert!(rt.state.windows.first().panes.room_posts.views.borrow()[&pane].urgent);
    assert!(
        rect_of(&rt, "mention-list").is_some(),
        "Urgent dismissed the list"
    );
    enter(&mut rt);
    assert!(
        sent(&rt).is_empty(),
        "the complete name posted instead of picking"
    );
    assert_eq!(draft(&rt, ROOM), "@Harbor ");

    rt.update(|s, _| send::edit(s, ROOM, TextEdit::clear));
    write(&mut rt, pane, "@Harbor");
    assert!(rect_of(&rt, "mention-list").is_some());
    key(&mut rt, Key::Escape, Mods::default());
    assert_eq!(draft(&rt, ROOM), "@Harbor");
    assert!(rect_of(&rt, "mention-list").is_none());
    enter(&mut rt);
    let posted = sent(&rt);
    assert_eq!(posted.len(), 1);
    assert_eq!(posted[0].1["params"]["text"], "@Harbor");
    assert_eq!(posted[0].1["params"]["urgent"], true);
}

#[test]
fn a_press_on_a_post_with_the_names_open_only_dismisses_the_names() {
    let (mut rt, pane) = names_room();
    write(&mut rt, pane, "@ha");
    assert!(rect_of(&rt, "mention-list").is_some());
    point_at(&mut rt, 4);
    // Where the post's Agree stands while the pointer is on it, or on the
    // post itself while the open names keep the rest of the window still.
    let at = rect_of(&rt, &agree_on(pane, 4))
        .or_else(|| card_of(&rt, "post-4"))
        .unwrap();
    click(&mut rt, at);
    settle(&mut rt, 2);
    assert!(rect_of(&rt, "mention-list").is_none());
    assert!(keyboard_in_box(&rt, pane));
    assert_eq!(draft(&rt, ROOM), "@ha");
    assert!(sent(&rt).is_empty(), "the dismissing click also agreed");
}

#[test]
fn send_in_the_box_with_names_open_posts_the_typed_draft_once_but_never_from_a_script() {
    for scripted in [false, true] {
        let (mut rt, pane) = names_room();
        if scripted {
            rt.update(|s, _| s.windows.first_mut().gate.look_only());
        }
        write(&mut rt, pane, "Ask @ha");
        assert!(rect_of(&rt, "mention-list").is_some());
        let send = rect_of(&rt, "room-send").unwrap();
        click(&mut rt, send);
        settle(&mut rt, 2);
        let calls = rt.state.room_calls.as_ref().unwrap();
        assert_eq!(calls.post_authorizations, [posting::post(ROOM, "Ask @ha")]);
        let posted = sent(&rt);
        if scripted {
            assert!(posted.is_empty(), "a scripted Send press posted");
            assert_eq!(draft(&rt, ROOM), "Ask @ha");
            assert!(rect_of(&rt, "mention-list").is_some());
        } else {
            assert_eq!(posted.len(), 1);
            assert_eq!(posted[0].1["params"]["text"], "Ask @ha");
            assert!(rect_of(&rt, "mention-list").is_none());
        }
    }
}

#[test]
fn the_room_names_float_above_the_caret_without_moving_the_box_or_posts() {
    let (mut rt, pane) = names_room();
    let box_rect = rect_of(&rt, &box_key(pane)).unwrap();
    let post_top = top_of(&rt, "Ordinary progress update.").unwrap();
    write(&mut rt, pane, "@");
    let [x, y, w, h] = rect_of(&rt, "mention-list").unwrap();
    let [_, cy, _, _] = rt.elements().into_iter().find_map(|e| e.caret).unwrap();
    assert!(x >= 0. && x + w <= 900. && y >= 0. && y + h <= cy);
    assert_eq!(rect_of(&rt, &box_key(pane)).unwrap(), box_rect);
    assert_eq!(top_of(&rt, "Ordinary progress update.").unwrap(), post_top);
    click(&mut rt, [0., 0., 50., 20.]);
    settle(&mut rt, 2);
    assert!(
        rect_of(&rt, "mention-list").is_none(),
        "an outside press did not dismiss the list"
    );
    assert_eq!(draft(&rt, ROOM), "@");
}

#[test]
fn q_quotes_the_latest_post_by_someone_else_only_in_writable_rooms() {
    let (mut rt, pane) = room_window(Answer::Taken);
    rt.update(|s, _| {
        let read = s
            .sample_picked_room_feed()
            .read
            .as_mut()
            .unwrap()
            .as_mut()
            .unwrap();
        let mut own = read.events.last().unwrap().clone();
        own.author = read
            .members
            .iter()
            .find(|m| m.identity.harness == rules::PERSON)
            .map(|m| m.identity.clone().into());
        own.seq += 1;
        if let alfonso_core::wire::rooms::Happening::Post { text, .. } = &mut own.what {
            *text = "My newer words".into();
        }
        read.served = own.seq;
        read.events.push(own);
        *s.data.room_rows_version += 1;
    });
    settle(&mut rt, 2);
    q(&mut rt, pane);
    let held = rt.state.panes.room_posts.drafts.draft(ROOM).unwrap();
    assert_eq!(held.quotes[0].quote, "Ordinary progress update.");
    assert!(rect_of(&rt, "room-quote-0").is_some());
    assert!(keyboard_in_box(&rt, pane));
    rt.update(|s, _| s.data.rooms.rows.get_mut(ROOM).unwrap().can_post = false);
    q(&mut rt, pane);
    assert_eq!(
        rt.state
            .panes
            .room_posts
            .drafts
            .draft(ROOM)
            .unwrap()
            .quotes
            .len(),
        1
    );
    assert!(rect_of(&rt, "room-quote-0").is_none());
    assert_eq!(keyboard_at(&rt).unwrap().0, crate::holder::pane_key(pane));
}

#[test]
fn q_quotes_the_selected_words_before_falling_back_to_the_latest_post() {
    let (mut rt, pane) = room_window(Answer::Taken);
    let path = rt
        .elements()
        .into_iter()
        .find(|e| e.text.as_deref() == Some("Ordinary progress update."))
        .unwrap()
        .path;
    rt.update(move |_, tx| {
        tx.focus(crate::holder::pane_key(pane), false);
        tx.select_text(path, 9..17);
    });
    settle(&mut rt, 2);
    key(&mut rt, Key::Text("q".into()), Mods::default());
    assert_eq!(
        rt.state.panes.room_posts.drafts.draft(ROOM).unwrap().quotes[0].quote,
        "progress"
    );
}

#[test]
fn keyboard_selection_is_used_by_room_quotes() {
    use crate::screen_tests::{menus, middle};

    for control in ["q", "menu", "middle click"] {
        let (mut rt, pane) = room_window(Answer::Taken);
        let post = menus::words(&rt, "Ordinary progress update.");
        rt.update(|_, tx| {
            tx.focus(crate::holder::pane_key(pane), false);
            tx.select_text(post.path, 9..16);
        });
        settle(&mut rt, 2);
        assert_eq!(rt.selection().unwrap().text(), "progres");
        key(
            &mut rt,
            Key::Right,
            Mods {
                shift: true,
                ..Mods::default()
            },
        );
        assert_eq!(rt.selection().unwrap().text(), "progress");
        match control {
            "q" => key(&mut rt, Key::Text("q".into()), Mods::default()),
            "menu" => {
                menus::secondary(&mut rt, post.rect);
                menus::pick(&mut rt, "Quote");
            }
            _ => middle(&mut rt, post.rect),
        }
        assert_eq!(
            rt.state.panes.room_posts.drafts.draft(ROOM).unwrap().quotes[0].quote,
            "progress",
            "{control}"
        );
        assert!(sent(&rt).is_empty());
    }
}

#[test]
fn middle_click_quotes_only_selected_room_words_and_not_in_a_read_only_room() {
    use crate::screen_tests::{menus::words, middle};
    let (mut rt, _) = room_window(Answer::Taken);
    let post = "Ordinary progress update.";
    let shown = words(&rt, post);
    middle(&mut rt, shown.rect);
    assert!(rect_of(&rt, "room-quote-0").is_none());
    rt.update(move |_, tx| tx.select_text(shown.path, 9..17));
    settle(&mut rt, 2);
    middle(&mut rt, shown.rect);
    assert_eq!(
        rt.state.panes.room_posts.drafts.draft(ROOM).unwrap().quotes[0].quote,
        "progress"
    );
    assert!(rect_of(&rt, "room-quote-0").is_some());

    rt.update(|s, _| s.data.rooms.rows.get_mut(ROOM).unwrap().can_post = false);
    settle(&mut rt, 3);
    let shown = words(&rt, post);
    rt.update(move |_, tx| tx.select_text(shown.path, 9..17));
    settle(&mut rt, 2);
    middle(&mut rt, shown.rect);
    assert_eq!(
        rt.state
            .panes
            .room_posts
            .drafts
            .draft(ROOM)
            .unwrap()
            .quotes
            .len(),
        1
    );
    assert!(rect_of(&rt, "room-quote-0").is_none());
}

#[test]
fn room_post_menu_quotes_the_clicked_post_and_withholds_quote_in_a_read_only_room() {
    use crate::screen_tests::menus::{dismiss, labels, pick, secondary, words};
    let (mut rt, pane) = room_window(Answer::Taken);
    let clipboard = rune::clipboard::memory();
    rt.use_clipboard(&clipboard);
    let post = "The user requested a narrow rollout.";
    let hit = words(&rt, post).rect;
    secondary(&mut rt, hit);
    assert_eq!(
        labels(&rt),
        ["Copy post", "Next link", "Quote post", "Agree"]
    );
    pick(&mut rt, "Copy post");
    assert!(
        clipboard
            .content()
            .unwrap()
            .text()
            .contains("Please keep the rollout small.")
    );
    secondary(&mut rt, hit);
    pick(&mut rt, "Quote post");
    assert_eq!(
        rt.state.panes.room_posts.drafts.draft(ROOM).unwrap().quotes[0].quote,
        post
    );
    assert!(keyboard_in_box(&rt, pane));
    assert!(sent(&rt).is_empty());
    rt.update(|s, tx| {
        s.data.rooms.rows.get_mut(ROOM).unwrap().can_post = false;
        tx.focus("rail-Clio", false);
    });
    settle(&mut rt, 3);
    for escape in [true, false] {
        let hit = words(&rt, post).rect;
        secondary(&mut rt, hit);
        assert_eq!(labels(&rt), ["Copy post", "Next link"]);
        dismiss(&mut rt, escape);
        assert_eq!(keyboard_at(&rt).unwrap().0, "rail-Clio");
    }
    let hit = words(&rt, post).rect;
    secondary(&mut rt, hit);
    pick(&mut rt, "Next link");
    assert_eq!(keyboard_at(&rt).unwrap().0, crate::holder::pane_key(pane));
}

#[test]
fn arrows_at_quote_boundaries_reach_the_opening_and_return_to_the_comment() {
    let (mut rt, pane) = room_window(Answer::Taken);
    q(&mut rt, pane);
    assert!(rect_of(&rt, &send::before_key(pane, 0)).is_none());
    key(&mut rt, Key::Up, Mods::default());
    assert!(
        rt.elements()
            .iter()
            .any(|e| e.focused && e.path.contains(&send::before_key(pane, 0)))
    );
    key(&mut rt, Key::Text("Opening".into()), Mods::default());
    key(&mut rt, Key::Down, Mods::default());
    key(&mut rt, Key::Text("Comment".into()), Mods::default());
    let held = rt.state.panes.room_posts.drafts.draft(ROOM).unwrap();
    assert_eq!(held.quotes[0].before, "Opening");
    assert_eq!(held.text, "Comment");
}

#[test]
fn a_long_quote_clamps_to_two_lines_and_leaves_the_remove_button_inside_the_box() {
    let (mut rt, pane) = room_window(Answer::Taken);
    let passage = "An unusuallylongunbrokentestingword beside the old trail sign. ".repeat(30);
    let words = passage.trim().to_string();
    rt.update(move |s, _| super::quote_scene(s, ROOM, &[("", &passage)], ""));
    settle(&mut rt, 2);
    let field = rect_of(&rt, &box_key(pane)).unwrap();
    let button = rect_of(&rt, "room-unquote-0").unwrap();
    let preview = rt
        .elements()
        .into_iter()
        .find(|e| e.text.as_deref() == Some(words.as_str()))
        .unwrap();
    assert!(preview.text_cut, "the preview didn't clamp the long quote");
    assert!(preview.rect[0] + preview.rect[2] <= button[0]);
    assert!(button[0] + button[2] <= field[0] + field[2]);
}

#[test]
fn the_post_and_its_gate_operation_carry_the_quote_lines_and_the_tray_empties() {
    let (mut rt, pane) = room_window(Answer::Taken);
    rt.update(|s, _| {
        let read = s
            .sample_picked_room_feed()
            .read
            .as_mut()
            .unwrap()
            .as_mut()
            .unwrap();
        if let alfonso_core::wire::rooms::Happening::Post { text, .. } =
            &mut read.events.last_mut().unwrap().what
        {
            *text = "A clear start.\n\nA clear end.".into();
        }
        *s.data.room_rows_version += 1;
    });
    write(&mut rt, pane, "Earlier words");
    q(&mut rt, pane);
    key(
        &mut rt,
        Key::Text("Between the quotes".into()),
        Mods::default(),
    );
    q(&mut rt, pane);
    key(&mut rt, Key::Text("Last words".into()), Mods::default());
    let expected = "Earlier words\n\n> A clear start.\n>\n> A clear end.\n\nBetween the quotes\n\n> A clear start.\n>\n> A clear end.\n\nLast words";
    enter(&mut rt);
    assert_eq!(sent(&rt)[0].1["params"]["text"], expected);
    let allowed = &rt.state.room_calls.as_ref().unwrap().post_authorizations;
    assert_eq!(
        allowed,
        &[posting::post(ROOM, expected)],
        "the gate must authorize the composed text, not just the field"
    );
    assert!(rect_of(&rt, "room-quote-0").is_none());
    assert!(rect_of(&rt, "room-quote-1").is_none());
    assert_eq!(draft(&rt, ROOM), "");
}

#[test]
fn fresh_empty_backspace_joins_quote_words_but_a_held_one_does_not_and_the_button_removes() {
    let (mut rt, pane) = room_window(Answer::Taken);
    write(&mut rt, pane, "Opening words ");
    q(&mut rt, pane);
    rt.repeat_key(KeyEvent {
        key: Key::Backspace,
        mods: Mods::default(),
    });
    settle(&mut rt, 2);
    assert!(
        rect_of(&rt, "room-quote-0").is_some(),
        "a held Backspace removed a quote"
    );
    key(&mut rt, Key::Backspace, Mods::default());
    assert!(rect_of(&rt, "room-quote-0").is_none());
    assert_eq!(draft(&rt, ROOM), "Opening words");

    q(&mut rt, pane);
    key(&mut rt, Key::Text("x".into()), Mods::default());
    key(&mut rt, Key::Backspace, Mods::default());
    assert!(
        rect_of(&rt, "room-quote-0").is_some(),
        "erasing the last letter removed a quote"
    );
    key(&mut rt, Key::Backspace, Mods::default());
    assert!(
        rect_of(&rt, "room-quote-0").is_some(),
        "the Backspace after deleting a word removed a quote"
    );
    key(&mut rt, Key::Text("After".into()), Mods::default());
    let remove = rect_of(&rt, "room-unquote-0").unwrap();
    click(&mut rt, remove);
    settle(&mut rt, 2);
    assert_eq!(draft(&rt, ROOM), "Opening words\n\nAfter");
    assert!(rect_of(&rt, "room-quote-0").is_none());
    assert!(sent(&rt).is_empty());
}

#[test]
fn the_quote_tray_stays_with_each_rooms_draft_for_the_run() {
    let (mut rt, pane) = room_window(Answer::Taken);
    rt.update(|s, _| {
        let mut other = s.data.rooms.rows[ROOM].clone();
        other.id = "rm_other_quote".into();
        other.title = "Another workroom".into();
        s.data.rooms.rows.insert(other.id.clone(), other);
    });
    write(&mut rt, pane, "For the first room");
    q(&mut rt, pane);
    rt.update(|s, _| {
        s.windows
            .first_mut()
            .panes
            .room_list
            .pick("rm_other_quote".into())
    });
    settle(&mut rt, 2);
    assert!(rect_of(&rt, "room-quote-0").is_none());
    write(&mut rt, pane, "For the other room");
    rt.update(|s, _| s.windows.first_mut().panes.room_list.pick(ROOM.into()));
    settle(&mut rt, 2);
    assert!(rect_of(&rt, "room-quote-0").is_some());
    assert_eq!(
        rt.state.panes.room_posts.drafts.draft(ROOM).unwrap().quotes[0].before,
        "For the first room"
    );
    assert_eq!(draft(&rt, "rm_other_quote"), "For the other room");
}

#[test]
fn a_scripted_room_cannot_post_with_a_pick_and_a_quote_held() {
    let (mut rt, pane) = names_room();
    rt.update(|s, _| s.windows.first_mut().gate.look_only());
    q(&mut rt, pane);
    key(&mut rt, Key::Text("@ha".into()), Mods::default());
    enter(&mut rt);
    assert_eq!(draft(&rt, ROOM), "@Harbor ");
    assert!(rect_of(&rt, "room-quote-0").is_some());
    enter(&mut rt);
    let send = rect_of(&rt, "room-send").unwrap();
    click(&mut rt, send);
    settle(&mut rt, 2);
    assert!(sent(&rt).is_empty(), "a scripted press sent quoted words");
    assert_eq!(draft(&rt, ROOM), "@Harbor ");
    assert!(rect_of(&rt, "room-quote-0").is_some());
}

/// The key of the element that holds the keyboard.
fn keyboard_at(rt: &Runtime<App>) -> Option<(String, [f32; 4])> {
    rt.elements()
        .into_iter()
        .find(|element| element.focused && !element.exiting)
        .map(|element| (element.key.unwrap_or_default(), element.rect))
}

/// Whether the keyboard is inside pane `pane`'s message box.
fn keyboard_in_box(rt: &Runtime<App>, pane: u64) -> bool {
    let (Some((_, at)), Some(area)) = (keyboard_at(rt), rect_of(rt, &box_key(pane))) else {
        return false;
    };
    at[0] >= area[0] && at[1] >= area[1] && at[0] + at[2] <= area[0] + area[2] + 0.5
}

/// `rect` with its left edge moved in, so a click there is not the second
/// click of a double click on the same place: Rune counts a run of clicks
/// by the real clock, which a test does not move.
fn elsewhere(rect: [f32; 4]) -> [f32; 4] {
    [rect[0] + rect[2] * 0.5, rect[1], rect[2] * 0.5, rect[3]]
}

/// The kept request of the person's newest send.
fn newest_pending(rt: &Runtime<App>) -> alfonso_core::wire::rooms::PendingSend {
    rt.state
        .data
        .room_writes
        .pending(ROOM)
        .last()
        .unwrap()
        .clone()
}

/// Gives the replayed room `count` more posts, so its history is longer
/// than the pane.
fn long_history(rt: &mut Runtime<App>, count: u64) {
    rt.update(move |s, _| {
        use alfonso_core::wire::rooms::Happening;
        let read = s
            .sample_picked_room_feed()
            .read
            .as_mut()
            .unwrap()
            .as_mut()
            .unwrap();
        let example = read.events.last().unwrap().clone();
        let first = example.seq + 1;
        for seq in first..first + count {
            let mut event = example.clone();
            event.seq = seq;
            event.what = Happening::Post {
                text: format!("An earlier post, number {seq}"),
                reply_to: None,
                urgent: false,
                verified_words: Vec::new(),
            };
            read.events.push(event);
        }
        read.served = first + count - 1;
        *s.data.room_rows_version += 1;
    });
    settle(rt, 4);
}

#[test]
fn return_and_the_send_button_post_through_the_gate_and_the_room_follows_the_post() {
    let (mut rt, pane) = room_window(Answer::Taken);
    long_history(&mut rt, 40);
    let scope = viewport(pane, ROOM);

    // The window hasn't been active and still for the gate's wait, so
    // Return sends nothing and the words stay.
    rt.update(|s, _| *s.windows.first_mut().gate = Gate::default());
    write(&mut rt, pane, "Hello room");
    enter(&mut rt);
    assert!(
        sent(&rt).is_empty(),
        "a post left that the gate did not allow"
    );
    assert_eq!(draft(&rt, ROOM), "Hello room");

    // Scrolled back to the room's first posts, the person posts.
    rt.update(|s, _| *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s)));
    let up = scope.clone();
    rt.update(move |_, tx| tx.scroll_to_y(up, 0.));
    settle(&mut rt, 4);
    assert_eq!(rt.scroll_at_bottom(&scope), Some(false));
    enter(&mut rt);
    let posts = sent(&rt);
    assert_eq!(posts.len(), 1, "Return posts");
    let (op, body) = &posts[0];
    assert_eq!(*op, Op::CoreRoomPost);
    let id = body["params"]["sendId"].as_str().unwrap().to_string();
    let expected = alfonso_core::wire::rooms::post_params(
        ROOM,
        "Hello room",
        &id,
        body["params"]["now"].as_i64().unwrap(),
        false,
    );
    assert_eq!(body["params"], expected, "core's request, word for word");
    assert_eq!(draft(&rt, ROOM), "", "the words left the message box");
    assert!(keyboard_in_box(&rt, pane), "the box lost the keyboard");
    settle(&mut rt, 4);
    // The receipt marks the person's own post as sent while its event is
    // still on the way, and the room follows its newest posts again.
    let card = card_of(&rt, &format!("sending-{id}")).expect("the post is drawn");
    let window = rect_of(&rt, &crate::holder::pane_key(pane)).unwrap();
    assert!(
        card[0] > window[0] + 40.,
        "the person's own post sits at the right"
    );
    assert!(top_of(&rt, "Sent").is_some());
    assert_eq!(
        rt.scroll_at_bottom(&scope),
        Some(true),
        "the room didn't go to its newest post"
    );

    // The send button posts too, and the keyboard goes back to the box.
    write(&mut rt, pane, "And again");
    let button = rect_of(&rt, "room-send").unwrap();
    click(&mut rt, button);
    settle(&mut rt, 2);
    let posts = sent(&rt);
    assert_eq!(posts.len(), 2, "the send button posts");
    assert_eq!(posts[1].1["params"]["text"], "And again");
    assert_eq!(draft(&rt, ROOM), "");
    assert!(keyboard_in_box(&rt, pane), "the box lost the keyboard");
}

#[test]
fn an_empty_or_blank_box_posts_nothing_and_shift_return_breaks_the_line() {
    let (mut rt, pane) = room_window(Answer::Taken);
    rt.update(move |_, tx| tx.focus(box_key(pane), false));
    settle(&mut rt, 2);
    enter(&mut rt);
    let button = rect_of(&rt, "room-send").unwrap();
    click(&mut rt, button);
    write(&mut rt, pane, "   ");
    enter(&mut rt);
    assert!(sent(&rt).is_empty(), "an empty or blank box posted");
    key(&mut rt, Key::Text("Line one".into()), Mods::default());
    key(
        &mut rt,
        Key::Enter,
        Mods {
            shift: true,
            ..Mods::default()
        },
    );
    key(&mut rt, Key::Text("line two".into()), Mods::default());
    assert!(sent(&rt).is_empty(), "Shift+Return posted");
    assert!(
        draft(&rt, ROOM).contains("Line one\nline two"),
        "Shift+Return didn't start a new line: {:?}",
        draft(&rt, ROOM)
    );
}

#[test]
fn multiline_room_post_sends_both_lines_from_its_box_and_quote_field() {
    for quote in [false, true] {
        let (mut rt, pane) = room_window(Answer::Taken);
        rt.update(|s, _| s.input.plain = alfonso_core::input::KeyChoice::NewLine);
        if quote {
            q(&mut rt, pane);
            key(&mut rt, Key::Up, Mods::default());
            key(&mut rt, Key::Text("First line".into()), Mods::default());
        } else {
            write(&mut rt, pane, "First line");
        }
        enter(&mut rt);
        assert!(sent(&rt).is_empty());
        let held = rt.state.panes.room_posts.drafts.draft(ROOM).unwrap();
        let text = if quote {
            &held.quotes[0].before
        } else {
            &held.text
        };
        assert_eq!(text, "First line\n");
        key(&mut rt, Key::Text("Second line".into()), Mods::default());
        crate::screen_tests::physical_return_with(
            &mut rt,
            Mods {
                shift: true,
                ..Mods::default()
            },
        );
        settle(&mut rt, 2);
        let posts = sent(&rt);
        assert_eq!(posts.len(), 1);
        let text = posts[0].1["params"]["text"].as_str().unwrap();
        assert!(text.contains("First line\nSecond line"), "{text:?}");
        assert_eq!(text.lines().any(|line| line.starts_with("> ")), quote);
    }
}

#[test]
fn the_second_click_of_a_double_click_posts_nothing_more() {
    let (mut rt, pane) = room_window(Answer::Taken);
    write(&mut rt, pane, "One");
    let at = rect_of(&rt, "room-send").unwrap();
    click(&mut rt, at);
    assert_eq!(sent(&rt).len(), 1, "a click posts");
    write(&mut rt, pane, "Two");
    click(&mut rt, at);
    assert_eq!(
        sent(&rt).len(),
        1,
        "the second click of a double click posted"
    );
    assert_eq!(draft(&rt, ROOM), "Two");
}

#[test]
fn urgent_is_offered_in_a_channel_while_the_draft_addresses_someone_and_goes_with_the_post() {
    let (mut rt, pane) = room_window(Answer::Taken);
    let urgent =
        |rt: &Runtime<App>| rt.state.windows.first().panes.room_posts.views.borrow()[&pane].urgent;
    let flip = |rt: &mut Runtime<App>| key(rt, Key::Command('u'), Mods::default());

    write(&mut rt, pane, "ship it");
    assert!(rect_of(&rt, "room-urgent").is_none(), "offered for nobody");
    flip(&mut rt);
    assert!(
        !urgent(&rt),
        "the key turned Urgent on for a post to nobody"
    );

    key(&mut rt, Key::Text(" @Host".into()), Mods::default());
    assert!(
        rect_of(&rt, "room-urgent").is_some(),
        "not offered for a member"
    );
    flip(&mut rt);
    assert!(urgent(&rt), "the key didn't turn Urgent on");
    let switch = rect_of(&rt, "room-urgent").unwrap();
    click(&mut rt, switch);
    assert!(!urgent(&rt), "a press didn't turn Urgent off");
    click(&mut rt, switch);
    settle(&mut rt, 2);
    assert!(urgent(&rt), "a press didn't turn Urgent on");
    assert!(sent(&rt).is_empty(), "the switch sent something");
    key(&mut rt, Key::Escape, Mods::default());
    enter(&mut rt);
    assert_eq!(
        sent(&rt)[0].1["params"]["urgent"],
        true,
        "the post isn't urgent"
    );
    assert!(!urgent(&rt), "Urgent stayed on after the post");

    // On, then the draft stops addressing anyone: the post is not urgent.
    write(&mut rt, pane, "@all again");
    flip(&mut rt);
    assert!(urgent(&rt));
    rt.update(|s, _| {
        send::edit(s, ROOM, |draft| {
            draft.clear();
            draft.insert("nobody named");
        });
    });
    settle(&mut rt, 2);
    assert!(rect_of(&rt, "room-urgent").is_none());
    enter(&mut rt);
    assert_eq!(
        sent(&rt)[1].1["params"].get("urgent"),
        None,
        "a post that addresses nobody went out urgent"
    );

    // A meeting never offers it.
    rt.update(|s, _| s.data.rooms.rows.get_mut(ROOM).unwrap().mode = "meeting".into());
    write(&mut rt, pane, "@all in a meeting");
    assert!(
        rect_of(&rt, "room-urgent").is_none(),
        "a meeting offered Urgent"
    );
}

/// A long post is written in a box that grows upward with it. The person had
/// a box that stopped at six lines and scrolled its words, under a pane that
/// was mostly empty.
#[test]
fn the_message_box_grows_with_a_long_post_up_to_half_its_pane() {
    let (mut rt, pane) = room_window(Answer::Taken);
    let height = |rt: &Runtime<App>| rect_of(rt, &box_key(pane)).expect("the message box")[3];
    let draft = |rt: &mut Runtime<App>, lines: usize| {
        let words = (1..=lines)
            .map(|line| format!("Line {line}"))
            .collect::<Vec<_>>()
            .join("\n");
        rt.update(move |s, _| {
            send::edit(s, ROOM, |draft| {
                draft.clear();
                draft.insert(&words);
            });
        });
        settle(rt, 6);
    };
    let pane_height = rect_of(&rt, &crate::holder::pane_key(pane)).expect("the pane")[3];
    assert!(
        pane_height > 600.,
        "the test needs a pane with room for twelve lines, not {pane_height}"
    );

    draft(&mut rt, 1);
    let one = height(&rt);
    draft(&mut rt, 12);
    let twelve = height(&rt);
    assert!(
        twelve - one >= 11. * 17.5 - 1.,
        "twelve lines grew the box by {} points, less than eleven lines",
        twelve - one
    );

    // Past half the pane the box stops, and its words scroll inside it.
    draft(&mut rt, 80);
    let most = height(&rt);
    assert!(most > twelve, "a longer post did not grow the box further");
    assert!(
        most - one <= pane_height * 0.5,
        "the box grew by {} points in a pane {pane_height} tall",
        most - one
    );
}

#[test]
fn a_pressed_twice_and_a_posts_agree_button_agree_through_the_gate() {
    let (mut rt, pane) = room_window(Answer::Taken);
    let pane_key = crate::holder::pane_key(pane);
    let a = physical_a;
    rt.update(|s, _| *s.windows.first_mut().gate = Gate::default());
    let focus = pane_key.clone();
    rt.update(move |_, tx| tx.focus(focus, true));
    settle(&mut rt, 2);
    a(&mut rt);
    a(&mut rt);
    assert!(
        agreements(&rt).is_empty(),
        "an agreement the gate did not allow"
    );
    wait(&mut rt, 5);

    rt.update(|s, _| *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s)));
    crate::gate::take_authorized();
    // The pointer is on no post: `a` names the newest post someone else
    // wrote, and agrees with it at the second press.
    a(&mut rt);
    assert_eq!(agreements(&rt), [], "the first press agreed");
    assert_eq!(crate::gate::take_authorized(), []);
    assert_eq!(named(&rt, pane), Some(6));
    a(&mut rt);
    assert_eq!(agreements(&rt), [Some(6)], "a didn't agree with post 6");
    assert_eq!(named(&rt, pane), None, "the box still asks");
    assert_eq!(crate::gate::take_authorized(), [posting::agree(ROOM, 6)]);
    // On a post, `a` names that one, and a held key's repeats are no
    // second press.
    point_at(&mut rt, 5);
    a(&mut rt);
    assert_eq!(named(&rt, pane), Some(5));
    for _ in 0..3 {
        rt.repeat_key(KeyEvent {
            key: Key::Text("a".into()),
            mods: Mods::default(),
        });
        settle(&mut rt, 2);
    }
    assert_eq!(agreements(&rt), [Some(6)], "a held key's repeat agreed");
    a(&mut rt);
    assert_eq!(
        agreements(&rt),
        [Some(6), Some(5)],
        "a didn't agree with the post under the pointer"
    );

    point_at(&mut rt, 4);
    let button = rect_of(&rt, &agree_on(pane, 4)).expect("Agree is drawn");
    click(&mut rt, button);
    assert_eq!(
        agreements(&rt),
        [Some(6), Some(5), Some(4)],
        "the Agree button didn't agree"
    );
    assert_eq!(sent(&rt).len(), 3, "something else was sent");
}

/// The second press agrees only with the post the first one named: a newer
/// post doesn't take its place, and after the time, after Escape, with the
/// pointer on another post, or once the post is another one, the press only
/// names a post again.
#[test]
fn the_second_press_of_a_starts_anew_when_the_named_post_no_longer_stands() {
    let start = || {
        let (mut rt, pane) = room_window(Answer::Taken);
        let focus = crate::holder::pane_key(pane);
        rt.update(move |_, tx| tx.focus(focus, true));
        settle(&mut rt, 2);
        point_at(&mut rt, 4);
        physical_a(&mut rt);
        assert_eq!(named(&rt, pane), Some(4));
        (rt, pane)
    };
    let edit = |rt: &mut Runtime<App>, change: fn(&mut alfonso_core::wire::rooms::RoomRead)| {
        rt.update(|s, _| {
            let read = s.sample_picked_room_feed().read.as_mut();
            change(read.unwrap().as_mut().unwrap());
            *s.data.room_rows_version += 1;
        });
        settle(rt, 2);
    };

    // The pointer left the post, and a newer one arrived.
    let (mut rt, pane) = start();
    rt.pointer_move(1., 1.);
    settle(&mut rt, 2);
    edit(&mut rt, |read| {
        let mut newer = read.events.iter().find(|e| e.seq == 6).unwrap().clone();
        newer.seq = read.events.last().unwrap().seq + 1;
        newer.send_id = Some("newer".into());
        read.served = newer.seq;
        read.events.push(newer);
    });
    physical_a(&mut rt);
    assert_eq!(agreements(&rt), [Some(4)], "not the post named");
    assert_eq!(named(&rt, pane), None);

    let (mut rt, pane) = start();
    point_at(&mut rt, 5);
    physical_a(&mut rt);
    assert_eq!(agreements(&rt), [], "agreed though the pointer went on");
    assert_eq!(named(&rt, pane), Some(5), "the pointer's post isn't named");

    let (mut rt, pane) = start();
    wait(&mut rt, 5);
    assert_eq!(named(&rt, pane), None, "the words outlast their time");
    physical_a(&mut rt);
    assert_eq!(agreements(&rt), [], "agreed after the time");
    assert_eq!(named(&rt, pane), Some(4));

    let (mut rt, pane) = start();
    key(&mut rt, Key::Escape, Mods::default());
    assert_eq!(named(&rt, pane), None, "Escape left the words");
    physical_a(&mut rt);
    assert_eq!(agreements(&rt), [], "agreed after Escape");

    let (mut rt, pane) = start();
    edit(&mut rt, |read| {
        read.events.retain(|event| event.seq != 4);
    });
    physical_a(&mut rt);
    assert_eq!(agreements(&rt), [], "agreed with a post that is gone");
    assert_ne!(named(&rt, pane), Some(4));
}

/// Puts the pointer on post `seq`'s card, and lets the window draw what
/// that shows.
fn point_at(rt: &mut Runtime<App>, seq: u64) {
    let [x, y, w, h] = card_of(rt, &format!("post-{seq}")).expect("the post is drawn");
    rt.pointer_move(x + w * 0.3, y + h / 2.);
    settle(rt, 2);
}

/// The key of the Agree button on post `seq` in pane `pane`.
fn agree_on(pane: u64, seq: u64) -> String {
    format!("room-agree-{pane}-{seq}")
}

/// Whether post `seq` in pane `pane` shows its bar of Agree and More.
fn bar_shown(rt: &Runtime<App>, pane: u64, seq: u64) -> bool {
    rect_of(rt, &format!("room-post-bar-{pane}-{seq}")).is_some()
}

/// The post each agreement that went out names, in order.
fn agreements(rt: &Runtime<App>) -> Vec<Option<u64>> {
    sent(rt)
        .into_iter()
        .filter(|(op, body)| *op == Op::CoreRoomSignal && body["params"]["kind"] == posting::AGREE)
        .map(|(_, body)| body["params"]["seq"].as_u64())
        .collect()
}

#[test]
fn pointing_at_a_post_shows_its_bar_and_agree_sends_that_post_through_the_gate() {
    let (mut rt, pane) = room_window(Answer::Taken);
    assert!(
        !bar_shown(&rt, pane, 4),
        "the bar shows with the pointer elsewhere"
    );
    point_at(&mut rt, 4);
    assert!(bar_shown(&rt, pane, 4), "pointing at post 4 shows no bar");
    assert!(!bar_shown(&rt, pane, 5), "post 5's bar shows too");
    // Over the first post of a run, the bar sits in the name row above the
    // card, at its right.
    let [x, y, w, h] = rect_of(&rt, &format!("room-post-bar-{pane}-4")).unwrap();
    let card = card_of(&rt, "post-4").unwrap();
    assert!(
        y + h < card[1] && (x + w - card[0] - card[2]).abs() < 1.5,
        "the first post's bar sits over its card's top right: {:?} over {card:?}",
        [x, y, w, h]
    );
    let agree = element(&rt, &agree_on(pane, 4));
    assert_eq!(
        (agree.role, agree.label.as_deref()),
        ("button", Some("Agree"))
    );
    crate::gate::take_authorized();
    click(&mut rt, agree.rect);
    settle(&mut rt, 2);
    assert_eq!(agreements(&rt), [Some(4)]);
    assert_eq!(
        crate::gate::take_authorized(),
        [posting::agree(ROOM, 4)],
        "the gate passed something other than agreeing with post 4"
    );

    // Prefrontal has no way to take it back: Agree draws as done, and
    // neither a second press nor the key sends again. Its fill may take a
    // few frames to come to rest.
    let done = rt.state.palette.picked_wash;
    let drawn = (0..60).any(|_| {
        rt.frame(1. / 60.);
        element(&rt, &agree_on(pane, 4)).fill == done
    });
    assert!(drawn, "Agree doesn't draw as done");
    rt.frame(1.);
    click(&mut rt, elsewhere(agree.rect));
    let focus = crate::holder::pane_key(pane);
    rt.update(move |_, tx| tx.focus(focus, false));
    point_at(&mut rt, 4);
    physical_a(&mut rt);
    assert_eq!(agreements(&rt), [Some(4)], "post 4 was agreed with twice");
}

#[test]
fn moving_the_pointer_from_post_to_post_moves_the_bar_and_builds_no_post_again() {
    use crate::screen_tests::kept_rows::List;
    let (mut rt, pane) = room_window(Answer::Taken);
    point_at(&mut rt, 4);
    assert!(bar_shown(&rt, pane, 4));
    let built = List::Room.count();
    point_at(&mut rt, 5);
    assert!(
        bar_shown(&rt, pane, 5) && !bar_shown(&rt, pane, 4),
        "the bar didn't move to post 5"
    );
    // A post that continues a run has no name row: its bar sits inside its
    // own card's top right, never over the post above.
    let bar = rect_of(&rt, &format!("room-post-bar-{pane}-5")).unwrap();
    let card = card_of(&rt, "post-5").unwrap();
    assert!(
        bar[1] > card[1] && (bar[0] + bar[2] - card[0] - card[2]).abs() < 1.5,
        "post 5's bar sits inside its card's top right: {bar:?} in {card:?}"
    );
    // Onto the bar itself, which floats over the posts: it stays.
    rt.pointer_move(bar[0] + bar[2] / 2., bar[1] + bar[3] / 2.);
    settle(&mut rt, 2);
    assert!(
        bar_shown(&rt, pane, 5),
        "the bar went as the pointer reached it"
    );
    point_at(&mut rt, 6);
    assert!(bar_shown(&rt, pane, 6) && !bar_shown(&rt, pane, 5));
    assert_eq!(
        List::Room.count(),
        built,
        "pointing at another post built posts again"
    );
}

#[test]
fn more_opens_the_posts_menu_whose_agree_agrees_with_that_post() {
    use crate::screen_tests::menus::{labels, pick};
    let (mut rt, pane) = room_window(Answer::Taken);
    point_at(&mut rt, 5);
    let more = rect_of(&rt, &format!("room-post-more-{pane}-5")).expect("More is drawn");
    click(&mut rt, more);
    settle(&mut rt, 2);
    assert_eq!(
        labels(&rt),
        ["Copy post", "Next link", "Quote post", "Agree"]
    );
    pick(&mut rt, "Agree");
    settle(&mut rt, 2);
    assert_eq!(agreements(&rt), [Some(5)]);
}

#[test]
fn the_message_box_offers_no_agree_of_its_own() {
    let (mut rt, pane) = room_window(Answer::Taken);
    let agrees = |rt: &Runtime<App>| -> Vec<rune::ElementInfo> {
        rt.elements()
            .into_iter()
            .filter(|e| !e.exiting && e.label.as_deref() == Some(rules::AGREE_LABEL))
            .collect()
    };
    assert!(
        agrees(&rt).is_empty(),
        "an Agree with the pointer on no post: {:?}",
        agrees(&rt)
            .iter()
            .map(|e| e.key.clone())
            .collect::<Vec<_>>()
    );
    point_at(&mut rt, 5);
    let composer = rect_of(&rt, "room-composer").expect("the message box is drawn");
    let shown = agrees(&rt);
    assert_eq!(
        shown
            .iter()
            .map(|e| e.key.clone().unwrap_or_default())
            .collect::<Vec<_>>(),
        [agree_on(pane, 5)],
        "an Agree that isn't the post's under the pointer"
    );
    assert!(
        shown.iter().all(|e| !inside(composer, centre(e.rect))),
        "an Agree inside the message box"
    );
}

/// The element keyed `key`, as drawn.
fn element(rt: &Runtime<App>, key: &str) -> rune::ElementInfo {
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key) && !e.exiting)
        .unwrap_or_else(|| panic!("{key} is not drawn"))
}

/// How many posts went, tries again included.
fn posts_tried(rt: &Runtime<App>) -> usize {
    sent(rt)
        .iter()
        .filter(|(op, _)| *op == Op::CoreRoomPost)
        .count()
}

/// Moves the window's clock on `seconds`, a second a frame.
fn wait(rt: &mut Runtime<App>, seconds: usize) {
    for _ in 0..seconds {
        rt.frame(1.);
    }
}

/// A post whose answer was lost goes again by itself under the same
/// request, as one that never left does: Prefrontal keys a post by its
/// sendId, so a repeat returns the first receipt and never posts twice. It
/// has no mark saying it may have arrived; once it has waited six seconds
/// its mark says Prefrontal can't be reached, and its menu deletes it,
/// sending nothing.
#[test]
fn a_post_with_no_answer_goes_again_by_itself_under_the_same_request() {
    use crate::screen_tests::menus::{labels, pick, secondary};
    let (mut rt, pane) = room_window(Answer::Lost);
    write(&mut rt, pane, "Maybe arrived");
    enter(&mut rt);
    settle(&mut rt, 3);
    let id = newest_pending(&rt).id;
    let mark = mark_key(&id);
    assert!(card_of(&rt, &format!("sending-{id}")).is_some());
    assert!(
        matches!(
            newest_pending(&rt).state,
            alfonso_core::wire::outbox::SendState::TryLater(_)
        ),
        "a post whose answer was lost doesn't wait"
    );
    assert_eq!(
        draft(&rt, ROOM),
        "",
        "a post whose answer was lost came back to the box"
    );
    assert_eq!(posts_tried(&rt), 1);
    wait(&mut rt, 6);
    assert_eq!(posts_tried(&rt), 2, "it didn't go again by itself");
    let bytes = sent_bytes(&rt);
    assert_eq!(
        bytes[0], bytes[1],
        "a try changed the request, its id or time"
    );
    let drawn = element(&rt, &mark);
    assert_eq!(
        drawn.text.as_deref(),
        Some("Can\u{2019}t reach Agent Coordination")
    );
    assert_eq!(drawn.help.as_deref(), Some(unsent::TRY_NOW));
    assert!(top_of(&rt, unsent::MAY_NOT_HAVE_ARRIVED).is_none());

    rt.update(|s, _| *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s)));
    let tried = sent(&rt).len();
    let at = rect_of(&rt, &mark).unwrap();
    secondary(&mut rt, at);
    assert_eq!(labels(&rt), ["Copy text", "Delete"]);
    pick(&mut rt, "Delete");
    settle(&mut rt, 2);
    assert!(
        rt.state.data.room_writes.pending(ROOM).is_empty(),
        "Delete kept the post"
    );
    assert!(card_of(&rt, &format!("sending-{id}")).is_none());
    assert_eq!(sent(&rt).len(), tried, "Delete sent something");
}

/// A post the module refused stays where it was, under a brick-red mark
/// that says why, with no line over the message box and nothing back in
/// the box. It never goes again by itself; its menu's Edit puts its words
/// after what the box holds and takes it off the list.
#[test]
fn a_refused_post_stays_marked_and_edit_puts_its_words_after_the_boxs() {
    use crate::screen_tests::menus::{labels, pick};
    let (mut rt, pane) = room_window(Answer::Refused);
    write(&mut rt, pane, "Refused words");
    enter(&mut rt);
    settle(&mut rt, 3);
    assert_eq!(
        rt.state.data.room_writes.pending(ROOM).len(),
        1,
        "the refused post left the list"
    );
    let id = newest_pending(&rt).id;
    let mark = mark_key(&id);
    assert_eq!(draft(&rt, ROOM), "", "the words came back to the box");
    let card = card_of(&rt, &format!("sending-{id}")).expect("the post left");
    let drawn = element(&rt, &mark);
    assert_eq!(drawn.text.as_deref(), Some(unsent::COULDNT_BE_SENT));
    assert_eq!(
        drawn.help.as_deref(),
        Some("this computer refused the post")
    );
    assert!(
        drawn
            .label
            .unwrap()
            .contains("this computer refused the post")
    );
    assert!(drawn.rect[1] > card[1], "the mark isn't under its post");
    let area = rect_of(&rt, &box_key(pane)).unwrap();
    assert!(
        !rt.elements().iter().any(|e| e
            .text
            .as_deref()
            .is_some_and(|t| t.starts_with("Not posted"))
            && e.rect[1] < area[1]
            && e.rect[1] > card[1] + card[3]),
        "a line over the message box says it wasn't posted"
    );
    wait(&mut rt, 70);
    assert_eq!(posts_tried(&rt), 1, "a refused post went again");

    write(&mut rt, pane, "New words");
    let at = rect_of(&rt, &mark).unwrap();
    click(&mut rt, at);
    assert_eq!(labels(&rt), ["Edit", "Delete"]);
    pick(&mut rt, "Edit");
    settle(&mut rt, 2);
    assert_eq!(draft(&rt, ROOM), "New words\nRefused words");
    assert_eq!(
        send::shown(&rt.state, ROOM).unwrap().focus,
        "New words\nRefused words".len(),
        "the caret isn't after the words that came back"
    );
    assert!(rt.state.data.room_writes.pending(ROOM).is_empty());
    assert!(card_of(&rt, &format!("sending-{id}")).is_none());
    assert_eq!(sent(&rt).len(), 1, "Edit sent something");
}

/// A post that couldn't reach Prefrontal reads as on its way for six
/// seconds, then says so; it goes again by itself every five seconds
/// under the same request, at once when the person comes back to the
/// window, and when they press its mark, through the gate. Once the module
/// takes it, the mark goes.
#[test]
fn a_post_that_cant_reach_its_module_goes_again_every_five_seconds_under_the_same_request() {
    use crate::screen_tests::menus::{labels, secondary};
    let (mut rt, pane) = room_window(Answer::Unreachable);
    write(&mut rt, pane, "Hello again");
    enter(&mut rt);
    let id = newest_pending(&rt).id;
    let mark = mark_key(&id);
    assert_eq!(draft(&rt, ROOM), "");
    assert!(card_of(&rt, &format!("sending-{id}")).is_some());
    assert!(top_of(&rt, unsent::SENDING).is_some());
    assert!(rect_of(&rt, &mark).is_none(), "marked at once");
    assert_eq!(posts_tried(&rt), 1);
    wait(&mut rt, 4);
    assert_eq!(posts_tried(&rt), 1, "it went again before five seconds");
    assert!(rect_of(&rt, &mark).is_none(), "marked before six seconds");
    wait(&mut rt, 1);
    assert_eq!(posts_tried(&rt), 2, "it didn't go again at five seconds");
    wait(&mut rt, 1);
    let drawn = element(&rt, &mark);
    assert_eq!(
        drawn.text.as_deref(),
        Some("Can\u{2019}t reach Agent Coordination")
    );
    assert_eq!(drawn.help.as_deref(), Some(unsent::TRY_NOW));
    wait(&mut rt, 3);
    assert_eq!(
        posts_tried(&rt),
        2,
        "it went again before five more seconds"
    );
    wait(&mut rt, 2);
    assert_eq!(posts_tried(&rt), 3, "it didn't go again five seconds later");
    let bytes = sent_bytes(&rt);
    assert!(
        bytes.iter().all(|sent| *sent == bytes[0]),
        "a try changed the request, its id or time"
    );

    // Coming back to the window sends it at once.
    rt.update(|s, tx| crate::windows::focus(s, true, tx));
    rt.frame(0.);
    assert_eq!(posts_tried(&rt), 4, "coming back to the window didn't try");
    rt.update(|s, _| *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s)));

    // Its menu copies or deletes it.
    let at = rect_of(&rt, &mark).unwrap();
    secondary(&mut rt, at);
    assert_eq!(labels(&rt), ["Copy text", "Delete"]);
    crate::screen_tests::menus::dismiss(&mut rt, true);

    // Pressing the mark tries now, through the gate; this time the
    // module takes it.
    rt.state.room_calls.as_mut().unwrap().reply = Box::new(|_| {
        Ok(
            json!({"result": {"roomId": ROOM, "eventId": "event-1", "state": "committed"}})
                .to_string()
                .into_bytes(),
        )
    });
    crate::gate::take_authorized();
    let at = rect_of(&rt, &mark).unwrap();
    click(&mut rt, at);
    settle(&mut rt, 2);
    assert_eq!(posts_tried(&rt), 5, "Try now didn't send");
    assert_eq!(
        crate::gate::take_authorized(),
        [posting::post(ROOM, "Hello again")]
    );
    assert!(
        rect_of(&rt, &mark).is_none(),
        "the taken post is still marked"
    );
    assert!(top_of(&rt, "Sent").is_some());
    wait(&mut rt, 10);
    assert_eq!(posts_tried(&rt), 5, "a taken post went again");
}

/// A busy Prefrontal that asks to be left a while is left that long, and
/// at least thirty seconds, and its post says it waits for Prefrontal.
#[test]
fn a_post_to_a_busy_module_waits_as_long_as_it_asks_and_at_least_thirty_seconds() {
    let (mut rt, pane) = room_window(Answer::Busy(1_000));
    write(&mut rt, pane, "Not so fast");
    enter(&mut rt);
    let id = newest_pending(&rt).id;
    wait(&mut rt, 29);
    assert_eq!(posts_tried(&rt), 1, "it went again before thirty seconds");
    assert_eq!(
        element(&rt, &mark_key(&id)).text.as_deref(),
        Some("Waiting for Agent Coordination")
    );
    wait(&mut rt, 1);
    assert_eq!(posts_tried(&rt), 2, "it didn't go again at thirty seconds");
}

/// The module's own copy of a post that waited takes its place, at the
/// same height, and the mark goes.
#[test]
fn a_waiting_posts_arrival_replaces_it_where_it_stood() {
    let (mut rt, pane) = room_window(Answer::Unreachable);
    write(&mut rt, pane, "Here at last");
    enter(&mut rt);
    let id = newest_pending(&rt).id;
    wait(&mut rt, 7);
    assert!(rect_of(&rt, &mark_key(&id)).is_some());
    let card = card_of(&rt, &format!("sending-{id}")).unwrap();
    // Prefrontal's copy carries the time the post was first sent.
    let at = newest_pending(&rt).params["now"].as_i64();
    let landed = id.clone();
    rt.update(move |s, _| {
        room_read(s, |read| {
            arrived(read, landed, "Here at last");
            read.events.last_mut().unwrap().at = at;
        })
    });
    settle(&mut rt, 4);
    assert!(rt.state.data.room_writes.pending(ROOM).is_empty());
    assert!(rect_of(&rt, &mark_key(&id)).is_none());
    let seq = rt
        .state
        .picked_room_feed(crate::state::FIRST)
        .read
        .as_ref()
        .and_then(|read| read.as_ref().ok())
        .map(|read| read.served)
        .unwrap();
    let stored = card_of(&rt, &format!("post-{seq}")).expect("the copy is drawn");
    assert!(
        (stored[1] - card[1]).abs() < 0.5 && (stored[3] - card[3]).abs() < 0.5,
        "the post moved from {card:?} to {stored:?}"
    );
    wait(&mut rt, 10);
    assert_eq!(posts_tried(&rt), 2, "tries went on after it arrived");
}

fn leave_room(rt: &mut Runtime<App>) {
    rt.update(|s, _| {
        let mut other = s.data.rooms.rows[ROOM].clone();
        other.id = "rm_other".into();
        other.title = "Other Room".into();
        s.data.rooms.rows.insert(other.id.clone(), other.clone());
        s.windows.first_mut().panes.room_list.pick(other.id.clone());
        let (feed, writes) = s.data.sample_room_feed(&other.id);
        feed.begin_follow(writes, &other);
    });
    rt.frame(0.);
    assert_eq!(
        rt.state
            .picked_room_feed(crate::state::FIRST)
            .room
            .as_deref(),
        Some("rm_other")
    );
}

fn return_to_room(rt: &mut Runtime<App>) {
    rt.update(|s, _| crate::live_room_posts_readings(s));
    rt.frame(0.);
    assert_eq!(rt.state.windows.first().panes.room_list.held(), Some(ROOM));
}

fn wait_for_room_control(rt: &mut Runtime<App>, key: &str) -> [f32; 4] {
    for _ in 0..12 {
        if let Some(rect) = rect_of(rt, key) {
            return rect;
        }
        rt.frame(0.);
    }
    panic!("room control did not appear: {key}");
}

/// Coming back to a room sends nothing again by itself before a post's
/// wait is over, and a press on the mark of a post whose answer was lost
/// sends its first request once more, exactly once.
#[test]
fn room_retry_after_return_sends_the_same_operation_and_id_once() {
    let (mut rt, pane) = room_window(Answer::Lost);
    write(&mut rt, pane, "Did this reach the room?");
    enter(&mut rt);
    let original = sent(&rt);
    assert_eq!(original.len(), 1);
    let id = newest_pending(&rt).id;

    leave_room(&mut rt);
    return_to_room(&mut rt);
    assert_eq!(sent(&rt).len(), 1, "returning retried before its wait");
    wait(&mut rt, 6);
    let mark = wait_for_room_control(&mut rt, &mark_key(&id));
    let tried = sent(&rt).len();
    rt.update(|s, _| *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s)));
    click(&mut rt, mark);
    settle(&mut rt, 2);

    let sends = sent(&rt);
    assert_eq!(
        sends.len(),
        tried + 1,
        "a retry press must send exactly once"
    );
    assert!(
        sends.iter().all(|send| *send == original[0]),
        "retry changed the operation or send id"
    );
}

/// A refusal that lands while another room shows stays with its post: back
/// in its room, the post is marked as not sent, nothing comes back into the
/// box, and nothing is sent.
#[test]
fn room_refusal_received_while_away_stays_with_its_post() {
    use alfonso_core::wire::rooms::{EventFailure, post_params};
    let (mut rt, _) = room_window(Answer::Taken);
    rt.update(|s, _| {
        let params = post_params(ROOM, "Words left behind", "held-post", s.model.now, false);
        s.data.begin_room_send(Op::CoreRoomPost, params);
    });
    leave_room(&mut rt);
    rt.update(|s, _| {
        s.data.finish_room_send(
            ROOM,
            "held-post",
            Err(EventFailure::Refused("The room refused it".into())),
        );
    });
    rt.frame(0.);
    assert_eq!(draft(&rt, "rm_other"), "", "another room took the refusal");
    return_to_room(&mut rt);

    let mark = wait_for_room_control(&mut rt, &mark_key("held-post"));
    let card = card_of(&rt, "sending-held-post").expect("the post is drawn");
    assert!(mark[1] > card[1], "the mark isn't under its post");
    assert_eq!(
        element(&rt, &mark_key("held-post")).help.as_deref(),
        Some("The room refused it")
    );
    assert_eq!(
        draft(&rt, ROOM),
        "",
        "the refused words came back to the box"
    );
    assert!(sent(&rt).is_empty(), "visiting a room resent its refusal");
}

#[test]
fn each_room_keeps_its_own_draft() {
    let (mut rt, pane) = room_window(Answer::Taken);
    rt.update(|s, _| {
        let mut two = s.data.rooms.rows[ROOM].clone();
        two.id = "rm_two".into();
        two.title = "Two".into();
        s.data.rooms.rows.insert("rm_two".into(), two);
    });
    let pick = |rt: &mut Runtime<App>, room: &'static str| {
        rt.update(move |s, _| s.windows.first_mut().panes.room_list.pick(room.into()));
        settle(rt, 3);
    };
    write(&mut rt, pane, "For room one");
    pick(&mut rt, "rm_two");
    assert_eq!(draft(&rt, "rm_two"), "", "room one's draft came along");
    assert!(top_of(&rt, "For room one").is_none());
    write(&mut rt, pane, "For two");
    pick(&mut rt, ROOM);
    assert_eq!(
        draft(&rt, ROOM),
        "For room one",
        "room one's draft was lost"
    );
    assert_eq!(draft(&rt, "rm_two"), "For two");
    assert!(sent(&rt).is_empty());
}

/// How many times the read position was asked to move, and through which
/// events.
fn marks(rt: &Runtime<App>) -> Vec<u64> {
    sent(rt)
        .into_iter()
        .filter(|(op, _)| *op == Op::CoreRoomMarkRead)
        .map(|(_, body)| body["params"]["throughSeq"].as_u64().unwrap())
        .collect()
}

/// A new event in the replayed room, unread.
fn one_more(rt: &mut Runtime<App>) {
    rt.update(|s, _| {
        let room = s.data.rooms.rows.get_mut(ROOM).unwrap();
        room.head_seq += 1;
        room.unread = Some(1);
    });
    settle(rt, 3);
}

/// Without another try, a room the person has read stays bold in the list
/// until something else happens in it.
#[test]
fn a_read_position_whose_answer_was_lost_goes_again_after_a_pause() {
    let (mut rt, _) = room_window(Answer::Lost);
    rt.update(|s, _| s.data.rooms.rows.get_mut(ROOM).unwrap().unread = Some(2));
    rt.window_focus(true);
    settle(&mut rt, 2);
    let head = rt.state.data.rooms.rows[ROOM].head_seq;
    assert_eq!(marks(&rt), [head], "the next try waits");
    std::thread::sleep(std::time::Duration::from_millis(1010));
    settle(&mut rt, 2);
    assert_eq!(marks(&rt), [head, head]);
}

#[test]
fn the_read_position_moves_while_the_newest_post_is_in_sight_in_the_active_window() {
    let (mut rt, pane) = room_window(Answer::Taken);
    rt.update(|s, _| s.data.rooms.rows.get_mut(ROOM).unwrap().unread = Some(2));
    settle(&mut rt, 3);
    assert!(marks(&rt).is_empty(), "an inactive window moved it");
    let head = rt.state.data.rooms.rows[ROOM].head_seq;

    rt.window_focus(true);
    settle(&mut rt, 3);
    assert_eq!(marks(&rt), [head], "the active window didn't move it");
    settle(&mut rt, 3);
    assert_eq!(marks(&rt), [head], "moved twice for one post");
    one_more(&mut rt);
    assert_eq!(marks(&rt), [head, head + 1], "a new post didn't move it");

    // Scrolled up to earlier posts: the newest isn't in sight.
    rt.update(move |s, _| {
        s.windows
            .first_mut()
            .panes
            .room_posts
            .views
            .get_mut()
            .get_mut(&pane)
            .unwrap()
            .scrolled_up = true;
    });
    one_more(&mut rt);
    assert_eq!(marks(&rt).len(), 2, "moved while scrolled up");

    // Back at the newest post, in a window that is no longer active.
    rt.window_focus(false);
    rt.update(move |s, _| {
        s.windows
            .first_mut()
            .panes
            .room_posts
            .views
            .get_mut()
            .get_mut(&pane)
            .unwrap()
            .scrolled_up = false;
    });
    one_more(&mut rt);
    assert_eq!(marks(&rt).len(), 2, "moved in an inactive window");
    rt.window_focus(true);
    settle(&mut rt, 3);
    assert_eq!(marks(&rt), [head, head + 1, head + 3]);
}

#[test]
fn a_window_a_script_drives_never_moves_the_read_position() {
    let (mut rt, _) = room_window(Answer::Taken);
    rt.update(|s, _| {
        s.data.rooms.rows.get_mut(ROOM).unwrap().unread = Some(2);
        s.windows.first_mut().gate.look_only();
    });
    rt.window_focus(true);
    settle(&mut rt, 3);
    one_more(&mut rt);
    assert!(
        marks(&rt).is_empty(),
        "a picture of the room marked it read"
    );
}

#[test]
fn join_sends_through_the_gate() {
    let (mut rt, _) = room_window(Answer::Lost);
    rt.update(|s, _| s.data.rooms.rows.get_mut(ROOM).unwrap().can_post = false);
    settle(&mut rt, 3);
    let join = rect_of(&rt, "room-join").expect("Join is offered");
    rt.update(|s, _| *s.windows.first_mut().gate = Gate::default());
    click(&mut rt, join);
    assert!(sent(&rt).is_empty(), "a join the gate did not allow");
    rt.update(|s, _| *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s)));
    rt.frame(1.);
    click(&mut rt, elsewhere(join));
    settle(&mut rt, 2);
    let posts = sent(&rt);
    assert_eq!(posts.len(), 1);
    assert_eq!(posts[0].0, Op::CoreRoomJoin);
    assert_eq!(posts[0].1["params"]["roomId"], ROOM);
    assert!(
        rt.state
            .picked_room_feed(crate::state::FIRST)
            .acted
            .is_some(),
        "how the join went isn't shown"
    );
}

#[test]
fn a_window_a_script_drives_sends_nothing_whatever_is_pressed_or_typed() {
    let (mut rt, pane) = room_window(Answer::Lost);
    // One post whose answer was lost, waited long enough that its mark
    // offers Try now.
    write(&mut rt, pane, "Before the script");
    enter(&mut rt);
    settle(&mut rt, 2);
    let id = newest_pending(&rt).id;
    wait(&mut rt, 6);
    let before = sent(&rt).len();
    rt.update(|s, _| s.windows.first_mut().gate.look_only());
    rt.frame(1.);

    write(&mut rt, pane, "@all scripted words");
    enter(&mut rt);
    let send = rect_of(&rt, "room-send").unwrap();
    click(&mut rt, send);
    let retry = rect_of(&rt, &mark_key(&id)).unwrap();
    click(&mut rt, retry);
    point_at(&mut rt, 4);
    let agree = rect_of(&rt, &agree_on(pane, 4)).unwrap();
    click(&mut rt, agree);
    let focus = crate::holder::pane_key(pane);
    rt.update(move |_, tx| tx.focus(focus, true));
    settle(&mut rt, 2);
    for _ in 0..2 {
        key(&mut rt, Key::Text("a".into()), Mods::default());
    }
    rt.update(|s, _| s.data.rooms.rows.get_mut(ROOM).unwrap().can_post = false);
    settle(&mut rt, 3);
    let join = rect_of(&rt, "room-join").unwrap();
    click(&mut rt, join);
    assert_eq!(
        sent(&rt).len(),
        before,
        "a scripted press or key sent something"
    );
}

#[test]
fn escape_leaves_the_message_box_for_the_pane_and_return_goes_back() {
    let (mut rt, pane) = room_window(Answer::Taken);
    let pane_key = crate::holder::pane_key(pane);
    write(&mut rt, pane, "Half a thought");
    assert!(keyboard_in_box(&rt, pane));
    key(&mut rt, Key::Escape, Mods::default());
    assert_eq!(
        keyboard_at(&rt).map(|(key, _)| key),
        Some(pane_key.clone()),
        "Esc left the keyboard in the box"
    );
    assert_eq!(draft(&rt, ROOM), "Half a thought", "Esc changed the words");
    enter(&mut rt);
    assert!(
        keyboard_in_box(&rt, pane),
        "Return didn't go back into the box"
    );
    assert!(sent(&rt).is_empty(), "Return on the pane posted");
}

/// Tab in the room's message box is the box's own, as in a chat: it moves to
/// no pane and to no other control, and what is written stays as it was.
#[test]
fn tab_in_the_message_box_keeps_the_keyboard_and_the_draft() {
    let (mut rt, pane) = room_window(Answer::Taken);
    write(&mut rt, pane, "Half a thought");
    for shift in [false, true] {
        let mods = Mods {
            shift,
            ..Mods::default()
        };
        key(&mut rt, Key::Tab, mods);
        assert!(
            keyboard_in_box(&rt, pane),
            "Tab took the keyboard out of the message box"
        );
        assert_eq!(draft(&rt, ROOM), "Half a thought", "Tab changed the words");
    }
    assert!(sent(&rt).is_empty(), "Tab posted");
}

/// A room list read in which the picked room's `can_post` is `can`, as the
/// live list read lands one.
fn room_list_says(s: &mut App, can: bool) {
    let mut room = s.data.rooms.rows[ROOM].clone();
    room.can_post = can;
    s.data
        .apply_rooms(alfonso_core::wire::snapshot::Update::All {
            rows: vec![room],
            at: None,
        });
}

/// Settles the window until it is at rest, lands `change`, and checks the
/// frame after it built the room's pane again. Drops what the gate passed
/// until then.
fn change_under(rt: &mut Runtime<App>, pane: u64, change: impl FnOnce(&mut App)) {
    use crate::screen_tests::pane_cells::{after_change, assert_kept};
    assert_kept(rt);
    let built = after_change(rt, change);
    assert!(
        built.contains(&pane),
        "the read did not build the room's pane again: {built:?}"
    );
    crate::gate::take_authorized();
}

fn centre([x, y, w, h]: [f32; 4]) -> (f32, f32) {
    (x + w / 2., y + h / 2.)
}

fn inside([x, y, w, h]: [f32; 4], (px, py): (f32, f32)) -> bool {
    px >= x && px <= x + w && py >= y && py <= y + h
}

#[test]
fn agree_after_a_read_says_the_person_cannot_post_sends_nothing_and_join_joins() {
    let (mut rt, pane) = room_window(Answer::Taken);
    point_at(&mut rt, 4);
    let agree = rect_of(&rt, &agree_on(pane, 4)).expect("Agree is drawn");
    change_under(&mut rt, pane, |s| room_list_says(s, false));
    assert!(
        rect_of(&rt, &agree_on(pane, 4)).is_none(),
        "Agree is still drawn"
    );
    let join = rect_of(&rt, "room-join").expect("Join is offered");
    click(&mut rt, agree);
    settle(&mut rt, 2);
    // A press where Agree stood acts on what stands there now: the post,
    // which sends nothing.
    assert!(
        sent(&rt).is_empty(),
        "a press where Agree stood sent {:?}",
        sent(&rt)
    );
    crate::gate::take_authorized();
    rt.frame(1.);
    click(&mut rt, elsewhere(join));
    settle(&mut rt, 2);
    let posts = sent(&rt);
    let last = posts.last().expect("Join sent");
    assert_eq!(posts.len(), 1);
    assert_eq!(last.0, Op::CoreRoomJoin);
    assert_eq!(last.1["params"]["roomId"], ROOM);
    assert_eq!(
        crate::gate::take_authorized(),
        [posting::act(Op::CoreRoomJoin, ROOM).operation]
    );
}

#[test]
fn join_after_a_read_says_the_person_can_post_sends_nothing_and_agree_agrees() {
    let (mut rt, pane) = room_window(Answer::Taken);
    rt.update(|s, _| room_list_says(s, false));
    settle(&mut rt, 3);
    point_at(&mut rt, 4);
    assert!(
        rect_of(&rt, &agree_on(pane, 4)).is_none(),
        "Agree is offered to someone who isn't in the room"
    );
    let join = rect_of(&rt, "room-join").expect("Join is offered");
    change_under(&mut rt, pane, |s| room_list_says(s, true));
    assert!(rect_of(&rt, "room-join").is_none(), "Join is still offered");
    click(&mut rt, join);
    settle(&mut rt, 2);
    assert!(
        sent(&rt).is_empty(),
        "a press where Join stood sent {:?}",
        sent(&rt)
    );
    crate::gate::take_authorized();
    rt.frame(1.);
    point_at(&mut rt, 4);
    let agree = rect_of(&rt, &agree_on(pane, 4)).expect("Agree is drawn");
    click(&mut rt, agree);
    settle(&mut rt, 2);
    let posts = sent(&rt);
    let last = posts.last().expect("Agree sent");
    assert_eq!(posts.len(), 1);
    assert_eq!(last.0, Op::CoreRoomSignal);
    assert_eq!(last.1["params"]["kind"], posting::AGREE);
    assert_eq!(last.1["params"]["roomId"], ROOM);
    assert_eq!(last.1["params"]["seq"], 4);
    assert_eq!(crate::gate::take_authorized(), [posting::agree(ROOM, 4)]);
}

/// The room read held now, changed by `edit`, landing as a read lands.
fn room_read(s: &mut App, edit: impl FnOnce(&mut alfonso_core::wire::rooms::RoomRead)) {
    let mut read = s
        .picked_room_feed(crate::state::FIRST)
        .read
        .clone()
        .expect("a read is held")
        .expect("the read worked");
    edit(&mut read);
    let (feed, writes) = s.data.sample_room_feed(ROOM);
    feed.apply_follow(writes, ROOM, Ok((read, vec![])), None);
}

/// Esc hands the keyboard from the message box to the pane. While a text
/// field holds the keyboard, Rune reaches its words through the field's
/// accessor at every commit, which writes the room's state and builds the
/// pane each time, so the window never rests with it there.
fn to_the_pane(rt: &mut Runtime<App>, pane: u64) {
    key(rt, Key::Escape, Mods::default());
    assert!(
        !keyboard_in_box(rt, pane),
        "the message box still holds the keyboard"
    );
}

/// A post that went with no answer, with its pending id.
fn lost_post(rt: &mut Runtime<App>, pane: u64, words: &str) -> String {
    write(rt, pane, words);
    enter(rt);
    settle(rt, 3);
    newest_pending(rt).id.clone()
}

/// A read holding the person's post `id` with `words`, as it lands once the
/// post arrived.
fn arrived(read: &mut alfonso_core::wire::rooms::RoomRead, id: String, words: &str) {
    use alfonso_core::wire::rooms::Happening;
    let mut post = read
        .events
        .iter()
        .rev()
        .find(|event| matches!(event.what, Happening::Post { .. }))
        .expect("a post in the read")
        .clone();
    post.seq = read.events.last().unwrap().seq + 1;
    post.send_id = Some(id);
    let author = post
        .author
        .get_or_insert_with(|| read.members[0].identity.clone().into());
    author.identity.harness = "ck-operator".into();
    author.identity.session = "operator".into();
    if let Happening::Post { text, .. } = &mut post.what {
        *text = words.into();
    }
    read.served = post.seq;
    read.events.push(post);
}

/// A read with one more event than the read held, as a read lands when
/// someone posted.
fn one_event_more(read: &mut alfonso_core::wire::rooms::RoomRead) {
    let mut later = read.events.last().unwrap().clone();
    later.seq += 1;
    later.send_id = None;
    read.served = later.seq;
    read.events.push(later);
}

/// The posts that went, leaving out where the read position moved to.
fn posts_sent(rt: &Runtime<App>) -> Vec<(Op, Value)> {
    sent(rt)
        .into_iter()
        .filter(|(op, _)| *op != Op::CoreRoomMarkRead)
        .collect()
}

#[test]
fn send_with_the_keyboard_in_the_box_after_a_read_posts_the_words_shown() {
    let (mut rt, pane) = room_window(Answer::Taken);
    write(&mut rt, pane, "Still typing");
    rt.update(|s, _| room_read(s, one_event_more));
    rt.frame(1.);
    let send = rect_of(&rt, "room-send").expect("Send is drawn");
    crate::gate::take_authorized();
    click(&mut rt, elsewhere(send));
    settle(&mut rt, 2);
    let posts = posts_sent(&rt);
    assert_eq!(posts.len(), 1, "{posts:?}");
    assert_eq!(posts[0].0, Op::CoreRoomPost);
    assert_eq!(posts[0].1["params"]["roomId"], ROOM);
    assert_eq!(posts[0].1["params"]["text"], "Still typing");
    assert_eq!(
        crate::gate::take_authorized(),
        [posting::post(ROOM, "Still typing")]
    );
}

#[test]
fn send_after_a_read_brought_new_posts_posts_the_words_shown_to_the_room_shown() {
    let (mut rt, pane) = room_window(Answer::Taken);
    write(&mut rt, pane, "After the news");
    to_the_pane(&mut rt, pane);
    let send = rect_of(&rt, "room-send").expect("Send is drawn");
    change_under(&mut rt, pane, |s| {
        room_read(s, |read| {
            let mut later = read.events.last().unwrap().clone();
            later.seq += 1;
            later.send_id = None;
            read.served = later.seq;
            read.events.push(later);
        })
    });
    rt.frame(1.);
    let send = rect_of(&rt, "room-send").unwrap_or(send);
    click(&mut rt, elsewhere(send));
    settle(&mut rt, 2);
    // Only posts count: the new event may also move the read position.
    let posts: Vec<_> = sent(&rt)
        .into_iter()
        .filter(|(op, _)| *op != Op::CoreRoomMarkRead)
        .collect();
    assert_eq!(posts.len(), 1, "{posts:?}");
    assert_eq!(posts[0].0, Op::CoreRoomPost);
    assert_eq!(posts[0].1["params"]["roomId"], ROOM);
    assert_eq!(posts[0].1["params"]["text"], "After the news");
    assert_eq!(
        crate::gate::take_authorized(),
        [posting::post(ROOM, "After the news")]
    );
}

#[test]
fn send_after_a_read_says_the_person_cannot_post_sends_nothing() {
    let (mut rt, pane) = room_window(Answer::Taken);
    write(&mut rt, pane, "Too late");
    to_the_pane(&mut rt, pane);
    let send = rect_of(&rt, "room-send").expect("Send is drawn");
    change_under(&mut rt, pane, |s| room_list_says(s, false));
    assert!(rect_of(&rt, "room-send").is_none(), "Send is still drawn");
    rt.frame(1.);
    click(&mut rt, elsewhere(send));
    settle(&mut rt, 2);
    let posts: Vec<_> = sent(&rt)
        .into_iter()
        .filter(|(op, _)| *op == Op::CoreRoomPost)
        .collect();
    assert_eq!(
        posts,
        [],
        "a post went from a room the person cannot post in"
    );
    assert!(
        crate::gate::take_authorized()
            .iter()
            .all(|operation| operation.kind != "rooms.post")
    );
}

/// A press on the mark of a waiting post, after a read showed the post
/// arrived, sends nothing: the mark is gone, and so is the post.
#[test]
fn try_again_after_a_read_shows_the_post_arrived_sends_nothing() {
    let (mut rt, pane) = room_window(Answer::Lost);
    write(&mut rt, pane, "Maybe arrived");
    enter(&mut rt);
    settle(&mut rt, 3);
    // Its mark, Try now, shows once it has waited six seconds.
    wait(&mut rt, 6);
    to_the_pane(&mut rt, pane);
    let id = newest_pending(&rt).id.clone();
    let retry = rect_of(&rt, &mark_key(&id)).expect("the post is marked");
    let posts = |rt: &Runtime<App>| {
        sent(rt)
            .into_iter()
            .filter(|(op, _)| *op == Op::CoreRoomPost)
            .count()
    };
    let before = posts(&rt);
    // The read that lands holds the post, under its send id.
    let arrived = id.clone();
    change_under(&mut rt, pane, |s| {
        room_read(s, |read| {
            use alfonso_core::wire::rooms::Happening;
            let mut post = read
                .events
                .iter()
                .rev()
                .find(|event| matches!(event.what, Happening::Post { .. }))
                .expect("a post in the read")
                .clone();
            post.seq = read.events.last().unwrap().seq + 1;
            post.send_id = Some(arrived);
            let author = post
                .author
                .get_or_insert_with(|| read.members[0].identity.clone().into());
            author.identity.harness = "ck-operator".into();
            author.identity.session = "operator".into();
            if let Happening::Post { text, .. } = &mut post.what {
                *text = "Maybe arrived".into();
            }
            read.served = post.seq;
            read.events.push(post);
        })
    });
    assert!(
        rect_of(&rt, &mark_key(&id)).is_none(),
        "the arrived post is still marked"
    );
    rt.frame(1.);
    click(&mut rt, elsewhere(retry));
    settle(&mut rt, 2);
    assert_eq!(posts(&rt), before, "a post that arrived went again");
    assert!(
        crate::gate::take_authorized()
            .iter()
            .all(|operation| operation.kind != "rooms.post")
    );
}

#[test]
fn a_post_on_its_way_keeps_room_for_its_number_so_its_words_dont_wrap_again() {
    let (mut rt, pane) = room_window(Answer::Lost);
    let words = "A long line of words that wraps in the card. ".repeat(6);
    let id = lost_post(&mut rt, pane, &words);
    let card = card_of(&rt, &format!("sending-{id}")).expect("the post is drawn");
    let held = rect_of(&rt, &format!("room-number-sending-{id}"))
        .expect("the post on its way keeps no room for its number");
    let stand_in = format!("room-number-sending-{id}");
    assert!(
        !rt.accessibility_tree()
            .nodes
            .iter()
            .any(|(_, node)| node.author_id() == Some(stand_in.as_str())),
        "a screen reader reads the stand-in for the number"
    );

    // The post lands with the next number the room gives.
    let landed = id.clone();
    rt.update(move |s, _| room_read(s, |read| arrived(read, landed, &words)));
    settle(&mut rt, 4);
    let seq = rt
        .state
        .picked_room_feed(crate::state::FIRST)
        .read
        .as_ref()
        .and_then(|read| read.as_ref().ok())
        .map(|read| read.served)
        .unwrap();
    let after = card_of(&rt, &format!("post-{seq}")).expect("the landed post is drawn");
    let number =
        rect_of(&rt, &format!("room-number-{seq}")).expect("the landed post has its number");
    assert!(
        (held[2] - number[2]).abs() < 0.5,
        "the kept room ({}) differs from the number's width ({})",
        held[2],
        number[2]
    );
    assert_eq!(
        (card[2], card[3]),
        (after[2], after[3]),
        "the post's card changed size when its number arrived"
    );
}

mod checks;
