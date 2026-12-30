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

use rune::{Cursor, Pick, Runtime};
use serde_json::Value;

use crate::state::App;

/// One of the two reference sizes; the larger shows the most of each scene.
pub const SIZE: (f32, f32) = (1728., 1080.);

/// How far apart the points are where each scene is sampled for a hand over
/// something no press acts on. Such a thing is mostly a layer that catches
/// presses over a whole window or panel, which a coarse grid finds.
pub(crate) const STEP: f32 = 24.;

/// Pressable things that may keep the arrow on purpose, by the start of
/// their key, each with the reason.
pub(crate) const OPTED_OUT: &[(&str, &str)] = &[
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
pub(crate) const UNSPOKEN: &[(&str, &str)] = &[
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
pub(crate) const CONTROL_ROLES: &[&str] = &[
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
pub(crate) struct Pressable {
    pub(crate) role: String,
    pub(crate) name: String,
    pub(crate) key: Option<String>,
    pub(crate) bounds: [f32; 4],
    /// Rune offers a click on it: it has a press handler, or is a text field.
    pub(crate) clicks: bool,
    pub(crate) enabled: bool,
    /// It is a menu, or one of a menu's items, where the arrow stays.
    pub(crate) in_menu: bool,
}

impl Pressable {
    pub(crate) fn describe(&self) -> String {
        let key = self
            .key
            .as_deref()
            .map_or_else(String::new, |key| format!(" (key {key})"));
        format!("{} {:?}{key}", self.role, self.name)
    }

    pub(crate) fn opted_out(&self) -> bool {
        self.key
            .as_deref()
            .is_some_and(|key| OPTED_OUT.iter().any(|(out, _)| key.starts_with(out)))
    }

    /// A control a person can aim at: enabled, outside a menu, and with a
    /// spoken name. Rune also offers a click on a layer that takes presses
    /// only to catch them (the window's root takes a mouse's back and
    /// forward buttons over all of its bare space); such a layer has no
    /// name, and the arrow stays over it.
    pub(crate) fn wants_hand(&self) -> bool {
        self.enabled && !self.in_menu && !self.name.is_empty()
    }

    /// Whether `rect` lies within this thing's bounds, give or take a point.
    pub(crate) fn holds(&self, [x, y, w, h]: [f32; 4]) -> bool {
        let [left, top, width, height] = self.bounds;
        x >= left - 1. && y >= top - 1. && x + w <= left + width + 1. && y + h <= top + height + 1.
    }
}

/// Every control in the window's accessibility tree, and everything else
/// in it a click acts on.
pub(crate) fn pressables(rt: &Runtime<App>) -> Vec<Pressable> {
    let mut found = Vec::new();
    walk(&rt.accessibility_json(), false, &mut found);
    found
}

pub(crate) fn walk(node: &Value, in_menu: bool, found: &mut Vec<Pressable>) {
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
pub(crate) fn unspoken(path: &str) -> bool {
    path.split('/')
        .any(|part| UNSPOKEN.iter().any(|(start, _)| part.starts_with(start)))
}

/// The shape the pointer takes at the middle of `things[at]`, or `None`
/// where it can't reach that thing there: outside the window, `size`
/// points big, where something else is drawn over it (a dialog over the
/// page), or where another pressable inside it lies, which is pointed at on
/// its own.
pub(crate) fn shape_over(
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

/// How far the accessibility tree's bounds can be off: it gives them with one
/// decimal, each edge rounded for itself.
const ROUNDED: f32 = 0.1;

pub(crate) fn pressable_rects(rt: &Runtime<App>, things: &[Pressable]) -> Vec<[f32; 4]> {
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
                .unwrap_or_else(|| {
                    let [x, y, w, h] = thing.bounds;
                    [x - ROUNDED, y - ROUNDED, w + 2. * ROUNDED, h + 2. * ROUNDED]
                })
        })
        .collect()
}

/// What breaks the rule in the window, `size` points big, as it stands,
/// one line each.
pub fn broken(rt: &mut Runtime<App>, size: (f32, f32)) -> Vec<String> {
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
