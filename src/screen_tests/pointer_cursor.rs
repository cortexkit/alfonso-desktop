//! One rule for the pointer's shape, written in DESIGN.md under "One
//! pointer rule": the hand over everything a press acts on; the arrow over a
//! disabled control, over a menu's items and over whatever a press doesn't
//! act on; the text cursor over words that can be typed or selected. These
//! tests point at things as a mouse would and read back the shape Rune would
//! show there.
//!
//! What can be pressed comes from Rune's accessibility tree, which offers a
//! click on exactly the elements with a press handler (and on text fields),
//! with the bounds each is drawn in.

use std::collections::BTreeMap;
use std::time::Instant;

use rune::{Cursor, Pick, Runtime};
use serde_json::Value;

use super::{settle, window_of};
use crate::state::App;

/// One of the two reference sizes; the larger shows the most of each scene.
const SIZE: (f32, f32) = (1728., 1080.);

/// How far apart the points are where each scene is sampled for a hand over
/// something no press acts on. Such a thing is mostly a layer that catches
/// presses over a whole window or panel, which a coarse grid finds.
const STEP: f32 = 24.;

/// Pressable things that may keep the arrow on purpose, by the start of
/// their key, each with the reason.
const OPTED_OUT: &[(&str, &str)] = &[
    (
        "settings-field-",
        "a settings row takes a press only to open its own page; a row with no page of its own \
         keeps the arrow, and its handler only keeps the press from dropping the keyboard",
    ),
    (
        "rune-caption-",
        "the window's own Minimize, Maximize and Close, which Rune draws on Windows in place of \
         the system's, keep the arrow, as the system's own caption buttons do",
    ),
];

/// Things a press acts on that the accessibility tree leaves out on purpose,
/// so the hand over them has no spoken control under it: by the start of
/// the key of the thing or of what it lies in, each with the reason.
const UNSPOKEN: &[(&str, &str)] = &[
    (
        "status-tag-",
        "a module's name over the status page's brain opens its details; screen readers pass the \
         brain by, as the list beside it says the same",
    ),
    (
        "status-pill-",
        "the pill beside the brain opens the module's details, as its row in the list does",
    ),
    (
        "sent-state-",
        "the words under an unsent message do what the button beside them does, which is what the \
         keyboard and a screen reader reach",
    ),
    (
        "chat-detail-Levels",
        "the names under the chat's level knobs pick a level as their knobs do, and a screen \
         reader reaches the knobs",
    ),
];

/// The accessibility roles of controls, which a press acts on even where
/// Rune offers no click: a hold, a drag or a slider takes the pointer its
/// own way.
const CONTROL_ROLES: &[&str] = &[
    "button",
    "default-button",
    "link",
    "tab",
    "check-box",
    "switch",
    "radio-button",
    "list-box-option",
    "menu-item",
    "menu-item-check-box",
    "menu-item-radio",
    "menu-list-option",
    "slider",
    "spin-button",
    "combo-box",
    "tree-item",
    "disclosure-triangle",
];

/// A control, or something else the accessibility tree says a click acts on.
struct Pressable {
    role: String,
    name: String,
    key: Option<String>,
    bounds: [f32; 4],
    /// Rune offers a click on it: it has a press handler, or is a text field.
    clicks: bool,
    enabled: bool,
    /// It is a menu, or one of a menu's items, where the arrow stays.
    in_menu: bool,
}

impl Pressable {
    fn describe(&self) -> String {
        let key = self
            .key
            .as_deref()
            .map_or_else(String::new, |key| format!(" (key {key})"));
        format!("{} {:?}{key}", self.role, self.name)
    }

    fn opted_out(&self) -> bool {
        self.key
            .as_deref()
            .is_some_and(|key| OPTED_OUT.iter().any(|(out, _)| key.starts_with(out)))
    }

    /// A control a person can aim at: enabled, outside a menu, and with a
    /// spoken name. Rune also offers a click on a layer that takes presses
    /// only to catch them (the window's root takes a mouse's back and
    /// forward buttons over all of its bare space); such a layer has no
    /// name, and the arrow stays over it.
    fn wants_hand(&self) -> bool {
        self.enabled && !self.in_menu && !self.name.is_empty()
    }

    /// Whether `rect` lies within this thing's bounds, give or take a point.
    fn holds(&self, [x, y, w, h]: [f32; 4]) -> bool {
        let [left, top, width, height] = self.bounds;
        x >= left - 1. && y >= top - 1. && x + w <= left + width + 1. && y + h <= top + height + 1.
    }
}

/// Every control in the window's accessibility tree, and everything else
/// in it a click acts on.
fn pressables(rt: &Runtime<App>) -> Vec<Pressable> {
    let mut found = Vec::new();
    walk(&rt.accessibility_json(), false, &mut found);
    found
}

fn walk(node: &Value, in_menu: bool, found: &mut Vec<Pressable>) {
    let role = node["role"].as_str().unwrap_or_default();
    // Every menu role's name starts so: the menu, its bar and its items.
    let in_menu = in_menu || role.starts_with("menu");
    let has = |field: &str, word: &str| {
        node[field]
            .as_array()
            .is_some_and(|list| list.iter().any(|value| value == word))
    };
    let bounds = node["bounds"].as_array().and_then(|bounds| {
        let edge = |at: usize| bounds.get(at)?.as_f64().map(|value| value as f32);
        Some([edge(0)?, edge(1)?, edge(2)?, edge(3)?])
    });
    let clicks = has("actions", "click");
    if (clicks || CONTROL_ROLES.contains(&role))
        && let Some(bounds) = bounds
    {
        found.push(Pressable {
            role: role.to_owned(),
            name: node["name"].as_str().unwrap_or_default().to_owned(),
            key: node["key"].as_str().map(str::to_owned),
            bounds,
            clicks,
            enabled: !has("states", "disabled"),
            in_menu,
        });
    }
    for child in node["children"].as_array().into_iter().flatten() {
        walk(child, in_menu, found);
    }
}

/// Whether the element at `path` lies in something [`UNSPOKEN`] names.
fn unspoken(path: &str) -> bool {
    path.split('/')
        .any(|part| UNSPOKEN.iter().any(|(start, _)| part.starts_with(start)))
}

/// The shape the pointer takes at the middle of `things[at]`, or `None`
/// where it can't reach that thing there: outside the window, `size`
/// points big, where something else is drawn over it (a dialog over the
/// page), or where another pressable inside it lies, which is pointed at on
/// its own.
fn shape_over(
    rt: &mut Runtime<App>,
    things: &[Pressable],
    at: usize,
    size: (f32, f32),
) -> Option<Cursor> {
    let thing = &things[at];
    let [x, y, w, h] = thing.bounds;
    let (px, py) = (x + w / 2., y + h / 2.);
    if w < 1. || h < 1. || !(0. ..size.0).contains(&px) || !(0. ..size.1).contains(&py) {
        return None;
    }
    // What a press there would land on must be the thing itself or a part
    // of it, which lies within its bounds.
    let hit = rt
        .element_at_with(px, py, Pick::new().interactive(true))?
        .rect();
    if !thing.holds(hit) {
        return None;
    }
    let nested = things.iter().enumerate().any(|(other, inner)| {
        let [_, _, iw, ih] = inner.bounds;
        other != at && iw * ih < w * h && thing.holds(inner.bounds) && inner.holds(hit)
    });
    if nested {
        return None;
    }
    rt.pointer_move(px, py);
    Some(rt.cursor())
}

fn pressable_rects(rt: &Runtime<App>, things: &[Pressable]) -> Vec<[f32; 4]> {
    let mut drawn: BTreeMap<_, Vec<_>> = BTreeMap::new();
    for element in rt.elements().into_iter().filter(|e| !e.exiting) {
        if let Some(key) = element.key {
            drawn.entry(key).or_default().push(element.rect);
        }
    }
    things
        .iter()
        .filter(|thing| thing.wants_hand() || thing.opted_out())
        .map(|thing| {
            // Accessibility bounds are rounded. Use the actual drawn rectangle
            // for a keyed element; compare bounds only to tell repeated keys
            // apart. An inline link or another node without a layout key still
            // has the bounds Rune gives it in the accessibility tree.
            let distance = |rect: [f32; 4]| {
                rect.into_iter()
                    .zip(thing.bounds)
                    .map(|(drawn, reported)| (drawn - reported).abs())
                    .sum::<f32>()
            };
            thing
                .key
                .as_ref()
                .and_then(|key| drawn.get(key))
                .and_then(|rects| {
                    rects
                        .iter()
                        .copied()
                        .min_by(|a, b| distance(*a).total_cmp(&distance(*b)))
                })
                .unwrap_or(thing.bounds)
        })
        .collect()
}

/// What breaks the rule in the window, `size` points big, as it stands,
/// one line each.
pub(super) fn broken(rt: &mut Runtime<App>, size: (f32, f32)) -> Vec<String> {
    let things = pressables(rt);
    let mut broken = Vec::new();
    for (at, thing) in things.iter().enumerate() {
        // A layer with no name catches presses rather than takes them.
        if thing.opted_out() || (thing.enabled && !thing.in_menu && thing.name.is_empty()) {
            continue;
        }
        let Some(shape) = shape_over(rt, &things, at, size) else {
            continue;
        };
        // The text cursor shows over a text field, and over words that can
        // be selected wherever they lie; a resize cursor over a handle.
        if thing.wants_hand() && thing.clicks && shape == Cursor::Default {
            broken.push(format!("{}: the arrow, not the hand", thing.describe()));
        } else if !thing.wants_hand() && shape == Cursor::Pointer {
            let why = if thing.in_menu {
                "a menu's item"
            } else {
                "disabled"
            };
            broken.push(format!(
                "{} ({why}): the hand, not the arrow",
                thing.describe()
            ));
        }
    }
    let rects = pressable_rects(rt, &things);
    let mut stray = BTreeMap::new();
    let mut y = STEP / 2.;
    while y < size.1 {
        let mut x = STEP / 2.;
        while x < size.0 {
            rt.pointer_move(x, y);
            let pressable = || {
                rects.iter().any(|&[left, top, w, h]| {
                    (left..left + w).contains(&x) && (top..top + h).contains(&y)
                })
            };
            if rt.cursor() == Cursor::Pointer && !pressable() {
                let hit = rt.element_at_with(x, y, Pick::new().interactive(true));
                if hit.as_ref().is_some_and(|hit| unspoken(hit.path())) {
                    x += STEP;
                    continue;
                }
                let what = hit.map_or_else(
                    || "nothing".to_owned(),
                    |hit| {
                        hit.key()
                            .map_or_else(|| hit.path().to_owned(), str::to_owned)
                    },
                );
                stray.entry(what).or_insert((x, y));
            }
            x += STEP;
        }
        y += STEP;
    }
    broken.extend(stray.into_iter().map(|(what, (x, y))| {
        format!("{what}: the hand at ({x}, {y}), where no press acts on anything")
    }));
    broken
}

/// Draws every scene the app can draw and points at everything in it a
/// press acts on, and over the whole window. It fails on an enabled control
/// that shows the arrow, on a disabled one or a menu's item that shows the
/// hand, and on the hand where nothing a press acts on lies under it.
#[test]
fn every_scene_shows_the_hand_over_what_a_press_acts_on_and_only_there() {
    let started = Instant::now();
    let scenes = crate::scene_table::picture_scenes();
    let mut found: BTreeMap<String, Vec<&str>> = BTreeMap::new();
    for &(name, show) in scenes {
        let mut rt = window_of(SIZE);
        rt.update(|s, _| show(s));
        settle(&mut rt, 4);
        for line in broken(&mut rt, SIZE) {
            found.entry(line).or_default().push(name);
        }
    }
    println!(
        "Pointed at every pressable in {} scenes in {:.1?}",
        scenes.len(),
        started.elapsed()
    );
    let report: Vec<_> = found
        .iter()
        .map(|(line, scenes)| {
            let more = scenes.len().saturating_sub(3);
            let named = scenes
                .iter()
                .take(3)
                .copied()
                .collect::<Vec<_>>()
                .join(", ");
            let more = if more > 0 {
                format!(" and {more} more")
            } else {
                String::new()
            };
            format!("{line}, in {named}{more}")
        })
        .collect();
    assert!(
        report.is_empty(),
        "{} places break the pointer rule (DESIGN.md, \"One pointer rule\"):\n{}",
        report.len(),
        report.join("\n")
    );
}

/// The Catalog's review of an install or an update in each of its review states, at
/// three window sizes: the hand over every control of the dialog, and only there.
/// The check of every scene above draws them at the largest size only.
#[test]
fn the_package_review_shows_the_hand_only_over_what_a_press_acts_on_at_its_picture_sizes() {
    use crate::panes::catalog::review_scenes::{SIZES, STATES};

    let mut found = Vec::new();
    for (state, scene) in STATES {
        for size in SIZES {
            let mut rt = super::nothing_touches::scene(scene, size, None);
            let things = pressables(&rt);
            let pointed = (0..things.len())
                .filter(|&at| {
                    things[at]
                        .key
                        .as_deref()
                        .is_some_and(|key| key.starts_with("catalog-review-"))
                })
                .filter(|&at| shape_over(&mut rt, &things, at, size).is_some())
                .count();
            assert!(
                pointed > 0,
                "{state} at {size:?} shows no control of the review to point at"
            );
            for line in broken(&mut rt, size) {
                found.push(format!("{state} ({scene}) at {size:?}: {line}"));
            }
        }
    }
    assert!(
        found.is_empty(),
        "{} places in the review break the pointer rule (DESIGN.md, \"One pointer rule\"):\n{}",
        found.len(),
        found.join("\n")
    );
}

/// The Catalog's tool area in each of its scenes, at two window sizes, with the
/// side scrolled to show the tools: the hand over every control there, and only
/// there. The check of every scene above draws them larger, where the tools may sit
/// below the side's sight.
#[test]
fn the_tool_area_shows_the_hand_only_over_what_a_press_acts_on_at_its_picture_sizes() {
    use crate::panes::catalog::tools_reach_tests::{SIZES, names, scene, tools_at_top};

    let mut found = Vec::new();
    for name in names() {
        for size in SIZES {
            let (mut rt, pane) = scene(name, size);
            tools_at_top(&mut rt, pane);
            let tools = format!("catalog-{pane}-tool");
            let things = pressables(&rt);
            let pointed = (0..things.len())
                .filter(|&at| {
                    things[at]
                        .key
                        .as_deref()
                        .is_some_and(|key| key.starts_with(&tools))
                })
                .filter(|&at| shape_over(&mut rt, &things, at, size).is_some())
                .count();
            assert!(
                pointed > 0,
                "{name} at {size:?} shows no control of its tool area to point at"
            );
            for line in broken(&mut rt, size) {
                found.push(format!("{name} at {size:?}: {line}"));
            }
        }
    }
    assert!(
        found.is_empty(),
        "{} places in the tool area break the pointer rule (DESIGN.md, \"One pointer rule\"):\n{}",
        found.len(),
        found.join("\n")
    );
}

/// The kinds of control the details' Automations page draws, each by how its key
/// starts and ends, and whether it is the one drawn disabled.
const FLOWS_TAB_CONTROLS: &[(&str, &str, &str, bool)] = &[
    (
        "a section's heading",
        "persona-config-flows-section-",
        "-press",
        true,
    ),
    (
        "a group's heading",
        "persona-config-flows-group-",
        "-press",
        true,
    ),
    (
        "a closed group's total",
        "persona-config-flows-group-",
        "-active",
        true,
    ),
    ("a copy's row", "persona-config-flows-copy-", "-press", true),
    ("a kind's check", "persona-config-flow-", "-check", true),
    ("a kind's count", "persona-config-flow-", "-active", true),
    (
        "a copy's switch",
        "persona-config-flows-copy-",
        " switch",
        true,
    ),
    (
        "a copy's link to the Flows place",
        "persona-config-flows-copy-",
        " open",
        true,
    ),
    (
        "the link while the page holds changes",
        "persona-config-flows-copy-",
        " open",
        false,
    ),
];

/// the details' Automations page in each of its scenes, at both reference sizes and
/// scrolled from its top to its end: the hand over every control it draws
/// (section and group headings, a group's total, copies, kinds' checks and
/// counts, a copy's switch and its link), the arrow over the link while it
/// waits for the page's changes, and nowhere else. Each kind of control is
/// pointed at in some scene, so the rule can't pass for want of one.
#[test]
fn the_flows_tab_shows_the_hand_over_its_controls_and_only_there() {
    use alfonso_core::panes::persona_config::Tab;

    let scenes = crate::scene_table::picture_scenes();
    let mut found = Vec::new();
    let mut pointed = std::collections::BTreeSet::new();
    for name in [
        "persona-config-flows-copies",
        "persona-config-flows-opened",
        "persona-config-flows-switch-refused",
    ] {
        let show = scenes
            .iter()
            .find(|(scene, _)| *scene == name)
            .unwrap_or_else(|| panic!("no scene {name}"))
            .1;
        for size in [(1728., 1080.), (1280., 800.)] {
            let mut rt = window_of(size);
            rt.update(|s, _| show(s));
            settle(&mut rt, 4);
            let panel = crate::dialog::persona_config::list_key(Tab::Flows);
            for _ in 0..8 {
                let things = pressables(&rt);
                for (at, thing) in things.iter().enumerate() {
                    let Some(key) = thing.key.as_deref() else {
                        continue;
                    };
                    let kind = FLOWS_TAB_CONTROLS
                        .iter()
                        .position(|(_, start, end, enabled)| {
                            key.starts_with(start)
                                && key.ends_with(end)
                                && thing.enabled == *enabled
                        });
                    if let Some(kind) = kind
                        && shape_over(&mut rt, &things, at, size).is_some()
                    {
                        pointed.insert(kind);
                    }
                }
                for line in broken(&mut rt, size) {
                    found.push(format!("{name} at {size:?}: {line}"));
                }
                let Some([x, y, w, h]) = super::rect_of(&rt, &panel) else {
                    break;
                };
                rt.wheel(x + w / 2., y + h / 2., -h * 0.8);
                settle(&mut rt, 3);
            }
        }
    }
    let missed: Vec<&str> = FLOWS_TAB_CONTROLS
        .iter()
        .enumerate()
        .filter(|(at, _)| !pointed.contains(at))
        .map(|(_, (what, ..))| *what)
        .collect();
    assert!(missed.is_empty(), "never pointed at: {missed:?}");
    found.sort();
    found.dedup();
    assert!(
        found.is_empty(),
        "{} places in the Flows tab break the pointer rule (DESIGN.md, \"One pointer rule\"):\n{}",
        found.len(),
        found.join("\n")
    );
}

/// The message box's paperclip and Send showed the arrow beside a model
/// picker and a microphone that showed the hand. Every control in the
/// message box shows the hand now.
#[test]
fn every_control_in_a_chats_message_box_shows_the_hand() {
    let (mut rt, _) = super::chat_files::chat();
    let card = rt
        .elements()
        .into_iter()
        .find(|element| {
            !element.exiting
                && element
                    .key
                    .as_deref()
                    .and_then(|key| key.strip_prefix("prompt-"))
                    .is_some_and(|pane| pane.parse::<u64>().is_ok())
        })
        .expect("the message box")
        .rect;
    let [x, y, w, h] = card;
    let inside = |thing: &Pressable| {
        let [tx, ty, tw, th] = thing.bounds;
        let (cx, cy) = (tx + tw / 2., ty + th / 2.);
        (x..x + w).contains(&cx) && (y..y + h).contains(&cy)
    };
    let things = pressables(&rt);
    let mut shapes = Vec::new();
    for (at, thing) in things.iter().enumerate().filter(|(_, thing)| inside(thing)) {
        if let Some(shape) = shape_over(&mut rt, &things, at, SIZE) {
            shapes.push((thing.name.clone(), shape));
        }
    }
    for name in ["Attach files", "Send"] {
        assert!(
            shapes.iter().any(|(named, _)| named == name),
            "no {name:?} in the message box: {shapes:?}"
        );
    }
    let arrows: Vec<_> = shapes
        .iter()
        .filter(|(_, shape)| *shape != Cursor::Pointer && *shape != Cursor::Text)
        .collect();
    assert!(arrows.is_empty(), "controls without the hand: {arrows:?}");
}

/// A context menu's items keep the arrow, as the system's own menus do, and
/// so does the window around the menu, where a press only closes it. Once
/// the menu has closed, the controls show the hand again.
#[test]
fn a_context_menus_items_and_the_window_around_it_keep_the_arrow() {
    use crate::holder::pane_key;

    let mut rt = window_of(SIZE);
    let panes = rt.state.view_of(crate::state::FIRST).root.panes();
    let [x, y, _, _] = super::rect_of(&rt, &pane_key(panes[0].0)).expect("the first pane");
    let hand = |rt: &mut Runtime<App>| {
        let things = pressables(rt);
        (0..things.len())
            .filter(|&at| things[at].wants_hand())
            .filter_map(|at| shape_over(rt, &things, at, SIZE))
            .filter(|shape| *shape == Cursor::Pointer)
            .count()
    };
    assert!(hand(&mut rt) > 0, "no control shows the hand");
    super::menus::secondary(&mut rt, [x + 8., y + 12., 0., 0.]);
    let items: Vec<_> = rt
        .elements()
        .into_iter()
        .filter(|element| !element.exiting && element.role == "menuitem")
        .collect();
    assert!(items.len() > 1, "the pane's menu did not open");
    for item in &items {
        let [ix, iy, iw, ih] = item.rect;
        rt.pointer_move(ix + iw / 2., iy + ih / 2.);
        assert_eq!(rt.cursor(), Cursor::Default, "menu item {:?}", item.label);
    }
    rt.pointer_move(SIZE.0 - 4., SIZE.1 - 4.);
    assert_eq!(rt.cursor(), Cursor::Default, "outside the menu");
    super::menus::dismiss(&mut rt, true);
    assert!(
        hand(&mut rt) > 0,
        "the hand did not come back after the menu"
    );
}
