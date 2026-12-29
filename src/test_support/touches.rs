//! Nothing touches: words keep clear of the next thing drawn beside them, a
//! row's fill, a card's edge, a divider or a control, as `DESIGN.md` asks.
//! These tests draw scenes with no screen and measure the gaps between the
//! boxes Rune laid out, so a heading that sits flush on the first row under
//! it fails here instead of in a picture someone has to look at.

use rune::{ElementInfo, Runtime};

use super::{settle, window_of};
use crate::state::App;
use crate::ui::scale::{GROUP_ABOVE, GROUP_BELOW};

/// What words came too close to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Other {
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
pub enum Side {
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
pub struct Touch {
    pub words: String,
    /// The words' type size.
    pub size: f32,
    pub words_path: String,
    /// Whether the words are a group heading's: a heading's, or a caption's.
    pub heading: bool,
    pub other: Other,
    pub other_role: &'static str,
    pub other_path: String,
    pub side: Side,
    pub gap: f32,
    /// Where the words are drawn, and the box they come close to.
    pub words_box: [f32; 4],
    pub other_box: [f32; 4],
}

pub(crate) fn shows(e: &ElementInfo) -> bool {
    !e.exiting && e.opacity > 0.05 && e.layer_opacity > 0.05 && e.rect[2] > 0. && e.rect[3] > 0.
}

/// The box the words themselves take: inside the element's padding, as
/// wide and tall as the laid-out text.
pub(crate) fn text_box(e: &ElementInfo) -> Option<[f32; 4]> {
    let [w, h] = e.text_size?;
    let text = e.text.as_deref()?;
    if text.trim().is_empty() || w <= 0. || h <= 0. {
        return None;
    }
    let [l, t, _, _] = e.inset;
    Some([e.rect[0] + l, e.rect[1] + t, w, h])
}

pub(crate) fn other_kind(e: &ElementInfo) -> Option<Other> {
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

pub(crate) fn ancestors(elements: &[ElementInfo], at: usize) -> Vec<usize> {
    let mut chain = Vec::new();
    let mut next = elements[at].parent;
    while let Some(up) = next {
        chain.push(up);
        next = elements[up].parent;
    }
    chain
}

pub(crate) fn tail(path: &str) -> String {
    let parts: Vec<&str> = path.split('/').filter(|p| !p.starts_with('#')).collect();
    parts[parts.len().saturating_sub(3)..].join("/")
}

pub(crate) fn overlap(a0: f32, a1: f32, b0: f32, b1: f32) -> f32 {
    a1.min(b1) - a0.max(b0)
}

/// Every place in `elements` where words come closer than `clear` points
/// to a box beside them, or closer than `inside` points to an inside edge
/// of the card or row they sit in. `window` is the window's size, so that
/// two boxes whose nearest shared box is the whole window, a pane's words
/// under a dialog for one, are not compared.
pub fn touches(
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
pub fn scene(name: &str, size: (f32, f32), shown: Option<&str>) -> Runtime<App> {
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

/// Where a group heading in the window `rt`, `size` points big, comes
/// closer to a row under or over it than the rule allows, one line each
/// beginning with `at`. Only the words of a touch `counts` accepts count.
pub fn cramped_headings(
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
