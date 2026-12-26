//! The line between the rail's Alfonsos and places, dragged and moved by
//! keys, and More's panel opened and closed by pointer and keyboard.

use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

use rune::{Env, Key, KeyEvent, Mods, Runtime};

use super::{MORE, PANEL, Place, row_key};
use crate::screen_tests::{click, rect_of, settle, window_of};
use crate::state::{self, App, Options};
use alfonso_core::rail_split::MORE_PLACES;

/// Waits up to two seconds of frames for `ready`, then fails naming `what`.
fn until(rt: &mut Runtime<App>, what: &str, ready: impl Fn(&Runtime<App>) -> bool) {
    for _ in 0..120 {
        if ready(rt) {
            return;
        }
        rt.frame(1. / 60.);
    }
    assert!(ready(rt), "the rail never showed {what}");
}

fn shows(rt: &Runtime<App>, key: &str) -> bool {
    rect_of(rt, key).is_some()
}

/// The element holding the keyboard, by its key.
fn keyboard_at(rt: &Runtime<App>) -> Option<String> {
    rt.elements()
        .into_iter()
        .find(|element| element.focused && !element.exiting)
        .and_then(|element| element.key)
}

/// What a screen reader calls More.
fn more_spoken(rt: &Runtime<App>) -> Option<String> {
    rt.elements()
        .into_iter()
        .find(|element| element.key.as_deref() == Some(MORE) && !element.exiting)
        .and_then(|element| element.label)
}

fn press(rt: &mut Runtime<App>, key: Key, mods: Mods) {
    rt.key(KeyEvent { key, mods });
    settle(rt, 2);
}

fn alt() -> Mods {
    Mods {
        alt: true,
        ..Mods::default()
    }
}

/// A wide window whose rail has been laid out, so it knows its room.
fn rail_window(size: (f32, f32)) -> Runtime<App> {
    let mut rt = window_of(size);
    until(&mut rt, "its places", |rt| shows(rt, "place-Rooms"));
    until(&mut rt, "its measured room", |rt| {
        rt.state.windows.first().rail_split.measured()
    });
    settle(&mut rt, 2);
    rt
}

/// Presses the line, drags it `dy` points down (up when negative), and lets go.
fn drag_line(rt: &mut Runtime<App>, dy: f32) {
    let [x, y, w, h] = rect_of(rt, "rail-split").expect("the rail draws its line");
    let (x, y) = (x + w / 2., y + h / 2.);
    rt.pointer_move(x, y);
    rt.frame(0.);
    rt.pointer_down(x, y);
    rt.frame(0.);
    rt.pointer_move(x, y + dy / 2.);
    rt.frame(0.);
    rt.pointer_move(x, y + dy);
    rt.frame(0.);
    rt.pointer_up(x, y + dy);
    settle(rt, 2);
}

/// The rail's places in its order, Settings last, as the rail lists them.
/// The tests count from this list rather than from a fixed number, so a
/// place added to the rail moves what they expect with it.
fn places(rt: &Runtime<App>) -> Vec<Place> {
    super::split(&rt.state, crate::state::FIRST).0
}

/// The rows the line is kept at, counted from where every place fits.
fn rows_up_from_all(rt: &Runtime<App>, up: usize) -> Option<u32> {
    Some(u32::try_from(places(rt).len() - up).unwrap())
}

/// What a screen reader calls More while it holds the places past the
/// first `shown`.
fn more_words(rt: &Runtime<App>, shown: usize) -> String {
    format!("{MORE_PLACES}, {}", places(rt).len() - shown)
}

/// The rows `folded_to_six` puts the line at: five places, then More.
const SIX: usize = 6;

/// The line put at six rows: five places, then More with the rest after
/// them.
fn folded_to_six(rt: &mut Runtime<App>) {
    rt.update(|s, _| s.windows.first_mut().rail_split.rows = Some(SIX as u32));
    until(rt, "More", |rt| shows(rt, MORE));
}

#[test]
fn dragging_the_line_folds_the_last_places_into_more_and_back() {
    let mut rt = rail_window((1440., 900.));
    assert!(!shows(&rt, MORE), "every place fits at first");
    assert!(shows(&rt, "open-settings"));

    // Five rows of 40 down gives the Alfonsos five place rows more.
    drag_line(&mut rt, 200.);
    let kept = rows_up_from_all(&rt, 5);
    assert_eq!(
        rt.state.windows.first().rail_split.rows,
        kept,
        "the line kept its rows"
    );
    until(&mut rt, "More", |rt| shows(rt, MORE));
    // The row More takes is the last of them; the places past it fold.
    let shown = kept.unwrap() as usize - 1;
    let places = places(&rt);
    for place in &places[..shown] {
        let key = place.key(&rt.state);
        assert!(shows(&rt, &key), "{key} still shows");
    }
    for place in &places[shown..] {
        let key = place.key(&rt.state);
        assert!(!shows(&rt, &key), "{key} folded");
    }
    assert_eq!(places.last(), Some(&Place::Settings));
    assert!(!shows(&rt, "open-settings"), "Settings, the last, folded");
    assert_eq!(more_spoken(&rt), Some(more_words(&rt, shown)));

    // Half a row is not enough to move it; past half a row moves one.
    drag_line(&mut rt, 15.);
    assert_eq!(
        rt.state.windows.first().rail_split.rows,
        kept,
        "under half a row stays"
    );
    drag_line(&mut rt, -25.);
    assert_eq!(
        rt.state.windows.first().rail_split.rows,
        rows_up_from_all(&rt, 4)
    );

    // Dragged up past every place, the line stands where they all fit.
    drag_line(&mut rt, -600.);
    assert_eq!(rt.state.windows.first().rail_split.rows, None);
    until(&mut rt, "every place again", |rt| {
        !shows(rt, MORE) && shows(rt, "open-settings")
    });
}

#[test]
fn a_double_click_on_the_line_shows_every_place_again() {
    let mut rt = rail_window((1440., 900.));
    folded_to_six(&mut rt);
    let [x, y, w, h] = rect_of(&rt, "rail-split").expect("the rail draws its line");
    let (x, y) = (x + w / 2., y + h / 2.);
    rt.pointer_move(x, y);
    for _ in 0..2 {
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.);
    }
    settle(&mut rt, 2);
    assert_eq!(rt.state.windows.first().rail_split.rows, None);
    until(&mut rt, "every place again", |rt| !shows(rt, MORE));
}

#[test]
fn the_line_thickens_with_a_grip_under_the_pointer() {
    let mut rt = rail_window((1440., 900.));
    assert!(!shows(&rt, "rail-split-grip"));
    let [x, y, w, h] = rect_of(&rt, "rail-split").expect("the rail draws its line");
    rt.pointer_move(x + w / 2., y + h / 2.);
    until(&mut rt, "the grip", |rt| shows(rt, "rail-split-grip"));
    rt.pointer_move(x + w / 2., y - 200.);
    until(&mut rt, "the line at rest", |rt| {
        !shows(rt, "rail-split-grip")
    });
}

#[test]
fn more_opens_beside_the_rail_and_closes_by_pointer() {
    let mut rt = rail_window((1440., 900.));
    folded_to_six(&mut rt);
    let more = rect_of(&rt, MORE).expect("More shows");
    click(&mut rt, more);
    until(&mut rt, "More's panel", |rt| shows(rt, PANEL));
    let panel = rect_of(&rt, PANEL).expect("the panel shows");
    assert!(
        panel[0] >= more[0] + more[2],
        "the panel opens beside the rail"
    );
    assert!(
        (panel[1] + panel[3] - (more[1] + more[3])).abs() < 1.,
        "the panel's bottom {panel:?} lines up with More's {more:?}"
    );
    for key in [
        "more-place-Sign-ins & keys",
        "more-place-Usage",
        "more-open-settings",
    ] {
        assert!(shows(&rt, key), "the panel lists {key}");
    }
    let top = |rt: &Runtime<App>, key: &str| rect_of(rt, key).map(|rect| rect[1]);
    assert!(
        top(&rt, "more-place-Usage") < top(&rt, "more-open-settings"),
        "the panel keeps the rail's order"
    );

    // A press anywhere else only closes it.
    let active = rt.state.view_of(crate::state::FIRST).id.clone();
    click(&mut rt, [900., 400., 1., 1.]);
    until(&mut rt, "More's panel closed", |rt| !shows(rt, PANEL));
    assert_eq!(
        rt.state.view_of(crate::state::FIRST).id.clone(),
        active,
        "the press outside opened nothing"
    );
}

#[test]
fn a_place_picked_in_more_shows_and_the_panel_closes() {
    let mut rt = rail_window((1440., 900.));
    folded_to_six(&mut rt);
    let more = rect_of(&rt, MORE).expect("More shows");
    click(&mut rt, more);
    until(&mut rt, "More's panel", |rt| shows(rt, "more-place-Usage"));
    let usage = rect_of(&rt, "more-place-Usage").unwrap();
    click(&mut rt, usage);
    until(&mut rt, "Usage", |rt| rt.state.view().title() == "Usage");
    until(&mut rt, "More's panel closed", |rt| !shows(rt, PANEL));
    assert_eq!(
        more_spoken(&rt),
        Some(format!("{}, Usage open", more_words(&rt, SIX - 1))),
        "More stands for the place showing"
    );
}

#[test]
fn more_opens_and_closes_from_the_keyboard() {
    let mut rt = rail_window((1440., 900.));
    folded_to_six(&mut rt);
    rt.update(|_, tx| tx.focus(MORE, true));
    settle(&mut rt, 2);
    assert_eq!(keyboard_at(&rt).as_deref(), Some(MORE));

    // Return opens the panel on its first place; Escape closes it.
    let folded = places(&rt).split_off(SIX - 1);
    press(&mut rt, Key::Enter, Mods::default());
    until(&mut rt, "More's panel", |rt| shows(rt, PANEL));
    assert_eq!(
        keyboard_at(&rt),
        Some(row_key(&rt.state, folded[0])),
        "the panel opens on the first place folded"
    );
    press(&mut rt, Key::Escape, Mods::default());
    until(&mut rt, "More's panel closed", |rt| !shows(rt, PANEL));
    assert_eq!(
        keyboard_at(&rt).as_deref(),
        Some(MORE),
        "the keyboard stays on More"
    );

    // → opens it, ← closes it.
    press(&mut rt, Key::Right, Mods::default());
    until(&mut rt, "More's panel", |rt| shows(rt, PANEL));
    press(&mut rt, Key::Left, Mods::default());
    until(&mut rt, "More's panel closed", |rt| !shows(rt, PANEL));
    assert_eq!(keyboard_at(&rt).as_deref(), Some(MORE));

    // ↓ moves along the folded places and Return opens one.
    press(&mut rt, Key::Enter, Mods::default());
    until(&mut rt, "More's panel", |rt| shows(rt, PANEL));
    press(&mut rt, Key::Down, Mods::default());
    press(&mut rt, Key::Down, Mods::default());
    let third = folded[2];
    assert_ne!(third, Place::Settings, "the third folded place is a view");
    assert_eq!(keyboard_at(&rt), Some(row_key(&rt.state, third)));
    let title = third.title(&rt.state).to_owned();
    press(&mut rt, Key::Enter, Mods::default());
    until(&mut rt, &title, |rt| rt.state.view().title() == title);
    until(&mut rt, "More's panel closed", |rt| !shows(rt, PANEL));
}

#[test]
fn option_arrows_move_the_line_while_the_rail_has_the_keyboard() {
    let mut rt = rail_window((1440., 900.));
    let first = rt.state.model.by_need()[0].id.clone();
    let row = format!("rail-{first}");
    rt.update(move |_, tx| tx.focus(row, true));
    settle(&mut rt, 2);
    until(&mut rt, "the rail's keys in the status bar", |rt| {
        rt.elements()
            .iter()
            .any(|element| !element.exiting && element.text.as_deref() == Some("More Fonsos"))
    });

    press(&mut rt, Key::Down, alt());
    assert_eq!(
        rt.state.windows.first().rail_split.rows,
        rows_up_from_all(&rt, 1),
        "⌥↓ gives the Fonsos a row"
    );
    until(&mut rt, "More", |rt| shows(rt, MORE));
    press(&mut rt, Key::Down, alt());
    assert_eq!(
        rt.state.windows.first().rail_split.rows,
        rows_up_from_all(&rt, 2)
    );
    press(&mut rt, Key::Up, alt());
    press(&mut rt, Key::Up, alt());
    assert_eq!(
        rt.state.windows.first().rail_split.rows,
        None,
        "⌥↑ shows every place again"
    );
    press(&mut rt, Key::Up, alt());
    assert_eq!(
        rt.state.windows.first().rail_split.rows,
        None,
        "and goes no further"
    );
    until(&mut rt, "every place", |rt| !shows(rt, MORE));
}

/// Tab steps only through the panes, so the window takes the rail's keys
/// too while a pane, not a text field, has the keyboard.
#[test]
fn option_arrows_move_the_line_from_a_pane_but_not_from_a_text_field() {
    let mut rt = rail_window((1440., 900.));
    press(&mut rt, Key::Tab, Mods::default());
    assert!(
        rt.state.windows.first().focused_pane.is_some(),
        "Tab puts the keyboard on a pane"
    );
    press(&mut rt, Key::Down, alt());
    assert_eq!(
        rt.state.windows.first().rail_split.rows,
        rows_up_from_all(&rt, 1),
        "⌥↓ from a pane moves the line"
    );

    // An Alfonso's chat alone, so the window has a message box to type in.
    let agent = crate::rail::order(&rt.state.model, None)[0].id.clone();
    rt.update(move |s, _| s.show_alone(agent));
    // The page before has a message box of its own, in another place.
    settle(&mut rt, 2);
    until(&mut rt, "the message box", |rt| shows(rt, "prompt-words"));
    let field = rect_of(&rt, "prompt-words").expect("the message box");
    click(&mut rt, field);
    settle(&mut rt, 2);
    let typing = keyboard_at(&rt);
    assert!(
        typing
            .as_deref()
            .is_some_and(|key| !key.starts_with("pane-") && !key.starts_with("rail")),
        "the message box has the keyboard, not a pane or the rail: {typing:?}"
    );
    press(&mut rt, Key::Down, alt());
    assert_eq!(
        rt.state.windows.first().rail_split.rows,
        rows_up_from_all(&rt, 1),
        "⌥↓ in the message box stays the field's own"
    );
}

#[test]
fn the_first_frame_keeps_the_places_clear_of_the_rail_switch() {
    for open in [true, false] {
        let mut rt = crate::screen_tests::window_starting((980., 640.), |s| {
            *s.windows.first_mut().rail_open = open;
        });
        let check = |rt: &Runtime<App>| {
            let [_, y, _, h] = rect_of(rt, "rail-places").unwrap();
            let [_, switch, _, _] = rect_of(rt, "toggle-rail").unwrap();
            assert!(
                y + h <= switch,
                "open={open}: places end at {}, switch begins at {switch}",
                y + h
            );
            let actual = rect_of(rt, "rail-parts").unwrap()[3];
            assert_eq!(rt.state.windows.first().rail_split.room.get(), Some(actual));
            assert!(shows(rt, MORE), "the last places fold on the first frame");
            let [_, _, _, agents] = rect_of(rt, "rail-alfonsos").unwrap();
            assert!(agents >= super::metrics(open).alfonsos - 0.5);
        };
        check(&rt);
        // A filter's tag makes the open header taller from the first frame
        // it shows; the places still keep clear of the switch.
        rt.update(|s, _| {
            crate::workspace_scene(s);
            s.windows.first_mut().rail_list.choices =
                vec![alfonso_core::panes::rail::Choice::Workspace("alder".into())];
        });
        rt.frame(0.);
        assert!(shows(&rt, crate::rail::head::HEAD));
        assert_eq!(
            shows(&rt, crate::rail::head::TAG),
            open,
            "open={open}: the tag shows only on the open rail"
        );
        check(&rt);
        rt.set_viewport((1440., 1080.), 1.);
        rt.frame(0.);
        assert!(!shows(&rt, MORE));
        rt.set_viewport((980., 640.), 1.);
        rt.frame(0.);
        check(&rt);
    }
}

#[test]
fn a_short_window_keeps_three_alfonsos_and_folds_more_until_it_grows() {
    let mut rt = rail_window((1440., 900.));
    assert!(!shows(&rt, MORE));
    rt.set_viewport((1440., 600.), 1.);
    until(&mut rt, "More in a short window", |rt| shows(rt, MORE));
    let alfonsos = rect_of(&rt, "rail-alfonsos").expect("the Fonsos' part");
    assert!(
        alfonsos[3] >= super::metrics(true).alfonsos - 0.5,
        "the Fonsos' part {alfonsos:?} keeps room for three"
    );
    assert_eq!(
        rt.state.windows.first().rail_split.rows,
        None,
        "the line itself is unchanged"
    );
    rt.set_viewport((1440., 900.), 1.);
    until(&mut rt, "every place again", |rt| !shows(rt, MORE));

    // A line set lower than a short window allows comes back with the room.
    rt.update(|s, _| s.windows.first_mut().rail_split.rows = Some(9));
    until(&mut rt, "nine rows", |rt| {
        super::split(&rt.state, crate::state::FIRST).1.rows == 9
    });
    rt.set_viewport((1440., 600.), 1.);
    until(&mut rt, "fewer rows", |rt| {
        super::split(&rt.state, crate::state::FIRST).1.rows < 9
    });
    rt.set_viewport((1440., 900.), 1.);
    until(&mut rt, "nine rows again", |rt| {
        super::split(&rt.state, crate::state::FIRST).1.rows == 9
    });
}

/// A configuration folder of the test's own, removed when the test ends.
struct Config(PathBuf);

impl Config {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "alfonso-rail-split-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed),
        ));
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    /// A launch with this folder, as a person's window: not scripted, so it
    /// saves what it would save.
    fn launch(&self) -> Runtime<App> {
        let options = || Options {
            sample: true,
            ..Options::default()
        };
        let _ = state::OPTIONS.set(options());
        let config = self.0.clone();
        let mut rt = crate::app()
            .init(move || App::with_config(options(), Some(&config), false))
            .headless_runtime((1440., 900.), Env::new(false, 1.));
        rt.frame(0.);
        until(&mut rt, "its measured room", |rt| {
            rt.state.windows.first().rail_split.measured()
        });
        settle(&mut rt, 2);
        rt
    }
}

impl Drop for Config {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).ok();
    }
}

#[test]
fn the_line_is_where_it_was_left_in_a_new_window() {
    let config = Config::new();
    let mut rt = config.launch();
    drag_line(&mut rt, 200.);
    let kept = rows_up_from_all(&rt, 5);
    assert_eq!(rt.state.windows.first().rail_split.rows, kept);
    drop(rt);

    let mut again = config.launch();
    assert_eq!(
        again.state.windows.first().rail_split.rows,
        kept,
        "the line was saved"
    );
    until(&mut again, "More", |rt| shows(rt, MORE));
    // The first place past the rows the line keeps is folded into More.
    let first_folded = places(&again)[kept.unwrap() as usize - 1];
    assert!(!shows(&again, &first_folded.key(&again.state)));
}
