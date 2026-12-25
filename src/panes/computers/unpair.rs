//! Unpairing a computer that added phones and apps here for the person: a
//! question in the computer's open row, in place of Unpair, about which of
//! them go with it. What it names and says is core's
//! (`alfonso_core::panes::computers::unpair`). One press sends one unpair for
//! the computer and then one for each ticked device, and passes the input
//! gate as a single operation that names them all. The app never sends any of
//! them again by itself.

use alfonso_core::gate::{Operation, Press};
use alfonso_core::panes::computers::{
    DeviceRow,
    actions::ComputerChanges,
    unpair::{self as rules, Question},
};
use rune::{Cursor, El, Tx, col, row};

use super::{NOTICE_INSET, pairing, removal, visible_open};
use crate::holder::pane_key;
use crate::icons::CHECK;
use crate::source::computer_actions as wire;
use crate::state::{App, InWindow, Which};
use crate::ui::action::{self, Size, Weight};
use crate::ui::scale::{RADIUS_CHIP, S4, S8, S10, S12, TEXT};
use crate::ui::{icon, key_cap, pressable};
use crate::views::Component;

pub(crate) mod scenes;
#[cfg(all(test, tests_in = "computers"))]
mod tests;

/// The square of a checkbox.
const CHECK_SIZE: f32 = 16.;

/// The question open in one pane.
pub(super) struct Asking {
    /// The computer's fingerprint.
    pub(super) computer: String,
    /// The ticked devices' fingerprints. A tick stays with its device while
    /// the list around it changes.
    pub(super) ticked: Vec<String>,
    /// Unpair was pressed, so the question closes once everything went.
    sent: bool,
}

impl Asking {
    /// The question about `computer` as a press on its Unpair opens it.
    pub(super) fn resting(computer: &str) -> Self {
        Self {
            computer: computer.to_owned(),
            ticked: Vec::new(),
            sent: false,
        }
    }
}

fn block_key(pane: u64) -> String {
    format!("computers-{pane}-unpair-question")
}

fn cancel_key(pane: u64) -> String {
    format!("computers-{pane}-unpair-cancel")
}

fn send_key(pane: u64) -> String {
    format!("computers-{pane}-unpair-send")
}

fn tick_key(pane: u64, id: &str) -> String {
    format!("computers-{pane}-unpair-tick-{id}")
}

fn own(s: &App) -> Option<&str> {
    s.panes.computers.account.own.as_deref()
}

/// The question open in `pane` of `which`, as it stands now. It follows the
/// list of devices, and shows only while its computer's row is open and has
/// something to ask about.
pub(super) fn question(s: &App, which: impl Which, pane: u64) -> Option<Question> {
    let own_panes = &s.windows.get(which).panes.computers;
    let asking = own_panes.panes.get(&pane)?.unpair.as_ref()?;
    if visible_open(s, which, pane) != Some(asking.computer.as_str()) {
        return None;
    }
    rules::question(&s.data.computers, &asking.computer, own(s), &asking.ticked)
}

/// Opens the question for a press on Unpair of `computer`, and says whether
/// this computer is one to ask about: one that added nothing isn't. The
/// keyboard goes to Cancel, so a key pressed too soon unpairs nothing.
pub(super) fn open(s: &mut App, pane: u64, computer: &str, tx: &mut Tx) -> bool {
    if rules::added(&s.data.computers, computer, own(s)).is_empty() {
        return false;
    }
    if question(s, tx.window_key(), pane).is_some() {
        crate::ui::focus(tx, cancel_key(pane));
        return true;
    }
    // The second click of a double click on Cancel, which stood here.
    if crate::gate::strays(s, tx) {
        return true;
    }
    let press = super::actions::press_kind(s, &format!("unpair-{computer}"), tx);
    let now = crate::gate::now(s);
    let window = s.windows.get_mut(tx.window_key());
    if press == Press::Refused || window.gate.check_press(press, now).is_err() {
        return true;
    }
    let pick = window.panes.computers.panes.entry(pane).or_default();
    pick.unpair = Some(Asking::resting(computer));
    tx.instant();
    crate::ui::focus_when_shown(tx, cancel_key(pane));
    tx.scroll_into_view_in(format!("computers-{pane}"), block_key(pane));
    true
}

/// Closes the question and hands the keyboard back to the list, with its
/// cursor on the computer's row. What was sent goes on.
pub(super) fn close(s: &mut App, pane: u64, tx: &mut Tx) {
    let own = &mut s.windows.get_mut(tx.window_key()).panes.computers;
    let asking = own.panes.get_mut(&pane).and_then(|p| p.unpair.take());
    if let Some(asking) = asking {
        own.pick(pane, asking.computer);
    }
    tx.instant();
    crate::ui::focus(tx, pane_key(pane));
}

/// Puts the question or a readied Unpair away for another one about the same
/// computer, which takes the keyboard.
pub(super) fn put_away(s: &mut App, pane: u64, tx: &Tx) {
    let own = &mut s.windows.get_mut(tx.window_key()).panes.computers;
    if let Some(pick) = own.panes.get_mut(&pane) {
        pick.unpair = None;
        pick.armed = None;
    }
}

/// Tab while the question is open in `pane`, backwards when `back`: steps
/// through its ticks, Cancel and Unpair. False when none is left that way,
/// so Tab goes on to the next pane.
pub(super) fn tab(s: &App, pane: u64, back: bool, tx: &mut Tx) -> bool {
    let Some(question) = question(s, tx.window_key(), pane) else {
        return false;
    };
    let ticks = question.rows.iter();
    let instead = removal::offered(s).then(|| removal::from_unpair_key(pane));
    let controls: Vec<_> = instead
        .into_iter()
        .chain(ticks.map(|(device, _)| tick_key(pane, &device.fingerprint)))
        .chain([cancel_key(pane), send_key(pane)])
        .collect();
    let at = controls
        .iter()
        .position(|key| tx.focused() == Some(key.as_str()));
    let next = match at {
        Some(at) if back => at.checked_sub(1),
        Some(at) => Some(at + 1),
        None => (!back && tx.focused() == Some(pane_key(pane).as_str())).then_some(0),
    };
    let Some(key) = next.and_then(|next| controls.get(next)) else {
        return false;
    };
    crate::ui::focus(tx, key.clone());
    tx.scroll_into_view_in(format!("computers-{pane}"), key.clone());
    true
}

fn cancel(s: &mut App, pane: u64, tx: &mut Tx) {
    if crate::gate::strays(s, tx) {
        return;
    }
    // Counted, so the second click of a double click doesn't press Unpair,
    // which comes back under it.
    super::actions::press_kind(s, "unpair-cancel", tx);
    close(s, pane, tx);
}

/// Ticks the device `id`, or takes its tick off, as the box that was pressed
/// showed. Nothing changes any more once Unpair was pressed.
fn tick(s: &mut App, pane: u64, id: &str, on: bool, tx: &mut Tx) {
    if crate::gate::strays(s, tx)
        || question(s, tx.window_key(), pane)
            .is_none_or(|question| rules::under_way(&s.data.computers, &question.computer))
    {
        return;
    }
    let own = &mut s.windows.get_mut(tx.window_key()).panes.computers;
    let Some(asking) = own.panes.get_mut(&pane).and_then(|p| p.unpair.as_mut()) else {
        return;
    };
    asking.ticked.retain(|ticked| ticked != id);
    if on {
        asking.ticked.push(id.to_owned());
    }
    tx.instant();
}

/// A press on Unpair, drawn for `drawn`: sends exactly what it named. When
/// the list has changed since, nothing goes, and the question shows the
/// change.
fn send(s: &mut App, pane: u64, drawn: &Question, tx: &mut Tx) {
    if crate::gate::strays(s, tx)
        || s.data.computers.unpair_under_way()
        || question(s, tx.window_key(), pane).as_ref() != Some(drawn)
    {
        return;
    }
    if !allows(s, "unpair-send", &drawn.operation(), tx) {
        return;
    }
    let own = &mut s.windows.get_mut(tx.window_key()).panes.computers;
    if let Some(asking) = own.panes.get_mut(&pane).and_then(|p| p.unpair.as_mut()) {
        asking.sent = true;
    }
    wire::unpair_together(s, Some(drawn.computer.clone()), drawn.ticked());
    tx.instant();
}

/// A press on Unpair under a phone or app whose unpairing with its computer
/// didn't finish: sends it once more, for this device alone.
fn send_device(s: &mut App, pane: u64, id: &str, tx: &mut Tx) {
    let state = &s.data.computers;
    if state.unpair_under_way() || rules::device_failure(state, id).is_none() {
        return;
    }
    let control = format!("unpair-device-{id}");
    if allows(s, &control, &rules::device_operation(id), tx) {
        wire::unpair_together(s, None, vec![id.to_owned()]);
        tx.instant();
        // The button goes with the failure it stood under.
        crate::ui::focus(tx, pane_key(pane));
    }
}

/// `u` while the cursor is on a phone or app whose unpairing didn't finish
/// presses the Unpair its row then shows.
pub(super) fn key(s: &mut App, pane: u64, key: &str, tx: &mut Tx) -> bool {
    if key != rules::KEY {
        return false;
    }
    let Some(id) = super::cursor(s, tx.window_key(), pane)
        .filter(|id| rules::device_failure(&s.data.computers, id).is_some())
        .map(str::to_owned)
    else {
        return false;
    };
    send_device(s, pane, &id, tx);
    true
}

fn allows(s: &mut App, control: &str, operation: &Operation, tx: &Tx) -> bool {
    let press = super::actions::press_kind(s, control, tx);
    s.allows_press(tx.window_key(), control, operation, press)
}

/// Closes this window's questions that have nothing left to ask: everything
/// went, or the computer or all it had added is gone. One whose computer
/// couldn't be unpaired stays, to be pressed again.
pub(super) fn poll(s: &mut App, tx: &mut Tx) -> bool {
    let window = s.windows.id_of(tx.window_key());
    let panes = &s.windows.get(window).panes.computers.panes;
    let ended: Vec<_> = panes
        .iter()
        .filter_map(|(&pane, pick)| {
            let asking = pick.unpair.as_ref()?;
            let state = &s.data.computers;
            let failed = state
                .failed
                .as_ref()
                .is_some_and(|(id, _)| *id == asking.computer);
            let answered = asking.sent && !rules::under_way(state, &asking.computer);
            if question(s, window, pane).is_none() || (answered && !failed) {
                Some((pane, true))
            } else {
                answered.then_some((pane, false))
            }
        })
        .collect();
    for &(pane, closes) in &ended {
        let shown = s
            .shown_panes(window)
            .contains(&(pane, Component::Computers));
        let own = &mut s.windows.get_mut(window).panes.computers;
        let Some(pick) = own.panes.get_mut(&pane) else {
            continue;
        };
        if !closes {
            if let Some(asking) = &mut pick.unpair {
                asking.sent = false;
            }
            continue;
        }
        pick.unpair = None;
        if shown && tx.focus_within(&block_key(pane)) {
            crate::ui::focus(tx, pane_key(pane));
        }
    }
    !ended.is_empty()
}

/// The question, in place of the row's Unpair.
pub(super) fn block(
    s: &InWindow,
    pane: u64,
    question: Question,
    changes: &ComputerChanges<'_>,
    narrow: bool,
) -> El {
    let p = &s.palette;
    let label = if changes.unpairing {
        rules::UNPAIRING.to_owned()
    } else {
        question.button()
    };
    let title = question.title();
    let words = question.words();
    let instead = removal::from_unpair(s, pane, &question.computer);
    let ticks: Vec<_> = question
        .rows
        .iter()
        .map(|(device, ticked)| checkbox(s, pane, device, *ticked))
        .collect();
    let cancel = pressable(
        action::button(p, rules::CANCEL, Weight::Plain, Size::Form, true)
            .focus_on_press()
            .key(cancel_key(pane)),
        move |s, tx| cancel(s, pane, tx),
    );
    let unpair = pressable(
        action::button(p, &label, Weight::Primary, Size::Form, true)
            .focus_on_press()
            .key(send_key(pane)),
        move |s, tx| send(s, pane, &question, tx),
    );
    pairing::strip_sheet(p)
        .key(block_key(pane))
        .role("group")
        .label(title.clone())
        .child(
            col()
                .min_w(0.)
                .gap(S4)
                .child(pairing::strip_title(title, p))
                .child(pairing::strip_words(words.to_owned(), p.ink_2))
                .children(instead),
        )
        .child(col().min_w(0.).gap(S8).children(ticks))
        .child(pairing::button_group(
            [(cancel, None), (unpair, None)],
            narrow,
            p,
        ))
        .children(
            changes
                .unpair_failure
                .map(|reason| pairing::strip_words(reason.to_owned(), p.write_failure(reason))),
        )
}

/// One device the computer added, pressed anywhere on its line.
fn checkbox(s: &InWindow, pane: u64, device: &rules::Added, ticked: bool) -> El {
    let p = &s.palette;
    let square = row()
        .size(CHECK_SIZE, CHECK_SIZE)
        .center()
        .radius(RADIUS_CHIP)
        .a11y_hidden();
    let square = if ticked {
        square.fill(p.picked_mark).child(icon(&CHECK, S12, p.sheet))
    } else {
        square
            .fill(p.sheet)
            .border(1.5, p.control_rule)
            .border_layout()
    };
    let id = device.fingerprint.clone();
    let control = row()
        .key(tick_key(pane, &id))
        .role("checkbox")
        .label(format!("{}, {}", device.name, device.kind))
        .checked(ticked)
        .focusable(true)
        .keyboard_focus_only()
        .focus_on_press()
        .cursor(Cursor::Pointer)
        .min_w(0.)
        .shrink()
        .center_y()
        .gap(S8)
        .child(square)
        .child(
            row()
                .min_w(0.)
                .shrink()
                .gap(S4)
                .a11y_hidden()
                .child(
                    rune::text(device.name.clone())
                        .font(TEXT)
                        .color(p.ink)
                        .min_w(0.)
                        .shrink()
                        .truncate(),
                )
                .child(
                    rune::text(format!("· {}", device.kind))
                        .font(TEXT)
                        .color(p.ink_3)
                        .nowrap(),
                ),
        );
    row().min_w(0.).child(pressable(control, move |s, tx| {
        tick(s, pane, &id, !ticked, tx);
    }))
}

/// Whether the phone or app `id` is being unpaired, which its row then says.
pub(super) fn device_under_way(s: &App, id: &str) -> bool {
    rules::under_way(&s.data.computers, id)
}

/// Under a phone's or app's name: why its unpairing with its computer didn't
/// finish, and the button that tries it again.
pub(super) fn device_failure(s: &InWindow, pane: u64, device: &DeviceRow) -> Option<El> {
    let p = &s.palette;
    let id = device.fingerprint.clone();
    let reason = rules::device_failure(&s.data.computers, &id)?;
    let again = pressable(
        action::button(p, rules::UNPAIR, Weight::Plain, Size::Compact, true)
            .label(format!("Unpair {}", device.name))
            .key(format!("computers-{pane}-unpair-device-{id}")),
        move |s, tx| send_device(s, pane, &id, tx),
    );
    Some(
        col()
            .min_w(0.)
            .pl(NOTICE_INSET)
            .pr(S12)
            .pb(S10)
            .gap(S8)
            .child(
                rune::text(reason.to_owned())
                    .font(TEXT)
                    .color(p.write_failure(reason))
                    .min_w(0.)
                    .wrap(),
            )
            .child(
                row()
                    .gap(S8)
                    .center_y()
                    .child(again)
                    .children(device.picked.then(|| key_cap(rules::KEY, p))),
            ),
    )
}
