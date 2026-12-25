//! Renaming this computer from its open row in Computers: the name Callosum
//! holds with "Rename…" beside it, and the field a new name is typed in,
//! with Cancel and Rename. What the field shows and what its words are is
//! core's (`alfonso_core::panes::computers::rename`). Rename passes the input
//! gate like every write: one press sends the typed name once, and the app
//! never sends it again by itself.

use alfonso_core::panes::computers::{self as cards, rename as rules};
use rune::{Cursor, El, Key, Mods, TextEdit, TextStyle, Tx, col, row, text_input};

use super::line;
use crate::dialog::{Weight, foot_action, frame_text};
use crate::icons::PENCIL;
use crate::palette::Palette;
use crate::state::{App, InWindow, WindowId};
use crate::ui::scale::{CONTROL_CHIP, CONTROL_LARGE, RADIUS_CONTROL, S4, S6, S8, S10};
use crate::ui::{MEDIUM, REGULAR, icon, key_cap, pressable};
use crate::views::Component;

pub(crate) mod scenes;

/// The field that renames this computer. It is open in one pane of one
/// window at a time, and shows and takes keys only there, so a name typed
/// in one window is never sent from another.
#[derive(Default)]
pub(crate) struct Field {
    /// The window and pane the field is open in.
    open: Option<(WindowId, u64)>,
    /// What the field holds. It stays while the field is closed, so the
    /// field's edit handler always has something to edit.
    pub(super) edit: TextEdit,
    /// A picture shows the field focused, as the keyboard leaves it after
    /// typing; the first layout gives it focus.
    scene_focus: bool,
}

impl Field {
    fn open_in(&self, window: WindowId, pane: u64) -> bool {
        self.open == Some((window, pane))
    }
}

/// The name of the press the input gate is asked about.
const CONTROL: &str = "rename-this-computer";

pub(super) fn action_key(pane: u64) -> String {
    format!("computers-{pane}-rename")
}

pub(super) fn field_key(pane: u64) -> String {
    format!("computers-{pane}-rename-field")
}

fn cancel_key(pane: u64) -> String {
    format!("computers-{pane}-rename-cancel")
}

fn send_key(pane: u64) -> String {
    format!("computers-{pane}-rename-send")
}

/// Whether Callosum renamed the computer since the field opened: opening
/// the field forgets how the last rename ended, so a rename that ended
/// while it is open is the one it sent. The field then shows as closed,
/// until its window's poll closes it.
fn renamed(s: &App) -> bool {
    rules::done(&s.data.computers.rename).is_some()
}

/// Whether the field shows in `pane` of the window `window`.
fn editing_in(s: &App, window: WindowId, pane: u64) -> bool {
    s.panes.computers.rename.open_in(window, pane) && !renamed(s)
}

/// The name's row in this computer's open row, at rest or with the field
/// open, and the line under it; none until Callosum names the computer.
pub(super) fn name_row(s: &InWindow, pane: u64) -> Option<El> {
    let current = rules::current(&s.data.computers)?;
    Some(if editing_in(s, s.id(), pane) {
        editing(s, pane, current)
    } else {
        rest(s, pane, current)
    })
}

fn caption(p: &Palette) -> El {
    line(rules::NAME, 12., REGULAR, p.ink_3).w(88.).nowrap()
}

/// The name, "Rename…" and its key, and after a rename the line saying
/// where the new name shows.
fn rest(s: &InWindow, pane: u64, current: &str) -> El {
    let p = &s.palette;
    let action = pressable(
        row()
            .key(action_key(pane))
            .role("button")
            .label(rules::ACTION_LABEL)
            .focusable(true)
            .keyboard_focus_only()
            .cursor(Cursor::Pointer)
            .h(CONTROL_CHIP)
            .px(S6)
            .gap(S4)
            .center_y()
            .radius(RADIUS_CONTROL)
            .hover(p.sheet_2)
            .child(icon(&PENCIL, 14., p.ink_2).a11y_hidden())
            .child(frame_text(rules::ACTION, 11., 15., MEDIUM, p.ink_2).a11y_hidden()),
        move |s, tx| open(s, pane, tx),
    );
    // As in the pairing id's row: the controls stand as tall as one line
    // of the name, so a long name that wraps keeps them on its first line.
    col()
        .min_w(0.)
        .gap(S4)
        .child(
            row()
                .min_w(0.)
                .gap(S10)
                .items_start()
                .child(caption(p))
                .child(
                    line(current, 12., REGULAR, p.ink_2)
                        .min_w(0.)
                        .shrink()
                        .wrap_anywhere(),
                )
                .child(
                    row()
                        .center_y()
                        .gap(5.)
                        .child(action)
                        .child(key_cap(rules::KEY, p)),
                ),
        )
        .children(
            rules::done(&s.data.computers.rename)
                .map(|words| line(words, 12., REGULAR, p.ink_3).pl(98.).min_w(0.).wrap()),
        )
}

/// The field holding the name being typed, Cancel and Rename, and the hint
/// or the reason the name can't be used under them.
fn editing(s: &InWindow, pane: u64, current: &str) -> El {
    let p = &s.palette;
    let held = &s.panes.computers.rename;
    let shown = rules::editing(current, &held.edit.text, &s.data.computers.rename);
    let saving = shown.saving;
    let field = text_input(
        &held.edit,
        TextStyle::new(13., REGULAR).lh(13. * crate::panes::LINE_HEIGHT),
    )
    .key(field_key(pane))
    .label(rules::FIELD_LABEL)
    .single_line()
    .read_only(saving)
    .color(if saving { p.ink_3 } else { p.ink })
    .caret(p.ink, p.text_selection)
    .align_y(rune::Align::Center)
    .min_w(0.)
    .shrink()
    .grow(1.)
    .h(CONTROL_LARGE)
    .px(S10)
    .radius(RADIUS_CONTROL)
    .fill(p.raised)
    .border(1., if saving { p.rule } else { p.picked_rule_strong })
    .border_layout()
    // The strong border marks the field being edited, so it draws no ring.
    .no_focus_ring()
    .on_edit(|s: &mut App| &mut s.panes.computers.rename.edit)
    .on_input_key(move |s: &mut App, ev, tx| {
        if ev.mods != Mods::default() {
            return false;
        }
        match ev.key {
            Key::Enter => {
                send(s, pane, tx);
                true
            }
            Key::Escape => {
                cancel(s, pane, tx);
                true
            }
            _ => false,
        }
    });
    let field = if held.scene_focus {
        field.on_layout_tx(move |s: &mut App, _, tx| {
            if s.panes.computers.rename.scene_focus {
                s.panes.computers.rename.scene_focus = false;
                tx.focus(field_key(pane), false);
            }
        })
    } else {
        field
    };
    // Off, Cancel and Rename stay where the keyboard can reach them, so
    // pressing Rename doesn't drop focus as it turns into "Renaming…".
    let cancel_button = foot_action(
        s,
        "computers-rename-cancel",
        rules::CANCEL,
        if saving {
            Weight::Preparing
        } else {
            Weight::Plain
        },
    )
    .bind(|button| {
        button
            .key(cancel_key(pane))
            .focusable(true)
            .aria_disabled(saving)
            .cursor(crate::ui::hand_if(!saving))
            .press_on_return()
            .on_press(move |s: &mut App, tx: &mut Tx| cancel(s, pane, tx))
    })
    .into_control();
    let send_button = foot_action(
        s,
        "computers-rename-send",
        shown.button,
        if shown.ready {
            Weight::Primary
        } else {
            Weight::Preparing
        },
    )
    .bind(|button| {
        button
            .key(send_key(pane))
            .focusable(true)
            .aria_disabled(!shown.ready)
            .cursor(crate::ui::hand_if(shown.ready))
            .press_on_return()
            .on_press(move |s: &mut App, tx: &mut Tx| {
                send(s, pane, tx);
                // The keyboard stays with the field, where Return tries
                // again and Esc cancels; after a rename the poll hands it
                // to "Rename…".
                let window = s.windows.id_of(tx.window_key());
                if editing_in(s, window, pane) {
                    crate::ui::focus(tx, field_key(pane));
                }
            })
    })
    .into_control();
    row()
        .min_w(0.)
        .gap(S10)
        .items_start()
        .child(caption(p).pt(S8))
        .child(
            col()
                .grow(1.)
                .shrink()
                .min_w(0.)
                .gap(S6)
                .child(
                    row()
                        .min_w(0.)
                        .gap(S8)
                        .center_y()
                        .child(field)
                        .child(cancel_button)
                        .child(send_button),
                )
                .child(
                    line(
                        shown.line.words,
                        12.,
                        REGULAR,
                        if shown.line.refused {
                            p.danger
                        } else {
                            p.ink_3
                        },
                    )
                    .min_w(0.)
                    .wrap(),
                ),
        )
}

/// Opens the field in `pane`, holding the name Callosum holds with the caret
/// at its end, and gives it the keyboard. Opening forgets how the last
/// rename ended. Nothing opens while a rename is on its way.
fn open(s: &mut App, pane: u64, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    if s.panes.computers.rename.open_in(window, pane) && !renamed(s) {
        crate::ui::focus(tx, field_key(pane));
        return;
    }
    let Some(current) = rules::current(&s.data.computers).map(str::to_owned) else {
        return;
    };
    if s.data.computers.rename.sending().is_some() {
        return;
    }
    let mut edit = TextEdit::new(current);
    edit.anchor = edit.text.len();
    edit.focus = edit.text.len();
    let field = &mut s.panes.computers.rename;
    field.open = Some((window, pane));
    field.edit = edit;
    field.scene_focus = false;
    if s.data.computers.rename.ended().is_some() {
        s.data.computers.rename.put_away();
    }
    crate::ui::focus_when_shown(tx, field_key(pane));
}

fn close(s: &mut App) {
    if s.panes.computers.rename.open.is_some() {
        let field = &mut s.panes.computers.rename;
        field.open = None;
        field.scene_focus = false;
    }
}

/// Closes the field without renaming, and hands the keyboard back to
/// "Rename…". Cancel is off while the name is on its way.
fn cancel(s: &mut App, pane: u64, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    if !editing_in(s, window, pane) || s.data.computers.rename.sending().is_some() {
        return;
    }
    close(s);
    if s.data.computers.rename.ended().is_some() {
        s.data.computers.rename.put_away();
    }
    crate::ui::focus_when_shown(tx, action_key(pane));
}

/// Sends the typed name, if Rename is on and the input gate lets this press
/// through for exactly this name.
fn send(s: &mut App, pane: u64, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    if !editing_in(s, window, pane) {
        return;
    }
    let held = &s.data.computers;
    let (Some(current), Some(fingerprint)) = (
        rules::current(held),
        held.inventory.as_ref().and_then(|i| i.fingerprint.clone()),
    ) else {
        return;
    };
    let typed = s.panes.computers.rename.edit.text.clone();
    if !rules::editing(current, &typed, &held.rename).ready {
        return;
    }
    let operation = rules::operation(&fingerprint, &typed);
    let press = super::actions::press_kind(s, CONTROL, tx);
    if s.allows_press(tx.window_key(), CONTROL, &operation, press) {
        crate::source::computer_actions::rename(s, typed);
    }
}

/// A key in `pane` while the pane itself has the keyboard: `r` opens the
/// field on this computer's open row while it has the cursor, and while the
/// field is open Return presses Rename and Esc presses Cancel, as they do in
/// the field.
pub(super) fn key(s: &mut App, pane: u64, key: &str, tx: &mut Tx) -> bool {
    let window = s.windows.id_of(tx.window_key());
    if editing_in(s, window, pane) {
        match key {
            "enter" => send(s, pane, tx),
            "escape" if !tx.key_repeat() => cancel(s, pane, tx),
            "escape" => {}
            _ => return false,
        }
        return true;
    }
    let open_row = super::visible_open(s, window, pane) == Some(cards::LOCAL_ROW);
    let picked = super::cursor(s, window, pane) == Some(cards::LOCAL_ROW);
    if !rules::key_opens(key, open_row, picked, &s.data.computers) {
        return false;
    }
    if !tx.key_repeat() {
        open(s, pane, tx);
    }
    true
}

/// The keys the status bar names while the field is open in `pane`, or
/// while `r` would open it; none otherwise.
pub(super) fn hints(s: &InWindow, pane: u64) -> Option<alfonso_core::pane_keys::Hints> {
    use alfonso_core::pane_keys::{
        COMPUTERS_RENAME_SENT, COMPUTERS_RENAMEABLE, COMPUTERS_RENAMING,
    };
    if editing_in(s, s.id(), pane) {
        return Some(if s.data.computers.rename.sending().is_some() {
            COMPUTERS_RENAME_SENT
        } else {
            COMPUTERS_RENAMING
        });
    }
    // Read Callosum's answers only once this computer's row is open, from the
    // window's own state first: the status bar is built again whenever what it
    // read changes, and with the row closed no answer can change its keys.
    let held = s.windows.get(s.id()).panes.computers.panes.get(&pane);
    if held.and_then(|pick| pick.open.as_deref()) != Some(cards::LOCAL_ROW) {
        return None;
    }
    let open_row = super::visible_open(s, s.id(), pane) == Some(cards::LOCAL_ROW);
    let picked = super::cursor(s, s.id(), pane) == Some(cards::LOCAL_ROW);
    rules::key_opens(rules::KEY, open_row, picked, &s.data.computers)
        .then_some(COMPUTERS_RENAMEABLE)
}

/// This computer's row closed in `pane` of the window `window`: its field
/// closes there, and the line after a rename goes.
pub(super) fn put_away(s: &mut App, window: WindowId, pane: u64) {
    if s.panes.computers.rename.open_in(window, pane) {
        close(s);
    }
    if s.data.computers.rename.ended().is_some() && s.data.computers.rename.sending().is_none() {
        s.data.computers.rename.put_away();
    }
}

/// Closes the field once Callosum renamed the computer, or once its window
/// no longer shows it, from the poll of the window it is open in. After a
/// rename, the keyboard goes from the field's controls to "Rename…".
pub(super) fn poll(s: &mut App, tx: &mut Tx) -> bool {
    let Some((owner, pane)) = s.panes.computers.rename.open else {
        return false;
    };
    if !s.windows.has(owner) {
        close(s);
        return true;
    }
    if owner != s.windows.id_of(tx.window_key()) {
        return false;
    }
    let shows = s.shown_panes(owner).contains(&(pane, Component::Computers))
        && super::visible_open(s, owner, pane) == Some(cards::LOCAL_ROW)
        && rules::current(&s.data.computers).is_some();
    let done = renamed(s);
    if shows && !done {
        return false;
    }
    let held = tx.focused().is_some_and(|focused| {
        [field_key(pane), cancel_key(pane), send_key(pane)]
            .iter()
            .any(|key| key.as_str() == focused)
    });
    close(s);
    if done && held {
        crate::ui::focus_when_shown(tx, action_key(pane));
    }
    true
}

/// Opens the field for a picture, holding `typed`.
pub(super) fn show_for_scene(s: &mut App, window: WindowId, pane: u64, typed: &str, focus: bool) {
    let mut edit = TextEdit::new(typed);
    edit.anchor = edit.text.len();
    edit.focus = edit.text.len();
    let field = &mut s.panes.computers.rename;
    field.open = Some((window, pane));
    field.edit = edit;
    field.scene_focus = focus;
}
