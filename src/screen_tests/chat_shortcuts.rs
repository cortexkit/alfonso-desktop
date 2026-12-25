//! The chat's commands on the platform's shortcut key (⌘ on macOS, Ctrl
//! elsewhere), pressed while the chat's message box has the keyboard and
//! while the chat itself has it.

use super::*;

use alfonso_core::wire::details::Details;
use alfonso_core::wire::head_model::Selection;
use alfonso_core::wire::transcript::Role;
use rune::PhysicalKeyCode;

use super::chat_keys::{promotions, waiting};
use super::chat_quotes::chat_window;
use crate::chat::pane::Chat;
use crate::chat::scenes::quote_page;
use crate::dialog::Dialog;
use alfonso_core::drafts::Draft;

const PANE: u64 = 2;
const WORDS: &str = "Compare it with the eastern ridge";
const REPLY: &str = "Build passed. 1,651 tests";
pub(super) const MINE: &str = "Did the build pass?";

/// Where the keyboard is when the chord is pressed.
#[derive(Clone, Copy, Debug)]
enum Place {
    MessageBox,
    Chat,
}

const PLACES: [Place; 2] = [Place::MessageBox, Place::Chat];

/// The platform's shortcut key, with Shift or not, as the system reports
/// it: ⌘ on macOS, Ctrl elsewhere.
fn chord(key: Key, shift: bool) -> KeyEvent {
    let mac = cfg!(target_os = "macos");
    KeyEvent {
        key,
        mods: Mods {
            cmd: true,
            ctrl: !mac,
            logo: mac,
            shift,
            alt: false,
        },
    }
}

fn model() -> KeyEvent {
    chord(Key::Command('m'), true)
}

fn settings() -> KeyEvent {
    chord(Key::Command('d'), false)
}

fn quote() -> KeyEvent {
    chord(Key::Command('\''), false)
}

fn send_now() -> KeyEvent {
    chord(Key::Enter, true)
}

fn press(rt: &mut Runtime<App>, ev: KeyEvent) {
    rt.key(ev);
    settle(rt, 3);
}

fn draft<'a>(rt: &'a Runtime<App>, agent: &str) -> &'a Draft {
    &rt.state.composer(agent).unwrap().draft
}

/// Types the words into the message box, then gives the keyboard to `place`.
fn type_then_go(rt: &mut Runtime<App>, agent: &str, place: Place) {
    assert_eq!(focus_message_box(rt), agent);
    press_text(rt, WORDS);
    assert_eq!(draft(rt, agent).text, WORDS, "typing reached the box");
    if let Place::Chat = place {
        rt.update(|_, tx| tx.focus(pane_key(PANE), false));
        settle(rt, 2);
        assert_eq!(keyboard_at(rt), Some(pane_key(PANE)));
    }
}

/// The runner's report of the model the Alfonso answers with, which the
/// chat's model picker changes.
pub(super) fn give_a_model(rt: &mut Runtime<App>, agent: &str) {
    let agent = agent.to_owned();
    rt.update(move |s, _| {
        let head = Selection {
            provider: "anthropic".into(),
            model: "claude-sonnet-4-5".into(),
            variant: None,
            service_tier: None,
        };
        s.data.details.by_agent.insert(
            agent,
            Details {
                head: Some(("sample-runner".into(), head)),
                ..Details::default()
            },
        );
    });
    settle(rt, 2);
}

/// The recorded chat with only the person's own message in it: no reply
/// for Quote to fall back to.
pub(super) fn only_mine(rt: &mut Runtime<App>, agent: &str) {
    let agent = agent.to_owned();
    rt.update(move |s, _| {
        let mine: Vec<_> = quote_page()
            .messages
            .into_iter()
            .filter(|message| message.role == Role::User)
            .collect();
        let name = &s.agent(&agent).unwrap().name;
        let chat = Chat::from_messages(&mine, name, Level::Conversation, s.zone());
        s.put_chat(&agent, chat);
    });
    settle(rt, 3);
}

#[test]
fn shortcut_model_settings_and_quote_act_from_the_message_box_and_the_chat_and_type_nothing() {
    for place in PLACES {
        let (mut rt, agent) = chat_window((1100., 900.));
        give_a_model(&mut rt, &agent);
        type_then_go(&mut rt, &agent, place);
        press(&mut rt, model());
        assert!(
            matches!(*rt.state.windows.first().dialog, Some(Dialog::Model(_))),
            "{place:?}: the model picker opens"
        );
        assert_eq!(draft(&rt, &agent).text, WORDS, "{place:?}");

        let (mut rt, agent) = chat_window((1100., 900.));
        type_then_go(&mut rt, &agent, place);
        press(&mut rt, settings());
        assert!(
            rect_of(&rt, "chat-detail-panel").is_some(),
            "{place:?}: the chat's settings open"
        );
        assert_eq!(draft(&rt, &agent).text, WORDS, "{place:?}");

        // With nothing selected and no ring, Quote takes the newest reply,
        // as the chat's q does, and the words typed stay before it.
        let (mut rt, agent) = chat_window((1100., 900.));
        type_then_go(&mut rt, &agent, place);
        press(&mut rt, quote());
        let draft = draft(&rt, &agent);
        assert_eq!(draft.quotes.len(), 1, "{place:?}: one quote");
        assert_eq!(draft.quotes[0].quote, REPLY, "{place:?}");
        assert_eq!(draft.quotes[0].before, WORDS, "{place:?}");
        assert_eq!(draft.text, "", "{place:?}");
    }
}

#[test]
fn shortcut_send_now_sends_the_waiting_message_once_and_never_the_draft() {
    for place in PLACES {
        let (mut rt, agent) = waiting();
        rt.update(|s, _| {
            *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
            s.chat_sends = Some(Vec::new());
        });
        type_then_go(&mut rt, &agent, place);
        queue_physical_key(&mut rt, send_now(), true, false);
        rt.frame(0.);
        // A held chord repeats; nothing is sent again on its own.
        queue_physical_key(&mut rt, send_now(), true, true);
        settle(&mut rt, 3);
        let [(by_key, _)] = promotions(&rt) else {
            panic!("{place:?}: expected one send, got {:?}", promotions(&rt));
        };
        assert_eq!(
            (by_key.kind, by_key.target.as_str(), by_key.choice.as_str()),
            ("session.promote_send", "ses_head", "c-second"),
            "{place:?}"
        );
        // ⌘Return in the box sends the draft after the turn; with Shift it
        // must not.
        assert!(
            rt.state.chat_sends.as_ref().unwrap().is_empty(),
            "{place:?}: the draft was sent"
        );
        assert_eq!(draft(&rt, &agent).text, WORDS, "{place:?}");
    }
}

#[test]
fn shortcut_quote_with_nothing_selected_no_ring_and_no_reply_does_nothing() {
    for place in PLACES {
        let (mut rt, agent) = chat_window((1100., 900.));
        only_mine(&mut rt, &agent);
        type_then_go(&mut rt, &agent, place);
        press(&mut rt, quote());
        assert!(draft(&rt, &agent).quotes.is_empty(), "{place:?}");
        assert_eq!(draft(&rt, &agent).text, WORDS, "{place:?}");
        assert!(
            rt.state
                .chat_reader(crate::state::FIRST, PANE, &agent)
                .unwrap()
                .ringed()
                .is_none(),
            "{place:?}: no ring"
        );
    }
}

#[test]
fn shortcut_quote_takes_words_selected_in_the_chat_while_the_box_has_the_keyboard() {
    let (mut rt, agent) = chat_window((1100., 900.));
    only_mine(&mut rt, &agent);
    type_then_go(&mut rt, &agent, Place::MessageBox);
    let path = rt
        .elements()
        .into_iter()
        .find(|e| e.text.as_deref() == Some(MINE))
        .expect("the person's message is drawn")
        .path;
    rt.update(move |_, tx| tx.select_text(path, 8..13));
    settle(&mut rt, 2);
    press(&mut rt, quote());
    assert_eq!(draft(&rt, &agent).quotes[0].quote, "build");
    assert_eq!(draft(&rt, &agent).quotes[0].before, WORDS);
}

#[test]
fn shortcut_quote_follows_the_key_that_types_an_apostrophe_on_the_layout() {
    let (mut rt, agent) = chat_window((1100., 900.));
    type_then_go(&mut rt, &agent, Place::MessageBox);
    // The system names another character for the chord, but the key types
    // ' on the person's layout with no modifiers.
    rt.key_with(
        chord(Key::Command('ä'), false),
        PhysicalKeyCode::Quote,
        Some('\''),
    );
    settle(&mut rt, 3);
    assert_eq!(draft(&rt, &agent).quotes[0].quote, REPLY);
    assert_eq!(draft(&rt, &agent).quotes[0].before, WORDS);
}
