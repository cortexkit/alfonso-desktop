//! Each model choice scene drawn the way `script/try.sh` draws it, at the
//! three reference sizes, and checked where no picture is compared by
//! pixels: what it shows and says, that every input and action stays in
//! sight inside the dialog, that nothing is cut or drawn over anything
//! else, that the search and the foot stay put while the list scrolls to
//! its last row, that the keyboard and the pointer reach and work every
//! control, and that a screen reader hears each one. Drawing a scene reads
//! and sends nothing.

use alfonso_core::panes::settings::models::LOADING;
use alfonso_core::panes::settings::words;
use rune::{ElementInfo, Key, KeyEvent, Mods, Runtime};

use super::*;
use crate::dialog::model::{COLUMNS, FIELD, LIST, PAID, PROVIDERS, choice_key};
use crate::dialog::{FOOT, SURFACE};
use crate::panes::settings::models::page::{DEFAULT, OVERRIDES};
use crate::panes::settings::models::{self as choice, CANCEL, PARTIAL, RETRY, ROW, SUBMIT};
use crate::screen_tests::{click, rect_of, settle, window_of};

/// The window sizes the pictures come in.
const SIZES: [(f32, f32); 3] = [(980., 640.), (1280., 800.), (1728., 1080.)];
/// The dialog's width at every one of them.
const WIDTH: f32 = 720.;
/// The most the two columns of providers and models are ever given.
const COLUMNS_MOST: f32 = 348.;
/// The row over the columns that says some models couldn't be checked.
const PARTIAL_HEIGHT: f32 = 40.;
/// How many frames a check waits for what it expects before it fails.
const PATIENCE: usize = 120;

/// The scene `name` drawn in a window `size` large, as `script/try.sh`
/// draws it, with a recorder for every request the Settings reads send.
fn drawn(name: &str, size: (f32, f32)) -> Runtime<App> {
    let mut rt = window_of(size);
    rt.update(|s, _| s.settings_reads.calls = Some(Vec::new()));
    let scene = format!("settings-model-{name}");
    let draw = crate::scene_table::picture_scenes()
        .iter()
        .find(|(named, _)| *named == scene)
        .unwrap_or_else(|| panic!("{scene} is registered"))
        .1;
    rt.update(|s, _| draw(s));
    settle(&mut rt, 8);
    rt
}

fn shown(rt: &Runtime<App>) -> Vec<ElementInfo> {
    rt.elements().into_iter().filter(|e| !e.exiting).collect()
}

fn keyed<'a>(all: &'a [ElementInfo], key: &str) -> Option<&'a ElementInfo> {
    all.iter().find(|e| e.key.as_deref() == Some(key))
}

/// Whether the element at `at` is `of` or lies inside it.
fn within(all: &[ElementInfo], mut at: usize, of: usize) -> bool {
    loop {
        if at == of {
            return true;
        }
        match all[at].parent {
            Some(parent) => at = parent,
            None => return false,
        }
    }
}

fn area([_, _, w, h]: [f32; 4]) -> f32 {
    w.max(0.) * h.max(0.)
}

fn overlap(a: [f32; 4], b: [f32; 4]) -> f32 {
    let w = (a[0] + a[2]).min(b[0] + b[2]) - a[0].max(b[0]);
    let h = (a[1] + a[3]).min(b[1] + b[3]) - a[1].max(b[1]);
    w.max(0.) * h.max(0.)
}

fn inside(outer: [f32; 4], inner: [f32; 4]) -> bool {
    inner[0] >= outer[0] - 0.5
        && inner[1] >= outer[1] - 0.5
        && inner[0] + inner[2] <= outer[0] + outer[2] + 0.5
        && inner[1] + inner[3] <= outer[1] + outer[3] + 0.5
}

/// Whether `rect` is wholly in sight: no clip of any ancestor hides part
/// of it.
fn whole(e: &ElementInfo) -> bool {
    (area(e.visible) - area(e.rect)).abs() <= 1.
}

fn says(rt: &Runtime<App>, words: &str) -> bool {
    shown(rt).iter().any(|e| e.text.as_deref() == Some(words))
}

fn dialog_open(rt: &Runtime<App>) -> bool {
    matches!(
        rt.state.windows.first().dialog.as_ref(),
        Some(crate::dialog::Dialog::SettingsModel(_))
    )
}

fn picked(rt: &Runtime<App>) -> Option<String> {
    choice::picked(&rt.state, rt.state.windows.first_id())
}

fn push(rt: &mut Runtime<App>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    settle(rt, 3);
}

/// Draws frames until `reached` holds, failing after [`PATIENCE`].
#[track_caller]
fn wait_for(rt: &mut Runtime<App>, what: &str, reached: impl Fn(&Runtime<App>) -> bool) {
    for _ in 0..PATIENCE {
        if reached(rt) {
            return;
        }
        rt.frame(1. / 60.);
    }
    panic!("{what} never came");
}

fn focused_key(rt: &Runtime<App>) -> Option<String> {
    shown(rt)
        .into_iter()
        .find(|e| e.focused)
        .and_then(|e| e.key)
}

/// Every check runs on every scene at every size, and names both on
/// failure.
fn each(check: impl Fn(&str, Map, State, (f32, f32))) {
    for (name, map, state) in NAMED {
        for size in SIZES {
            check(name, *map, *state, size);
        }
    }
}

#[test]
fn every_model_choice_scene_is_registered_once() {
    let registered: Vec<&str> = crate::scene_table::picture_scenes()
        .iter()
        .filter_map(|(name, _)| name.strip_prefix("settings-model-"))
        .collect();
    let mut named: Vec<&str> = NAMED.iter().map(|(name, _, _)| *name).collect();
    let mut sorted = registered.clone();
    sorted.sort_unstable();
    named.sort_unstable();
    assert_eq!(sorted, named);
}

/// A scene is given Routing's answers and the models' names; drawing it,
/// the pay-per-token switch and a value given by the scene included,
/// sends nothing at all.
#[test]
fn model_choice_scenes_send_nothing() {
    for (name, _, _) in NAMED {
        let mut rt = drawn(name, SIZES[0]);
        settle(&mut rt, 8);
        let calls = rt.state.settings_reads.calls.as_deref().unwrap_or_default();
        assert!(calls.is_empty(), "{name} sent {calls:?}");
    }
}

/// The dialog is 720 points wide and stays inside the window; its search,
/// switch, list, values and foot are each wholly in sight; and nothing in
/// it is cut short unless it truncates on purpose, overflows the dialog or
/// lies over anything else.
#[test]
fn model_choice_scenes_keep_every_part_in_sight() {
    each(|name, map, state, size| {
        let rt = drawn(name, size);
        let all = shown(&rt);
        let at = format!("{name} at {size:?}");
        if !state.dialog() {
            return page_geometry(&rt, &all, &at);
        }
        let window = [0., 0., size.0, size.1];
        let dialog = keyed(&all, SURFACE).unwrap_or_else(|| panic!("{at}: the dialog"));
        assert!(
            (dialog.rect[2] - WIDTH).abs() <= 0.5,
            "{at}: dialog {:?}",
            dialog.rect
        );
        assert!(
            inside(window, dialog.rect),
            "{at}: the dialog leaves the window"
        );
        let fixed = [FIELD, PAID, LIST, PROVIDERS, FOOT, CANCEL, SUBMIT];
        for key in fixed {
            let part = keyed(&all, key).unwrap_or_else(|| panic!("{at}: {key} is drawn"));
            assert!(
                inside(dialog.rect, part.rect),
                "{at}: {key} leaves the dialog"
            );
            assert!(whole(part), "{at}: {key} is partly hidden");
        }
        let field = keyed(&all, FIELD).unwrap().rect;
        let columns = keyed(&all, COLUMNS).unwrap().rect;
        let foot = keyed(&all, FOOT).unwrap().rect;
        assert!(
            columns[3] <= COLUMNS_MOST + 0.5,
            "{at}: columns {columns:?}"
        );
        assert!(
            field[1] + field[3] <= columns[1] + 0.5,
            "{at}: search over the list"
        );
        let partial = keyed(&all, PARTIAL);
        assert_eq!(
            partial.is_some(),
            state == State::Partial,
            "{at}: the notice that some models couldn't be checked"
        );
        if let Some(partial) = partial {
            let [_, y, _, h] = partial.rect;
            assert!((h - PARTIAL_HEIGHT).abs() <= 0.5, "{at}: notice {h} high");
            assert!(
                y >= field[1] + field[3] - 0.5 && y + h <= columns[1] + 0.5,
                "{at}: the notice stands between the search and the columns"
            );
        }
        // The value rows stand between the columns and the foot, 54 points
        // high each, and only when the dialog lists models.
        let mut below = columns[1] + columns[3];
        for path in map.columns() {
            let row = keyed(&all, &format!("settings-model-row-{path}"));
            if !state.listed() {
                assert!(row.is_none(), "{at}: no value rows without a list");
                continue;
            }
            let row = row.unwrap_or_else(|| panic!("{at}: the row of {path}"));
            assert!((row.rect[3] - ROW).abs() <= 0.5, "{at}: {path} row height");
            assert!(row.rect[1] >= below - 0.5, "{at}: {path} row order");
            assert!(whole(row), "{at}: {path} row hidden");
            below = row.rect[1] + row.rect[3];
        }
        assert!(below <= foot[1] + 0.5, "{at}: values reach into the foot");
        let surface = all
            .iter()
            .position(|e| e.key.as_deref() == Some(SURFACE))
            .unwrap();
        clean(&all, surface, &at);
    });
}

/// The words of every element inside `root`: none is cut short unless it
/// truncates on purpose, none leaves `root`, and no two of them, nor any
/// control, lie over each other.
fn clean(all: &[ElementInfo], root: usize, at: &str) {
    let bounds = all[root].rect;
    let content: Vec<usize> = (0..all.len())
        .filter(|&i| i != root && within(all, i, root))
        .filter(|&i| area(all[i].visible) > 1.)
        .collect();
    for &i in &content {
        let e = &all[i];
        assert!(
            inside(bounds, e.visible),
            "{at}: {:?} {:?} leaves its frame {:?}",
            e.key,
            e.text,
            e.visible
        );
        if e.text.is_some() && !e.truncate {
            assert!(
                !e.text_cut,
                "{at}: {:?} is cut short without truncating",
                e.text
            );
            if let Some([w, _]) = e.text_size {
                assert!(
                    e.wrap || w <= e.rect[2] + 1.,
                    "{at}: {:?} runs {w} wide in {}",
                    e.text,
                    e.rect[2]
                );
            }
        }
    }
    let leaves: Vec<usize> = content
        .iter()
        .copied()
        .filter(|&i| all[i].text.is_some() || all[i].focusable)
        .collect();
    // A frame with only a few words would make this check say nothing.
    assert!(
        leaves.len() >= 8,
        "{at}: only {} parts to check",
        leaves.len()
    );
    for (n, &a) in leaves.iter().enumerate() {
        for &b in &leaves[n + 1..] {
            if within(all, a, b) || within(all, b, a) {
                continue;
            }
            let shared = overlap(all[a].visible, all[b].visible);
            assert!(
                shared <= 1.,
                "{at}: {:?} {:?} and {:?} {:?} overlap",
                all[a].key,
                all[a].text,
                all[b].key,
                all[b].text
            );
        }
    }
}

/// The page: the heading over the overrides on the left and Add a model…
/// on the right of one row, under the Default, each wholly in sight, and
/// nothing in the page cut short or drawn over anything else.
fn page_geometry(rt: &Runtime<App>, all: &[ElementInfo], at: &str) {
    let heading = all
        .iter()
        .find(|e| e.text.as_deref() == Some(OVERRIDES))
        .unwrap_or_else(|| panic!("{at}: the heading"));
    let add = all
        .iter()
        .find(|e| e.focusable && e.label.as_deref() == Some(words::ADD_A_MODEL))
        .unwrap_or_else(|| panic!("{at}: Add a model…"));
    let default = all
        .iter()
        .find(|e| e.text.as_deref() == Some(DEFAULT))
        .unwrap_or_else(|| panic!("{at}: the Default"));
    assert!(
        whole(heading) && whole(add),
        "{at}: heading and Add in sight"
    );
    let middle = |r: [f32; 4]| r[1] + r[3] / 2.;
    assert!(
        (middle(heading.rect) - middle(add.rect)).abs() <= 2.,
        "{at}: heading {:?} and Add {:?} share a row",
        heading.rect,
        add.rect
    );
    assert!(
        heading.rect[0] + heading.rect[2] <= add.rect[0],
        "{at}: heading left of Add"
    );
    assert!(
        default.rect[1] < heading.rect[1],
        "{at}: the Default comes first"
    );
    let pane = rt
        .state
        .view_of(crate::state::FIRST)
        .root
        .panes()
        .into_iter()
        .find(|(_, part)| *part == crate::views::Component::Settings)
        .map(|(id, _)| id)
        .expect("Settings shows");
    let scroll = all
        .iter()
        .position(|e| e.key.as_deref() == Some(&crate::panes::settings::scroll(pane, "page")))
        .unwrap_or_else(|| panic!("{at}: the page's list"));
    clean(all, scroll, at);
}

/// Scrolled to its end, the list shows its last line whole inside it, and
/// the search, the switch and the foot haven't moved.
#[test]
fn model_choice_scenes_reach_the_last_row_with_the_search_and_foot_fixed() {
    each(|name, _, state, size| {
        if !state.listed() || state == State::NoMatch {
            return;
        }
        let mut rt = drawn(name, size);
        let at = format!("{name} at {size:?}");
        let fixed = |rt: &Runtime<App>| [FIELD, PAID, FOOT].map(|key| rect_of(rt, key));
        let before = fixed(&rt);
        let list = rect_of(&rt, LIST).unwrap_or_else(|| panic!("{at}: the list"));
        let middle = (list[0] + list[2] / 2., list[1] + list[3] / 2.);
        // The wheel's turn that scrolls down, whichever sign it takes.
        let mut turn = -120.;
        for _ in 0..PATIENCE {
            if rt.scroll_at_bottom(LIST) != Some(false) {
                break;
            }
            let from = rt.scroll_offset_f64(LIST).map_or(0., |(_, y)| y);
            rt.wheel(middle.0, middle.1, turn);
            settle(&mut rt, 2);
            if rt.scroll_offset_f64(LIST).map_or(0., |(_, y)| y) <= from {
                turn = -turn;
            }
        }
        assert_eq!(rt.scroll_at_bottom(LIST), Some(true), "{at}: the list ends");
        let all = shown(&rt);
        let viewport = keyed(&all, LIST).unwrap();
        let lines: Vec<&ElementInfo> = all
            .iter()
            .filter(|e| {
                e.key
                    .as_deref()
                    .is_some_and(|key| key.starts_with("model-choice-"))
                    && area(e.visible) > 1.
            })
            .collect();
        let last = lines
            .iter()
            .max_by(|a, b| a.rect[1].total_cmp(&b.rect[1]))
            .unwrap_or_else(|| panic!("{at}: a line in sight"));
        assert!(whole(last), "{at}: the last line {:?} is cut", last.key);
        assert!(
            inside(viewport.rect, last.rect),
            "{at}: the last line leaves the list"
        );
        assert_eq!(fixed(&rt), before, "{at}: the search and the foot moved");
    });
}

/// From the search, the arrows move the pick among the models the map can
/// take, Tab reaches every control in turn, and Escape closes the dialog
/// with nothing added. With no list, Tab reaches Try again, which starts
/// over with the list's place saying the models are being read.
#[test]
fn model_choice_scenes_work_by_keyboard() {
    each(|name, map, state, size| {
        if !state.dialog() {
            return;
        }
        let mut rt = drawn(name, size);
        let at = format!("{name} at {size:?}");
        let field = rect_of(&rt, FIELD).unwrap();
        click(&mut rt, field);
        settle(&mut rt, 2);
        let mut reached = Vec::new();
        for _ in 0..24 {
            push(&mut rt, Key::Tab);
            let Some(key) = focused_key(&rt) else {
                continue;
            };
            if reached.contains(&key) {
                break;
            }
            reached.push(key);
        }
        let mut wanted = vec![PAID.to_owned(), CANCEL.to_owned()];
        if state.listed() {
            wanted.push(LIST.to_owned());
            for path in map.columns() {
                let available = !(map == Map::TableWorkspace && *path == LIMITS);
                if available {
                    wanted.push(choice::value_key(path));
                }
            }
        }
        if matches!(
            state,
            State::Error | State::Refused | State::Empty | State::Partial
        ) {
            wanted.push(RETRY.to_owned());
        }
        for key in &wanted {
            assert!(
                reached.contains(key),
                "{at}: Tab never reaches {key}: {reached:?}"
            );
        }
        if state.listed() && state != State::NoMatch {
            let list = rect_of(&rt, LIST).unwrap();
            rt.update(|_, tx| crate::ui::focus(tx, LIST));
            settle(&mut rt, 2);
            // From the scene's pick, or from none, Up reaches a model the
            // map can take, at the list's end or above the pick.
            push(&mut rt, Key::Up);
            push(&mut rt, Key::Down);
            assert!(picked(&rt).is_some(), "{at}: the arrows pick a model");
            let line = picked(&rt).and_then(|value| {
                let (provider, model) = value.split_once('/')?;
                rect_of(&rt, &choice_key(provider, model))
            });
            assert!(
                line.is_some_and(|line| inside(list, line)),
                "{at}: the pick is brought into view"
            );
        }
        if matches!(state, State::Error | State::Refused | State::Empty) {
            rt.update(|_, tx| crate::ui::focus(tx, RETRY));
            settle(&mut rt, 2);
            push(&mut rt, Key::Enter);
            wait_for(&mut rt, &format!("{at}: loading after Try again"), |rt| {
                says(rt, LOADING)
            });
        }
        push(&mut rt, Key::Escape);
        assert!(!dialog_open(&rt), "{at}: Escape closes the dialog");
        assert!(nothing_added(&rt), "{at}: nothing added");
    });
}

/// Whether the drafts hold no edit at all.
fn nothing_added(rt: &Runtime<App>) -> bool {
    rt.state
        .data
        .settings
        .drafts
        .values()
        .all(|draft| draft.held().is_empty())
}

/// A press on a model the map can take picks it; one on a model the map
/// refuses picks nothing; Try again starts over; Cancel closes the dialog
/// with nothing added. On the page, Add a model… opens the dialog.
#[test]
fn model_choice_scenes_work_by_pointer() {
    each(|name, map, state, size| {
        let mut rt = drawn(name, size);
        let at = format!("{name} at {size:?}");
        if !state.dialog() {
            let add = shown(&rt)
                .into_iter()
                .find(|e| e.focusable && e.label.as_deref() == Some(words::ADD_A_MODEL))
                .map(|e| e.rect)
                .unwrap_or_else(|| panic!("{at}: Add a model…"));
            click(&mut rt, add);
            wait_for(&mut rt, &format!("{at}: the dialog"), dialog_open);
            assert!(
                says(&rt, LOADING),
                "{at}: a scene reads nothing, so it waits"
            );
            return;
        }
        if state.listed() && state != State::NoMatch {
            let offered = choice::offered(&rt.state, rt.state.windows.first_id()).unwrap();
            let list = rect_of(&rt, LIST).unwrap();
            let lines: Vec<(String, [f32; 4], bool)> = shown(&rt)
                .into_iter()
                .filter(|e| {
                    e.key
                        .as_deref()
                        .is_some_and(|key| key.starts_with("model-choice-"))
                        && whole(e)
                        && inside(list, e.rect)
                })
                .filter_map(|e| Some((e.key?, e.rect, e.disabled)))
                .collect();
            let key_of = |value: &String| {
                let (provider, model) = value.split_once('/').unwrap();
                choice_key(provider, model)
            };
            let before = picked(&rt);
            let target = offered
                .iter()
                .find(|value| {
                    Some(*value) != before.as_ref()
                        && lines
                            .iter()
                            .any(|(key, _, refused)| *key == key_of(value) && !refused)
                })
                .unwrap_or_else(|| panic!("{at}: a model to press"));
            let rect = lines
                .iter()
                .find(|(key, ..)| *key == key_of(target))
                .unwrap()
                .1;
            click(&mut rt, rect);
            settle(&mut rt, 2);
            assert_eq!(picked(&rt).as_ref(), Some(target), "{at}: a press picks");
            let now = picked(&rt);
            let refused = lines.iter().find(|(_, _, refused)| *refused);
            assert_eq!(
                refused.is_some(),
                state != State::NarrowProvider,
                "{at}: a model the map refuses is in sight"
            );
            if let Some((_, rect, _)) = refused {
                click(&mut rt, *rect);
                settle(&mut rt, 2);
                assert_eq!(picked(&rt), now, "{at}: a refused model takes no press");
            }
        }
        if let Some(retry) = rect_of(&rt, RETRY) {
            click(&mut rt, retry);
            wait_for(&mut rt, &format!("{at}: loading after Try again"), |rt| {
                says(rt, LOADING)
            });
            assert!(picked(&rt).is_none(), "{at}: Try again drops the pick");
            assert!(
                rect_of(&rt, &format!("settings-model-row-{}", map.path())).is_none(),
                "{at}: no values while loading"
            );
        }
        let cancel = rect_of(&rt, CANCEL).unwrap();
        click(&mut rt, cancel);
        settle(&mut rt, 2);
        assert!(!dialog_open(&rt), "{at}: Cancel closes the dialog");
        assert!(nothing_added(&rt), "{at}: nothing added");
    });
}

/// Every control in the dialog, or on the page, has a role and words a
/// screen reader says; each model's line says its name and provider.
#[test]
fn model_choice_scenes_label_every_control() {
    each(|name, _, state, size| {
        let rt = drawn(name, size);
        let at = format!("{name} at {size:?}");
        let all = shown(&rt);
        let root = if state.dialog() {
            all.iter()
                .position(|e| e.key.as_deref() == Some(SURFACE))
                .unwrap()
        } else {
            0
        };
        for (i, e) in all.iter().enumerate() {
            if !e.focusable || !within(&all, i, root) || area(e.visible) <= 1. {
                continue;
            }
            assert!(!e.role.is_empty(), "{at}: {:?} has no role", e.key);
            assert!(
                e.label
                    .as_deref()
                    .is_some_and(|label| !label.trim().is_empty()),
                "{at}: {:?} ({}) has no spoken label",
                e.key,
                e.role
            );
        }
        if let Some(value) = picked(&rt) {
            let (provider, model) = value.split_once('/').unwrap();
            let line = keyed(&all, &choice_key(provider, model))
                .unwrap_or_else(|| panic!("{at}: the pick's line"));
            let label = line.label.clone().unwrap_or_default();
            assert!(
                label.contains(&alfonso_core::analytics::provider_name(provider)),
                "{at}: the pick's line says {label:?}"
            );
        }
    });
}

/// The words each scene shows, exactly, and none of the words a service
/// gave its failure in.
#[test]
fn model_choice_scenes_say_their_words() {
    use alfonso_core::panes::settings::models::{NO_MODELS, SOME_UNCHECKED, UNUSABLE};
    const TIMED_OUT: &str = "AI Model Routing didn\u{2019}t answer in time.";
    const COULD_NOT_LOAD: &str = "Couldn\u{2019}t load available models";
    let subtitle = |page: &str| format!("{page} \u{b7} Models available on this computer");
    for (name, map, state) in NAMED {
        let rt = drawn(name, SIZES[0]);
        let at = *name;
        let mut copy: Vec<String> = Vec::new();
        if state.dialog() {
            copy.push("Add a model".into());
            copy.push(subtitle(match map {
                Map::Threshold => "Execute threshold",
                Map::Preset => "Model prompt presets",
                Map::Tokens => "Reasoning tokens",
                Map::Table | Map::TableWorkspace => "Output limit",
                Map::Long => "The longest output a single answer may run to before it is cut off",
            }));
            copy.push(words::ADD_MODEL.into());
            copy.push("Cancel".into());
        }
        match state {
            State::Page => {
                copy.extend(
                    [OVERRIDES, DEFAULT, "For models without their own threshold"]
                        .map(String::from),
                );
                copy.extend(["Claude Opus 5.5", "GPT-6 Astra"].map(String::from));
            }
            State::Unavailable => copy.extend(
                [
                    "openai/gpt-5.5-fast",
                    "openai/gpt-5.6-sol",
                    "openai/gpt-5.6-sol-max",
                    "Claude Opus 4.1",
                ]
                .map(String::from),
            ),
            State::Error => copy.extend([COULD_NOT_LOAD, TIMED_OUT, "Try again"].map(String::from)),
            State::Refused => {
                copy.extend([COULD_NOT_LOAD, UNUSABLE, "Try again"].map(String::from))
            }
            State::Loading => copy.push(LOADING.into()),
            State::Empty => copy.extend([NO_MODELS, "Try again"].map(String::from)),
            State::Partial => copy.extend([SOME_UNCHECKED, "Try again"].map(String::from)),
            State::NoMatch => copy.push("No models match".into()),
            _ => {}
        }
        if state.listed() && *state != State::NoMatch {
            match map {
                Map::Threshold => {
                    copy.extend(["Model execute threshold", "20% to 90%"].map(String::from));
                    if *state == State::All || *state == State::Partial {
                        copy.push("Already set \u{b7} 80%".into());
                    }
                }
                Map::Preset => {
                    copy.extend(["Model prompt preset", "Already set"].map(String::from))
                }
                Map::Tokens => copy.extend(
                    ["Reasoning tokens", "0 to 1,000,000", "Already set"].map(String::from),
                ),
                Map::Table => copy.extend(
                    [
                        "Output limit",
                        "Maximum output tokens.",
                        "Streaming",
                        "Show output as it arrives.",
                        "Already set",
                    ]
                    .map(String::from),
                ),
                Map::TableWorkspace => copy.extend(
                    [
                        "Output limit",
                        "Unavailable for this workspace",
                        "Streaming",
                        "Already set",
                    ]
                    .map(String::from),
                ),
                Map::Long => {
                    copy.push(
                        "How much wording the prompt gives this model about its own surroundings"
                            .into(),
                    );
                    copy.push("The full wording, with every tool explained at length".into());
                    // The model the catalog has no name for reads by its
                    // exact id wherever its provider is in sight.
                    if *state != State::NarrowProvider {
                        copy.push(LONG_UNNAMED.into());
                    }
                }
            }
        }
        for want in &copy {
            assert!(says(&rt, want), "{at}: {want:?} isn't shown");
        }
        let all = shown(&rt);
        for e in &all {
            for said in [&e.text, &e.label, &e.help, &e.description]
                .into_iter()
                .flatten()
            {
                assert!(
                    !said.contains("deadline passed"),
                    "{at}: a service's words reach the page: {said:?}"
                );
            }
        }
        if !state.listed() && state.dialog() {
            assert!(
                all.iter()
                    .any(|e| e.key.as_deref() == Some(SUBMIT) && e.disabled),
                "{at}: Add model is disabled"
            );
        }
    }
}

// ---- Pictures for crates/design-check

/// The reference pictures' scale: two pixels to a point.
const SCALE: f32 = 2.;

/// The reference pictures, each by its name, which is also its scene's, and
/// the window size it was drawn at.
const PICTURES: [(&str, (f32, f32)); 8] = [
    ("all", (980., 640.)),
    ("search", (980., 640.)),
    ("error", (980., 640.)),
    ("page", (980., 820.)),
    ("preset", (980., 640.)),
    ("tokens", (980., 640.)),
    ("table", (980., 640.)),
    ("table-workspace", (980., 640.)),
];

/// The parts the comparison measures, by the names given them for the
/// comparison, in window points. The dialog's: its frame, title, subtitle
/// and close button, the search and the switch, the notice over the
/// columns, the columns, each provider's line and each line of models
/// wholly in sight, the value rows, the foot and its buttons, and an empty
/// list's words and button. The page's: its parent link, title, scope,
/// description, the Default's title and caption, the heading over the
/// overrides, Add a model… and each override's name wholly in sight.
fn measured(rt: &Runtime<App>, dialog: bool) -> Vec<(String, [f32; 4], bool)> {
    let all = shown(rt);
    // Words measure by the words themselves, as inline text does, not by the
    // box they may stretch across.
    let words_box = |e: &ElementInfo| match e.text_size {
        Some([w, _]) if e.text.is_some() => [e.rect[0], e.rect[1], w.min(e.rect[2]), e.rect[3]],
        _ => e.rect,
    };
    let by_key = |key: &str| keyed(&all, key).map(|e| e.rect);
    let by_words = |words: &str| {
        all.iter()
            .find(|e| e.text.as_deref() == Some(words))
            .map(words_box)
    };
    let starting = |prefix: &str, within: Option<[f32; 4]>| {
        let mut found: Vec<[f32; 4]> = all
            .iter()
            .filter(|e| {
                e.key.as_deref().is_some_and(|key| key.starts_with(prefix))
                    && whole(e)
                    && within.is_none_or(|bounds| inside(bounds, e.rect))
            })
            .map(|e| e.rect)
            .collect();
        found.sort_by(|a, b| a[1].total_cmp(&b[1]));
        found
    };
    let mut parts: Vec<(String, Option<[f32; 4]>, bool)> = Vec::new();
    if dialog {
        parts.extend([
            ("dialog".into(), by_key(SURFACE), false),
            ("title".into(), by_words("Add a model"), true),
            ("close".into(), by_key(crate::dialog::CLOSE_BUTTON), false),
            ("search".into(), by_key(FIELD), false),
            ("switch".into(), by_key(PAID), false),
            ("partial".into(), by_key(PARTIAL), false),
            ("providers".into(), by_key(PROVIDERS), false),
            ("models".into(), by_key(LIST), false),
            ("foot".into(), by_key(FOOT), false),
            ("cancel".into(), by_key(CANCEL), false),
            ("submit".into(), by_key(SUBMIT), false),
            ("retry".into(), by_key(RETRY), false),
        ]);
        let subtitle = all
            .iter()
            .find(|e| {
                e.text
                    .as_deref()
                    .is_some_and(|text| text.ends_with("Models available on this computer"))
            })
            .map(words_box);
        parts.push(("subtitle".into(), subtitle, true));
        let reason = all
            .iter()
            .find(|e| {
                e.text
                    .as_deref()
                    .is_some_and(|text| text.starts_with("AI Model Routing"))
            })
            .map(words_box);
        parts.push((
            "empty-title".into(),
            by_words("Couldn\u{2019}t load available models"),
            true,
        ));
        parts.push(("empty-reason".into(), reason, true));
        for (at, rect) in starting("model-provider-", None).into_iter().enumerate() {
            parts.push((format!("provider-{at}"), Some(rect), false));
        }
        let list = by_key(LIST);
        let mut lines = starting("model-choice-", list);
        lines.extend(starting("model-group-", list));
        lines.sort_by(|a, b| a[1].total_cmp(&b[1]));
        for (at, rect) in lines.into_iter().enumerate() {
            parts.push((format!("line-{at}"), Some(rect), false));
        }
        for (at, rect) in starting("settings-model-row-", None)
            .into_iter()
            .enumerate()
        {
            parts.push((format!("value-{at}"), Some(rect), false));
        }
    } else {
        let scope = all
            .iter()
            .find(|e| e.focusable && e.label.as_deref().is_some_and(|l| l.contains("Everywhere")))
            .map(|e| e.rect);
        parts.extend([
            ("back".into(), by_words("Context and Memory Manager"), true),
            ("title".into(), by_words("Execute threshold"), true),
            ("scope".into(), scope, false),
            ("default".into(), by_words(DEFAULT), true),
            (
                "caption".into(),
                by_words("For models without their own threshold"),
                true,
            ),
            ("heading".into(), by_words(OVERRIDES), true),
        ]);
        let description = all
            .iter()
            .find(|e| {
                e.text
                    .as_deref()
                    .is_some_and(|text| text.starts_with("How full the context window"))
            })
            .map(|e| e.rect);
        parts.push(("description".into(), description, true));
        let add = all
            .iter()
            .find(|e| e.focusable && e.label.as_deref() == Some(words::ADD_A_MODEL))
            .map(|e| e.rect);
        parts.push(("add".into(), add, false));
        let names = [
            "Claude Opus 5.5",
            "GPT-5.6 Luna",
            "GPT-5.6 Luna Fast",
            "GPT-5.6 Sol",
            "GPT-5.6 Sol Fast",
            "GPT-5.6 Terra",
            "GPT-5.6 Terra Fast",
            "GPT-6 Astra",
        ];
        for (at, name) in names.into_iter().enumerate() {
            let rect = all
                .iter()
                .find(|e| e.text.as_deref() == Some(name) && whole(e))
                .map(words_box);
            parts.push((format!("entry-{at}"), rect, true));
        }
    }
    parts
        .into_iter()
        .filter_map(|(id, rect, text)| Some((id, rect?, text)))
        .collect()
}

/// The page's own part of the window, cut as in its reference picture: from
/// its parent link to the last override in sight, across the title, the
/// scope and the overrides.
fn page_panel(parts: &[(String, [f32; 4], bool)]) -> [f32; 4] {
    let (mut left, mut top, mut right, mut bottom) = (f32::MAX, f32::MAX, 0f32, 0f32);
    for (_, [x, y, w, h], _) in parts {
        left = left.min(*x);
        top = top.min(*y);
        right = right.max(x + w);
        bottom = bottom.max(y + h);
    }
    [left, top, right - left, bottom - top]
}

/// Draws each reference picture's scene at the picture's size and scale,
/// with the blue accent, and writes under
/// `$MODEL_CHOICE_OUT/settings-model` the whole window
/// (`<name>-window.png`) and, for `crates/design-check`, the dialog's
/// panel, or the page's own part, with the measured parts (`<name>.png` and
/// `<name>.json`). Run by hand, on a computer with a graphics device.
#[test]
#[ignore = "writes pictures for design-check; requires a headless graphics adapter"]
fn picture_each_state_for_reference_comparison() {
    use crate::screen_tests::gpu::Pictures;
    use serde_json::json;

    let out = std::path::PathBuf::from(
        std::env::var_os("MODEL_CHOICE_OUT").expect("MODEL_CHOICE_OUT names a folder"),
    )
    .join("settings-model");
    std::fs::create_dir_all(&out).expect("the pictures' folder");
    let pixels = |points: f32| (points * SCALE).round() as u32;
    for (name, size) in PICTURES {
        let (_, state) = NAMED
            .iter()
            .find(|(named, _, _)| *named == name)
            .map(|(_, map, state)| (*map, *state))
            .expect("a named scene");
        let mut pictures = Pictures::sized(pixels(size.0), pixels(size.1));
        let mut rt = window_of(size);
        let scene = format!("settings-model-{name}");
        let draw = crate::scene_table::picture_scenes()
            .iter()
            .find(|(named, _)| *named == scene)
            .expect("the scene is registered")
            .1;
        rt.update(|s, _| {
            s.pick_accent(crate::palette::Accent::Blue);
            draw(s);
        });
        settle(&mut rt, 8);
        rt.set_viewport(size, SCALE);
        settle(&mut rt, 4);
        let mut picture = pictures.capture(&mut rt);
        let mut steady = false;
        for _ in 0..4 {
            rt.frame(0.);
            let again = pictures.capture(&mut rt);
            steady = again == picture;
            picture = again;
            if steady {
                break;
            }
        }
        assert!(steady, "{name} keeps changing");
        let width = pixels(size.0) as usize;
        rune::render::write_png(
            &out.join(format!("{name}-window.png")),
            pixels(size.0),
            pixels(size.1),
            &picture,
        )
        .expect("the window's picture");
        let parts = measured(&rt, state.dialog());
        let [x, y, w, h] = if state.dialog() {
            parts[0].1
        } else {
            page_panel(&parts)
        };
        let (left, top) = (pixels(x) as usize, pixels(y) as usize);
        let (right, bottom) = (pixels(x + w) as usize, pixels(y + h) as usize);
        let rgba: Vec<u8> = (top..bottom)
            .flat_map(|row| picture[(row * width + left) * 4..(row * width + right) * 4].to_vec())
            .collect();
        rune::render::write_png(
            &out.join(format!("{name}.png")),
            (right - left) as u32,
            (bottom - top) as u32,
            &rgba,
        )
        .expect("the panel's picture");
        let boxes: Vec<serde_json::Value> = parts
            .iter()
            .map(|(id, [bx, by, bw, bh], text)| {
                json!({"id": id, "x": bx - x, "y": by - y, "w": bw, "h": bh, "text": text})
            })
            .collect();
        let frame = json!({"board": "settings-model", "state": name, "width": w, "height": h,
            "scale": SCALE, "boxes": boxes});
        std::fs::write(
            out.join(format!("{name}.json")),
            serde_json::to_vec_pretty(&frame).expect("a frame"),
        )
        .expect("the frame");
    }
}
