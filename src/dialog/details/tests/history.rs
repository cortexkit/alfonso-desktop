//! An Alfonso's details in the window's history: opening and closing them
//! is a step, going back or forward reopens them on the same Alfonso and
//! reads what they show again, and a form of their own holds history still
//! until it closes.

use alfonso_core::history::Shown;

use super::*;
use crate::screen_tests::go_in_history;
use crate::state::FIRST;

/// The Alfonso whose details are open, if they are.
fn shown(rt: &Runtime<App>) -> Option<String> {
    opened(&rt.state, FIRST).map(|opened| opened.agent().to_owned())
}

#[test]
fn details_back_and_forward_close_and_reopen_them_on_the_same_alfonso() {
    let (mut rt, id, calls) = window();
    show(&mut rt, &id);
    assert_eq!(
        rt.state.place().dialogs,
        [Shown::Details { agent: id.clone() }]
    );
    let reads = sent(&calls, Op::ProjectGetPack).len();
    go_in_history(&mut rt, false);
    assert_eq!(shown(&rt), None, "Back left the details open");
    go_in_history(&mut rt, true);
    assert_eq!(
        shown(&rt).as_deref(),
        Some(id.as_str()),
        "Forward did not reopen the details on the same Fonso"
    );
    assert_eq!(
        sent(&calls, Op::ProjectGetPack).len(),
        reads + 1,
        "the reopened details did not read the memory pack again"
    );
    // Closing them is a step too, which Back takes back.
    key(&mut rt, Key::Escape);
    assert_eq!(shown(&rt), None);
    go_in_history(&mut rt, false);
    assert_eq!(
        shown(&rt).as_deref(),
        Some(id.as_str()),
        "Back after closing the details did not reopen them"
    );
}

#[test]
fn details_rename_holds_history_still_until_it_closes() {
    let (mut rt, id, _) = window();
    show(&mut rt, &id);
    press(&mut rt, RENAME);
    key(&mut rt, Key::Text("Typed".into()));
    let typed = |rt: &Runtime<App>| opened(&rt.state, FIRST).map(|opened| opened.edit.text.clone());
    assert_eq!(typed(&rt).as_deref(), Some("Typed"));
    assert!(
        !rt.state.can_go(FIRST, false),
        "the Back arrow stayed on over Rename"
    );
    go_in_history(&mut rt, false);
    assert_eq!(
        typed(&rt).as_deref(),
        Some("Typed"),
        "Back dropped the name being typed"
    );
    assert!(matches!(
        opened(&rt.state, FIRST).map(|opened| &opened.page),
        Some(Page::Identity(_))
    ));
    // Leaving Rename makes the details a reading again. Opening Rename was
    // no step, so one Back closes them and nothing is left behind.
    key(&mut rt, Key::Escape);
    assert!(matches!(
        opened(&rt.state, FIRST).map(|opened| &opened.page),
        Some(Page::Rows)
    ));
    go_in_history(&mut rt, false);
    assert_eq!(shown(&rt), None, "Back did not close the details");
    assert!(
        !rt.state.can_go(FIRST, false),
        "opening or leaving Rename was a step of its own"
    );
}

/// The title bar's Back arrow lies under the dimmed window while the
/// details are open, and still takes a press, as it does over every
/// reading; Forward then reopens them.
#[test]
fn details_the_back_arrow_takes_a_press_over_them() {
    let (mut rt, id, _) = window();
    show(&mut rt, &id);
    let back = rect_of(&rt, "reading-go-back").expect("the Back arrow over the details");
    click(&mut rt, back);
    settle(&mut rt, 4);
    assert_eq!(shown(&rt), None, "a press on Back left the details open");
    let forward = rect_of(&rt, "go-forward").expect("the Forward arrow");
    click(&mut rt, forward);
    settle(&mut rt, 4);
    assert_eq!(shown(&rt).as_deref(), Some(id.as_str()));
}
