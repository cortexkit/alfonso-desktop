//! The card of a voice call and its page, driven through a window by the
//! keyboard and by the pointer.

use alfonso_core::history::Shown as Reading;
use rune::Runtime;

use super::*;
use crate::chat::items::CallCard;
use crate::chat::scenes::call_card::{ASKED, long_call, setup, short_call};
use crate::holder::pane_key;
use crate::screen_tests::{chat_area, click, rect_of, settle, window_of};
use crate::state::FIRST;

const PANE: u64 = 2;

fn window(size: (f32, f32), long: bool) -> (Runtime<App>, String, CallCard) {
    let mut rt = window_of(size);
    let mut made = None;
    rt.update(|s, _| {
        let now = s.model.now;
        let entries = if long {
            long_call(now)
        } else {
            short_call(now)
        };
        made = setup(s, entries);
    });
    rt.update(|_, tx| tx.focus(pane_key(PANE), false));
    settle(&mut rt, 3);
    let (agent, card) = made.expect("the chat has the card");
    (rt, agent, card)
}

fn press(rt: &mut Runtime<App>, key: Key) {
    let mods = Mods::default();
    rt.key(KeyEvent { key, mods });
    settle(rt, 2);
}

fn is_open(rt: &Runtime<App>) -> bool {
    let dialog = &rt.state.windows.first().dialog;
    matches!(&**dialog, Some(Dialog::CallWords(_)))
}

fn focused(rt: &Runtime<App>) -> Option<String> {
    let elements = rt.elements();
    let element = elements.iter().find(|element| element.focused)?;
    element.key.as_deref().map(str::to_owned)
}

fn ringed(rt: &Runtime<App>, agent: &str) -> Option<String> {
    let chat = rt.state.chat_reader(FIRST, PANE, agent)?;
    chat.ringed().map(str::to_owned)
}

fn shows(rt: &Runtime<App>, words: &str) -> bool {
    let elements = rt.elements();
    let mut texts = elements.iter().filter(|element| !element.exiting);
    texts.any(|element| element.text.as_deref() == Some(words))
}

fn top(rt: &Runtime<App>, key: &str) -> Option<f32> {
    rect_of(rt, key).map(|[_, y, ..]| y)
}

#[test]
fn the_keyboard_alone_reaches_the_card_reads_the_page_and_comes_back() {
    let size = (1100., 760.);
    for open_with in [Key::Enter, Key::Text(" ".into())] {
        let (mut rt, agent, card) = window(size, true);
        let stop = format!("voice-call-{}", card.id);
        press(&mut rt, Key::Up);
        assert_eq!(ringed(&rt, &agent), Some(stop.clone()));
        assert!(!is_open(&rt));
        press(&mut rt, open_with);
        assert!(is_open(&rt));
        assert_eq!(focused(&rt).as_deref(), Some(crate::dialog::SURFACE));
        assert!(
            shows(&rt, &start_missing(sentences::Language::English)),
            "it opens at the top"
        );

        let first = line_key(0);
        let start = top(&rt, &first).expect("the first bubble");
        press(&mut rt, Key::Down);
        assert_eq!(top(&rt, &first), Some(start - STEP));
        press(&mut rt, Key::Up);
        assert_eq!(top(&rt, &first), Some(start));
        press(&mut rt, Key::PageDown);
        assert!(top(&rt, &first).is_none_or(|now| now < start - STEP));
        press(&mut rt, Key::PageUp);
        assert_eq!(top(&rt, &first), Some(start));
        press(&mut rt, Key::End);
        assert!(rect_of(&rt, &passed_on_key(1)).is_some());
        let last = line_key(card.call.lines.len() - 1);
        assert!(rect_of(&rt, &last).is_some(), "the last words are in sight");
        press(&mut rt, Key::Home);
        assert_eq!(top(&rt, &first), Some(start));

        press(&mut rt, Key::Escape);
        assert!(!is_open(&rt));
        assert_eq!(focused(&rt), Some(pane_key(PANE)));
        assert_eq!(ringed(&rt, &agent), Some(stop), "the ring is on the card");
    }
}

#[test]
fn a_passed_on_row_closes_the_page_and_goes_to_its_message() {
    for by_key in [true, false] {
        // Low enough that the chat doesn't fit, so that going there scrolls.
        let (mut rt, _, card) = window((900., 420.), false);
        let key = format!("voice-call-{}", card.id);
        let at = rect_of(&rt, &key).unwrap();
        click(&mut rt, at);
        settle(&mut rt, 2);
        assert!(is_open(&rt));
        let caption = {
            let Some(Dialog::CallWords(opened)) = &*rt.state.windows.first().dialog else {
                panic!("the page is open");
            };
            let agent = agent(&rt.state, &opened.reading).unwrap();
            format!("Passed on to {}", agent.name)
        };
        press(&mut rt, Key::End);
        assert!(shows(&rt, &caption));
        assert!(shows(&rt, &format!("\u{ab}{ASKED}\u{bb}")));
        if by_key {
            for _ in 0..8 {
                if focused(&rt) == Some(passed_on_key(0)) {
                    break;
                }
                press(&mut rt, Key::Tab);
            }
            assert_eq!(focused(&rt), Some(passed_on_key(0)));
            press(&mut rt, Key::Enter);
        } else {
            let at = rect_of(&rt, &passed_on_key(0)).unwrap();
            click(&mut rt, at);
            settle(&mut rt, 2);
        }
        assert!(!is_open(&rt));
        settle(&mut rt, 3);
        let message = rect_of(&rt, "user-asked:handOff").expect("the message is built");
        let view = rect_of(&rt, &chat_area(&rt.state, 2)).unwrap();
        assert!(
            message[1] >= view[1] - 1. && message[1] < view[1] + view[3],
            "{message:?} is out of sight in {view:?}"
        );
        assert!(rt.state.windows.first().going.is_empty());
    }
}

#[test]
fn a_call_without_words_is_no_stop_and_opens_nothing() {
    let mut rt = window_of((1100., 760.));
    rt.update(|s, _| crate::chat::scenes::call_card::not_kept(s));
    rt.update(|_, tx| tx.focus(pane_key(PANE), false));
    settle(&mut rt, 3);
    let agent = crate::rail::order(&rt.state.model, None)[0].id.clone();
    press(&mut rt, Key::Up);
    assert_eq!(ringed(&rt, &agent).as_deref(), Some("said-done:passage"));
    let card = "voice-call-ended:handOff";
    let at = rect_of(&rt, card).expect("the card");
    click(&mut rt, at);
    settle(&mut rt, 2);
    assert!(!is_open(&rt));
    let elements = rt.elements();
    let card = elements.iter().find(|el| el.key.as_deref() == Some(card));
    assert_ne!(card.unwrap().role, "button");
}

#[test]
fn the_page_stays_when_the_chat_lets_go_of_the_card() {
    let (mut rt, agent, _) = window((1100., 760.), false);
    press(&mut rt, Key::Up);
    press(&mut rt, Key::Enter);
    let first = "Hi! The harbour walk is open here. What\u{2019}s on your mind?";
    assert!(is_open(&rt) && shows(&rt, first));
    rt.update(move |s, _| {
        let level = crate::chat::levels::Level::Conversation;
        let chat = crate::chat::pane::Chat::new(Vec::new(), false, String::new(), level);
        s.put_chat(&agent, chat);
    });
    settle(&mut rt, 3);
    assert!(is_open(&rt) && shows(&rt, first));
}

#[test]
fn a_long_call_builds_only_the_bubbles_near_sight() {
    let (mut rt, _, card) = window((1100., 760.), true);
    press(&mut rt, Key::Up);
    press(&mut rt, Key::Enter);
    let elements = rt.elements();
    let lines = elements.iter().filter(|element| {
        let key = element.key.as_deref();
        !element.exiting && key.is_some_and(|key| key.starts_with("call-line-"))
    });
    let (built, all) = (lines.count(), card.call.lines.len());
    assert!((1..40).contains(&built), "{built} of {all} are built");
}

#[test]
fn back_and_forward_close_the_page_and_open_it_again() {
    let (mut rt, _, _) = window((1100., 760.), false);
    press(&mut rt, Key::Up);
    press(&mut rt, Key::Enter);
    let shown = |rt: &Runtime<App>| {
        let dialog = rt.state.windows.first().dialog.as_ref();
        dialog.and_then(Dialog::reading)
    };
    let opened = shown(&rt);
    assert!(matches!(opened, Some(Reading::CallWords(_))));
    rt.update(|s, tx| s.go(false, tx));
    settle(&mut rt, 2);
    assert!(!is_open(&rt));
    assert_eq!(focused(&rt), Some(pane_key(PANE)));
    rt.update(|s, tx| s.go(true, tx));
    settle(&mut rt, 2);
    assert_eq!(shown(&rt), opened);
}
