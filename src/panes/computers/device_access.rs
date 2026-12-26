use std::{cell::RefCell, collections::HashSet, rc::Rc};

use alfonso_core::{
    gate::Press as GatePress,
    model::Source,
    panes::computers::{
        DeviceRow, Disclosure,
        device_access::{self as rules, Control, Editor, Press, Row, Tree},
    },
    wire::device_access::{Aggregate, Target},
};
use rune::{Cursor, El, GrowthSpec, TextStyle, Tx, col, el, row, text};

use crate::state::{InWindow, Which, WindowId};
use crate::ui::action::Size;
use crate::ui::scale::{S4, S6, S8, S10, S12};
use crate::{
    holder::pane_key,
    icons::{CHEVRON_DOWN, CHEVRON_RIGHT, MONITOR},
    palette::Palette,
    shown::Shown,
    source::device_access as source,
    state::App,
    ui::{REGULAR, SEMIBOLD, icon, key_cap},
    views::Component,
};

#[derive(Clone, Copy, Hash, Eq, PartialEq)]
pub(super) enum VisiblePart {
    Body,
    Uses,
}

/// Where an open row's body begins: under the name.
const BODY_INSET: f32 = 41.;

/// The open rows in sight: the window and pane each is in, its device, and
/// which part of it is in sight. The pages are shared, so the same pane can
/// show the same phone in two windows, and one can close its row while the
/// other's stays open.
type VisibleRows = HashSet<(WindowId, u64, String, VisiblePart)>;
pub(super) type Visibility = Rc<RefCell<VisibleRows>>;
pub(crate) mod scenes;
#[cfg(all(test, tests_in = "computers"))]
mod tests;

/// Follows the devices whose rows are open and in sight in any window. Every
/// window's poll asks for the same ones: a device that only another window
/// shows would lose its watch otherwise, and with it the answer to what its
/// switches would change.
pub(super) fn poll(s: &mut App) {
    if s.model.source != Source::Live {
        return;
    }
    let wanted = visible_devices(s);
    if let Some(live) = Shown::quiet(&mut s.live).as_mut() {
        live.follow_device_access(&mut s.data, &wanted);
    }
}

fn visible_devices(s: &App) -> HashSet<String> {
    let mut visible = s.panes.computers.access_visible.borrow_mut();
    visible.retain(|(window, ..)| s.windows.has(*window));
    visible
        .iter()
        .filter(|(window, pane, id, _)| {
            s.shown_panes(*window)
                .contains(&(*pane, Component::Computers))
                && super::visible_open(s, *window, *pane) == Some(id.as_str())
        })
        .map(|(_, _, id, _)| id.clone())
        .collect()
}

pub(super) fn devices(s: &InWindow, pane: u64, devices: Vec<DeviceRow>) -> El {
    let p = &s.palette;
    col()
        .role("list")
        .label("Phones and apps")
        .w_full()
        .min_w(0.)
        .radius(12.)
        .clip_rounded(12.)
        .fill(p.sheet)
        .border(1., p.rule)
        .border_layout()
        .children(devices.into_iter().enumerate().map(|(i, device)| {
            col()
                .min_w(0.)
                .w_full()
                .children((i != 0).then(|| el().h(1.).w_full().fill(p.rule).a11y_hidden()))
                .child(device_row(s, pane, device))
        }))
}

fn summary_key(pane: u64, id: &str) -> String {
    format!("computers-{pane}-device-summary-{id}")
}

fn device_row(s: &InWindow, pane: u64, device: DeviceRow) -> El {
    let p = &s.palette;
    let id = &device.fingerprint;
    let open = s.window().panes.computers.open(pane) == Some(id.as_str());
    let editor = open.then(|| s.data.device_access.get(id)).flatten();
    let computer = super::local_name(s);
    let has_uses = editor
        .and_then(Editor::reported)
        .is_none_or(|body| !body.modules.is_empty());
    // A one-step pairing card past its first step stands in for the body.
    // Nothing else on the row can be pressed while the phone is being removed
    // from the account.
    // The version rides only on the resting summary, at its end, so line-end
    // truncation cuts the version away before the connection state.
    let off = super::removal::on_way(s, id);
    let summary = match open
        .then(|| super::one_step::device_view(s, &device))
        .flatten()
        .filter(super::one_step::View::alone)
    {
        _ if off => super::removal::phone_summary(s, id).unwrap_or(device.summary.clone()),
        _ if super::unpair::device_under_way(s, id) => {
            alfonso_core::panes::computers::unpair::UNPAIRING.to_owned()
        }
        Some(view) => super::one_step::summary(&view, &device.summary),
        None if open && has_uses => rules::caption(computer),
        None => super::rules::summary_with_version(&device.summary, device.version.as_deref()),
    };
    let click = id.clone();
    let focused = crate::panes::shows_ring(s, pane);
    let head = row()
        .key(format!("computers-{pane}-device-{id}"))
        .role("button")
        .label(format!("{}, {summary}", device.name))
        .expanded(open)
        .focusable(false)
        .focus_selected(device.picked && !open)
        .cursor(Cursor::Pointer)
        .grow(1.)
        .shrink()
        .min_w(0.)
        .h(44.)
        .px(14.)
        .gap(S8)
        .center_y()
        .fill(if device.picked && focused && !open {
            p.sheet_2
        } else {
            rune::Color::TRANSPARENT
        })
        .child(chevron(open, p))
        .child(if device.phone {
            phone(p)
        } else {
            icon(&MONITOR, 14., p.ink_3).a11y_hidden()
        })
        .child(truncated(device.name.clone(), 13., SEMIBOLD, p.ink))
        .child(
            truncated(summary, 12., REGULAR, p.ink_3)
                .grow(1.)
                .key(summary_key(pane, id)),
        )
        .on_press(move |s: &mut App, tx: &mut Tx| {
            if super::cursor(s, tx.window_key(), pane) != Some(click.as_str()) {
                let own = &mut s.windows.get_mut(tx.window_key()).panes.computers;
                own.pick(pane, click.clone());
            }
            super::disclose(s, tx.window_key(), pane, &click, Disclosure::Toggle);
            crate::ui::focus(tx, pane_key(pane));
        });
    let reset = editor
        .filter(|editor| !off && editor.reported().is_some_and(|access| access.customized))
        .map(|editor| write_button(s, pane, id, editor, Control::Reset));
    let head = row()
        .min_w(0.)
        .w_full()
        .h(44.)
        .pr(14.)
        .center_y()
        .child(head)
        .children(reset);
    let body = open.then(|| body(s, pane, &device, editor, computer));
    let remove = open
        .then(|| super::removal::row_button_alone(s, pane, id))
        .flatten()
        .map(|button| row().min_w(0.).pl(BODY_INSET).pr(S12).pb(S12).child(button));
    let unproven = device
        .unproven
        .as_ref()
        .filter(|_| !off)
        .filter(|unproven| !unproven.silent || crate::dialog::add_phone::offered(s))
        .map(|unproven| super::unproven(s, pane, &device.fingerprint, &device.name, unproven));
    col()
        .w_full()
        .min_w(0.)
        .child(head)
        .children(
            (!off)
                .then(|| super::unpair::device_failure(s, pane, &device))
                .flatten(),
        )
        .children(unproven)
        .children(
            (!off)
                .then(|| super::device_vault(s, pane, device))
                .flatten(),
        )
        .children(body)
        .children(remove)
}

fn phone(p: &Palette) -> El {
    // The device outline uses the same stroke and corners as the other row glyphs.
    row().w(14.).h(14.).center().a11y_hidden().child(
        col()
            .w(9.)
            .h(13.)
            .radius(2.)
            .border(1., p.ink_3)
            .border_layout()
            .child(el().absolute(3., 9.).w(1.).h(1.).fill(p.ink_3)),
    )
}

fn chevron(open: bool, p: &Palette) -> El {
    icon(
        if open { &CHEVRON_DOWN } else { &CHEVRON_RIGHT },
        14.,
        p.ink_3,
    )
    .a11y_hidden()
}

fn truncated(words: impl Into<String>, size: f32, weight: f32, ink: rune::Color) -> El {
    super::line(words, size, weight, ink)
        .min_w(0.)
        .shrink()
        .truncate()
}

fn body(
    s: &InWindow,
    pane: u64,
    device: &DeviceRow,
    editor: Option<&Editor>,
    computer: &str,
) -> El {
    let p = &s.palette;
    let id = &device.fingerprint;
    let visible = s.panes.computers.access_visible.clone();
    let wake = s.poll_waker();
    let mark = (s.id(), pane, id.clone(), VisiblePart::Body);
    let body = col()
        .w_full()
        .min_w(0.)
        .pl(BODY_INSET)
        .pr(13.)
        .pb(S10)
        .gap(S8)
        .key(format!("computers-{pane}-device-access-{id}"))
        .on_visible_any(move |on, tx| {
            let changed = if on {
                visible.borrow_mut().insert(mark.clone())
            } else {
                visible.borrow_mut().remove(&mark)
            };
            if changed && let Some(wake) = &wake {
                wake();
            }
            tx.live_only();
        });
    let off = super::removal::on_way(s, id);
    // The version stands as one fact line at the top of the row's details,
    // as Connection stands at the top of a computer's open row, and is there
    // also while the access list is still loading.
    let body = body.children(
        device
            .version
            .as_ref()
            .map(|version| super::list::fact(super::rules::VERSION, version.clone(), false, p)),
    );
    let card = super::one_step::device_view(s, device).filter(|_| !off);
    let alone = card.as_ref().is_some_and(super::one_step::View::alone);
    let body = body.children(card.map(|view| super::one_step::draw(s, pane, &view, true)));
    if alone {
        return body;
    }
    let Some(editor) = editor else {
        return body.child(super::line(rules::LOADING, 12., REGULAR, p.ink_3));
    };
    let body = body.children(
        editor
            .read_problem()
            .map(|line| super::line(line, 12., REGULAR, p.danger).wrap()),
    );
    let Some(access) = editor.shown() else {
        return body.children(
            editor
                .read_problem()
                .is_none()
                .then(|| super::line(rules::LOADING, 12., REGULAR, p.ink_3)),
        );
    };
    if access.modules.is_empty() {
        let (heading, empty) = rules::empty(&device.name, computer);
        return body
            .child(super::heading(&heading, p))
            .child(super::line(empty, 12., REGULAR, p.ink_3).wrap());
    }
    let pick = s.window().panes.computers.panes.get(&pane);
    let default = Tree::default();
    let tree = pick.map_or(&default, |p| &p.access);
    let mut rows = tree.rows(&access, computer);
    if let Some(story) = s.panes.computers.access_story {
        story.example_reasons(&mut rows);
    }
    let selected = tree.selected(&rows).map(|row| row.target.clone());
    let rows = Rc::new(rows);
    let keys = Rc::clone(&rows);
    let fingerprint = id.clone();
    let visible_uses = (s.id(), pane, id.clone(), VisiblePart::Uses);
    let busy = editor.busy() || off;
    let focused = crate::panes::shows_ring(s, pane);
    body.child(
        col()
            .min_w(0.)
            .w_full()
            .role("list")
            .label(rules::caption(computer))
            .growth(GrowthSpec::default())
            .virtual_rows(
                rows.len(),
                32.,
                move |_: &App, i| row_key(pane, &keys[i].target).into(),
                move |s: &App, i| {
                    let row = &rows[i];
                    let picked = selected.as_ref() == Some(&row.target) && focused;
                    draw_row(s, pane, &fingerprint, row, picked, busy)
                },
            )
            // A long list can show rows without half of its whole body fitting.
            .on_visible_rows(move |s: &mut App, range| {
                let changed = if range.is_empty() {
                    s.panes
                        .computers
                        .access_visible
                        .borrow_mut()
                        .remove(&visible_uses)
                } else {
                    s.panes
                        .computers
                        .access_visible
                        .borrow_mut()
                        .insert(visible_uses.clone())
                };
                if changed {
                    s.wake_for_poll();
                }
                false
            }),
    )
    .children(footer(s, pane, id, editor, computer))
    .child(hints(p, editor.armed(pane, Control::Save)))
}

fn row_key(pane: u64, target: &Target) -> String {
    format!("computers-{pane}-use-{target:?}")
}

fn draw_row(s: &App, pane: u64, id: &str, item: &Row, selected: bool, busy: bool) -> El {
    #[cfg(test)]
    crate::screen_tests::kept_rows::List::DeviceAccess.built();
    let p = &s.palette;
    let ink = if item.unavailable { p.ink_3 } else { p.ink };
    let style = TextStyle::new(12.5, REGULAR).lh(16.);
    let title = text(item.title.clone())
        .font(if item.code_title { style.mono() } else { style })
        .color(ink)
        .min_w(0.)
        .shrink()
        .truncate();
    let words = if let Some(line) = &item.description {
        col()
            .min_w(0.)
            .shrink()
            .gap(1.)
            .child(title)
            .child(truncated(line.clone(), 11.5, REGULAR, p.ink_3))
    } else {
        row()
            .min_w(0.)
            .shrink()
            .center_y()
            .gap(S8)
            .child(title)
            .children(
                item.count
                    .as_ref()
                    .map(|count| super::line(count.clone(), 11.5, REGULAR, p.ink_3).nowrap()),
            )
    };
    let at = item.target.clone();
    let opened = item.open;
    let mut name = row()
        .min_w(0.)
        .shrink()
        .grow(1.)
        .h_full()
        .center_y()
        .gap(7.)
        .pl(8. + item.depth as f32 * 15.)
        .child(
            item.open
                .map_or_else(|| el().w(14.), |open| chevron(open, p)),
        )
        .child(words);
    if let Some(open) = opened {
        name = name
            .role("button")
            .label(&item.title)
            .expanded(open)
            .focusable(false)
            .cursor(Cursor::Pointer);
    }
    let disclosure = item.clone();
    name = name.on_press(move |s: &mut App, tx: &mut Tx| {
        let mut tree = s
            .windows
            .get(tx.window_key())
            .panes
            .computers
            .panes
            .get(&pane)
            .map(|p| p.access.clone())
            .unwrap_or_default();
        if let Some(open) = opened {
            tree.disclose(&disclosure, !open);
        } else {
            tree.pick(at.clone());
        }
        set_tree(s, tx.window_key(), pane, tree);
        crate::ui::focus(tx, pane_key(pane));
    });
    let track = match item.state {
        Aggregate::On => p.ink,
        Aggregate::Mixed => p.ink_3,
        Aggregate::Off => p.control_rule,
    };
    let left = match item.state {
        Aggregate::On => 16.,
        Aggregate::Mixed => 9.,
        Aggregate::Off => 2.,
    };
    let id = id.to_owned();
    let target = item.target.clone();
    let switch = row()
        .role("switch")
        .label(item.switch_label())
        .checked(item.state == Aggregate::On)
        .focusable(false)
        .disabled(item.unavailable || busy)
        .cursor(crate::ui::hand_if(!(item.unavailable || busy)))
        .w(34.)
        .h(20.)
        .radius(10.)
        .fill(if item.unavailable { p.rule } else { track })
        .child(
            el().absolute(left, 2.)
                .w(16.)
                .h(16.)
                .radius(8.)
                .fill(p.sheet)
                .a11y_hidden(),
        )
        .on_press(move |s: &mut App, tx: &mut Tx| {
            let own = &s.windows.get(tx.window_key()).panes.computers;
            if let Some(pick) = own.panes.get(&pane) {
                let mut tree = pick.access.clone();
                tree.pick(target.clone());
                set_tree(s, tx.window_key(), pane, tree);
            }
            toggle(s, &id, target.clone());
            crate::ui::focus(tx, pane_key(pane));
        });
    row()
        .key(row_key(pane, &item.target))
        .w_full()
        .min_w(0.)
        .h(if item.description.is_some() { 44. } else { 32. })
        .pr(S8)
        .center_y()
        .gap(S8)
        .radius(5.)
        .border(
            1.,
            if selected {
                p.ink
            } else {
                rune::Color::TRANSPARENT
            },
        )
        .border_layout()
        .fill(if selected {
            p.sheet_2
        } else {
            rune::Color::TRANSPARENT
        })
        .child(name)
        .child(switch)
}

fn set_tree(s: &mut App, which: impl Which, pane: u64, tree: Tree) {
    let own = &s.windows.get(which).panes.computers;
    if own.panes.get(&pane).is_none_or(|pick| pick.access != tree) {
        let own = &mut s.windows.get_mut(which).panes.computers;
        own.panes.entry(pane).or_default().access = tree;
    }
}

fn toggle(s: &mut App, id: &str, target: Target) {
    source::edit(&mut s.data, id, |editor| editor.toggle(target));
    s.wake_for_poll();
}

fn footer(s: &InWindow, pane: u64, id: &str, editor: &Editor, computer: &str) -> Option<El> {
    let p = &s.palette;
    let problem = s
        .panes
        .computers
        .access_story
        .and_then(scenes::Story::example_failure)
        .map(str::to_owned)
        .or_else(|| editor.problem(computer));
    let preview_problem = editor.preview_problem();
    let preview = editor.preview_words(computer);
    let changed = editor.changed_count();
    if !editor.draft() && problem.is_none() && preview_problem.is_none() && preview.is_empty() {
        return None;
    }
    let mut note = col()
        .min_w(0.)
        .shrink()
        .grow(1.)
        .gap(3.)
        .children(problem.map(|line| super::line(line, 12., REGULAR, p.danger).wrap()))
        .children(preview_problem.map(|line| super::line(line, 12., REGULAR, p.danger).wrap()));
    if editor.draft() {
        note = note
            .children(
                (changed != 0).then(|| super::line(rules::unsaved(changed), 12., REGULAR, p.ink_2)),
            )
            .children(
                preview
                    .into_iter()
                    .map(|line| super::line(line, 11., REGULAR, p.ink_3).wrap()),
            );
    }
    let undo_id = id.to_owned();
    Some(
        col()
            .min_w(0.)
            .w_full()
            .gap(S8)
            .child(el().w_full().h(1.).fill(p.rule).a11y_hidden())
            .child(
                row()
                    .w_full()
                    .min_w(0.)
                    .gap(S6)
                    .center_y()
                    .px(7.)
                    .child(note)
                    .children(editor.draft().then(|| {
                        super::control_if(
                            rules::UNDO,
                            &super::Control::Plain,
                            Size::Form,
                            !editor.busy(),
                            p,
                        )
                        .on_press(move |s: &mut App, tx: &mut Tx| {
                            source::edit(&mut s.data, &undo_id, Editor::undo);
                            s.wake_for_poll();
                            crate::ui::focus(tx, pane_key(pane));
                        })
                    }))
                    .children(
                        editor
                            .draft()
                            .then(|| write_button(s, pane, id, editor, Control::Save)),
                    ),
            ),
    )
}

fn write_button(s: &InWindow, pane: u64, id: &str, editor: &Editor, control: Control) -> El {
    let window = s.id();
    let access = editor
        .reported()
        .expect("only a reported device offers a write");
    let title = rules::button(
        control,
        access.class,
        editor.armed(pane, control),
        editor.retrying(control),
    );
    // Save keeps the edits made in the list above it, at a form's height;
    // Reset stands beside the device's row.
    let (look, size) = if control == Control::Save {
        (super::Control::Primary, Size::Form)
    } else {
        (super::Control::Plain, Size::Compact)
    };
    let id = id.to_owned();
    let enabled = editor.can_press(control)
        && !s.windows.get(window).gate.looks_only()
        && !super::removal::on_way(s, &id);
    super::control_if(title, &look, size, enabled, &s.palette)
        .key(write_key(pane, &id, control))
        .on_press(move |s: &mut App, tx: &mut Tx| press(s, pane, &id, control, tx))
}

fn write_key(pane: u64, id: &str, control: Control) -> String {
    format!("computers-{pane}-device-{id}-{control:?}")
}

fn press(s: &mut App, pane: u64, id: &str, control: Control, tx: &Tx) {
    if super::visible_open(s, tx.window_key(), pane) != Some(id) {
        return;
    }
    let key = write_key(pane, id, control);
    let input = super::actions::press_kind(s, &key, tx);
    if input == GatePress::Refused {
        return;
    }
    let asks = |s: &App| {
        s.data
            .device_access
            .get(id)
            .map_or(Press::Ignore, |editor| editor.press(pane, control))
    };
    let mut press = asks(s);
    if let Press::Arm = press
        && input == GatePress::Assistive
        && s.windows.get(tx.window_key()).gate.holds_confirmation()
    {
        // The person confirmed something to the computer. If it was this very
        // change, the press is the last one, and needs none before it.
        source::edit(&mut s.data, id, |editor| {
            editor.arm(pane, control, alfonso_core::wire::outbox::new_id)
        });
        press = match asks(s) {
            Press::Send(write, operation) if s.confirmed(tx.window_key(), &operation, input) => {
                Press::Send(write, operation)
            }
            _ => return,
        };
    }
    match press {
        Press::Arm
            if s.windows
                .get(tx.window_key())
                .gate
                .check_press(input, crate::gate::now(s))
                .is_ok() =>
        {
            source::edit(&mut s.data, id, |editor| {
                editor.arm(pane, control, alfonso_core::wire::outbox::new_id)
            });
        }
        Press::Send(write, operation) => {
            source::edit(&mut s.data, id, |editor| {
                editor.disarm();
            });
            if s.allows_press(tx.window_key(), &key, &operation, input) {
                source::send(s, write);
            }
        }
        _ => {}
    }
}

fn hints(p: &Palette, armed: bool) -> El {
    row()
        .min_w(0.)
        .w_full()
        .px(7.)
        .gap(S12)
        .center_y()
        .children(
            rules::KEYS
                .iter()
                .copied()
                .chain(armed.then_some(rules::SAVE_KEY))
                .map(|(key, words)| {
                    row()
                        .min_w(0.)
                        .shrink()
                        .gap(S4)
                        .center_y()
                        .child(key_cap(key, p))
                        .child(truncated(words, 11., REGULAR, p.ink_3))
                }),
        )
}

pub(super) fn key(s: &mut App, pane: u64, key: &str, tx: &mut Tx) -> bool {
    let window = s.windows.id_of(tx.window_key());
    let Some(id) = s
        .windows
        .get(window)
        .panes
        .computers
        .open(pane)
        .filter(|id| {
            alfonso_core::panes::computers::picked_device(&s.data.computers, Some(id)).is_some()
        })
        .map(str::to_owned)
    else {
        return false;
    };
    if key == "escape" {
        if s.data.device_access.get(&id).is_some_and(|editor| {
            editor.armed(pane, Control::Save) || editor.armed(pane, Control::Reset)
        }) {
            source::edit(&mut s.data, &id, |editor| {
                editor.disarm();
            });
        } else {
            super::disclose(s, window, pane, &id, Disclosure::Close);
        }
        return true;
    }
    let editor = s.data.device_access.get(&id);
    if key == "enter" {
        if editor.is_some_and(|editor| editor.armed(pane, Control::Save)) {
            press(s, pane, &id, Control::Save, tx);
        }
        return true;
    }
    if !matches!(key, "up" | "down" | "left" | "right" | " ") {
        return false;
    }
    let mut tree = s
        .windows
        .get(window)
        .panes
        .computers
        .panes
        .get(&pane)
        .map(|p| p.access.clone())
        .unwrap_or_default();
    let shown = editor.and_then(Editor::shown);
    let rows = shown
        .as_ref()
        .map_or_else(Vec::new, |access| tree.rows(access, super::local_name(s)));
    if matches!(key, "up" | "down") {
        if let Some(next) = tree.step(&rows, if key == "down" { 1 } else { -1 }) {
            set_tree(s, window, pane, tree);
            tx.scroll_into_view_in(format!("computers-{pane}"), row_key(pane, &next));
        }
    } else if !tx.key_repeat() {
        let at = tree.selected(&rows);
        match key {
            " " => {
                if let Some(item) = at {
                    toggle(s, &id, item.target.clone());
                }
            }
            direction => {
                if at.is_some_and(|item| tree.disclose(item, direction == "right")) {
                    set_tree(s, window, pane, tree);
                } else if direction == "left" {
                    super::disclose(s, window, pane, &id, Disclosure::Close);
                }
            }
        }
    }
    true
}
