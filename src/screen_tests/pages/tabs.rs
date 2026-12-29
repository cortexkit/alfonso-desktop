//! More pages than the title bar has room for: the strip of their tabs
//! scrolls, the tab in front is always whole in sight, and one button leads
//! to every page.

use alfonso_core::views::PageInfo as _;
use rune::{Key, Runtime, WheelEvent};

use super::super::{App, click, press_key, press_text, rect_of, settle, window_of};
use super::{shortcut, titles};
use crate::shell::MORE_PAGES;
use crate::state::FIRST;

/// The least size a window can have.
const SMALL: (f32, f32) = (980., 640.);

fn tab(id: &str) -> String {
    format!("view-{id}")
}

fn end([x, _, w, _]: [f32; 4]) -> f32 {
    x + w
}

fn at(rt: &Runtime<App>, key: &str) -> [f32; 4] {
    rect_of(rt, key).unwrap_or_else(|| panic!("{key} is not drawn"))
}

/// What of `key` can be seen.
fn seen(rt: &Runtime<App>, key: &str) -> [f32; 4] {
    (rt.elements().into_iter())
        .find(|one| !one.exiting && one.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("{key} is not drawn"))
        .visible
}

#[track_caller]
fn front_is_whole(rt: &Runtime<App>, when: &str) {
    let key = tab(&rt.state.view_of(FIRST).id);
    let (drawn, seen) = (at(rt, &key), seen(rt, &key));
    assert!(
        (seen[0] - drawn[0]).abs() < 0.6 && (seen[2] - drawn[2]).abs() < 0.6,
        "{when}: {key} at {drawn:?} shows only {seen:?}"
    );
    let plus = at(rt, "new-page");
    assert!(
        end(plus) <= at(rt, "search")[0],
        "{when}: the plus is hidden"
    );
}

/// Adds a page as a person does: the shortcut, and Return on the first choice.
fn add(rt: &mut Runtime<App>) {
    shortcut(rt, 't', false);
    press_key(rt, Key::Enter);
    settle(rt, 4);
}

fn with_pages(size: (f32, f32), count: usize) -> Runtime<App> {
    let mut rt = window_of(size);
    settle(&mut rt, 2);
    while titles(&rt).len() < count {
        add(&mut rt);
    }
    rt
}

/// The number the button says, or none without the button.
fn more(rt: &Runtime<App>) -> Option<usize> {
    let button = (rt.elements().into_iter())
        .find(|one| !one.exiting && one.key.as_deref() == Some(MORE_PAGES))?;
    let label = button.label.expect("the button has a name");
    Some(label.split(' ').next().unwrap().parse().unwrap())
}

/// Where the title bar's other parts stand.
fn rest(rt: &Runtime<App>) -> Vec<[f32; 4]> {
    let keys = ["go-back", "go-forward", "search", MORE_PAGES, "new-page"];
    let panels = [crate::approvals_panel::TRIGGER];
    (keys.iter().chain(&panels))
        .filter_map(|key| rect_of(rt, key))
        .collect()
}

#[test]
fn each_new_page_and_each_page_stepped_to_has_its_whole_tab_in_sight() {
    let mut rt = window_of(SMALL);
    settle(&mut rt, 2);
    let search = at(&rt, "search");
    assert_eq!(more(&rt), None);
    while titles(&rt).len() < 10 {
        add(&mut rt);
        front_is_whole(&rt, &format!("{} pages", titles(&rt).len()));
    }
    assert!(more(&rt).unwrap() >= 5);
    for key in ["]", "["] {
        for step in 0..10 {
            press_text(&mut rt, key);
            settle(&mut rt, 4);
            front_is_whole(&rt, &format!("{key} {step}"));
        }
    }
    assert_eq!(at(&rt, "search"), search, "the command field moved");
    // In a wide window all of them fit, and nothing speaks of hidden ones.
    rt.set_viewport((2200., 900.), 1.);
    settle(&mut rt, 6);
    assert_eq!(more(&rt), None);
    for view in rt.state.views().iter().filter(|view| view.is_page()) {
        let key = tab(&view.id);
        let cut = at(&rt, &key)[2] - seen(&rt, &key)[2];
        assert!(cut.abs() < 0.6, "{key} is cut by {cut}");
    }
    let last = tab(&rt.state.views()[9].id);
    assert!(at(&rt, "new-page")[0] - end(at(&rt, &last)) < 4.);
    // And back: the tab in front stays whole as the room goes.
    rt.update(|s, _| {
        let last = s.views()[9].id.clone();
        s.show_view(&last);
    });
    for width in [1600., 1300., 980.] {
        rt.set_viewport((width, 640.), 1.);
        settle(&mut rt, 6);
        front_is_whole(&rt, &format!("{width} wide"));
    }
}

/// A plain mouse wheel turns the strip. Nothing but the tabs moves, and the
/// button goes on to say how many can't be read.
#[test]
fn the_wheel_turns_the_strip_alone() {
    let mut rt = with_pages(SMALL, 10);
    rt.update(|s, _| s.show_page("Focus"));
    settle(&mut rt, 4);
    let first = tab("Focus");
    let (before, bar, hidden) = (at(&rt, &first), rest(&rt), more(&rt).unwrap());
    let strip = seen(&rt, "views");
    let turn = |rt: &mut Runtime<App>, by: f32| {
        let over = WheelEvent::new(0., by).at(strip[0] + 60., strip[1] + 10.);
        rt.wheel_event(over);
        settle(rt, 20);
    };
    turn(&mut rt, -150.);
    assert!(
        at(&rt, &first)[0] < before[0] - 100.,
        "the strip stood still"
    );
    assert_eq!(rest(&rt), bar);
    assert!(more(&rt).unwrap().abs_diff(hidden) <= 2);
    // It stays where the person turned it.
    let turned = at(&rt, &first);
    rt.frame(5.);
    settle(&mut rt, 4);
    assert_eq!(at(&rt, &first), turned);
    turn(&mut rt, 900.);
    assert_eq!(at(&rt, &first), before);
    assert_eq!(more(&rt), Some(hidden));
}

/// A press on a tab that is whole in sight only marks it.
#[test]
fn a_press_on_a_tab_in_sight_moves_nothing_in_the_title_bar() {
    let mut rt = with_pages(SMALL, 10);
    rt.update(|s, _| s.show_page("Focus"));
    settle(&mut rt, 4);
    let next = tab(&rt.state.views()[1].id);
    let places = |rt: &Runtime<App>| {
        let tabs: Vec<_> = (rt.state.views().iter())
            .filter(|view| view.is_page())
            .map(|view| at(rt, &tab(&view.id)))
            .collect();
        (tabs, rest(rt))
    };
    let before = places(&rt);
    let whole = at(&rt, &next);
    click(&mut rt, whole);
    settle(&mut rt, 4);
    assert_eq!(tab(&rt.state.view_of(FIRST).id), next);
    assert_eq!(places(&rt), before);
}

/// The button's list has every page, marks the one in front, and brings a
/// hidden one to the front with its tab.
#[test]
fn the_button_for_hidden_pages_leads_to_every_page() {
    let mut rt = with_pages(SMALL, 10);
    rt.update(|s, _| s.show_page("Focus"));
    settle(&mut rt, 4);
    let button = at(&rt, MORE_PAGES);
    click(&mut rt, button);
    settle(&mut rt, 3);
    let rows: Vec<_> = (rt.elements().into_iter())
        .filter(|one| !one.exiting && one.role.starts_with("menuitem"))
        .collect();
    let names: Vec<_> = rows.iter().filter_map(|row| row.label.clone()).collect();
    assert_eq!(names, titles(&rt));
    assert!(
        rows[0].focused,
        "the page in front is where the keyboard is"
    );
    let last = names.last().unwrap().clone();
    let row = rows.last().unwrap().rect;
    click(&mut rt, row);
    settle(&mut rt, 4);
    assert_eq!(rt.state.view_of(FIRST).title(), last);
    front_is_whole(&rt, "picked in the list");

    // From the page in front the arrows go to its neighbours.
    let button = at(&rt, MORE_PAGES);
    click(&mut rt, button);
    settle(&mut rt, 3);
    let keyboard = |rt: &Runtime<App>| {
        let at = rt.elements().into_iter().find(|one| one.focused);
        let at = at.filter(|one| one.role.starts_with("menuitem"));
        at.and_then(|one| one.label)
    };
    assert_eq!(keyboard(&rt), Some(last));
    // Opened by the pointer, the list shows its highlight with the first arrow
    // and moves it with the next.
    press_key(&mut rt, Key::Up);
    press_key(&mut rt, Key::Up);
    assert_eq!(keyboard(&rt).as_deref(), Some(&*names[names.len() - 2]));
    press_key(&mut rt, Key::Enter);
    settle(&mut rt, 4);
    assert_eq!(rt.state.view_of(FIRST).title(), names[names.len() - 2]);
    front_is_whole(&rt, "picked by keys");
}

/// A title longer than the strip of a small window gives way in its tab.
#[test]
fn a_long_title_leaves_its_tab_whole_in_a_small_window() {
    let long = "Observatory rollout coordination across asynchronous release environments";
    for (leading, trailing) in [(0., 0.), (66., 0.), (0., 138.)] {
        let mut rt = window_of(SMALL);
        let mut chrome = rt.chrome_insets();
        chrome.leading = leading;
        chrome.trailing = trailing;
        rt.set_chrome_insets(chrome);
        rt.update(|s, _| s.edit_shown(|page| page.set_title(long.into())));
        settle(&mut rt, 6);
        front_is_whole(&rt, "a long title");
    }
}
