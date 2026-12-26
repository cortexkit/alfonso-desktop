//! Nothing touches: words keep clear of the next thing drawn beside them, a
//! row's fill, a card's edge, a divider or a control, as `DESIGN.md` asks.
//! These tests draw scenes with no screen and measure the gaps between the
//! boxes Rune laid out, so a heading that sits flush on the first row under
//! it fails here instead of in a picture someone has to look at.

use rune::{ElementInfo, Runtime};

use super::{settle, window_of};
use crate::state::App;
use crate::ui::scale::{CLEAR, GROUP_ABOVE, GROUP_BELOW, S6};

/// What words came too close to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Other {
    /// A box with a fill of its own.
    Fill,
    /// A box drawn with a border.
    Border,
    /// A hairline rule.
    Divider,
    /// A row or control the pointer can press, which takes a fill when the
    /// pointer rests on it.
    Pressable,
}

/// Which side of the words the other box is on, or, for the words' own
/// card or row, which of its inside edges they come close to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Side {
    Below,
    Above,
    Right,
    Left,
    InsideTop,
    InsideBottom,
    InsideLeft,
    InsideRight,
}

/// Words that come closer to another box than the rule allows.
#[derive(Clone, Debug)]
pub(super) struct Touch {
    pub(super) words: String,
    /// The words' type size.
    pub(super) size: f32,
    pub(super) words_path: String,
    /// Whether the words are a group heading's: a heading's, or a caption's.
    pub(super) heading: bool,
    pub(super) other: Other,
    pub(super) other_role: &'static str,
    pub(super) other_path: String,
    pub(super) side: Side,
    pub(super) gap: f32,
    /// Where the words are drawn, and the box they come close to.
    pub(super) words_box: [f32; 4],
    pub(super) other_box: [f32; 4],
}

fn shows(e: &ElementInfo) -> bool {
    !e.exiting && e.opacity > 0.05 && e.layer_opacity > 0.05 && e.rect[2] > 0. && e.rect[3] > 0.
}

/// The box the words themselves take: inside the element's padding, as
/// wide and tall as the laid-out text.
fn text_box(e: &ElementInfo) -> Option<[f32; 4]> {
    let [w, h] = e.text_size?;
    let text = e.text.as_deref()?;
    if text.trim().is_empty() || w <= 0. || h <= 0. {
        return None;
    }
    let [l, t, _, _] = e.inset;
    Some([e.rect[0] + l, e.rect[1] + t, w, h])
}

fn other_kind(e: &ElementInfo) -> Option<Other> {
    let [_, _, w, h] = e.rect;
    if e.fill.a > 0.03 && ((w <= 1.5 && h >= 8.) || (h <= 1.5 && w >= 8.)) {
        return Some(Other::Divider);
    }
    if w < 4. || h < 4. {
        return None;
    }
    if e.fill.a > 0.03 {
        return Some(Other::Fill);
    }
    if e.border_color.is_some_and(|c| c.a > 0.03) {
        return Some(Other::Border);
    }
    let presses = e.focusable
        || matches!(
            e.role,
            "button" | "option" | "menuitem" | "tab" | "checkbox" | "switch" | "radio"
        );
    (presses
        && e.text.is_none()
        && h >= 16.
        && !e.key.as_deref().is_some_and(|k| k.starts_with("grip-")))
    .then_some(Other::Pressable)
}

fn ancestors(elements: &[ElementInfo], at: usize) -> Vec<usize> {
    let mut chain = Vec::new();
    let mut next = elements[at].parent;
    while let Some(up) = next {
        chain.push(up);
        next = elements[up].parent;
    }
    chain
}

fn tail(path: &str) -> String {
    let parts: Vec<&str> = path.split('/').filter(|p| !p.starts_with('#')).collect();
    parts[parts.len().saturating_sub(3)..].join("/")
}

fn overlap(a0: f32, a1: f32, b0: f32, b1: f32) -> f32 {
    a1.min(b1) - a0.max(b0)
}

/// Every place in `elements` where words come closer than `clear` points
/// to a box beside them, or closer than `inside` points to an inside edge
/// of the card or row they sit in. `window` is the window's size, so that
/// two boxes whose nearest shared box is the whole window, a pane's words
/// under a dialog for one, are not compared.
pub(super) fn touches(
    elements: &[ElementInfo],
    window: (f32, f32),
    clear: f32,
    inside: f32,
) -> Vec<Touch> {
    let whole = window.0 * window.1 * 0.9;
    let boxes: Vec<bool> = elements
        .iter()
        .map(|e| shows(e) && other_kind(e).is_some_and(|kind| kind != Other::Divider))
        .collect();
    let others: Vec<(usize, Other)> = elements
        .iter()
        .enumerate()
        .filter(|(_, e)| shows(e) && e.visible == e.rect)
        .filter_map(|(at, e)| other_kind(e).map(|kind| (at, kind)))
        .collect();
    let mut found = Vec::new();
    for (at, e) in elements.iter().enumerate() {
        if !shows(e) {
            continue;
        }
        let Some([x, y, w, h]) = text_box(e) else {
            continue;
        };
        let [vx, vy, vw, vh] = e.visible;
        if vx > x + 0.5 || vy > y + 0.5 || vx + vw < x + w - 0.5 || vy + vh < y + h - 0.5 {
            continue;
        }
        let chain = ancestors(elements, at);
        let text = e.text.as_deref().unwrap_or_default();
        // A group heading is one a screen reader calls a heading, or a
        // caption, whose words are set in capitals.
        let heading = e.role == "heading"
            || chain.iter().any(|&up| elements[up].role == "heading")
            || (text.chars().filter(char::is_ascii_uppercase).count() >= 2
                && !text.chars().any(char::is_lowercase));
        let words: String = text.chars().take(48).collect();
        let mut nearest: [Option<Touch>; 8] = Default::default();
        for &(other_at, kind) in &others {
            if other_at == at {
                continue;
            }
            let o = &elements[other_at];
            let [ox, oy, ow, oh] = o.rect;
            let (side, gap) = if chain.contains(&other_at) {
                if matches!(kind, Other::Pressable | Other::Divider) || ow * oh >= whole * 0.5 {
                    continue;
                }
                let edges = [
                    (Side::InsideTop, y - oy),
                    (Side::InsideBottom, oy + oh - (y + h)),
                    (Side::InsideLeft, x - ox),
                    (Side::InsideRight, ox + ow - (x + w)),
                ];
                let Some(&(side, gap)) = edges
                    .iter()
                    .filter(|(_, gap)| *gap >= -0.5)
                    .min_by(|a, b| a.1.total_cmp(&b.1))
                else {
                    continue;
                };
                if gap >= inside {
                    continue;
                }
                (side, gap)
            } else {
                let lca = ancestors(elements, other_at)
                    .into_iter()
                    .find(|up| chain.contains(up));
                let Some(lca) = lca else {
                    continue;
                };
                if elements[lca].rect[2] * elements[lca].rect[3] >= whole {
                    continue;
                }
                // Words inside a row or card of their own keep that box's
                // padding from its neighbours: two rows of a list meet
                // edge to edge, as rows do, and that is not words touching.
                if chain
                    .iter()
                    .take_while(|&&up| up != lca)
                    .any(|&up| boxes[up] && elements[up].rect[3] >= h + 4.)
                {
                    continue;
                }
                let across = overlap(x, x + w, ox, ox + ow);
                let along = overlap(y, y + h, oy, oy + oh);
                let (side, gap) = if across > 2. && oy >= y + h - 0.5 {
                    (Side::Below, oy - (y + h))
                } else if across > 2. && oy + oh <= y + 0.5 {
                    (Side::Above, y - (oy + oh))
                } else if along > 2. && ox >= x + w - 0.5 {
                    (Side::Right, ox - (x + w))
                } else if along > 2. && ox + ow <= x + 0.5 {
                    (Side::Left, x - (ox + ow))
                } else {
                    continue;
                };
                let enough = if matches!(side, Side::Below | Side::Above) {
                    clear
                } else {
                    clear / 2.
                };
                if gap >= enough {
                    continue;
                }
                (side, gap)
            };
            let slot = &mut nearest[side as usize];
            if slot.as_ref().is_none_or(|held| gap < held.gap) {
                *slot = Some(Touch {
                    words: words.clone(),
                    size: e.text_style.as_ref().map_or(0., |style| style.size),
                    words_path: tail(&e.path),
                    heading,
                    other: kind,
                    other_role: o.role,
                    other_path: tail(&o.path),
                    side,
                    gap,
                    words_box: [x, y, w, h],
                    other_box: o.rect,
                });
            }
        }
        found.extend(nearest.into_iter().flatten());
    }
    found
}

/// A window `size` points big on the design sample, showing the scene
/// `name`, drawn until the words `shown` are on it, or for the frames a
/// scene's moves take to come to rest when `shown` is `None`.
pub(super) fn scene(name: &str, size: (f32, f32), shown: Option<&str>) -> Runtime<App> {
    let mut rt = window_of(size);
    let show = crate::scene_table::picture_scenes()
        .iter()
        .find(|(scene, _)| *scene == name)
        .unwrap_or_else(|| panic!("no scene {name}"))
        .1;
    rt.update(|s, _| show(s));
    let Some(words) = shown else {
        settle(&mut rt, 8);
        return rt;
    };
    let drawn = |rt: &Runtime<App>| {
        rt.elements()
            .iter()
            .any(|e| !e.exiting && e.text.as_deref() == Some(words))
    };
    for _ in 0..90 {
        if drawn(&rt) {
            break;
        }
        rt.frame(1. / 60.);
    }
    assert!(drawn(&rt), "{name} at {size:?} shows {words:?}");
    // One more frame, for a pane that lays its rows out for the width its
    // first frame measured.
    rt.frame(1. / 60.);
    rt
}

/// Scenes where a list draws group headings over rows that take a fill
/// when picked or under the pointer, each with the words of one heading it
/// shows. Several have a row picked under a heading.
const GROUPED: &[(&str, &str)] = &[
    ("backup-rest", "Example computer"),
    ("status-page-hover", "OUTER BRAIN"),
    ("06-copy", "AI MODELS"),
    ("story-delete", "API KEYS"),
    ("chat-command-palette", "ASKS"),
    ("magic-context-switch", "STUDIO"),
    ("magic-context-run", "CHANGED · 1"),
    ("workspace-picker", "ALDER STUDIO"),
    ("rail-lists-rest", "BAKEHOUSE"),
    ("rail-lists-project", "bakery-orders"),
    ("projects-project", "FONSOS"),
    ("projects-many", "PROJECTS"),
    ("notices-open", "EARLIER"),
    ("ask-names-long", "FONSOS"),
    ("changes-later", "FILES"),
    ("pane-flow_details-live", "IT MAY CALL"),
    ("details-persona-today", "ON THIS COMPUTER"),
    ("approval-flow-details", "WHAT IT CAN DO"),
    ("approval-connect-rest", "CONNECT WHAT IT NEEDS"),
    ("catalog-package-review", "2 FLOWS FROM THIS PERSONA"),
    ("model-long", "OpenAI"),
    ("room-actions-long", "WHO MAY JOIN"),
    ("catalog-package-update", "USED BY 2 FONSOS"),
    ("catalog-package-ready", "COMPUTERS"),
    ("persona-config-flow-groups", "Automatic"),
    ("add-provider-match", "OTHER WAYS TO ADD"),
    ("settings-rework-routing", "MODULES"),
];

/// Where a group heading in the window `rt`, `size` points big, comes
/// closer to a row under or over it than the rule allows, one line each
/// beginning with `at`. Only the words of a touch `counts` accepts count.
fn cramped_headings(
    rt: &Runtime<App>,
    size: (f32, f32),
    at: &str,
    counts: impl Fn(&Touch) -> bool,
) -> Vec<String> {
    let mut cramped = Vec::new();
    for touch in touches(&rt.elements(), size, GROUP_ABOVE, 0.) {
        let least = match (touch.side, touch.other) {
            (Side::Below, Other::Fill | Other::Pressable | Other::Border) => GROUP_BELOW,
            (Side::Above, Other::Pressable) => GROUP_ABOVE,
            _ => continue,
        };
        // Half a point covers words centred in a box of whole points.
        if counts(&touch) && touch.gap < least - 0.5 {
            cramped.push(format!(
                "{at}: {:?} is {:.1} pt from a {:?} {:?} it ({})",
                touch.words, touch.gap, touch.other, touch.side, touch.other_path
            ));
        }
    }
    cramped
}

/// Fails when a group heading whose words `only` accepts, in the window
/// `rt` drawn `size` points big, comes closer to a row under or over it
/// than [`group_headings_keep_clear_of_their_rows`] allows. For a screen
/// reached through presses, `at` names the screen in the failure.
pub(crate) fn assert_group_headings_keep_clear(
    rt: &Runtime<App>,
    size: (f32, f32),
    at: &str,
    only: impl Fn(&str) -> bool,
) {
    let cramped = cramped_headings(rt, size, at, |touch| touch.heading && only(&touch.words));
    assert!(
        cramped.is_empty(),
        "group headings too close to their rows:\n{}",
        cramped.join("\n")
    );
}

/// A list's group heading keeps `GROUP_BELOW` from the first row under it
/// and `GROUP_ABOVE` from a row above it, at both reference sizes, so a
/// picked or hovered row's fill never runs up to the heading's words.
#[test]
fn group_headings_keep_clear_of_their_rows() {
    let mut cramped = Vec::new();
    for (name, heading) in GROUPED {
        for size in [(1728., 1080.), (1280., 800.)] {
            let rt = scene(name, size, Some(heading));
            cramped.extend(cramped_headings(
                &rt,
                size,
                &format!("{name} at {size:?}"),
                // The list of names floats over the question, whose own
                // headings can come to stand right at its edge.
                |touch| touch.heading && (*name != "ask-names-long" || touch.words == *heading),
            ));
        }
    }
    assert!(
        cramped.is_empty(),
        "group headings too close to their rows:\n{}",
        cramped.join("\n")
    );
}

/// The Catalog's review of an install or an update in each of its review states, at
/// three window sizes: each group heading in the dialog keeps `GROUP_BELOW` from
/// the row under it and `GROUP_ABOVE` from a row over it. The dialog's foot is
/// no row: a longer review scrolls behind it, so whichever heading the first
/// screenful ends with can stand right over its edge.
#[test]
fn the_package_review_headings_keep_clear_of_their_rows_at_its_picture_sizes() {
    use crate::panes::catalog::review_scenes::{SIZES, STATES};

    let mut cramped = Vec::new();
    for (state, name) in STATES {
        for size in SIZES {
            let rt = scene(name, size, None);
            let headings: Vec<String> = rt
                .elements()
                .into_iter()
                .filter(|e| shows(e) && e.path.contains(crate::dialog::SURFACE))
                .filter_map(|e| e.text)
                .collect();
            cramped.extend(cramped_headings(
                &rt,
                size,
                &format!("{state} ({name}) at {size:?}"),
                |touch| {
                    touch.heading
                        && headings.contains(&touch.words)
                        && !touch.other_path.ends_with("/dialog-foot")
                },
            ));
        }
    }
    assert!(
        cramped.is_empty(),
        "the review's group headings are too close to their rows:\n{}",
        cramped.join("\n")
    );
}

/// The words of the headings the details' Automations page draws now, with the box
/// each is drawn in: everything a section's or a kind group's heading says
/// inside the control that opens and closes it.
fn flows_tab_headings(elements: &[ElementInfo]) -> Vec<(String, [f32; 4])> {
    let heads: Vec<usize> = elements
        .iter()
        .enumerate()
        .filter(|(_, e)| {
            shows(e)
                && e.key.as_deref().is_some_and(|key| {
                    (key.starts_with("persona-config-flows-section-")
                        || key.starts_with("persona-config-flows-group-"))
                        && key.ends_with("-press")
                })
        })
        .map(|(at, _)| at)
        .collect();
    elements
        .iter()
        .enumerate()
        .filter(|(at, e)| shows(e) && ancestors(elements, *at).iter().any(|up| heads.contains(up)))
        .filter_map(|(_, e)| Some((e.text.clone()?, text_box(e)?)))
        .filter(|(words, _)| !words.trim().is_empty())
        // As a touch names its words: their first 48 characters.
        .map(|(words, at)| (words.chars().take(48).collect(), at))
        .collect()
}

/// the details' Automations page draws its section headings ("Active for …",
/// "Paused", "Needs attention", "Available to …", "Other choices",
/// "Unavailable") and Available's group headings ("Automatic", "On
/// demand") as buttons that open and close, which a screen reader doesn't
/// call headings, so the check above doesn't tell them by their role. Here
/// they are told by the control they stand in, and keep the same room from
/// the rows under and over them in the tab's scenes at both reference
/// sizes, scrolled from the list's top to its end.
#[test]
fn the_flows_tabs_headings_keep_clear_of_their_rows() {
    use alfonso_core::panes::persona_config::Tab;

    let mut cramped = Vec::new();
    let mut seen = std::collections::BTreeSet::new();
    for name in [
        "persona-config-flows-copies",
        "persona-config-flows-opened",
        "persona-config-flow-groups",
    ] {
        for size in [(1728., 1080.), (1280., 800.)] {
            let mut rt = scene(name, size, None);
            let panel = crate::dialog::persona_config::list_key(Tab::Flows);
            for _ in 0..8 {
                let headings = flows_tab_headings(&rt.elements());
                cramped.extend(cramped_headings(
                    &rt,
                    size,
                    &format!("{name} at {size:?}"),
                    |touch| {
                        headings
                            .iter()
                            .any(|(words, at)| *words == touch.words && *at == touch.words_box)
                    },
                ));
                seen.extend(headings.into_iter().map(|(words, _)| words));
                let Some([x, y, w, h]) = super::rect_of(&rt, &panel) else {
                    break;
                };
                rt.wheel(x + w / 2., y + h / 2., -h * 0.8);
                settle(&mut rt, 3);
            }
        }
    }
    for words in [
        "Paused",
        "Needs attention",
        "Other choices",
        "Unavailable",
        "Automatic",
        "On demand",
        "Other",
    ] {
        assert!(
            seen.contains(words),
            "no {words:?} heading was measured: {seen:?}"
        );
    }
    for start in ["Active for ", "Available to "] {
        assert!(
            seen.iter().any(|words| words.starts_with(start)),
            "no {start:?} heading was measured: {seen:?}"
        );
    }
    cramped.sort();
    cramped.dedup();
    assert!(
        cramped.is_empty(),
        "the Flows tab's headings too close to their rows:\n{}",
        cramped.join("\n")
    );
}

/// The Catalog's tool area heading keeps the same room from the rows under it in
/// each tool scene, at two window sizes, with the side scrolled to show the tools.
#[test]
fn the_tool_area_heading_keeps_clear_of_its_rows_at_its_picture_sizes() {
    use crate::panes::catalog::tools_reach_tests::{SIZES, names, scene, tools_at_top};

    const HEADING: &str = "Tools on this computer";
    let mut cramped = Vec::new();
    for name in names() {
        for size in SIZES {
            let (mut rt, pane) = scene(name, size);
            tools_at_top(&mut rt, pane);
            let seen = rt.elements().into_iter().any(|e| {
                shows(&e) && e.text.as_deref() == Some(HEADING) && e.visible[3] >= e.rect[3] - 0.5
            });
            assert!(seen, "{name} at {size:?} shows the tool area's heading");
            cramped.extend(cramped_headings(
                &rt,
                size,
                &format!("{name} at {size:?}"),
                |touch| touch.heading && touch.words == HEADING,
            ));
        }
    }
    assert!(
        cramped.is_empty(),
        "the tool area's heading is too close to its rows:\n{}",
        cramped.join("\n")
    );
}

/// Writes every touch in every scene, at both reference sizes, to the file
/// `NOTHING_TOUCHES_OUT` names: a survey to look through, not a check.
#[test]
#[ignore = "a survey of every scene, run by hand"]
fn survey_every_scene() {
    use std::fmt::Write as _;
    let Ok(out) = std::env::var("NOTHING_TOUCHES_OUT") else {
        return;
    };
    let shards: usize = std::env::var("NOTHING_TOUCHES_SHARDS")
        .ok()
        .and_then(|n| n.parse().ok())
        .unwrap_or(8);
    let names: Vec<&'static str> = crate::scene_table::picture_scenes()
        .iter()
        .map(|(name, _)| *name)
        .filter(|name| {
            std::env::var("NOTHING_TOUCHES_SCENES")
                .map_or(true, |only| only.split(',').any(|one| one == *name))
        })
        .collect();
    let report = std::thread::scope(|scope| {
        let handles: Vec<_> = (0..shards)
            .map(|shard| {
                let names = &names;
                std::thread::Builder::new()
                    .stack_size(256 << 20)
                    .spawn_scoped(scope, move || {
                        let mut lines = String::new();
                        for name in names.iter().skip(shard).step_by(shards) {
                            for size in [(1728., 1080.), (1280., 800.)] {
                                let found = std::panic::catch_unwind(|| {
                                    let rt = scene(name, size, None);
                                    touches(&rt.elements(), size, 8., 2.)
                                });
                                let Ok(found) = found else {
                                    let _ = writeln!(lines, "{}x{}\t{name}\tPANIC", size.0, size.1);
                                    continue;
                                };
                                for t in found {
                                    let _ = writeln!(
                                        lines,
                                        "{}x{}\t{name}\t{:?}\t{:.1}\t{:?}\t{}/{}\t{}\t{}\t{}\t{}\t{:?}\t{:?}",
                                        size.0,
                                        size.1,
                                        t.side,
                                        t.gap,
                                        t.other,
                                        t.heading,
                                        t.size,
                                        t.words.replace(['\t', '\n'], " "),
                                        t.other_role,
                                        t.words_path,
                                        t.other_path,
                                        t.words_box,
                                        t.other_box,
                                    );
                                }
                            }
                        }
                        lines
                    })
                    .expect("a survey thread starts")
            })
            .collect();
        handles
            .into_iter()
            .map(|h| h.join().unwrap_or_default())
            .collect::<String>()
    });
    std::fs::write(out, report).expect("the survey is written");
}

/// The Runs tab's pictures: each of its states and the made-up cases of its
/// figures. Explore is left out: it shows Explore's own table, which Runs only adds
/// Show runs to.
fn runs_scenes() -> Vec<&'static str> {
    crate::analytics_scenes::RUNS_STATES
        .iter()
        .map(|(_, scene)| *scene)
        .filter(|scene| *scene != "runs-state-explore")
        .chain([
            "pane-analytics-runs-amounts",
            "pane-analytics-runs-coverage",
            "pane-analytics-runs-cache",
        ])
        .collect()
}

/// Whether `touch` breaks the rule in DESIGN.md for words in Runs: at
/// least `CLEAR` from a box above or below them, half that from one beside
/// them, and inside the box they sit in. Half a point covers words centred
/// in a box of whole points, as for group headings. A mark no bigger than
/// a status dot stands in a line of words, not as a box beside them. The
/// window's key bar is not part of Runs, and its own rules hold it.
fn breaks_the_runs_rule(touch: &Touch) -> bool {
    let [_, _, w, h] = touch.other_box;
    if touch.words_path.starts_with("status/") || (w <= S6 + 1. && h <= S6 + 1.) {
        return false;
    }
    let least = match touch.side {
        Side::Above | Side::Below => CLEAR,
        Side::Left | Side::Right => CLEAR / 2.,
        _ => 0.,
    };
    touch.gap < least - 0.5
}

/// Words in every Runs picture keep clear of what stands beside them, at three
/// window sizes, by [`breaks_the_runs_rule`].
#[test]
fn runs_words_keep_clear_of_what_stands_beside_them() {
    let mut found = Vec::new();
    for name in runs_scenes() {
        for size in super::runs_frames::SIZES {
            let rt = scene(name, size, None);
            for touch in touches(&rt.elements(), size, CLEAR, 0.) {
                if breaks_the_runs_rule(&touch) {
                    found.push(format!(
                        "{name} at {size:?}: {:?} is {:.2} pt from a {:?} {:?} it ({})",
                        touch.words, touch.gap, touch.other, touch.side, touch.other_path
                    ));
                }
            }
        }
    }
    assert!(
        found.is_empty(),
        "{} words too close to what stands beside them:\n{}",
        found.len(),
        found.join("\n")
    );
}
