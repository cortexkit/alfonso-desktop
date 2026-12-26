//! The page's tabs as pages of the details' window: one draft under all of
//! them, one Save on the bar at the foot, and what a refusal brings back.

use alfonso_core::panes::details_dialog::window as words;

use super::*;
use crate::dialog::details::tests::{element, turn_to};
use crate::screen_tests::rect_of;

const BAR: &str = "details-save-bar";
const DISCARD: &str = "details-discard";
/// The question in the bar's place, and two of its answers.
const CLOSING: &str = "details-closing";
const KEEP: &str = "details-closing-keep";
const THROW_AWAY: &str = "details-closing-discard";

fn check_shell(rt: &mut Runtime<App>) {
    open_page(rt);
    press_row(rt, &control_key(&shell(), "check"));
    wait_for(rt, "one change", |rt| {
        note(rt).as_deref() == Some("1 change")
    });
}

/// The change stands on the bar under every page until the person saves or
/// discards it, and comes back to the page it was made on.
#[test]
fn details_keep_one_draft_under_all_their_pages() {
    let (mut rt, _, calls) = window("configure");
    check_shell(&mut rt);
    for part in [Part::About, Part::Skills, Part::Memory, Part::Workers] {
        turn_to(&mut rt, part);
        assert_eq!(note(&rt).as_deref(), Some("1 change"), "under {part:?}");
        assert!(rect_of(&rt, SAVE).is_some());
    }
    press(&mut rt, DISCARD);
    assert!(rect_of(&rt, BAR).is_none(), "nothing waits any more");
    assert!(sent(&calls, Op::CoreAgentConfigure).is_empty());
    turn_to(&mut rt, Part::Tools);
    assert_eq!(note(&rt), None);
}

/// Save from another page sends the whole draft once, says that it landed,
/// and lets go of the words with the next change of page.
#[test]
fn details_save_the_draft_from_any_page() {
    let (mut rt, id, calls) = window("configure");
    check_shell(&mut rt);
    turn_to(&mut rt, Part::About);
    rt.key(KeyEvent {
        key: Key::Enter,
        mods: Mods {
            cmd: true,
            ..Mods::default()
        },
    });
    let name = rt.state.agent(&id).unwrap().name.clone();
    let saved = alfonso_core::panes::details_dialog::window::saved(&name);
    wait_for(&mut rt, "the bar's word that it is saved", |rt| {
        text(rt, &saved)
    });
    assert_eq!(sent(&calls, Op::CoreAgentConfigure).len(), 1);
    turn_to(&mut rt, Part::Memory);
    assert!(rect_of(&rt, BAR).is_none());
}

/// A refused Save comes to the front with the page of what was refused, and
/// the draft stays.
#[test]
fn details_bring_the_refused_change_to_the_front() {
    let (mut rt, _, calls) = window("agent_moving");
    check_shell(&mut rt);
    turn_to(&mut rt, Part::Memory);
    press(&mut rt, SAVE);
    wait_for(&mut rt, "the tools, with the refusal", |rt| {
        page_open(rt) && shown_tab(rt) == Tab::Tools
    });
    assert_eq!(note(&rt).as_deref(), Some(MOVING));
    assert_eq!(sent(&calls, Op::CoreAgentConfigure).len(), 1);
}

fn escape(rt: &mut Runtime<App>) {
    rt.key(KeyEvent::from(Key::Escape));
    settle(rt, 3);
}

fn closed(rt: &Runtime<App>) -> bool {
    rt.state.windows.first().dialog.is_none()
}

/// Escape with a change that waits asks instead of closing. The keyboard
/// stands on Keep editing, which leaves everything as it is, as Escape does.
#[test]
fn details_ask_before_a_draft_goes_and_keep_it() {
    let (mut rt, _, calls) = window("configure");
    check_shell(&mut rt);
    for by_key in [true, false] {
        if by_key {
            escape(&mut rt);
        } else {
            press(&mut rt, crate::dialog::CLOSE_BUTTON);
        }
        assert!(!closed(&rt) && rect_of(&rt, CLOSING).is_some());
        assert!(rect_of(&rt, BAR).is_none(), "it stands in the bar's place");
        assert_eq!(note(&rt), Some(words::not_saved(1)));
        let ring = element(&rt, |e| e.focused).and_then(|e| e.key);
        assert_eq!(ring.as_deref(), Some(KEEP));
        if by_key {
            escape(&mut rt);
        } else {
            press(&mut rt, KEEP);
        }
        assert!(rect_of(&rt, CLOSING).is_none());
        assert_eq!(note(&rt).as_deref(), Some("1 change"));
    }
    assert!(sent(&calls, Op::CoreAgentConfigure).is_empty());
}

#[test]
fn details_close_and_send_nothing_when_the_draft_is_thrown_away() {
    let (mut rt, _, calls) = window("configure");
    check_shell(&mut rt);
    escape(&mut rt);
    press(&mut rt, THROW_AWAY);
    assert!(closed(&rt));
    assert!(sent(&calls, Op::CoreAgentConfigure).is_empty());
}

/// Save on the question closes the window, and only once the change is taken.
#[test]
fn details_close_once_a_save_from_the_question_is_taken() {
    let (mut rt, _, calls) = window("configure");
    check_shell(&mut rt);
    turn_to(&mut rt, Part::Memory);
    escape(&mut rt);
    let _ = crate::gate::take_authorized();
    press(&mut rt, SAVE);
    wait_for(&mut rt, "the window gone", closed);
    assert_eq!(sent(&calls, Op::CoreAgentConfigure).len(), 1);
    assert_eq!(crate::gate::take_authorized().len(), 1);
}

/// Refused, the window stays, with the page of the refusal in front and the
/// draft as it was, and doesn't go by itself later.
#[test]
fn details_stay_when_a_save_from_the_question_is_refused() {
    let (mut rt, _, calls) = window("agent_moving");
    check_shell(&mut rt);
    turn_to(&mut rt, Part::Memory);
    escape(&mut rt);
    press(&mut rt, SAVE);
    wait_for(&mut rt, "the tools, with the refusal", |rt| {
        page_open(rt) && shown_tab(rt) == Tab::Tools
    });
    settle(&mut rt, 20);
    assert!(!closed(&rt) && rect_of(&rt, CLOSING).is_none());
    assert_eq!(note(&rt).as_deref(), Some(MOVING));
    assert_eq!(sent(&calls, Op::CoreAgentConfigure).len(), 1);
}

/// The details of another Fonso don't take the place of a draft before the
/// person says so.
#[test]
fn details_of_another_fonso_wait_for_the_answer() {
    let (mut rt, id, _) = window("configure");
    let other = (rt.state.model.agents.iter())
        .map(|agent| agent.id.clone())
        .find(|other| *other != id)
        .expect("another Fonso");
    check_shell(&mut rt);
    let opened_for =
        |rt: &Runtime<App>| details::shown_agent(&rt.state, crate::state::FIRST).map(str::to_owned);
    let same = id.clone();
    rt.update(move |s, tx| details::open(s, &same, tx));
    settle(&mut rt, 3);
    assert!(
        rect_of(&rt, CLOSING).is_none(),
        "its own draft is not in the way"
    );
    assert_eq!(note(&rt).as_deref(), Some("1 change"));
    let to = other.clone();
    rt.update(move |s, tx| details::open(s, &to, tx));
    settle(&mut rt, 3);
    assert_eq!(opened_for(&rt), Some(id));
    assert!(rect_of(&rt, CLOSING).is_some());
    press(&mut rt, THROW_AWAY);
    assert_eq!(opened_for(&rt), Some(other));
    assert_eq!(note(&rt), None);
}

/// A changed row has its dot and so has its page in the list; the bar's count
/// names what it counts. All of it goes with the change.
#[test]
fn details_mark_what_waits_for_save_with_a_dot() {
    let (mut rt, _, _) = window("configure");
    let place = |rt: &Runtime<App>, part| {
        let key = details::window::list_key(part);
        element(rt, |e| e.key.as_deref() == Some(key.as_str()))
            .and_then(|e| e.label)
            .expect("the page's place in the list")
    };
    let dots = |rt: &Runtime<App>| {
        let row = rect_of(rt, &control_key(&shell(), "row")).expect("the changed row");
        let inside = |dot: &[f32; 4]| dot[1] > row[1] && dot[1] + dot[3] < row[1] + row[3];
        let all: Vec<[f32; 4]> = rt
            .elements()
            .into_iter()
            .filter(|e| !e.exiting && e.label.as_deref() == Some(words::NOT_SAVED))
            .map(|e| e.rect)
            // The page's own dot stands in the list at the left.
            .filter(|dot| dot[0] >= row[0])
            .collect();
        assert!(all.iter().all(inside), "a dot stands beside the wrong row");
        all.len()
    };
    open_page(&mut rt);
    assert_eq!(dots(&rt), 0);
    check_shell(&mut rt);
    assert_eq!(dots(&rt), 1);
    let parts =
        |rt: &Runtime<App>| ["row", "check"].map(|part| rect_of(rt, &control_key(&shell(), part)));
    let marked = parts(&rt);
    assert!(place(&rt, Part::Tools).ends_with(words::NOT_SAVED));
    assert!(!place(&rt, Part::Skills).contains(words::NOT_SAVED));
    let title = opened(&rt.state, crate::state::FIRST)
        .map(|page| changed_titles(&rt.state, page))
        .expect("the page");
    let help =
        element(&rt, |e| e.key.as_deref() == Some("persona-config-note")).and_then(|e| e.help);
    assert_eq!((title.len(), help), (1, Some(title[0].clone())));
    press(&mut rt, DISCARD);
    assert_eq!(dots(&rt), 0);
    assert_eq!(
        parts(&rt),
        marked,
        "neither the dot nor the switch moves it"
    );
    assert!(!place(&rt, Part::Tools).contains(words::NOT_SAVED));
}
