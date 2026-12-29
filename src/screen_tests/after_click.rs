//! Letters typed after a click go into the message box, and are commands
//! again once a key has moved the keyboard.

use super::*;
use rune::Ime;

use crate::chat::scenes::{give_page, quote_page};
use crate::panes::room_posts;
use crate::state::FIRST;
use crate::views::Component;

const CHAT: u64 = 2;
/// Holds a letter for each command a chat, its page and the window have:
/// w, x and t, q, s, d and m, r and g, and the digits and signs.
const SENTENCE: &str = "we expect a limit [here], quickly: 1 more dog, same as X?";
const SHIFT: Mods = Mods {
    shift: true,
    alt: false,
    cmd: false,
    ctrl: false,
    logo: false,
};

/// Types `words` a character at a time, with Shift where it takes one.
fn type_words(rt: &mut Runtime<App>, words: &str) {
    for letter in words.chars() {
        let mods = if letter.is_uppercase() || ":?".contains(letter) {
            SHIFT
        } else {
            Mods::default()
        };
        press_with(rt, Key::Text(letter.into()), mods);
    }
    settle(rt, 3);
}

/// Where the text that starts with `words` is drawn.
fn text_at(rt: &Runtime<App>, words: &str) -> [f32; 4] {
    rt.elements()
        .into_iter()
        .find(|e| {
            let text = e.text.as_deref().or(e.label.as_deref());
            !e.exiting && text.is_some_and(|text| text.starts_with(words))
        })
        .unwrap_or_else(|| panic!("{words:?} is not drawn"))
        .rect
}

/// A press at `x`, `y`, `times` in a row.
fn press_at(rt: &mut Runtime<App>, (x, y): (f32, f32), times: usize) {
    rt.pointer_move(x, y);
    for _ in 0..times {
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.);
    }
    settle(rt, 3);
}

/// The start of the text that starts with `words`.
fn start_of(rt: &Runtime<App>, words: &str) -> (f32, f32) {
    let [x, y, _, _] = text_at(rt, words);
    (x + 12., y + 8.)
}

/// Makes the chat's one answer longer than the window.
fn give_long_answer(rt: &mut Runtime<App>, agent: &str) {
    let mut page = quote_page();
    let messages = page["messages"].as_array_mut().unwrap().iter_mut();
    let mut parts = messages.flat_map(|message| message["parts"].as_array_mut().unwrap());
    let answer = parts.find(|part| part["type"] == "message");
    let lines: Vec<_> = (0..90).map(|n| format!("Line {n}.")).collect();
    answer.expect("the recorded page has a reply")["text"] = lines.join("\n\n").into();
    rt.update(|s, tx| {
        give_page(s, agent, &page, Level::Conversation);
        tx.scroll_to_bottom_instant(format!("chat-{CHAT}"));
    });
    settle(rt, 4);
}

/// Whether the text `words` is drawn inside what is in view.
fn in_sight(rt: &Runtime<App>, words: &str) -> bool {
    rt.elements()
        .iter()
        .any(|e| !e.exiting && e.text.as_deref() == Some(words) && e.visible[3] > 0.)
}

fn draft(rt: &Runtime<App>, agent: &str) -> String {
    let own = rt.state.chat_editor(FIRST, agent).expect("the box");
    own.editor.draft.after.text.clone()
}

fn quotes(rt: &Runtime<App>, agent: &str) -> Vec<String> {
    let own = rt.state.chat_editor(FIRST, agent).expect("the box");
    let quotes = own.editor.draft.quotes.iter();
    quotes.map(|quote| quote.quote.clone()).collect()
}

/// Whether a field has the keyboard.
fn in_a_field(rt: &Runtime<App>) -> bool {
    rt.elements().iter().any(|e| e.focused && e.caret.is_some())
}

/// The words of the status bar's keys.
fn bar(rt: &Runtime<App>) -> String {
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some("status-keys"))
        .and_then(|e| e.label)
        .expect("the status bar's keys")
}

/// Nothing a letter does has happened: the page has its panes, no mode is on
/// and nothing is open.
fn assert_untouched(rt: &Runtime<App>, page: &crate::views::Node, case: &str) {
    let window = rt.state.windows.first();
    assert_eq!(&rt.state.view_of(FIRST).root, page, "{case}: the page");
    assert!(!window.layout.on, "{case}: the layout mode");
    assert!(!*window.pane_letters, "{case}: the panes' letters");
    assert!(window.dialog.is_none(), "{case}: a dialog");
    assert!(window.chat_detail_open.is_none(), "{case}: the settings");
}

#[test]
fn a_sentence_typed_after_a_click_in_a_chat_is_in_its_message_box() {
    // Where the click lands: on an answer's words, a double click on one of
    // them, beside them, on the pane's header, on the person's own message,
    // and on an answer once the chat was scrolled far.
    for case in ["words", "word twice", "beside", "header", "own", "scrolled"] {
        let (mut rt, agent) = chat_quotes::chat_window((1100., 900.));
        rt.update(|_, tx| tx.blur());
        settle(&mut rt, 2);
        let page = rt.state.view_of(FIRST).root.clone();
        let reply = start_of(&rt, "Build passed.");
        let pane = rect_of(&rt, &pane_key(CHAT)).unwrap();
        match case {
            "words" => press_at(&mut rt, reply, 1),
            "word twice" => press_at(&mut rt, reply, 2),
            "beside" => press_at(&mut rt, (pane[0] + 6., reply.1), 1),
            "header" => press_at(&mut rt, (pane[0] + pane[2] * 0.6, pane[1] + 12.), 1),
            "own" => {
                let mine = rt
                    .elements()
                    .into_iter()
                    .find(|e| e.path.contains("/user-") && e.path.ends_with("message-bubble"))
                    .expect("the person's own message");
                press_at(&mut rt, (mine.rect[0] + 12., mine.rect[1] + 12.), 1);
            }
            _ => {
                give_long_answer(&mut rt, &agent);
                assert!(in_sight(&rt, "Line 89."), "the chat isn't at its end");
                let middle = (pane[0] + pane[2] * 0.4, pane[1] + pane[3] * 0.4);
                for by in [-9_000., 9_000.] {
                    if in_sight(&rt, "Line 89.") {
                        rt.wheel(middle.0, middle.1, by);
                        settle(&mut rt, 20);
                    }
                }
                assert!(!in_sight(&rt, "Line 89."), "the chat didn't scroll");
                press_at(&mut rt, middle, 1);
            }
        }
        assert_eq!(keyboard_at(&rt), Some(pane_key(CHAT)), "{case}");
        type_words(&mut rt, SENTENCE);
        assert_eq!(draft(&rt, &agent), SENTENCE, "{case}");
        assert!(in_a_field(&rt), "{case}: the box has no keyboard");
        assert!(quotes(&rt, &agent).is_empty(), "{case}: a quote");
        assert_untouched(&rt, &page, case);
    }
}

#[test]
fn the_first_letter_goes_after_the_words_that_stand_in_the_box() {
    let (mut rt, agent) = chat_quotes::chat_window((1100., 900.));
    rt.update(|s, _| {
        let edit = s.chat_draft_field(FIRST, &agent, None);
        edit.insert("Half a thought, ");
        edit.set_caret(0);
        s.keep_chat_draft(FIRST, &agent);
    });
    settle(&mut rt, 3);
    let reply = start_of(&rt, "Build passed.");
    press_at(&mut rt, reply, 1);
    type_words(&mut rt, "and more");
    assert_eq!(draft(&rt, &agent), "Half a thought, and more");
}

/// The keyboard gives a pane its letters as commands, also where a click
/// came first: Escape, Tab, `g` and an arrow all do.
#[test]
fn letters_are_commands_once_a_key_moved_the_keyboard() {
    for case in ["escape", "arrow", "tab", "g"] {
        let (mut rt, agent) = chat_quotes::chat_window((1100., 900.));
        let reply = start_of(&rt, "Build passed.");
        press_at(&mut rt, reply, 1);
        match case {
            "escape" => press_key(&mut rt, Key::Escape),
            "arrow" => press_key(&mut rt, Key::Down),
            "tab" => press_key(&mut rt, Key::Tab),
            // After a click `g` is typed, so Escape comes first.
            _ => {
                press_key(&mut rt, Key::Escape);
                press_text(&mut rt, "g");
                press_text(&mut rt, "a");
            }
        }
        settle(&mut rt, 2);
        assert_eq!(keyboard_at(&rt), Some(pane_key(CHAT)), "{case}");
        // The app moving the keyboard, as it does when a page's panes change,
        // leaves the letters commands.
        rt.update(|_, tx| tx.blur());
        rt.update(|_, tx| crate::ui::focus(tx, pane_key(CHAT)));
        settle(&mut rt, 2);
        press_text(&mut rt, "d");
        settle(&mut rt, 2);
        assert_eq!(draft(&rt, &agent), "", "{case}: the letter was typed");
        assert!(
            rt.state.windows.first().chat_detail_open.is_some(),
            "{case}: d opened no settings"
        );
    }
}

/// With words selected, `q` quotes them, and every other letter is typed.
#[test]
fn q_quotes_what_a_click_selected_and_other_letters_are_typed() {
    let (mut rt, agent) = chat_quotes::chat_window((1100., 900.));
    let reply = start_of(&rt, "Build passed.");
    press_at(&mut rt, reply, 2);
    assert!(bar(&rt).contains("q Quote"), "{}", bar(&rt));
    press_text(&mut rt, "q");
    settle(&mut rt, 2);
    assert_eq!(quotes(&rt, &agent), ["Build"]);
    assert_eq!(draft(&rt, &agent), "");

    let (mut rt, agent) = chat_quotes::chat_window((1100., 900.));
    let reply = start_of(&rt, "Build passed.");
    press_at(&mut rt, reply, 2);
    type_words(&mut rt, "so what");
    assert_eq!(draft(&rt, &agent), "so what");
    assert!(quotes(&rt, &agent).is_empty());
}

/// What isn't a character stays as it was after a click: Return goes into
/// the box, and Command with a letter, Control elsewhere than on a Mac, is
/// still a command.
#[test]
fn return_and_shortcuts_after_a_click_stay_what_they_were() {
    let (mut rt, agent) = chat_quotes::chat_window((1100., 900.));
    let reply = start_of(&rt, "Build passed.");
    press_at(&mut rt, reply, 1);
    let command = Mods {
        cmd: true,
        ctrl: !cfg!(target_os = "macos"),
        logo: cfg!(target_os = "macos"),
        ..Mods::default()
    };
    press_with(&mut rt, Key::Command('d'), command);
    settle(&mut rt, 2);
    assert!(rt.state.windows.first().chat_detail_open.is_some());
    press_key(&mut rt, Key::Escape);
    settle(&mut rt, 2);
    press_at(&mut rt, reply, 1);
    press_key(&mut rt, Key::Enter);
    settle(&mut rt, 2);
    assert!(in_a_field(&rt), "Return didn't go into the box");
    assert_eq!(draft(&rt, &agent), "");
}

#[test]
fn the_status_bar_offers_letters_only_while_they_are_commands() {
    let (mut rt, _) = chat_quotes::chat_window((1700., 900.));
    let reply = start_of(&rt, "Build passed.");
    press_at(&mut rt, reply, 1);
    let words = bar(&rt);
    for (key, what) in [("d", "Chat settings"), ("g", "Jump to a pane")] {
        assert!(!words.contains(&format!("{key} {what}")), "{words}");
    }
    assert!(
        !words.contains("Detail") && !words.contains("Quote"),
        "{words}"
    );
    assert!(words.contains("Enter Write") && words.contains("Tab Next pane"));
    press_key(&mut rt, Key::Escape);
    settle(&mut rt, 2);
    let words = bar(&rt);
    for named in [
        "1–4 Detail",
        "d Chat settings",
        "q Quote",
        "g Jump to a pane",
    ] {
        assert!(words.contains(named), "{named:?} in {words}");
    }
}

/// An input method composes the first characters in the box as well: they
/// show there as they are composed, and typing goes on in the box after.
#[test]
fn a_composition_begun_after_a_click_ends_in_the_message_box() {
    let (mut rt, agent) = chat_quotes::chat_window((1100., 900.));
    let mark = format!("typed-here-{CHAT}");
    rt.update(|_, tx| tx.focus(pane_key(CHAT), true));
    settle(&mut rt, 2);
    assert!(
        rect_of(&rt, &mark).is_none(),
        "an input method would take the pane's commands"
    );
    let reply = start_of(&rt, "Build passed.");
    press_at(&mut rt, reply, 1);
    assert!(
        rect_of(&rt, &mark).is_some(),
        "no input method is asked for"
    );
    for composed in ["k", "か"] {
        rt.ime(Ime::Preedit(composed.into(), None, Vec::new()));
        settle(&mut rt, 2);
        let shown = rt
            .elements()
            .into_iter()
            .any(|e| e.path.contains("prompt-words") && e.text.as_deref() == Some(composed));
        assert!(shown, "{composed} doesn't show in the box");
        assert_eq!(draft(&rt, &agent), "", "held before it is done");
        assert_eq!(keyboard_at(&rt), Some(pane_key(CHAT)));
    }
    rt.ime(Ime::Commit("か".into()));
    settle(&mut rt, 3);
    assert_eq!(draft(&rt, &agent), "か");
    assert!(in_a_field(&rt));
    rt.ime(Ime::Commit("な".into()));
    settle(&mut rt, 2);
    assert_eq!(draft(&rt, &agent), "かな");
}

/// A chat with no message box keeps its letters as commands after a click.
#[test]
fn a_click_in_a_pane_without_a_message_box_changes_no_key() {
    let mut rt = window_of((1400., 900.));
    let panes = rt.state.view_of(FIRST).root.panes();
    let (board, _) = *panes
        .iter()
        .find(|(_, shown)| *shown == Component::Board)
        .expect("the board");
    let [x, y, _, h] = rect_of(&rt, &pane_key(board)).unwrap();
    press_at(&mut rt, (x + 4., y + h - 4.), 1);
    assert_eq!(keyboard_at(&rt), Some(pane_key(board)));
    press_text(&mut rt, "g");
    assert!(*rt.state.windows.first().pane_letters, "g was taken");
}

/// While a voice message records in the box, there is no field for the
/// words: they are typed nowhere, and still run no command.
#[test]
fn letters_after_a_click_do_nothing_while_the_box_takes_no_words() {
    let (mut rt, agent) = chat_quotes::chat_window((1100., 900.));
    let page = rt.state.view_of(FIRST).root.clone();
    rt.update(|s, _| {
        let spot = crate::voice::Spot {
            at: crate::voice::VoiceBox::Chat {
                agent: agent.clone(),
            },
            alfonso: Some(agent.clone()),
            prefix: format!("chat-{CHAT}"),
            field: crate::chat::composer::words_key(CHAT, &agent),
        };
        let window = s.windows.first_id();
        s.voice
            .show(spot, window, crate::voice::scenes::recording());
    });
    settle(&mut rt, 3);
    let reply = start_of(&rt, "Build passed.");
    press_at(&mut rt, reply, 1);
    type_words(&mut rt, "we expect");
    assert_eq!(draft(&rt, &agent), "");
    assert_eq!(keyboard_at(&rt), Some(pane_key(CHAT)));
    assert_untouched(&rt, &page, "recording");
}

/// A room in the Rooms page, and its pane.
fn room() -> (Runtime<App>, u64, String) {
    let mut rt = window_of((1100., 900.));
    rt.update(|s, _| {
        crate::live_room_posts_readings(s);
        crate::pane_alone(s, Component::Room);
    });
    settle(&mut rt, 4);
    let pane = rt.state.room_posts_shown(FIRST)[0];
    let room = room_posts::host_room(&rt.state, FIRST, pane).unwrap();
    let room = room.id.clone();
    (rt, pane, room)
}

#[test]
fn a_sentence_typed_after_a_click_in_a_room_is_in_its_message_box() {
    let words = "as I said, not before the quiet backup or more of it";
    let (mut rt, pane, room) = room();
    let page = rt.state.view_of(FIRST).root.clone();
    let [x, y, w, _] = room_posts::card_of(&rt, "post-4").expect("a post");
    press_at(&mut rt, (x + w * 0.3, y + 10.), 1);
    assert_eq!(keyboard_at(&rt), Some(pane_key(pane)));
    let keys = bar(&rt);
    assert!(!keys.contains("Agree") && !keys.contains("Quote"), "{keys}");
    type_words(&mut rt, words);
    let written = room_posts::mention_field(&rt.state, &room).unwrap();
    assert_eq!(written.text, words);
    assert!(written.quotes.is_empty());
    assert!(in_a_field(&rt));
    assert!(rt.state.windows.first().menu.is_none(), "the room's menu");
    assert_untouched(&rt, &page, "room");

    // After Escape the letters are the room's commands again.
    press_key(&mut rt, Key::Escape);
    settle(&mut rt, 2);
    let keys = bar(&rt);
    assert!(
        keys.contains("a Agree") && keys.contains("q Quote"),
        "{keys}"
    );
    press_text(&mut rt, "q");
    settle(&mut rt, 2);
    let written = room_posts::mention_field(&rt.state, &room).unwrap();
    assert_eq!(written.quotes.len(), 1);
}

/// `q` quotes words selected in a room after a click, as in a chat.
#[test]
fn q_quotes_the_word_a_double_click_selected_in_a_room() {
    let (mut rt, _, room) = room();
    let post = rt
        .elements()
        .into_iter()
        .find(|e| e.path.contains("room-card-") && e.text.as_deref().is_some_and(|t| t.len() > 12))
        .expect("a post's words");
    press_at(&mut rt, (post.rect[0] + 6., post.rect[1] + 8.), 2);
    let selected = post.text.unwrap();
    press_text(&mut rt, "q");
    settle(&mut rt, 3);
    let written = room_posts::mention_field(&rt.state, &room).unwrap();
    let quote = &written.quotes.first().expect("a quote").quote;
    assert!(selected.starts_with(quote.as_str()) && quote != &selected);
}
