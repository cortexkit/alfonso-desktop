//! The list of pages: how the keyboard and the pointer go through it, what
//! leaving a page does, and what the window shows once there is nothing left
//! to go to.

use alfonso_core::panes::details_dialog::window::{self as rules, Part};
use alfonso_core::panes::details_dialog::{Page, retired};
use alfonso_core::wire::Op;
use rune::{Key, Runtime};

use super::super::tests::{
    element, hold_retire, key, press, sent, show, text, turn_to, window, window_sized,
};
use super::super::{NAME, PERSONA, RENAME, RETIRE, SEARCH, opened};
use super::{BACK, list_key};
use crate::dialog::Dialog;
use crate::screen_tests::{rect_of, settle};
use crate::state::{App, FIRST};

#[track_caller]
fn part(rt: &Runtime<App>) -> Part {
    let opened = opened(&rt.state, FIRST).expect("the details are open");
    opened.window.part
}

fn focused(rt: &Runtime<App>, key: &str) -> bool {
    element(rt, |e| e.focused && e.key.as_deref() == Some(key)).is_some()
}

fn at_rest(rt: &Runtime<App>) -> bool {
    matches!(opened(&rt.state, FIRST).unwrap().page, Page::Rows)
}

#[test]
fn details_pages_follow_the_arrows_and_digits_in_the_list() {
    let (mut rt, id, _) = window();
    show(&mut rt, &id);
    let about = list_key(Part::About);
    assert!(focused(&rt, &about), "the window opens on About's place");
    key(&mut rt, Key::Down);
    assert_eq!(part(&rt), Part::Abilities);
    assert!(focused(&rt, &list_key(Part::Abilities)));
    key(&mut rt, Key::Up);
    key(&mut rt, Key::Up);
    assert_eq!(part(&rt), Part::About, "the list ends at its top");
    key(&mut rt, Key::Text("5".into()));
    assert_eq!(part(&rt), Part::Folders);
    key(&mut rt, Key::Text("1".into()));
    assert_eq!(part(&rt), Part::About);
}

#[test]
fn details_pages_are_entered_and_left_with_the_keyboard() {
    let (mut rt, id, _) = window();
    show(&mut rt, &id);
    for enter in [Key::Right, Key::Enter, Key::Tab] {
        key(&mut rt, enter.clone());
        assert!(
            !focused(&rt, &list_key(Part::About)),
            "{enter:?} goes into the page"
        );
        key(&mut rt, Key::Left);
        assert!(
            focused(&rt, &list_key(Part::About)),
            "Left goes back to the list after {enter:?}"
        );
    }
    key(&mut rt, Key::Escape);
    assert!(opened(&rt.state, FIRST).is_none(), "Escape closes at last");
}

/// Escape goes one step at a time: the page inside, then the window. The way
/// back beside its title does the same as the first step.
#[test]
fn details_page_inside_goes_back_to_the_page_it_came_from() {
    let (mut rt, id, _) = window();
    show(&mut rt, &id);
    for back in [None, Some(BACK)] {
        press(&mut rt, PERSONA);
        assert!(rect_of(&rt, SEARCH).is_some());
        assert_eq!(part(&rt), Part::About, "About stays marked");
        match back {
            Some(button) => press(&mut rt, button),
            None => key(&mut rt, Key::Escape),
        }
        assert!(at_rest(&rt) && rect_of(&rt, SEARCH).is_none());
    }
    press(&mut rt, PERSONA);
    turn_to(&mut rt, Part::Memory);
    assert!(
        at_rest(&rt),
        "another page at the left leaves the one inside"
    );
    assert_eq!(part(&rt), Part::Memory);
}

/// A typed name isn't thrown away by a press on another page: the question
/// stands over the window, and keeping it changes nothing.
#[test]
fn details_ask_before_typed_words_go_with_their_page() {
    let (mut rt, id, calls) = window();
    show(&mut rt, &id);
    press(&mut rt, RENAME);
    turn_to(&mut rt, Part::Memory);
    assert_eq!(part(&rt), Part::Memory, "an untouched name asks nothing");

    press(&mut rt, RENAME);
    key(&mut rt, Key::Text("Juniper".into()));
    let ask = |rt: &mut Runtime<App>| {
        turn_to(rt, Part::Memory);
        assert!(matches!(
            &*rt.state.windows.first().dialog,
            Some(Dialog::Confirm(_))
        ));
        assert!(text(rt, rules::LEAVE_TITLE));
    };
    ask(&mut rt);
    key(&mut rt, Key::Escape);
    assert_eq!(part(&rt), Part::About);
    assert_eq!(opened(&rt.state, FIRST).unwrap().edit.text, "Juniper");
    assert!(rect_of(&rt, NAME).is_some());

    ask(&mut rt);
    press(&mut rt, crate::dialog::CONFIRM);
    assert_eq!(part(&rt), Part::Memory);
    assert!(at_rest(&rt));
    assert!(sent(&calls, Op::AgentRename).is_empty());
}

/// Numbers nobody knows yet stand empty; the window never says zero for them.
#[test]
fn details_list_shows_no_number_before_its_read() {
    let (mut rt, id, _) = window();
    rt.update(|s, _| s.data.agent_dialogs.held_details_replies = Some(Vec::new()));
    show(&mut rt, &id);
    let label = |rt: &Runtime<App>, part| {
        element(rt, |e| e.key.as_deref() == Some(list_key(part).as_str()))
            .and_then(|e| e.label)
            .expect("the page's place")
    };
    assert_eq!(label(&rt, Part::Folders), "Folders");
    let (mut rt, id, _) = window();
    show(&mut rt, &id);
    settle(&mut rt, 10);
    assert!(label(&rt, Part::Folders).starts_with("Folders, "));
}

/// After a retirement only its result is left, with the way to close it.
#[test]
fn details_have_no_pages_once_the_fonso_is_retired() {
    let (mut rt, id, calls) = window();
    show(&mut rt, &id);
    let name = rt.state.agent(&id).unwrap().name.clone();
    press(&mut rt, RETIRE);
    assert_eq!(part(&rt), Part::About);
    assert!(rect_of(&rt, BACK).is_some());
    hold_retire(&mut rt);
    assert_eq!(sent(&calls, Op::AgentDispose).len(), 1);
    assert!(text(&rt, &retired(&name)));
    for gone in [&list_key(Part::About), BACK, RETIRE] {
        assert!(rect_of(&rt, gone).is_none(), "{gone} has nothing to do");
    }
    press(&mut rt, crate::dialog::CLOSE_BUTTON);
    assert!(opened(&rt.state, FIRST).is_none());
}

/// In a narrow app window the column is only pictures, which the keyboard goes
/// through as it does through the words, and Archive… and Retire… end About.
#[test]
fn details_in_a_narrow_window_keep_every_page_for_the_keyboard() {
    let (mut rt, id, _) = window_sized((800., 900.));
    show(&mut rt, &id);
    let name = rt.state.agent(&id).unwrap().name.clone();
    let about = list_key(Part::About);
    let place = element(&rt, |e| e.key.as_deref() == Some(about.as_str())).unwrap();
    assert!(place.focused && place.rect[2] <= 60., "{:?}", place.rect);
    assert_eq!(place.help.as_deref(), Some("About"), "the name is its help");
    assert!(
        element(&rt, |e| e.help.as_deref() == Some(name.as_str())).is_some(),
        "and the Fonso's name that of its picture"
    );
    key(&mut rt, Key::Down);
    assert_eq!(part(&rt), Part::Abilities);
    key(&mut rt, Key::Text("3".into()));
    assert_eq!(part(&rt), Part::Skills);
    assert!(rect_of(&rt, RETIRE).is_none(), "they stand on About alone");
    key(&mut rt, Key::Text("1".into()));
    key(&mut rt, Key::Right);
    for _ in 0..20 {
        if focused(&rt, RETIRE) {
            break;
        }
        key(&mut rt, Key::Down);
    }
    assert!(focused(&rt, RETIRE), "the last thing on About");
    key(&mut rt, Key::Enter);
    assert!(matches!(
        opened(&rt.state, FIRST).unwrap().page,
        Page::Retire(_)
    ));

    let (mut rt, id, _) = window_sized((860., 900.));
    show(&mut rt, &id);
    assert!(
        rect_of(&rt, &about).unwrap()[2] > 200.,
        "from 860 on, words"
    );
}
