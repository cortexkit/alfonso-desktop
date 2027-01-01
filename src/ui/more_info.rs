//! A question mark that holds the longer explanation of a setting.

use std::time::Duration;

use rune::{Cursor, Cx, El, PointerEvent, Tx, col, el, row, text};
use rune_kit::headless::{FloatingPlacement, HoverCard, Placement, hover_card_key};

use super::scale::{
    CONTROL_SMALL, MORE_INFO_ICON, MORE_INFO_INSET, MORE_INFO_TEXT, MORE_INFO_WIDTH, RADIUS_PANEL,
    S2, S6, S8, S12,
};
use crate::icons::CIRCLE_QUESTION_MARK;
use crate::state::{App, InWindow};

const REST: Duration = Duration::from_millis(250);
// Let the pointer cross the gap from the sign to the card without dismissing it.
const CROSS: Duration = Duration::from_millis(200);

#[derive(Clone, PartialEq, Eq)]
pub struct Info {
    pub id: String,
    pub label: &'static str,
    pub paragraphs: Vec<String>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Hovered,
    Pinned,
    Dismissed,
}

#[derive(Clone, PartialEq, Eq)]
struct Held {
    info: Info,
    mode: Mode,
    visit: u64,
}

#[derive(Default)]
pub(crate) struct Window(Option<Held>);

/// Opens a panel in a sample window without sending or saving anything.
pub fn picture(s: &mut App, info: Info) {
    let window = s.windows.scene_mut();
    window.more_info.0 = Some(Held {
        info,
        mode: Mode::Pinned,
        visit: window.departures,
    });
}

impl Info {
    pub fn title_key(&self) -> String {
        format!("{}-title", self.id)
    }

    pub fn line_key(&self) -> String {
        format!("{}-line", self.id)
    }

    pub fn control_key(&self) -> String {
        format!("{}-control", self.id)
    }

    pub fn sign_key(&self) -> String {
        format!("{}-sign", self.id)
    }

    pub fn panel_key(&self) -> String {
        hover_card_key(&self.id)
    }

    /// The title sets the row height. The sign's hit room is centred over it.
    pub fn heading(&self, s: &InWindow, title: El) -> El {
        self.heading_at(s, title, None)
    }

    /// A summary without a heading keeps the sign alongside its first line.
    pub fn summary(&self, s: &InWindow, line: El, line_height: f32) -> El {
        self.heading_at(s, line, Some(line_height))
    }

    fn heading_at(&self, s: &InWindow, title: El, line_height: Option<f32>) -> El {
        let hit_room = self.sign(s).absolute(0., -CONTROL_SMALL / 2.);
        let glyph_inset = (CONTROL_SMALL - MORE_INFO_ICON) / 2.;
        let sign = el()
            .w(CONTROL_SMALL)
            .h(0.)
            .mt(line_height.unwrap_or(0.) / 2.)
            .child(hit_room);
        let heading = row()
            .min_w(0.)
            .gap(S6 - glyph_inset)
            .child(title.key(self.title_key()).min_w(0.).shrink())
            .child(sign);
        if line_height.is_some() {
            heading.items_start()
        } else {
            heading.center_y()
        }
    }

    /// The sign on its own, for a control drawn beside a pressable tile.
    pub fn sign(&self, s: &InWindow) -> El {
        let p = &s.palette;
        let open = shown(s).is_some_and(|held| held.info == *self);
        let face = row()
            .key(self.sign_key())
            .size(CONTROL_SMALL, CONTROL_SMALL)
            .justify_center()
            .center_y()
            .cursor(Cursor::Pointer)
            .role("button")
            .label(self.label)
            .expanded(open)
            .focusable(true)
            .focus_on_press()
            .hover_group_pointer()
            .child(
                super::icon(&CIRCLE_QUESTION_MARK, MORE_INFO_ICON, p.ink_3)
                    .group_color(p.ink)
                    .a11y_hidden(),
            );
        let face = if open {
            face.description(self.paragraphs.join(" "))
        } else {
            face
        };
        let info = self.clone();
        let face = super::pressable(face, move |s, tx| toggle(s, tx, &info));
        let info = self.clone();
        let face = face
            .hover_delays(REST, CROSS)
            .on_hover_change(move |s, inside, tx| around_sign(s, tx, &info, inside));
        let info = self.clone();
        row()
            .size(CONTROL_SMALL, CONTROL_SMALL)
            // A press can cancel an enter before the delay ends. In that case
            // the sign gets no delayed leave, but its wrapper still hears it.
            .on_hover_change(move |s, inside, tx| {
                if !inside && mode(s, tx, &info) == Some(Mode::Dismissed) {
                    set(s, tx, &info, None);
                } else {
                    tx.live_only();
                }
            })
            .child(face)
    }
}

fn shown<'a>(s: &'a InWindow) -> Option<&'a Held> {
    let window = s.window();
    window
        .more_info
        .0
        .as_ref()
        .filter(|held| held.visit == window.departures && held.mode != Mode::Dismissed)
}

fn set(s: &mut App, tx: &mut Tx, info: &Info, mode: Option<Mode>) {
    let Some(window) = s.windows.live_mut(tx.window_key()) else {
        return;
    };
    let next = mode.map(|mode| Held {
        info: info.clone(),
        mode,
        visit: window.departures,
    });
    if window.more_info.0 != next {
        window.more_info.0 = next;
    } else {
        tx.live_only();
    }
}

fn mode(s: &App, tx: &Tx, info: &Info) -> Option<Mode> {
    let window = s.windows.get(tx.window_key());
    let held = window.more_info.0.as_ref()?;
    (held.visit == window.departures && held.info == *info).then_some(held.mode)
}

fn dismiss(s: &mut App, tx: &mut Tx, info: &Info) {
    // Escape or a second press should not reopen the card under a resting pointer.
    let next = tx.is_hovered(&info.sign_key()).then_some(Mode::Dismissed);
    set(s, tx, info, next);
}

fn toggle(s: &mut App, tx: &mut Tx, info: &Info) {
    if mode(s, tx, info) == Some(Mode::Pinned) {
        dismiss(s, tx, info);
    } else {
        set(s, tx, info, Some(Mode::Pinned));
    }
}

fn around_sign(s: &mut App, tx: &mut Tx, info: &Info, inside: bool) {
    if inside {
        let window = s.windows.get(tx.window_key());
        let keep = window.more_info.0.as_ref().is_some_and(|held| {
            held.visit == window.departures && (held.mode == Mode::Pinned || held.info == *info)
        });
        if !keep {
            set(s, tx, info, Some(Mode::Hovered));
            return;
        }
    } else {
        away(s, tx, info);
        return;
    }
    tx.live_only();
}

fn away(s: &mut App, tx: &mut Tx, info: &Info) {
    if mode(s, tx, info) == Some(Mode::Hovered)
        && !tx.is_hovered(&info.sign_key())
        && !tx.is_hovered(&info.panel_key())
    {
        set(s, tx, info, None);
    } else {
        tx.live_only();
    }
}

fn right([x, _, w, _]: [f32; 4]) -> f32 {
    x + w
}

fn bottom([_, y, _, h]: [f32; 4]) -> f32 {
    y + h
}

fn contains(rect: [f32; 4], at: PointerEvent) -> bool {
    (rect[0]..=right(rect)).contains(&at.window_x)
        && (rect[1]..=bottom(rect)).contains(&at.window_y)
}

pub(crate) fn draw(s: &InWindow, cx: &Cx<App>, layer: &mut Vec<El>) {
    let Some(held) = shown(s) else { return };
    let info = &held.info;
    // The card is in the window layer, outside the scrolling settings page.
    let (Some(sign), Some(title), Some(line)) = (
        cx.window_layout(&info.sign_key()),
        cx.window_layout(&info.title_key()),
        cx.window_layout(&info.line_key()),
    ) else {
        return;
    };
    let (win_w, win_h) = cx.window_size();
    if sign[1] < 0. || bottom(sign) > win_h {
        return;
    }
    let right_limit = cx
        .window_layout(&info.control_key())
        .map_or(win_w, |control| control[0])
        .min(win_w - S8);
    let edge = right(sign).max(right(line));
    let (placement, anchor_rect) = if edge + S8 + MORE_INFO_WIDTH <= right_limit {
        (
            Placement::RightStart,
            [edge, (title[1] - S8).max(S8), S2, S2],
        )
    } else {
        // Give the existing hover card both edges of the text: it can flip above
        // the title, not into it, if the space below the summary is too short.
        (
            Placement::BottomStart,
            [sign[0], title[1], S2, bottom(line) - title[1]],
        )
    };
    let pinned = held.mode == Mode::Pinned;
    let copy =
        col()
            .w_full()
            .px(MORE_INFO_INSET)
            .py(S12)
            .gap(S8)
            .children(info.paragraphs.iter().map(|words| {
                text(words.clone())
                    .font(MORE_INFO_TEXT)
                    .color(s.palette.ink)
                    .w_full()
                    .min_w(0.)
                    .wrap()
                    .wrap_anywhere()
                    .selectable(pinned)
            }));
    let outside = info.clone();
    let surface = col()
        .w(MORE_INFO_WIDTH.min((win_w - 2. * S8).max(0.)))
        .min_h(0.)
        .shrink()
        .hover_delays(Duration::ZERO, CROSS)
        .on_any_press(move |s, _, at, tx| {
            let in_panel = (0. ..=at.w).contains(&at.x) && (0. ..=at.h).contains(&at.y);
            if !in_panel && !contains(sign, at) {
                dismiss(s, tx, &outside);
            } else {
                tx.live_only();
            }
        })
        .child(rune_kit::popover::fit_scroll(copy));
    let leave = info.clone();
    let escape = info.clone();
    let anchor = HoverCard::new(info.id.as_str())
        .open(true)
        .role("note")
        .floating(FloatingPlacement::new(placement).gap(S6).margin(S8))
        .on_hover_tx(move |s, inside, tx| {
            if inside {
                tx.live_only();
            } else {
                away(s, tx, &leave);
            }
        })
        .on_escape(move |s, tx| dismiss(s, tx, &escape))
        .content(super::floating(surface, &s.palette, RADIUS_PANEL))
        .build(layer);
    layer.push(
        anchor
            .absolute(anchor_rect[0], anchor_rect[1])
            .size(anchor_rect[2], anchor_rect[3])
            .a11y_hidden(),
    );
}
