//! A dialog opened over another: the covered one stays drawn beneath it,
//! where it stood, inert, and kept between frames; the one on top stands in
//! from its own place; and closing the one on top, by Escape or by a press
//! on the covered one, gives the keyboard back where it was.

use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use rune::{Key, KeyEvent, Mods, PointerPress, Runtime};

use super::{Dialog, SURFACE, stack};
use crate::panes::ask_dialog::scenes::{self as ask, ThreadPhotos};
use crate::panes::run_chart;
use crate::screen_tests::{click, settle, window_of};
use crate::state::App;

const WINDOW: (f32, f32) = (1728., 1080.);

/// How far the dialog on top stands in from its own place.
const INSET: f32 = 24.;

fn wait(rt: &mut Runtime<App>, what: &str, ready: impl Fn(&Runtime<App>) -> bool) {
    let start = Instant::now();
    while !ready(rt) {
        assert!(
            start.elapsed() < Duration::from_secs(5),
            "did not see {what}"
        );
        rt.frame(1. / 60.);
    }
}

fn press(rt: &mut Runtime<App>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    rt.frame(0.);
}

fn near(actual: f32, expected: f32, what: &str) {
    assert!(
        (actual - expected).abs() < 0.6,
        "{what}: {actual} where {expected} was expected"
    );
}

/// Whether the element at `path` sits in the dialog `at` places from the
/// bottom of the stack.
fn in_level(path: &str, at: usize) -> bool {
    let level = format!("dialog-level-{at}");
    path.split('/').any(|part| part == level)
}

/// Where the surface of the dialog `at` places from the bottom is drawn.
fn surface(rt: &Runtime<App>, at: usize) -> Option<[f32; 4]> {
    rt.elements()
        .into_iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some(SURFACE) && in_level(&e.path, at))
        .map(|e| e.rect)
}

/// The element that holds the keyboard.
fn keyboard(rt: &Runtime<App>) -> Option<String> {
    rt.elements()
        .into_iter()
        .find(|e| e.focused && !e.exiting)
        .and_then(|e| e.key)
}

/// Checks that `top` stands `INSET` in from `under` on the left, the right
/// and the top, and ends above it.
fn stands_in(top: [f32; 4], under: [f32; 4]) {
    near(top[0], under[0] + INSET, "the left edge");
    near(
        top[0] + top[2],
        under[0] + under[2] - INSET,
        "the right edge",
    );
    near(top[1], under[1] + INSET, "the top edge");
    assert!(
        top[1] + top[3] < under[1] + under[3],
        "the dialog on top {top:?} reaches below the one under it {under:?}"
    );
}

/// The covered dialog's elements take no keyboard and no press.
fn inert(rt: &Runtime<App>, at: usize) {
    let elements = rt.elements();
    let covered: Vec<_> = elements.iter().filter(|e| in_level(&e.path, at)).collect();
    assert!(!covered.is_empty(), "the covered dialog is not drawn");
    assert!(covered.iter().all(|e| e.inert && !e.focused));
}

/// Shows the run chart on its Steps side and opens, from the keyboard, the
/// step below the one the side starts on. Returns the key of that step's
/// row in the chart, where closing the step puts the keyboard.
fn chart_with_a_step(rt: &mut Runtime<App>) -> Option<String> {
    rt.update(|s, _| run_chart::scene::show(s, "seat-steps"));
    settle(rt, 12);
    rt.update(|_, tx| tx.focus(crate::holder::pane_key(run_chart::READER_PANE), false));
    press(rt, Key::Down);
    settle(rt, 2);
    press(rt, Key::Enter);
    wait(rt, "the step over the chart", |rt| {
        matches!(*rt.state.windows.first().dialog, Some(Dialog::Step(_)))
            && surface(rt, 1).is_some()
    });
    match &*rt.state.windows.first().dialog {
        Some(Dialog::Step(opened)) => Some(opened.origin()),
        _ => None,
    }
}

fn chart_back(rt: &mut Runtime<App>, row: Option<&str>, how: &str) {
    wait(rt, "the chart on top again", |rt| {
        matches!(*rt.state.windows.first().dialog, Some(Dialog::RunChart(_)))
            && rt.state.windows.first().covered_dialogs.is_empty()
    });
    let start = Instant::now();
    while keyboard(rt).as_deref() != row {
        assert!(
            start.elapsed() < Duration::from_secs(5),
            "after {how} the keyboard is on {:?}, not on the chart's step {row:?}",
            keyboard(rt)
        );
        rt.frame(1. / 60.);
    }
    assert!(surface(rt, 1).is_none(), "{how} left the step drawn");
}

#[test]
fn a_step_over_the_run_chart_leaves_the_chart_drawn_inert_where_it_stood() {
    let mut rt = window_of(WINDOW);
    rt.update(|s, _| run_chart::scene::show(s, "seat-steps"));
    settle(&mut rt, 12);
    let alone = surface(&rt, 0).expect("the chart is drawn");
    let row = chart_with_a_step(&mut rt);
    let chart = surface(&rt, 0);
    assert!(
        chart.is_some(),
        "the chart is no longer drawn under the step"
    );
    let chart = chart.unwrap();
    assert_eq!(chart, alone, "the chart moved when the step opened over it");
    let step = surface(&rt, 1).unwrap();
    // The step's own place is 1,240 points wide and a tenth of the window
    // down, centred.
    let own = alfonso_core::panes::ask_dialog::width_in(None, 1240., WINDOW.0);
    near(step[2], own - 2. * INSET, "the step's width");
    near(step[0], (WINDOW.0 - step[2]) / 2., "the step's left edge");
    near(step[1], WINDOW.1 / 10. + INSET, "the step's top edge");
    assert!(step[1] + step[3] < chart[1] + chart[3]);
    inert(&rt, 0);
    let picked = rt.state.data.run_charts.first().unwrap().runs.step.clone();

    // Escape closes the step and gives the keyboard back to the chart's
    // step it opened from.
    press(&mut rt, Key::Escape);
    chart_back(&mut rt, row.as_deref(), "Escape");
    assert_eq!(surface(&rt, 0), Some(alone));

    // A press on the chart where it shows, left of the step, is a press
    // outside the step: it closes the step the same way and reaches
    // nothing in the chart.
    press(&mut rt, Key::Enter);
    wait(&mut rt, "the step over the chart again", |rt| {
        surface(rt, 1).is_some()
    });
    assert!(
        chart[0] < step[0],
        "no strip of the chart shows beside the step"
    );
    click(
        &mut rt,
        [(chart[0] + step[0]) / 2., step[1] + step[3] / 2., 0., 0.],
    );
    chart_back(&mut rt, row.as_deref(), "a press on the chart");
    assert_eq!(
        rt.state.data.run_charts.first().unwrap().runs.step,
        picked,
        "the press picked a step in the chart"
    );
    assert_eq!(surface(&rt, 0), Some(alone));
}

/// Shows the ask whose thread holds photos and returns the key of its first
/// photo's tile.
fn ask_with_photos(rt: &mut Runtime<App>) -> String {
    rt.update(|s, _| ask::thread_photos(s, ThreadPhotos::Pictures));
    let tile = |rt: &Runtime<App>| {
        rt.elements()
            .into_iter()
            .find(|e| {
                !e.exiting
                    && e.role == "button"
                    && e.key.as_deref().is_some_and(|key| {
                        key.starts_with("ask-thread-photo-") && key.ends_with("-0")
                    })
            })
            .and_then(|e| e.key)
    };
    wait(rt, "the thread's first photo", |rt| tile(rt).is_some());
    settle(rt, 4);
    tile(rt).unwrap()
}

/// Opens the photo whose tile is `tile` from the keyboard, as Return on the
/// tile does.
fn open_photo(rt: &mut Runtime<App>, tile: &str) {
    let key = tile.to_owned();
    rt.update(move |_, tx| tx.focus(key, true));
    settle(rt, 2);
    assert_eq!(keyboard(rt).as_deref(), Some(tile));
    press(rt, Key::Enter);
    wait(rt, "the photo over the ask", |rt| {
        matches!(*rt.state.windows.first().dialog, Some(Dialog::Document(_)))
            && surface(rt, 1).is_some()
    });
    settle(rt, 4);
}

fn ask_back(rt: &mut Runtime<App>, tile: &str) {
    wait(rt, "the ask on top again", |rt| {
        matches!(*rt.state.windows.first().dialog, Some(Dialog::Ask(_)))
            && rt.state.windows.first().covered_dialogs.is_empty()
    });
    wait(rt, "the keyboard back on the photo's tile", |rt| {
        keyboard(rt).as_deref() == Some(tile)
    });
}

#[test]
fn a_photo_over_an_ask_leaves_the_ask_drawn_inert_where_it_stood() {
    for window in [WINDOW, (1000., 800.)] {
        let mut rt = window_of(window);
        let tile = ask_with_photos(&mut rt);
        let alone = surface(&rt, 0).expect("the ask is drawn");
        open_photo(&mut rt, &tile);
        let under = surface(&rt, 0);
        assert!(
            under.is_some(),
            "the ask is no longer drawn under the photo"
        );
        let under = under.unwrap();
        assert_eq!(under, alone, "the ask moved when the photo opened over it");
        // The reader and the ask choose the same width, so the reader's own
        // place is the ask's, in a window that caps that width too.
        let reader = surface(&rt, 1).unwrap();
        stands_in(reader, under);
        inert(&rt, 0);

        // A press on the ask where it shows, below the reader, closes the
        // reader as a press outside it does.
        click(
            &mut rt,
            [
                under[0] + under[2] / 2.,
                (reader[1] + reader[3] + under[1] + under[3]) / 2.,
                0.,
                0.,
            ],
        );
        ask_back(&mut rt, &tile);
        assert_eq!(
            surface(&rt, 0),
            Some(alone),
            "the ask alone stands as before"
        );

        open_photo(&mut rt, &tile);
        press(&mut rt, Key::Escape);
        ask_back(&mut rt, &tile);
    }
}

#[test]
fn a_menu_opened_from_the_dialog_on_top_draws_over_both() {
    let mut rt = window_of(WINDOW);
    let tile = ask_with_photos(&mut rt);
    open_photo(&mut rt, &tile);
    let (under, reader) = (surface(&rt, 0).unwrap(), surface(&rt, 1).unwrap());
    let picked = Rc::new(Cell::new(false));
    let action = picked.clone();
    // Opened at the strip of the ask left of the reader, so the menu lies
    // over both.
    let at = PointerPress {
        x: under[0] + 2.,
        y: reader[1] + 60.,
    };
    rt.update(move |s, tx| {
        crate::menu::Opened::show_at(
            s,
            tx,
            at,
            "Context",
            [alfonso_core::menus::Row::Command(())],
            |()| {
                let action = action.clone();
                crate::menu::Item::action("Action", move |_, _| action.set(true))
            },
        );
    });
    settle(&mut rt, 4);
    let item = crate::screen_tests::rect_of(&rt, "menu-item-0").expect("the menu is drawn");
    assert!(
        item[0] < reader[0] && item[0] + item[2] > reader[0],
        "the menu's row {item:?} doesn't lie over both dialogs"
    );
    // A press on the row where it lies over the covered ask reaches the
    // menu, and nothing beneath it.
    click(
        &mut rt,
        [(item[0] + reader[0]) / 2., item[1] + item[3] / 2., 0., 0.],
    );
    settle(&mut rt, 2);
    assert!(picked.get(), "the menu did not take the press");
    assert!(matches!(
        *rt.state.windows.first().dialog,
        Some(Dialog::Document(_))
    ));
    assert_eq!(rt.state.windows.first().covered_dialogs.len(), 1);
}

/// The covered dialog is kept between frames: a frame that builds the
/// window again, a change behind the dialogs and a change in the dialog on
/// top build none of it again. A change to the covered dialog does.
#[test]
fn a_covered_dialog_is_built_again_only_when_it_changes() {
    let mut rt = window_of(WINDOW);
    chart_with_a_step(&mut rt);
    settle(&mut rt, 12);
    let before = stack::tests::builds();
    rt.invalidate();
    rt.frame(0.);
    assert_eq!(stack::tests::builds(), before, "a frame with nothing new");
    rt.update(|s, _| *s.notifications_off = !*s.notifications_off);
    rt.frame(0.);
    assert_eq!(
        stack::tests::builds(),
        before,
        "a change behind the dialogs"
    );
    rt.update(|s, _| {
        let _ = &mut *s.windows.first_mut().dialog;
    });
    rt.frame(0.);
    assert_eq!(
        stack::tests::builds(),
        before,
        "a change in the step on top"
    );
    rt.update(|s, _| {
        let _ = &mut *s.windows.first_mut().covered_dialogs;
    });
    rt.frame(0.);
    assert!(
        stack::tests::builds() > before,
        "a change to the covered chart didn't build it again"
    );
}
