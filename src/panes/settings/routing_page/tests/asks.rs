//! A control that asks routing for a change: by pointer, by key, and when
//! its press ends anywhere else.

use alfonso_core::wire::routing_page::AskedChange;

use super::*;
use crate::source::routing_page::tests::best_effort;

/// The first window on Tasks with a control on it that asks for `change`,
/// and the middle of that control.
fn with_control(change: AskedChange) -> (Runtime<App>, [f32; 2]) {
    let mut rt = read();
    asks_for(&mut rt, change);
    asked(&mut rt);
    // It stands under everything else on the tab.
    let control = part(&rt, "added");
    rt.update(move |_, tx| tx.scroll_into_view(control));
    settle(&mut rt, 3);
    let [x, y, w, h] = rect_of(&rt, &part(&rt, "added")).expect("the control is drawn");
    (rt, [x + w / 2., y + h / 2.])
}

fn asks_for(rt: &mut Runtime<App>, change: AskedChange) {
    rt.update(|s, _| views_mut(s, FIRST).routing_page.added = Some(change));
    settle(rt, 3);
}

/// How many changes were asked for since the last look.
fn changes(rt: &mut Runtime<App>) -> usize {
    asked(rt)
        .iter()
        .filter(|query| query.get("change").is_some())
        .count()
}

#[test]
fn the_pointer_asks_once_as_it_comes_up_on_the_control() {
    let (mut rt, [x, y]) = with_control(never());
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    settle(&mut rt, 3);
    assert_eq!(changes(&mut rt), 0, "nothing is asked for while it is held");
    rt.pointer_up(x, y);
    settle(&mut rt, 3);
    assert_eq!(changes(&mut rt), 1);
    assert!(holds(&rt));
}

#[test]
fn return_and_space_ask_once_each() {
    for key in [Key::Enter, Key::Text(" ".into())] {
        let (mut rt, _) = with_control(never());
        let control = part(&rt, "added");
        rt.update(move |_, tx| crate::ui::focus(tx, control));
        settle(&mut rt, 3);
        push(&mut rt, key.clone());
        assert_eq!(changes(&mut rt), 1, "{key:?}");
    }
}

/// A press that comes up beside the control, or on it once it asks for
/// something else, asks for nothing, and the next press counts again.
#[test]
fn a_press_that_ends_elsewhere_or_on_another_change_asks_for_nothing() {
    let (mut rt, [x, y]) = with_control(never());
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_move(x, y - 200.);
    rt.pointer_up(x, y - 200.);
    settle(&mut rt, 3);
    assert_eq!(changes(&mut rt), 0, "beside the control");

    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    settle(&mut rt, 3);
    asks_for(&mut rt, best_effort());
    rt.pointer_up(x, y);
    settle(&mut rt, 3);
    assert_eq!(changes(&mut rt), 0, "another change by then");
    assert!(!holds(&rt));

    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(&mut rt, 3);
    assert_eq!(changes(&mut rt), 1);
}
