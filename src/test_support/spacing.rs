//! Measure paint, not the invisible flex wrappers that position it.

use rune::{Color, ElementInfo, FlexDirection, Runtime};

use super::touches::{overlap, shows, tail, text_box};
use super::{settle, window_of};
use crate::state::App;
use crate::ui::scale::*;

#[cfg(test)]
tests_in! { spacing: mod tests; }

type Rect = [f32; 4];
/// Top, right, bottom, left, in window points.
type Edges = [f32; 4];
const ROUNDING: f32 = 0.25;

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum Kind {
    Surface,
    Viewport,
    Row,
    Button,
    Chip,
    Badge,
    Tab,
    Input,
    Cell,
    CodeMark,
    Avatar,
    Divider,
    Track,
    Frame,
}

impl Kind {
    fn limits(self) -> (f32, f32) {
        // The small sizes come from the scale's compact controls; their
        // face can be shorter than a card's padding and line together.
        match self {
            Self::Button => (S4, S4),
            Self::Chip => (FLOW_CHIP_PAD_Y, S4),
            Self::Badge => ((KEY_CAP - KEY_CAP_TEXT.line_px()) / 2., CARD_MARK_INSET),
            Self::Tab => (S2, S6),
            Self::Input => (S4, S6),
            Self::Cell => (S4, S6),
            Self::CodeMark => ((KEY_CAP - CODE_SMALL.line_px()) / 2., S2),
            Self::Avatar | Self::Divider | Self::Track | Self::Frame => (0., 0.),
            Self::Surface | Self::Viewport | Self::Row => (S8, S10),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum Rule {
    Cramped,
    Uneven,
    RowAgainstRow,
    Touching,
}

#[derive(Debug)]
pub struct Finding {
    pub rule: Rule,
    pub kind: Kind,
    pub element: usize,
    pub other: Option<usize>,
    /// Directions that failed, in the same order as the room.
    pub sides: [bool; 4],
    pub room: Edges,
    /// External clearance on the indicated side, for a touching pair.
    pub gap: Option<f32>,
}

pub struct Survey {
    pub boxes: Vec<BoxRoom>,
    pub findings: Vec<Finding>,
}

pub struct BoxRoom {
    pub element: usize,
    pub kind: Kind,
    pub room: Edges,
    pub against: [Option<usize>; 4],
}

pub fn scene_light(draw: fn(&mut App), size: (f32, f32), frames: usize) -> Runtime<App> {
    let mut rt = window_of(size);
    rt.update(|s, _| {
        draw(s);
        s.pick_theme(alfonso_core::appearance::Theme::Light);
    });
    settle(&mut rt, frames);
    rt
}

pub fn describe(e: &ElementInfo) -> String {
    let words: String = e
        .text
        .as_deref()
        .or(e.label.as_deref())
        .unwrap_or_default()
        .chars()
        .take(64)
        .collect();
    format!("{} {} {words:?}", e.role, tail(&e.path))
}

fn ends([x, y, w, h]: Rect) -> [f32; 4] {
    [x, y, x + w, y + h]
}

fn inside(outer: Rect, inner: Rect) -> Edges {
    let [l, t, r, b] = ends(outer);
    let [il, it, ir, ib] = ends(inner);
    [it - t, r - ir, b - ib, il - l]
}

fn intersect(a: Rect, other: Rect) -> Option<Rect> {
    let [l, t, r, b] = ends(a);
    let [il, it, ir, ib] = ends(other);
    let w = overlap(l, r, il, ir);
    let h = overlap(t, b, it, ib);
    (w > 0. && h > 0.).then_some([l.max(il), t.max(it), w, h])
}

fn paint_over(front: Color, back: Color) -> Color {
    let a = front.a + back.a * (1. - front.a);
    let blend = |f, b| (f * front.a + b * back.a * (1. - front.a)) / a;
    Color {
        r: blend(front.r, back.r),
        g: blend(front.g, back.g),
        b: blend(front.b, back.b),
        a,
    }
}

fn kind_of(e: &ElementInfo) -> Kind {
    let [_, _, w, h] = e.rect;
    let round = e.radius;
    if w <= S4 + ROUNDING || h <= S4 + ROUNDING {
        return Kind::Divider;
    }
    match e.role {
        "textbox" | "searchbox" | "combobox" | "spinbutton" => Kind::Input,
        "dialog" | "alertdialog" | "window" => Kind::Frame,
        "row" => Kind::Cell,
        "listitem" | "treeitem" => Kind::Row,
        "cell" | "gridcell" | "columnheader" | "rowheader" => Kind::Cell,
        "tab" => Kind::Tab,
        "switch" | "progressbar" | "slider" | "scrollbar" | "radiogroup" | "tablist" => Kind::Track,
        "option" | "menuitem" if h > CONTROL_LARGE => Kind::Row,
        "button" | "option" | "menuitem" | "radio" | "checkbox" | "link"
            if h <= CONTROL_FIELD + ROUNDING =>
        {
            Kind::Button
        }
        _ if e.scroll_axes.into_iter().any(|axis| axis) => Kind::Viewport,
        _ if (w - h).abs() <= ROUNDING && round >= w / 2. && w <= PACKAGE_LOGO => Kind::Avatar,
        _ if h <= KEY_CAP
            && e.text_style
                .as_ref()
                .and_then(|s| s.family.as_deref())
                .is_some_and(|s| s.contains("Mono")) =>
        {
            Kind::CodeMark
        }
        _ if h <= KEY_CAP + ROUNDING && round > 0. => Kind::Badge,
        _ if h <= CONTROL_REGULAR + ROUNDING && round >= RADIUS_CHIP => Kind::Chip,
        _ => Kind::Surface,
    }
}

#[derive(Clone, Copy)]
struct Ink {
    at: usize,
    rect: Rect,
    surface: bool,
}

fn is_row(e: &ElementInfo) -> bool {
    matches!(e.role, "listitem" | "treeitem" | "option" | "menuitem")
}

pub fn measure(elements: &[ElementInfo], size: (f32, f32)) -> Survey {
    let screen = [0., 0., size.0, size.1];
    let mut boxes = Vec::new();
    let mut findings = Vec::new();
    let mut backdrops = Vec::with_capacity(elements.len());
    let mut owner = Vec::with_capacity(elements.len());
    let mut surfaces = Vec::with_capacity(elements.len());
    let mut ink = vec![Vec::new(); elements.len() + 1];
    let mut line_top = vec![f32::INFINITY; elements.len()];

    // Runtime lists parents before their children. Carry the visible surface
    // down through wrappers: the wrapper's bounds aren't ink of their own.
    for (at, e) in elements.iter().enumerate() {
        let parent_box = e.parent.and_then(|up| owner[up]);
        let backdrop = e.parent.map_or(Color::TRANSPARENT, |up| backdrops[up]);
        let seen = shows(e).then(|| intersect(e.visible, screen)).flatten();
        // A nearly transparent fill can affect pixel snapping without
        // introducing a visible edge.
        let fill = e.effective_fill.filter(|color| color.a > 1. / 255.);
        let ground = fill.map_or(backdrop, |fill| paint_over(fill, backdrop));
        let border = e.border_color.is_some_and(|c| c.a > 0.05);
        let surface = seen.is_some() && (ground != backdrop || border);
        backdrops.push(ground);
        owner.push(if surface { Some(at) } else { parent_box });
        surfaces.push(surface.then(|| {
            if e.parent.is_none()
                || (e.rect[2] >= size.0 - ROUNDING && e.rect[3] >= size.1 - ROUNDING)
            {
                Kind::Frame
            } else {
                kind_of(e)
            }
        }));
        let Some(seen) = seen else { continue };

        if surface {
            ink[parent_box.unwrap_or(elements.len())].push(Ink {
                at,
                rect: seen,
                surface: true,
            });
        }
        if let Some((line, rect)) = text_box(e).and_then(|line| {
            // Text can be wider than its layout element when it is ellipsized.
            intersect(line, seen).map(|rect| (line, rect))
        }) {
            ink[owner[at].unwrap_or(elements.len())].push(Ink {
                at,
                rect,
                surface: false,
            });
            let mut up = Some(at);
            while let Some(node) = up {
                if is_row(&elements[node]) && (rect[1] - line[1]).abs() <= ROUNDING {
                    line_top[node] = line_top[node].min(line[1]);
                    break;
                }
                up = elements[node].parent;
            }
        } else if !surface && matches!(e.role, "icon" | "img" | "image" | "svg") {
            ink[parent_box.unwrap_or(elements.len())].push(Ink {
                at,
                rect: seen,
                surface: false,
            });
        }
    }

    for (at, kind) in surfaces.iter().copied().enumerate() {
        if let Some(kind) = kind {
            let e = &elements[at];
            let mut bx = BoxRoom {
                element: at,
                kind,
                room: [f32::INFINITY; 4],
                against: [None; 4],
            };
            for item in &ink[at] {
                for (side, gap) in inside(e.rect, item.rect).into_iter().enumerate() {
                    if gap < bx.room[side] {
                        bx.room[side] = gap;
                        bx.against[side] = Some(item.at);
                    }
                }
            }
            boxes.push(bx);
        }
    }
    let mut rooms = vec![None; elements.len()];
    for (index, bx) in boxes.iter().enumerate() {
        rooms[bx.element] = Some(index);
        if bx.against[0].is_some() {
            check_room(elements, &surfaces, bx, screen, &mut findings);
        }
    }
    for siblings in &ink {
        check_neighbours(elements, &surfaces, siblings, &mut findings);
    }
    check_rows(elements, &line_top, &mut findings);
    for f in &mut findings {
        if matches!(f.rule, Rule::Touching | Rule::RowAgainstRow)
            && let Some(index) = rooms[f.element]
        {
            if f.rule == Rule::Touching {
                f.room = boxes[index].room;
            } else {
                f.room[1..].copy_from_slice(&boxes[index].room[1..]);
            }
        }
    }
    Survey { boxes, findings }
}

fn check_room(
    elements: &[ElementInfo],
    kinds: &[Option<Kind>],
    bx: &BoxRoom,
    screen: Rect,
    found: &mut Vec<Finding>,
) {
    let e = &elements[bx.element];
    let Some(visible) = intersect(e.visible, screen) else {
        return;
    };
    let clipped = inside(e.rect, visible);
    let [top, right, bottom, left] = bx.room;
    let (vertical, horizontal) = bx.kind.limits();
    let limits = [vertical, horizontal, vertical, horizontal];
    let room_is_real = |side: usize| {
        let axis = usize::from(side.is_multiple_of(2));
        clipped[side].abs() <= ROUNDING
            && !e.scroll_axes[axis]
            && bx.against[side].is_some_and(|at| {
                let ink = &elements[at];
                let delta = inside(ink.rect, ink.visible)[side];
                if delta.abs() > ROUNDING {
                    return false;
                }
                if kinds[at].is_some() && at != bx.element {
                    // A header or footer that spans the whole face and shares
                    // its edge is a piece of it, not a card packed against it.
                    let across = 3 - axis;
                    if (e.rect[across] - ink.rect[across]).abs() <= ROUNDING
                        && bx.room[side].abs() <= ROUNDING
                    {
                        return false;
                    }
                }
                let mut node = ink.parent;
                while let Some(up) = node.filter(|&up| up != bx.element) {
                    let wrapper = &elements[up];
                    if wrapper.scroll_axes[axis]
                        && (inside(wrapper.rect, ink.rect)[side] <= ROUNDING || bx.room[side] > S24)
                    {
                        return false;
                    }
                    node = wrapper.parent;
                }
                true
            })
    };
    let sides = std::array::from_fn(|side| {
        limits[side] > 0. && room_is_real(side) && bx.room[side] + ROUNDING < limits[side]
    });
    if sides.into_iter().any(|side| side) {
        found.push(Finding {
            rule: Rule::Cramped,
            kind: bx.kind,
            element: bx.element,
            other: None,
            sides,
            room: bx.room,
            gap: None,
        });
    }

    if matches!(
        bx.kind,
        Kind::Cell | Kind::Divider | Kind::Viewport | Kind::Track | Kind::Frame | Kind::Avatar
    ) {
        return;
    }
    // At a free end of a taller or wider container, unused space is not
    // padding. An uneven inset is a comparison between two close edges.
    let vertical = room_is_real(0)
        && room_is_real(2)
        && top.max(bottom) <= S24 + ROUNDING
        && (top - bottom).abs() > S4 + ROUNDING;
    let horizontal = room_is_real(1)
        && room_is_real(3)
        && left.max(right) <= S24 + ROUNDING
        && (left - right).abs() > S6 + ROUNDING;
    if vertical || horizontal {
        found.push(Finding {
            rule: Rule::Uneven,
            kind: bx.kind,
            element: bx.element,
            other: None,
            sides: [vertical, horizontal, vertical, horizontal],
            room: bx.room,
            gap: None,
        });
    }
}

fn neighbour_gap(a: Rect, b: Rect) -> Option<(usize, f32)> {
    let [l, t, r, btm] = ends(a);
    let [bl, bt, br, bb] = ends(b);
    let x = overlap(l, r, bl, br);
    let y = overlap(t, btm, bt, bb);
    if x > ROUNDING && y <= ROUNDING {
        if t < bt {
            Some((2, bt - btm))
        } else {
            Some((0, t - bb))
        }
    } else if y > ROUNDING && x <= ROUNDING {
        if l < bl {
            Some((1, bl - r))
        } else {
            Some((3, l - br))
        }
    } else {
        None
    }
}

fn check_neighbours(
    elements: &[ElementInfo],
    kinds: &[Option<Kind>],
    siblings: &[Ink],
    found: &mut Vec<Finding>,
) {
    for (i, a) in siblings.iter().enumerate().filter(|(_, ink)| ink.surface) {
        let kind = kinds[a.at].unwrap();
        let ea = &elements[a.at];
        let mark = |rect: Rect| rect[2].min(rect[3]) <= S8 + ROUNDING;
        if matches!(
            kind,
            Kind::Divider | Kind::Frame | Kind::Track | Kind::Avatar
        ) || mark(a.rect)
        {
            continue;
        }
        for (j, b) in siblings.iter().enumerate() {
            if a.at == b.at || (j <= i && b.surface) {
                continue;
            }
            let eb = &elements[b.at];
            let other = kinds[b.at];
            if matches!(
                other,
                Some(Kind::Divider | Kind::Frame | Kind::Track | Kind::Avatar)
            ) || (b.surface && mark(b.rect))
                || (!b.surface && eb.text.is_none())
            {
                // Rules separate adjoining faces; the visible space on the
                // face itself was measured against its own contents.
                continue;
            }
            if other == Some(kind) && matches!(kind, Kind::Row | Kind::Cell) {
                continue;
            }
            if ea.inert != eb.inert || inside(ea.rect, a.rect).into_iter().any(|d| d > ROUNDING) {
                continue;
            }
            if let Some((side, gap)) = neighbour_gap(a.rect, b.rect)
                && gap + ROUNDING < S4
            {
                let across = 2 + side % 2;
                if b.surface
                    && gap.abs() <= ROUNDING
                    && (a.rect[across] - b.rect[across]).abs() <= ROUNDING
                    && (ea.radius == 0. || eb.radius == 0.)
                {
                    // Straight, full-width pieces sharing a seam belong to
                    // one assembly, unlike two separate rounded cards.
                    continue;
                }
                let mut sides = [false; 4];
                sides[side] = true;
                found.push(Finding {
                    rule: Rule::Touching,
                    kind,
                    element: a.at,
                    other: Some(b.at),
                    sides,
                    room: [f32::INFINITY; 4],
                    gap: Some(gap),
                });
            }
        }
    }
}

fn check_rows(elements: &[ElementInfo], line_top: &[f32], found: &mut Vec<Finding>) {
    use std::collections::BTreeMap;

    let mut previous = BTreeMap::new();
    for (at, e) in elements.iter().enumerate() {
        let top = line_top[at] - e.rect[1];
        if !top.is_finite() || e.rect[1] < e.visible[1] - ROUNDING {
            continue;
        }
        let ltr = e.layout.as_ref().is_some_and(|layout| {
            matches!(
                layout.direction,
                FlexDirection::Row | FlexDirection::RowReverse
            )
        });
        let key = (e.parent, e.role, e.level, ltr);
        if let Some((earlier, previous_top)) = previous.insert(key, (at, top)) {
            let diff: f32 = top - previous_top;
            if diff.abs() > 2. * ROUNDING && e.rect[1] > elements[earlier].rect[1] + ROUNDING {
                found.push(Finding {
                    rule: Rule::RowAgainstRow,
                    kind: Kind::Row,
                    element: at,
                    other: Some(earlier),
                    sides: [true, false, false, false],
                    room: [top, f32::INFINITY, f32::INFINITY, f32::INFINITY],
                    gap: None,
                });
            }
        }
    }
}
