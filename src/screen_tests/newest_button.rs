//! The round button over a conversation that jumps to its newest message.

use alfonso_core::wire::transcript;
use rune::{ElementInfo, Runtime};

use super::{rect_of, settle, window_of};
use crate::chat::levels::Level;
use crate::chat::pane::Chat;
use crate::panes::newest::RESERVED;
use crate::state::{App, FIRST};

const VIEW: &str = "chat-2";
const BUTTON: &str = "chat-newest-2";

fn near(a: f32, b: f32) -> bool {
    (a - b).abs() < 0.5
}

/// Shows the first Alfonso's recorded chat alone in the first window.
fn show_chat(s: &mut App) {
    let agent = crate::rail::order(&s.model, None)[0].id.clone();
    let messages = transcript::page(include_bytes!(
        "../../fixtures/phone-reader-say-v3/04-newest-page-without-say.json"
    ))
    .unwrap()
    .messages;
    s.show_alone(agent.clone());
    let name = &s.agent(&agent).unwrap().name;
    let chat = Chat::from_messages(&messages, name, Level::Conversation, s.zone());
    s.put_chat(&agent, chat);
}

/// A chat told it stands above its end without being scrolled, so the
/// button shows where it does at rest and nothing else moves.
fn chat_above_its_end() -> Runtime<App> {
    let mut rt = window_of((1100., 900.));
    rt.update(|s, _| show_chat(s));
    settle(&mut rt, 3);
    rt.update(|s, _| {
        s.windows
            .get(FIRST)
            .chat_ring_positions
            .at_end(VIEW)
            .note(false);
    });
    settle(&mut rt, 3);
    rt
}

fn button(drawn: &[ElementInfo]) -> &ElementInfo {
    drawn
        .iter()
        .find(|el| el.key.as_deref() == Some(BUTTON) && !el.exiting)
        .expect("Newest shows above the chat's end")
}

#[test]
fn the_newest_button_is_a_round_arrow_centred_on_the_chats_bottom_inside_the_room_it_reserves() {
    let rt = chat_above_its_end();
    let drawn = rt.elements();
    let button = button(&drawn);
    let [vx, vy, vw, vh] = rect_of(&rt, VIEW).expect("the chat is drawn");
    let [x, y, w, h] = button.rect;
    assert_eq!(button.role, "button");
    assert_eq!(button.label.as_deref(), Some("Jump to the newest message"));
    assert!(
        near(x + w / 2., vx + vw / 2.),
        "Newest is not centred: {:?} over {:?}",
        button.rect,
        [vx, vy, vw, vh]
    );
    assert!(
        near(vy + vh - (y + h), 10.),
        "Newest stands {} above the chat's bottom",
        vy + vh - (y + h)
    );
    assert!(
        near(vy + vh - y, RESERVED),
        "Newest needs {} of the bottom edge, but {RESERVED} is reserved for it",
        vy + vh - y
    );
    assert!(near(w, 32.) && near(h, 32.), "{:?}", button.rect);
    assert_eq!(button.fill, rt.state.palette.newest_round_glass);
    let words = drawn
        .iter()
        .filter(|el| el.path.starts_with(&button.path) && el.text.is_some() && !el.exiting)
        .filter_map(|el| el.text.as_deref())
        .collect::<Vec<_>>();
    assert!(
        words.is_empty(),
        "the round button holds only its arrow: {words:?}"
    );
}
