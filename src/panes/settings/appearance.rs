//! The Appearance page's local radio groups.

use alfonso_core::input::SendKey;
use alfonso_core::panes::settings as rules;
use alfonso_core::panes::settings::search::Control;
use rune::{Color, Cursor, El, Spring, Tx, col, el, row};

use super::{Edge, frame, line};
use crate::palette::{Palette, Theme};
use crate::state::{App, InWindow};
use crate::ui::scale::{RADIUS_CARD, S4, S6, S10, S12, S24, SETTINGS_ROW_MIN};
use crate::ui::{MEDIUM, REGULAR};

const THEME: &str = "theme-choices";
const ACCENT: &str = "accent-choices";

fn chip_key(group: &str, pane: u64, name: &str) -> String {
    format!("{group}-{pane}-{name}")
}

/// The key of the control on the page a search's match leads to: the
/// chip picked now in a radio group, or one of the Input section's
/// dropdowns.
pub(super) fn control_key(s: &App, pane: u64, control: Control) -> String {
    match control {
        Control::Theme => chip_key(THEME, pane, rules::theme_name(s.appearance.theme)),
        Control::Accent => chip_key(ACCENT, pane, rules::accent_name(s.appearance.accent)),
        Control::AppIcon => super::app_icon::tile_key(pane, s.appearance.icon.pick()),
        Control::Key(key) => super::input::control_key(
            pane,
            SendKey::ALL
                .iter()
                .position(|each| *each == key)
                .expect("every sending key has a row"),
        ),
        Control::Microphone => super::input::control_key(pane, super::input::MICROPHONE),
    }
}

/// Visit the selected radio in each group, then each of the Input
/// section's dropdowns, before continuing to the next pane.
pub(super) fn tab(s: &App, pane: u64, back: bool, tx: &mut Tx) -> bool {
    let home = crate::holder::pane_key(pane);
    let input = super::input::focused(pane, tx.focused());
    // Each stop's key, and whether the keyboard is at it now: on it, or on
    // another radio of its group.
    let mut stops = vec![
        (home.clone(), tx.focused() == Some(home.as_str())),
        (control_key(s, pane, Control::Theme), tx.focus_within(THEME)),
        (
            control_key(s, pane, Control::Accent),
            tx.focus_within(ACCENT),
        ),
    ];
    if s.panes.settings.icon_offered {
        stops.push((
            control_key(s, pane, Control::AppIcon),
            tx.focus_within(&super::app_icon::group_key(pane)),
        ));
    }
    stops.extend(
        (0..super::input::CONTROLS)
            .map(|at| (super::input::control_key(pane, at), input == Some(at))),
    );
    let next = stops
        .iter()
        .position(|(_, here)| *here)
        .and_then(|at| {
            if back {
                at.checked_sub(1)
            } else {
                Some(at + 1)
            }
        })
        .and_then(|at| stops.get(at));
    let Some((key, _)) = next else {
        return false;
    };
    crate::ui::focus(tx, key.clone());
    true
}

fn choices<T: Copy + PartialEq + 'static, const N: usize>(
    p: &Palette,
    pane: u64,
    group: &'static str,
    options: [T; N],
    selected: T,
    draw: impl Fn(T) -> (&'static str, El),
    pick: fn(&mut App, T),
) -> El {
    let (label, description) = words(group);
    let mut group_row = row()
        .key(group)
        .role("radiogroup")
        .label_static(label)
        .focus_group()
        .flex_wrap()
        .min_w(0.)
        .gap(S6)
        .center_y();
    if let Some(description) = description {
        group_row = group_row.description_static(description);
    }
    if group == THEME {
        group_row = group_row.on_focus_within_change(|s: &mut App, focused, _| {
            if s.panes.settings.theme_focused != focused {
                s.panes.settings.theme_focused = focused;
            }
        });
    }
    group_row.children(options.into_iter().enumerate().map(|(index, option)| {
        let (name, swatch) = draw(option);
        let picked = selected == option;
        row()
            .key(chip_key(group, pane, name))
            .role("radio")
            .label_static(name)
            .position_in_set(index + 1, N)
            .checked(picked)
            .focusable(true)
            .focus_selected(picked)
            .keyboard_focus_only()
            .press_on_return()
            .cursor(Cursor::Pointer)
            .center_y()
            .gap(S6)
            .pl(S6)
            .pr(S10)
            .py(5.)
            .radius(8.)
            .fill(if picked { p.sheet_3 } else { p.sheet })
            .hover_fill(p.sheet_2)
            .border(1., if picked { p.picked_rule } else { p.rule })
            .border_layout()
            .child(swatch.a11y_hidden())
            .child(
                line(name, 13., if picked { MEDIUM } else { REGULAR }, p.ink)
                    .nowrap()
                    .a11y_hidden(),
            )
            .on_press(move |s: &mut App, tx: &mut Tx| {
                pick(s, option);
                tx.color_motion(Spring::NONE);
                // A pointer press returns to the pane. Arrow selection must
                // leave the keyboard in its radio group.
                if tx.press_point().is_some() {
                    crate::ui::focus(tx, crate::holder::pane_key(pane));
                }
            })
    }))
}

fn words(group: &str) -> (&'static str, Option<&'static str>) {
    if group == THEME {
        (rules::THEME_LABEL, None)
    } else {
        (rules::ACCENT_LABEL, Some(rules::ACCENT_DESCRIPTION))
    }
}

fn card(s: &InWindow, pane: u64, width: f32, group: &str, swatches: El) -> El {
    let p = &s.palette;
    let (label, description) = words(group);
    let name = col()
        .min_w(0.)
        .shrink()
        .child(line(label, 14., MEDIUM, p.ink))
        .children(
            description.map(|word| line(word, 12., REGULAR, p.ink_3).min_w(0.).wrap_anywhere()),
        );
    // Leave a readable column of words beside the chips. Below that width
    // the chips get the full line below, where they can wrap independently.
    let content = if width < 500. {
        col().child(name).child(swatches)
    } else {
        row().center_y().child(name.grow(1.)).child(swatches)
    };
    let accent = group == ACCENT;
    // The accent row reports itself selected whenever the pane holds the
    // keyboard, and draws its wash only while keys led.
    let selected = accent
        && crate::panes::holds_keyboard(s, pane)
        && !s.panes.settings.theme_focused
        && !s.panes.settings.icon_focused;
    let reached = selected && crate::panes::shows_ring(s, pane);
    // A row's room, and its least height.
    let (across, down) = super::row_room(pane);
    let card = content
        .key(if accent {
            "settings-accent"
        } else {
            "settings-theme"
        })
        .w_full()
        .min_w(0.)
        .min_h(SETTINGS_ROW_MIN)
        .gap(S12)
        .motion(Spring::NONE)
        .px(across)
        .py(down)
        // A row at rest has no fill: a square one would paint over the
        // card's rounded corners.
        .radius(RADIUS_CARD)
        .fill(if reached {
            p.sheet_3
        } else {
            Color::TRANSPARENT
        })
        .focus_selected(selected);
    if accent {
        card.focus_ring_for(crate::holder::pane_key(pane), 2., 2., p.control_ring)
            .focus_ring_radius(8.)
    } else {
        card
    }
}

pub(super) fn page(s: &InWindow, pane: u64, width: f32) -> El {
    let p = &s.palette;
    let theme = choices(
        p,
        pane,
        THEME,
        rules::THEMES,
        s.appearance.theme,
        |theme| {
            // A dot filled with the theme's background colour, shaped like
            // the accent dots. A light background needs an edge to show on a
            // light chip.
            let colours = Palette::of(&Theme::from_choice(theme));
            let swatch = el()
                .size(14., 14.)
                .radius(7.)
                .fill(colours.paper)
                .border(1., p.ink_4)
                .border_layout();
            (rules::theme_name(theme), swatch)
        },
        App::pick_theme,
    );
    let accent = choices(
        p,
        pane,
        ACCENT,
        rules::ACCENTS,
        s.appearance.accent,
        |accent| {
            let swatch = el().size(14., 14.).radius(7.).fill(p.accent_swatch(accent));
            (rules::accent_name(accent), swatch)
        },
        App::pick_accent,
    );
    let icon = s
        .panes
        .settings
        .icon_offered
        .then(|| super::app_icon::card(s, pane));
    let rows = 2 + usize::from(icon.is_some());
    col()
        .w_full()
        .min_w(0.)
        .gap(S4)
        .child(
            line(rules::APPEARANCE_CAPTION, 12., REGULAR, p.ink_3)
                .min_w(0.)
                .wrap_anywhere(),
        )
        .child(
            col()
                .w_full()
                .min_w(0.)
                .pt(S24)
                .child(frame(
                    card(s, pane, width, THEME, theme),
                    Edge::at(0, rows),
                    p,
                ))
                .child(frame(
                    card(s, pane, width, ACCENT, accent),
                    Edge::at(1, rows),
                    p,
                ))
                .children(icon.map(|card| frame(card, Edge::at(2, rows), p))),
        )
        .child(super::input::section(s, pane, width))
}
