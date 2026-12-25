//! One window at most shows the dialog. Opened from another window, it is
//! brought forward there, or moves here as a new opening that carries no
//! approval and no key; what the old opening's press comes to never reaches
//! the new one, and nothing is sent again.

use alfonso_core::panes::catalog::add_server::dialog::Blocked;

use super::*;
use crate::dialog::one_holder::{self, By as Opening};

/// The second window's key.
pub(super) const B: &str = "b";

/// The first window's dialog pressed Add server, which is out; a second
/// window, settled, stands beside it.
fn pressed_with_a_second_window() -> (Runtime<App>, u64) {
    let mut rt = window();
    review(&mut rt, By::Pointer, URL, Way::Browser, &[]);
    press(&mut rt, keys::ADD);
    assert_eq!(count("connections.add_mcp"), 1);
    let opening = opened(&rt).map(|opened| opened.core.opening()).unwrap();
    rt.update(|s, _| {
        s.open_test_window(B);
        let now = crate::gate::now(s);
        *s.windows.get_mut(Some(B)).gate = Gate::settled(now);
    });
    (rt, opening)
}

/// The dialog in window B, on top.
pub(super) fn in_b(rt: &Runtime<App>) -> Option<&super::super::Opened> {
    super::super::opened(&rt.state, Some(B))
}

/// Whether the first window still holds the dialog, on top or covered.
fn in_a(rt: &Runtime<App>) -> bool {
    let window = rt.state.windows.first();
    window
        .dialog
        .as_ref()
        .into_iter()
        .chain(window.covered_dialogs.iter().map(|(dialog, _)| dialog))
        .any(|dialog| matches!(dialog, Dialog::AddServer(_)))
}

/// The dialog arrived in B as a new opening: on the review, with nothing
/// approved and no key, Add server held back while the first press's add
/// is out. That add's answer reaches no window, and nothing more is sent.
fn moved_as_a_new_opening(rt: &mut Runtime<App>, old: u64) {
    assert!(!in_a(rt), "the first window let the dialog go");
    let moved = in_b(rt).expect("the dialog is in the second window");
    assert_ne!(moved.core.opening(), old, "a new opening");
    assert!(!moved.core.pending(), "it carries no press");
    assert_eq!(moved.core.page(), Page::Review);
    assert_eq!(moved.core.url(), URL);
    assert!(moved.key.text.is_empty());
    let held = Shown::peek(&rt.state.data.connections).adding.held(URL);
    let candidates = runtime::candidates(&rt.state);
    assert_eq!(
        moved.core.approval(held, &candidates, Some(1)),
        Err(Blocked::Waiting),
        "Add server waits while the address is held"
    );
    answer(rt, "connections.add_mcp", added("auth_required"));
    let moved = in_b(rt).expect("still in the second window");
    assert_eq!(
        moved.core.page(),
        Page::Review,
        "the answer isn't this one's"
    );
    assert!(moved.core.added().is_none());
    assert_eq!(count("connections.add_mcp"), 1, "never sent again");
    assert!(starts().is_empty());
}

#[test]
fn a_press_in_another_window_whose_raise_fails_moves_the_dialog_as_a_new_opening() {
    let (mut rt, old) = pressed_with_a_second_window();
    one_holder::answer_raises(Activation::Unavailable);
    rt.set_window_key(Some(B));
    rt.update(super::super::open);
    rt.set_window_key(None);
    moved_as_a_new_opening(&mut rt, old);
}

#[test]
fn an_opening_finished_after_its_press_moves_the_dialog_as_a_new_opening() {
    let (mut rt, old) = pressed_with_a_second_window();
    rt.update(|s, _| {
        let b = s.windows.id_of(Some(B));
        let landed = super::super::open_by(s, Opening::Later(b));
        assert!(matches!(landed, one_holder::Landed::Moved(_)));
    });
    moved_as_a_new_opening(&mut rt, old);
}

#[test]
fn a_covered_dialog_moves_from_under_its_cover_as_a_new_opening() {
    let (mut rt, old) = pressed_with_a_second_window();
    rt.update(|s, _| {
        let question = crate::dialog::Confirmation {
            title: "A question over the dialog".into(),
            detail: "It covers the dialog.".into(),
            cancel: "Keep",
            confirm: "Go on",
            action: Box::new(|_, _| {}),
        };
        s.cover_with_reader(crate::state::FIRST, Dialog::Confirm(question), None);
    });
    settle(&mut rt);
    assert!(in_a(&rt), "covered, it stays held there");
    one_holder::answer_raises(Activation::Denied);
    rt.set_window_key(Some(B));
    rt.update(super::super::open);
    rt.set_window_key(None);
    moved_as_a_new_opening(&mut rt, old);
}

#[test]
fn a_press_in_another_window_that_brings_the_first_forward_leaves_the_dialog_there() {
    let (mut rt, old) = pressed_with_a_second_window();
    one_holder::answer_raises(Activation::Activated);
    rt.set_window_key(Some(B));
    rt.update(super::super::open);
    rt.set_window_key(None);
    assert!(in_b(&rt).is_none(), "nothing opens in the second window");
    assert_eq!(opened(&rt).map(|opened| opened.core.opening()), Some(old));
    assert!(opened(&rt).is_some_and(|opened| opened.core.pending()));
    answer(&mut rt, "connections.add_mcp", added("auth_required"));
    wait(&mut rt, "the pressing opening hears its answer", |rt| {
        page(rt) == Some(Page::SignIn)
    });
    assert_eq!(count("connections.add_mcp"), 1);
}

#[test]
fn closing_while_the_add_is_out_ends_nothing_it_started_and_a_new_opening_waits() {
    let mut rt = window();
    review(&mut rt, By::Keyboard, URL, Way::None, &[]);
    enter(&mut rt, keys::ADD);
    rt.update(crate::dialog::close);
    settle(&mut rt);
    assert!(opened(&rt).is_none());
    // A new opening reviewing the same address waits too.
    review(&mut rt, By::Keyboard, URL, Way::None, &[]);
    assert!(shows(&rt, words::WAITING));
    assert!(!enabled(&rt, keys::ADD));
    press(&mut rt, keys::ADD);
    assert_eq!(count("connections.add_mcp"), 1);
    // The add is lost after the close: one read settles it, and a failed
    // read leaves the address unknown to the new opening, with Check again.
    answer(&mut rt, "connections.add_mcp", lost());
    assert_eq!(count("connections.overview"), 1);
    answer(&mut rt, "connections.overview", lost());
    assert!(shows(&rt, words::UNKNOWN));
    enter(&mut rt, keys::CHECK_ADD);
    assert_eq!(count("connections.overview"), 2);
    answer(&mut rt, "connections.overview", overview(Vec::new()));
    assert!(shows(&rt, words::MAYBE_NOT_ADDED));
    assert!(enabled(&rt, keys::ADD), "the address is free again");
    assert_eq!(count("connections.add_mcp"), 1, "nothing resent");
    assert!(starts().is_empty(), "no sign-in");
}

#[test]
fn an_address_differing_only_in_letter_case_is_held_on_its_own() {
    let mut rt = window();
    review(&mut rt, By::Pointer, URL, Way::None, &[]);
    press(&mut rt, keys::ADD);
    rt.update(crate::dialog::close);
    settle(&mut rt);
    // The same host, its path in other letters: another server.
    let other = "https://Docs.Example.test:443/mcp?team=dev";
    review(&mut rt, By::Keyboard, other, Way::None, &[]);
    assert!(!shows(&rt, words::WAITING));
    assert!(enabled(&rt, keys::ADD));
    enter(&mut rt, keys::ADD);
    let adds = sent("connections.add_mcp");
    assert_eq!(adds.len(), 2);
    assert_eq!(adds[0]["params"]["url"], URL);
    assert_eq!(adds[1]["params"]["url"], other);
}
