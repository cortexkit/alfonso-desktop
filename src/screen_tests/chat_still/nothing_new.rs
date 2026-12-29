//! The line over a chat whose rows are there while nothing new comes to it.

use alfonso_chat::list::words::stands_still;

use super::listed::{Played, recorded};
use super::*;

#[test]
fn a_faded_chat_does_not_request_a_frame_at_rest() {
    use crate::chat::{
        items::{Item, Said},
        levels::Level,
        pane::Chat,
    };

    let scene = crate::reference_scenes::SCENES
        .iter()
        .find(|(name, _)| *name == "ref-chat")
        .unwrap()
        .1;
    let mut rt = window_starting((1280., 460.), |s| {
        scene(s);
        let fonso = s.windows.scene().focus.clone();
        let rows = (1..=24)
            .map(|i| {
                Item::Said(Said {
                    id: format!("message-{i}"),
                    markdown: format!("Post {i}: The orders are ready to collect."),
                    rich: None,
                    quote: None,
                    about: None,
                    time: String::new(),
                })
            })
            .collect();
        s.put_chat(
            &fonso,
            Chat::new(rows, false, String::new(), Level::Conversation),
        );
    });
    rt.frame(2.);
    settle(&mut rt, 8);
    let viewport = rt
        .elements()
        .into_iter()
        .find(|e| !e.exiting && e.role == "list" && e.label.as_deref() == Some("Chat with Clio"))
        .and_then(|e| e.key)
        .expect("the chat viewport is drawn");
    let (_, offset) = rt.scroll_offset_f64(&viewport).expect("chat scrolls");
    assert!(offset > 18., "there is text under the fading edge");
    let commits = rt.stats.commits;
    assert!(
        !rt.frame(0.),
        "a chat at rest must not ask for another frame"
    );
    assert_eq!(rt.stats.commits, commits, "a chat at rest did not rebuild");
}

#[test]
fn a_chat_that_gets_nothing_new_says_so_over_its_rows_until_it_does() {
    let (opened, _) = recorded("anthropic");
    let mut played = Played::new(&opened, Level::Everything);
    let chat = played.chat.clone();
    // The rows above the viewport are scrolled out of sight.
    let rows = |rt: &Runtime<App>| {
        let [_, top, _, height] = rect_of(rt, &chat_area(&rt.state, 2)).expect("the chat is drawn");
        let elements = rt.elements().into_iter();
        let rows = elements.filter(|e| !e.exiting && e.path.contains("/rows-2/"));
        let in_sight = rows.filter(|e| (top..top + height).contains(&e.rect[1]));
        in_sight.filter(|e| e.text.is_some()).count()
    };
    let still = |played: &mut Played, still: bool| {
        let chat = &chat;
        played
            .rt
            .update(|s, _| s.data.chat_stands_still_now(chat, still));
        settle(&mut played.rt, 3);
    };
    assert!(top_of(&played.rt, &stands_still(sentences::Language::English)).is_none());
    assert!(rows(&played.rt) > 0);

    still(&mut played, true);
    let line = top_of(&played.rt, &stands_still(sentences::Language::English)).expect("the line");
    let top = rect_of(&played.rt, &chat_area(&played.rt.state, 2)).expect("the chat stays")[1];
    assert!(line < top, "it stands over the rows");
    assert!(rows(&played.rt) > 0, "the rows stay");

    still(&mut played, false);
    assert!(top_of(&played.rt, &stands_still(sentences::Language::English)).is_none());
    assert!(rows(&played.rt) > 0);
}
