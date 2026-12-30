//! Other devices below this computer's own approvals switch.

use std::{collections::HashMap, rc::Rc};

use alfonso_core::panes::computers::{
    LOCAL_ROW,
    approvers::{self as words, Kind, Press, Row},
};
use rune::{El, GrowthSpec, Tx, col, row};

use super::approvals::styled;
use crate::shown::Shown;
use crate::source::approvers;
use crate::state::{App, InWindow, WindowId};
use crate::ui::{
    action::{self, Size, Weight},
    icon,
    scale::{COMPUTER_NAME, LABEL, S4, S6, S8, S10, S12, TEXT},
};
use crate::views::Component;

pub(crate) mod scenes;

#[derive(Default)]
pub(super) struct Visits(HashMap<(WindowId, u64), bool>);

pub(super) fn poll(s: &mut App) {
    let mut visible = HashMap::new();
    for window in s.windows.ids() {
        let held = s.windows.get(window);
        if !held.on_screen || held.gate.looks_only() {
            continue;
        }
        for (pane, component) in s.shown_panes(window) {
            if component == Component::Computers
                && super::visible_open(s, window, pane) == Some(LOCAL_ROW)
            {
                visible.insert((window, pane), *held.window_active);
            }
        }
    }
    let was = &mut Shown::quiet(&mut s.panes.computers).approver_visits.0;
    let refresh = visible
        .iter()
        .any(|(place, active)| was.get(place).is_none_or(|before| *active && !*before));
    let wanted = !visible.is_empty();
    *was = visible;
    if refresh {
        approvers::request(s);
    }
    approvers::poll(s, wanted);
}

pub(super) fn draw(s: &InWindow, pane: u64, narrow: bool) -> Option<El> {
    let list = &s.data.approvers;
    let rows = Rc::new(list.rows(s.zone()));
    let message = list.message();
    if rows.is_empty() && !list.unread() && message.is_none() {
        return None;
    }
    let p = &s.palette;
    let mut section =
        col()
            .w_full()
            .min_w(0.)
            .pt(S8)
            .gap(S8)
            .child(styled("Other devices", LABEL, p.ink_3));
    if list.unread() {
        section = section.child(
            row()
                .min_w(0.)
                .gap(S10)
                .center_y()
                .flex_wrap()
                .child(
                    styled(words::UNREAD, TEXT, p.ink_3)
                        .min_w(0.)
                        .wrap_anywhere(),
                )
                .children(list.can_check_again().then(|| {
                    action::button(p, "Check again", Weight::Plain, Size::Compact, true)
                        .key(check_key(pane))
                        .on_press(move |s: &mut App, tx: &mut Tx| {
                            if shown(s, tx, pane) && s.data.approvers.can_check_again() {
                                approvers::request(s);
                                s.wake_for_poll();
                            }
                        })
                })),
        );
    }
    let window = s.id();
    let keys = Rc::clone(&rows);
    Some(
        section
            .children(message.map(|message| styled(message, TEXT, p.ink_3).wrap_anywhere()))
            .children((!rows.is_empty()).then(|| {
                col()
                    .w_full()
                    .min_w(0.)
                    .key(format!("approvers-{pane}-rows"))
                    .growth(GrowthSpec::default())
                    .virtual_rows(
                        rows.len(),
                        if narrow { 70. } else { 46. },
                        move |_: &App, i| row_key(pane, &keys[i].id).into(),
                        move |s: &App, i| device(&InWindow::new(s, window), pane, &rows[i], narrow),
                    )
            })),
    )
}

fn device(s: &InWindow, pane: u64, device: &Row, narrow: bool) -> El {
    let p = &s.palette;
    let glyph = match device.kind {
        Kind::Phone => &crate::icons::PHONE,
        Kind::Computer => &crate::icons::LAPTOP,
        _ => &crate::icons::MONITOR,
    };
    let key = row_key(pane, &device.id);
    let words = col()
        .w_full()
        .min_w(0.)
        .shrink()
        .child(
            styled(&device.name, COMPUTER_NAME, p.ink)
                .min_w(0.)
                .shrink()
                .truncate(),
        )
        .child(
            styled(&device.line, TEXT, p.ink_3)
                .min_w(0.)
                .wrap_anywhere(),
        );
    let buttons = (!device.actions.is_empty()).then(|| {
        row().min_w(0.).gap(S8).flex_wrap().children(
            device
                .actions
                .iter()
                .map(|pressed| button(s, pane, device, pressed)),
        )
    });
    let inside = if narrow {
        col()
            .w(0.)
            .min_w(0.)
            .grow(1.)
            .gap(S4)
            .child(words)
            .children(buttons)
    } else {
        row()
            .w(0.)
            .min_w(0.)
            .grow(1.)
            .gap(S10)
            .center_y()
            .child(words.w(0.).grow(1.))
            .children(buttons)
    };
    row()
        .key(key)
        .w_full()
        .min_w(0.)
        .py(S6)
        .gap(S10)
        .child(
            col()
                .pt(S4)
                .w(S12 + S4)
                .child(icon(glyph, 14., p.ink_3).a11y_hidden()),
        )
        .child(inside)
}

fn button(s: &InWindow, pane: u64, device: &Row, pressed: &Press) -> El {
    let key = button_key(pane, pressed);
    let control = key.clone();
    let pressed = pressed.clone();
    let label = pressed.action.label();
    action::button(&s.palette, label, Weight::Plain, Size::Compact, true)
        .key(key)
        .label(format!("{label} {}", device.name))
        .on_press(move |s: &mut App, tx: &mut Tx| {
            if shown(s, tx, pane) {
                approvers::decide(s, &control, &pressed, tx);
            }
        })
}

fn check_key(pane: u64) -> String {
    format!("approvers-{pane}-check-again")
}

fn row_key(pane: u64, id: &str) -> String {
    format!("approvers-{pane}-row-{id}")
}

fn button_key(pane: u64, pressed: &Press) -> String {
    // Changing the revision replaces the control, not just its callback, so
    // releasing a pointer or a key held on the former button sends nothing.
    format!(
        "approvers-{pane}-{}-{}-{}-{}",
        pressed.decision.id,
        pressed.action.key(),
        pressed.epoch,
        pressed.decision.revision
    )
}

/// A control and the row to reveal before focusing it, even when the row is
/// too far down the list to have been built yet.
pub(super) fn controls(s: &App, window: WindowId, pane: u64) -> Vec<(String, String)> {
    if super::visible_open(s, window, pane) != Some(LOCAL_ROW) {
        return Vec::new();
    }
    let mut controls = super::approvals::own_controls(s, window, pane);
    if s.data.approvers.can_check_again() {
        let key = check_key(pane);
        controls.push((key.clone(), key));
        return controls;
    }
    controls.extend(
        s.data
            .approvers
            .rows(s.zone())
            .into_iter()
            .flat_map(|row| row.actions)
            .map(|pressed| {
                (
                    button_key(pane, &pressed),
                    row_key(pane, &pressed.decision.id),
                )
            }),
    );
    controls
}

pub(super) fn shown(s: &App, tx: &Tx, pane: u64) -> bool {
    let window = s.windows.id_of(tx.window_key());
    s.shown_panes(window)
        .contains(&(pane, Component::Computers))
        && super::visible_open(s, window, pane) == Some(LOCAL_ROW)
}

#[cfg(test)]
tests_in! { computers: mod tests; }
