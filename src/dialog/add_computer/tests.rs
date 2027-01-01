use alfonso_core::gate::Gate;
use alfonso_core::wire::computer_add::Step;
use rune::{Key, KeyEvent, Mods, Runtime};

use super::*;
use crate::screen_tests::{physical_return, queue_physical_key, settle, window_of};
use crate::test_support::waiting;

mod reads;

fn window(other: bool) -> Runtime<App> {
    let mut rt = window_of((1140., 960.));
    rt.update(|s, _| {
        crate::live_computers_scene(s);
        s.test_clock = Some(std::rc::Rc::new(std::cell::Cell::new(s.model.now)));
        let now = source::now(s);
        scenes::show(
            s,
            Attempt::from_asking(scenes::sample_row(now.wall, other), now),
            "",
        );
        source::hold_confirm(s);
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
    });
    rt.window_focus(true);
    settle(&mut rt, 3);
    crate::gate::take_authorized();
    rt
}

#[test]
fn computer_add_keeps_the_keyed_rectangles_from_question_to_done() {
    keeps_the_keyed_rectangles(false);
}

#[test]
fn computer_add_keeps_the_keyed_rectangles_from_another_network_to_done() {
    keeps_the_keyed_rectangles(true);
}

fn keeps_the_keyed_rectangles(other: bool) {
    let mut rt = window(other);
    let button = crate::screen_tests::rect_of(&rt, MAIN).unwrap();
    if other {
        crate::screen_tests::click(&mut rt, button);
        settle(&mut rt, 3);
        assert_eq!(crate::screen_tests::rect_of(&rt, MAIN), Some(button));
        assert_eq!(crate::gate::take_authorized()[0].choice, "review");
        let clock = rt.state.test_clock.as_ref().unwrap();
        clock.set(clock.get() + 1000);
        // The gate uses the window's frame clock to reject double-clicks.
        rt.frame(1.);
    }
    let now = rt.state.model.now;
    let spoken = |rt: &Runtime<App>, needle: &str| {
        rt.elements()
            .iter()
            .any(|e| !e.exiting && e.label.as_deref().is_some_and(|x| x.contains(needle)))
    };
    assert!(spoken(&rt, "Test Loft"));
    let read = waiting::observe(
        &mut rt,
        MAIN,
        |rt| source::confirm_is_out(&rt.state),
        |rt| {
            let mut row = scenes::sample_row(now, other);
            row.step = Step::Added;
            row.waiting_there = true;
            row.works_at_ms = other.then_some(now + 600_000);
            rt.update(move |s, _| source::answer_confirm(s, row));
        },
        |rt| spoken(rt, "is added"),
    );
    assert!(
        read.while_waiting().is_empty(),
        "{:?}",
        read.while_waiting()
    );
    let changes = read.after_reply();
    assert!(
        matches!(&changes[..], [one] if one.contains("/dialog-esc-hint: vanished from")),
        "only the hint for closing gives way to Enter on Done: {changes:?}"
    );
    assert_eq!(crate::gate::take_authorized().len(), 1);
}

#[test]
fn computer_add_screen_reader_declines_once_without_a_check_from_all_three_controls() {
    use crate::source::screen_reader::played;
    for control in [Some(SECOND), Some(crate::dialog::CLOSE_BUTTON), None] {
        let mut rt = window(false);
        played::begin(&mut rt);
        if let Some(control) = control {
            played::activate(&mut rt, control);
        } else {
            let escape = KeyEvent {
                key: Key::Escape,
                mods: Mods::default(),
            };
            rt.key(escape.clone());
            rt.key_up(escape);
            settle(&mut rt, 3);
        }
        assert!(rt.state.windows.first().dialog.is_none(), "{control:?}");
        assert!(played::questions(&rt).is_empty(), "{control:?}");
        let authorised = crate::gate::take_authorized();
        assert_eq!(authorised.len(), 1, "{control:?}");
        assert_eq!(authorised[0].kind, "callosum.computer_add_decline");
        assert_eq!(authorised[0].choice, "decline");
    }
}

#[test]
fn computer_add_screen_reader_yes_still_needs_a_check() {
    use crate::source::screen_reader::played;
    let mut rt = window(false);
    played::begin(&mut rt);
    played::activate(&mut rt, MAIN);
    assert_eq!(played::questions(&rt).len(), 1);
    assert!(!source::confirm_is_out(&rt.state));
    assert!(crate::gate::take_authorized().is_empty());
}

#[test]
fn computer_add_another_network_has_no_default_and_needs_two_focused_presses() {
    let mut rt = window(true);
    physical_return(&mut rt);
    settle(&mut rt, 3);
    assert!(!source::confirm_is_out(&rt.state));
    assert!(crate::gate::take_authorized().is_empty());
    for _ in 0..6 {
        if rt
            .elements()
            .iter()
            .any(|e| e.focused && e.key.as_deref() == Some(MAIN))
        {
            break;
        }
        rt.key(KeyEvent {
            key: Key::Tab,
            mods: Mods::default(),
        });
        settle(&mut rt, 2);
    }
    assert!(
        rt.elements()
            .iter()
            .any(|e| e.focused && e.key.as_deref() == Some(MAIN))
    );
    physical_return(&mut rt);
    settle(&mut rt, 3);
    assert!(!source::confirm_is_out(&rt.state));
    let recorded = crate::gate::take_authorized();
    assert_eq!(recorded.len(), 1);
    assert_eq!(recorded[0].choice, "review");
    let clock = rt.state.test_clock.as_ref().expect("the test clock");
    clock.set(clock.get() + 700);
    physical_return(&mut rt);
    settle(&mut rt, 3);
    assert!(source::confirm_is_out(&rt.state));
    let recorded = crate::gate::take_authorized();
    assert_eq!(recorded.len(), 1);
    assert_eq!(recorded[0].choice, "confirm");
}

#[test]
fn computer_add_only_a_fresh_return_closes_done_and_add_needs_focus() {
    let mut rt = window(false);
    let focus = |rt: &mut Runtime<App>, control| {
        rt.update(move |_, tx| tx.focus(control, true));
        settle(rt, 1);
    };
    let enter = KeyEvent {
        key: Key::Enter,
        mods: Mods::default(),
    };
    focus(&mut rt, crate::dialog::SURFACE);
    physical_return(&mut rt);
    assert!(
        crate::gate::take_attempted()
            .iter()
            .all(|op| op.kind != "callosum.computer_add_confirm")
    );
    assert!(!source::confirm_is_out(&rt.state));
    focus(&mut rt, MAIN);
    queue_physical_key(&mut rt, enter.clone(), true, false);
    settle(&mut rt, 3);
    assert!(source::confirm_is_out(&rt.state));
    focus(&mut rt, crate::dialog::SURFACE);
    queue_physical_key(&mut rt, enter.clone(), true, true);
    settle(&mut rt, 2);
    assert!(in_window(&rt.state, rt.state.windows.first_id()).is_some());

    let mut row = scenes::sample_row(rt.state.model.now, false);
    row.step = Step::Added;
    row.waiting_there = true;
    rt.update(move |s, _| source::answer_confirm(s, row));
    settle(&mut rt, 3);
    assert!(
        rt.elements()
            .iter()
            .any(|e| !e.exiting && matches!(e.text.as_deref(), Some("Enter" | "Return")))
    );
    focus(&mut rt, crate::dialog::SURFACE);
    queue_physical_key(&mut rt, enter.clone(), true, true);
    settle(&mut rt, 2);
    assert!(in_window(&rt.state, rt.state.windows.first_id()).is_some());
    queue_physical_key(&mut rt, enter, false, false);
    rt.frame(0.);
    physical_return(&mut rt);
    settle(&mut rt, 3);
    assert!(in_window(&rt.state, rt.state.windows.first_id()).is_none());
    assert_eq!(crate::gate::take_authorized().len(), 1);
}

#[test]
fn computer_add_typed_digits_stay_out_of_window_element_records_and_debug() {
    let mut rt = window_of((1140., 960.));
    rt.update(|s, _| scenes::show(s, Attempt::default(), "4816 3529 4072"));
    settle(&mut rt, 3);
    let drawn = format!("{:?}", rt.elements());
    for piece in ["4816", "3529", "4072"] {
        assert!(!drawn.contains(piece));
    }
    let opened = in_window(&rt.state, rt.state.windows.first_id()).expect("the code field");
    assert!(opened.code.ready());
    assert!(!format!("{:?}", opened.code.edit).contains("4816"));
}

#[test]
fn computer_add_entry_has_two_separate_buttons_with_continue_on_the_right() {
    let mut rt = crate::screen_tests::window_of((1280., 900.));
    rt.update(|s, _| scenes::show(s, Attempt::default(), "1837 426"));
    settle(&mut rt, 3);
    let cancel = crate::screen_tests::rect_of(&rt, super::SECOND).unwrap();
    let next = crate::screen_tests::rect_of(&rt, MAIN).unwrap();
    assert!(
        cancel[0] + cancel[2] <= next[0],
        "{cancel:?} overlaps {next:?}"
    );
}
