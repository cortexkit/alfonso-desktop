//! A choice in a Runs filter picker: its check and its name are one
//! control, which a press on either toggles once, Tab stops at once and a
//! screen reader names. A parent's partial check and the arrow that shows
//! its children still work, and a long name is cut short inside the picker
//! with the arrow still beside it.

use alfonso_core::analytics::runs::filters::{self, Check, Group, Pick};
use alfonso_core::wire::runs::v2::{Filter, Work};
use rune::{Cursor, Runtime};

use super::runs_filters::{button_key, choice_key, fold_key};
use super::runs_scenes;
use crate::screen_tests::{click, rect_of, settle, window_of};
use crate::state::{App, FIRST};
use crate::views::Component;

const SIZE: (f32, f32) = (1280., 800.);

const PANEL: &str = "analytics-runs-filter-panel";

/// `scene` in a window, with the Work type picker open.
fn work_picker(scene: fn(&mut App)) -> Runtime<App> {
    let mut rt = window_of(SIZE);
    rt.update(|s, _| scene(s));
    settle(&mut rt, 4);
    let pane = rt
        .state
        .shown_panes(FIRST)
        .into_iter()
        .find(|(_, component)| *component == Component::Analytics)
        .expect("Analytics is shown")
        .0;
    press_on(&mut rt, &button_key(pane, Group::Work));
    rt
}

fn press_on(rt: &mut Runtime<App>, key: &str) {
    let rect = rect_of(rt, key).unwrap_or_else(|| panic!("{key} is drawn"));
    click(rt, rect);
    settle(rt, 3);
}

fn press_at(rt: &mut Runtime<App>, x: f32, y: f32) {
    click(rt, [x, y, 0., 0.]);
    settle(rt, 3);
}

fn draft(rt: &Runtime<App>) -> Filter {
    rt.state
        .windows
        .get(FIRST)
        .runs_filter
        .draft()
        .cloned()
        .unwrap_or_default()
}

fn work(workload: &str, task: Option<&str>) -> Pick {
    Pick::Work(Work {
        workload: workload.into(),
        task: task.map(Into::into),
    })
}

/// Where the words `words` are drawn inside `within`.
fn words_in(rt: &Runtime<App>, words: &str, within: [f32; 4]) -> rune::ElementInfo {
    let [x, y, w, h] = within;
    rt.elements()
        .into_iter()
        .find(|e| {
            let [ex, ey, ew, eh] = e.rect;
            !e.exiting
                && e.text.as_deref() == Some(words)
                && ex >= x - 0.5
                && ey >= y - 0.5
                && ex + ew <= x + w + 0.5
                && ey + eh <= y + h + 0.5
        })
        .unwrap_or_else(|| panic!("{words:?} is drawn inside {within:?}"))
}

#[test]
fn a_press_on_a_choices_name_or_its_box_toggles_it_once() {
    let mut rt = work_picker(runs_scenes::day);
    // Chat has no kinds of task under it, so its line holds no arrow.
    let chat = work("interactive", None);
    let line = rect_of(&rt, &choice_key(&chat)).expect("Chat's choice");
    let [nx, ny, nw, nh] = words_in(&rt, "Chat", line).rect;
    let (x, y) = (nx + nw / 2., ny + nh / 2.);

    // A press on the name lands on the choice's own control, under the
    // hand, and checks it once.
    let hit = rt
        .element_at_with(x, y, rune::Pick::new().interactive(true))
        .expect("something takes a press on the name");
    assert_eq!(
        hit.key(),
        Some(choice_key(&chat).as_str()),
        "a press on the name lands on the check's control"
    );
    rt.pointer_move(x, y);
    assert_eq!(rt.cursor(), Cursor::Pointer);
    press_at(&mut rt, x, y);
    assert_eq!(draft(&rt).work.len(), 1, "checked once");
    assert_eq!(filters::check(&draft(&rt), &chat), Check::On);

    // A press on the box unchecks it, once.
    let [lx, ly, _, lh] = line;
    press_at(&mut rt, lx + 8., ly + lh / 2.);
    assert_eq!(filters::check(&draft(&rt), &chat), Check::Off);
    assert!(draft(&rt).work.is_empty());

    // The line is one stop for Tab, and one control a screen reader names
    // by its choice.
    let within = |[x, y, w, h]: [f32; 4]| {
        x >= lx - 0.5 && y >= ly - 0.5 && x + w <= line[0] + line[2] + 0.5 && y + h <= ly + lh + 0.5
    };
    let mut controls = Vec::new();
    a11y_controls(&rt.accessibility_json(), &within, &mut controls);
    assert_eq!(
        controls,
        [("check-box".to_owned(), "Chat".to_owned())],
        "one control on the line"
    );
    let stops: Vec<_> = rt
        .elements()
        .into_iter()
        .filter(|e| !e.exiting && e.focusable && within(e.rect))
        .map(|e| (e.role, e.key, e.path))
        .collect();
    assert!(
        stops
            .iter()
            .filter(|(role, ..)| *role == "checkbox")
            .count()
            == 1
            && stops.iter().all(|(role, ..)| *role == "checkbox"),
        "one stop on the line: {stops:?}"
    );
}

/// Every node of the accessibility tree inside `within` that a click acts
/// on, by its role and name.
fn a11y_controls(
    node: &serde_json::Value,
    within: &dyn Fn([f32; 4]) -> bool,
    found: &mut Vec<(String, String)>,
) {
    let clicks = node["actions"]
        .as_array()
        .is_some_and(|actions| actions.iter().any(|action| action == "click"));
    let bounds = node["bounds"].as_array().and_then(|bounds| {
        let edge = |at: usize| bounds.get(at)?.as_f64().map(|value| value as f32);
        Some([edge(0)?, edge(1)?, edge(2)?, edge(3)?])
    });
    if clicks && bounds.is_some_and(within) {
        found.push((
            node["role"].as_str().unwrap_or_default().to_owned(),
            node["name"].as_str().unwrap_or_default().to_owned(),
        ));
    }
    for child in node["children"].as_array().into_iter().flatten() {
        a11y_controls(child, within, found);
    }
}

#[test]
fn a_parents_partial_check_and_its_arrow_still_work() {
    let mut rt = work_picker(runs_scenes::day);
    let sidekick = work("sidekick", None);
    let gather = work("sidekick", Some("prefrontal.sidekick.gather"));
    assert!(rect_of(&rt, &choice_key(&gather)).is_none(), "folded");
    press_on(&mut rt, &fold_key(&sidekick));
    let line = rect_of(&rt, &choice_key(&gather)).expect("the arrow shows Gather");
    let name = words_in(&rt, "Gather", line).rect;
    press_at(&mut rt, name[0] + name[2] / 2., name[1] + name[3] / 2.);
    assert_eq!(filters::check(&draft(&rt), &gather), Check::On);
    assert_eq!(
        filters::check(&draft(&rt), &sidekick),
        Check::Partial,
        "a parent with some children checked is partly checked"
    );
    assert_eq!(draft(&rt).work.len(), 1);
    press_on(&mut rt, &fold_key(&sidekick));
    assert!(
        rect_of(&rt, &choice_key(&gather)).is_none(),
        "the arrow hides Gather again"
    );
    assert_eq!(
        filters::check(&draft(&rt), &gather),
        Check::On,
        "hiding keeps the check"
    );
}

#[test]
fn a_long_name_is_cut_short_inside_the_picker_beside_its_arrow() {
    const LONG: &str = "infrastructure-maintenance-and-long-running-migrations";
    let rt = work_picker(runs_scenes::long);
    let panel = rect_of(&rt, PANEL).expect("the picker");
    let parent = work(LONG, None);
    let line = rect_of(&rt, &choice_key(&parent)).expect("the long choice");
    // The choice's control, and the name drawn inside it, which may be
    // worded otherwise than the workload the choice filters by.
    let control = rt
        .elements()
        .into_iter()
        .find(|e| {
            !e.exiting
                && e.role == "checkbox"
                && e.key.as_deref() == Some(choice_key(&parent).as_str())
        })
        .expect("the choice's checkbox")
        .rect;
    let name = rt
        .elements()
        .into_iter()
        .find(|e| {
            let [x, y, w, h] = e.rect;
            !e.exiting
                && e.opacity > 0.05
                && e.text.as_deref().is_some_and(|text| text.len() > 20)
                && x >= control[0] - 0.5
                && y >= control[1] - 0.5
                && x + w <= control[0] + control[2] + 0.5
                && y + h <= control[1] + control[3] + 0.5
        })
        .unwrap_or_else(|| panic!("the long name is drawn inside its check's control {control:?}"));
    let arrow = rect_of(&rt, &fold_key(&parent)).expect("its arrow");
    let inside = |[x, y, w, h]: [f32; 4]| {
        x >= panel[0] - 0.5
            && y >= panel[1] - 0.5
            && x + w <= panel[0] + panel[2] + 0.5
            && y + h <= panel[1] + panel[3] + 0.5
    };
    assert!(name.text_cut, "the long name is cut short");
    assert!(inside(name.rect) && inside(line) && inside(arrow));
    assert!(
        name.rect[0] + name.rect[2] <= arrow[0] + 0.5,
        "the arrow stands beside the name, not over it"
    );
}

/// The Fonsos the filters hold when the picker opens stand first in it.
/// Unticking one moves nothing, and a search keeps the same order.
#[test]
fn the_fonsos_filtered_by_stand_first_in_their_picker() {
    let mut rt = window_of(SIZE);
    rt.update(|s, _| runs_scenes::day(s));
    settle(&mut rt, 4);
    let pane = rt
        .state
        .shown_panes(FIRST)
        .into_iter()
        .find(|(_, component)| *component == Component::Analytics)
        .expect("Analytics is shown")
        .0;
    // A choice is drawn as more than one element with its key.
    let order = |rt: &Runtime<App>| -> Vec<String> {
        let mut keys: Vec<String> = rt
            .elements()
            .into_iter()
            .filter(|e| !e.exiting)
            .filter_map(|e| e.key)
            .filter(|key| key.starts_with("analytics-runs-choice-"))
            .map(|key| key.to_string())
            .collect();
        keys.dedup();
        keys
    };
    let button = button_key(pane, Group::Alfonso);
    press_on(&mut rt, &button);
    let usual = order(&rt);
    assert!(usual.len() > 3, "{usual:?}");
    // Tick the third, apply, and open the picker again.
    press_on(&mut rt, &usual[2]);
    assert_eq!(order(&rt), usual, "ticking moves nothing");
    press_on(&mut rt, super::runs_filters::APPLY_KEY);
    press_on(&mut rt, &button);
    let mut first = usual.clone();
    let third = first.remove(2);
    first.insert(0, third.clone());
    assert_eq!(order(&rt)[..3], first[..3]);
    press_on(&mut rt, &third);
    assert_eq!(order(&rt)[..3], first[..3], "unticking moves nothing");
}
