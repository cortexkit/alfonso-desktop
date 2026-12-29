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

use rune::{Cursor, Runtime};

use super::{settle, window_of};
use crate::state::App;
pub(super) use crate::test_support::pointer::broken;
use crate::test_support::pointer::{Pressable, SIZE, pressables, shape_over};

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
