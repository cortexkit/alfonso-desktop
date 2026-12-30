//! The approvals row on a computer's entry in Computers. On a paired
//! computer's entry it says whether this computer answers that computer's
//! approvals, permission approvals among them; on this computer's own
//! entry, whether it can approve permission requests here. Each row shows
//! its name, a state line in the state's tone and any note beneath, with
//! only the controls that state allows. Its words are core's
//! (`panes::approval_key`).
//!
//! Each control is drawn with what it acts on ([`RowPress`]): the row, the
//! action it shows, the state or typed confirmation it was drawn from and
//! the pairing or connection it targets. Its key is fixed when it is drawn
//! too. A press acts only while all of that still holds.

use std::rc::Rc;

use alfonso_core::approval_registration::Ticket;
use alfonso_core::panes::approval_key::{self as words, Row, RowAction, Tone};
use alfonso_core::panes::computers::LOCAL_ROW;
use alfonso_core::panes::computers::approvers::{Action, Own, OwnStatus};
use alfonso_core::spoken;
use rune::{El, TextStyle, Tx, col, row, text};

use super::{Control, control, control_if};
use crate::source::approval_key::owner::{RowPress, here_approver, row_observer};
use crate::state::{App, InWindow, WindowId};
use crate::ui::action::Size;
use crate::ui::scale::{META, S6, S8, S10, TEXT, TITLE};

/// The caption over this computer's own row.
const HERE_CAPTION: &str = "Approvals";
/// The least width the row's name and state line keep beside its controls.
/// Where the row is narrower, the controls move under the words rather
/// than squeeze them.
const WORDS_LEAST: f32 = 200.;

pub(super) fn button_key(pane: u64, computer: &str) -> String {
    format!("computers-{pane}-approvals-{computer}")
}

pub(super) fn cancel_key(pane: u64, computer: &str) -> String {
    format!("computers-{pane}-approvals-cancel-{computer}")
}

fn turn_off_key(pane: u64, computer: &str) -> String {
    format!("computers-{pane}-approvals-turn-off-{computer}")
}

fn allow_key(pane: u64) -> String {
    format!("computers-{pane}-approvals-allow")
}

/// The column holding the row's name and state line. Its width says whether
/// a typed confirmation's summary can be shown whole.
pub(super) fn words_key(pane: u64, computer: &str) -> String {
    format!("computers-{pane}-approval-words-{computer}")
}

/// The controls a row shows, each as it was drawn.
#[derive(PartialEq)]
struct Captured {
    button: RowPress,
    retry: Option<RowPress>,
    cancel: Option<RowPress>,
    turn_off: Option<RowPress>,
    own: Option<Own>,
}

/// A typed confirmation that the approvals row in one pane owns but
/// measured it couldn't show whole: the poll settles that very attempt as
/// refused ([`crate::source::approval_key::settle_unshown`]).
pub(crate) struct Unshown {
    pub(crate) window: WindowId,
    pub(crate) pane: u64,
    pub(crate) row: String,
    pub(crate) attempt: Ticket,
}

/// Rune releases the pointer on the current handler at the path where it
/// went down. Keep that path only while the controls still mean the same
/// thing. A pane has just one open row; the path holds no pairing data.
#[derive(Default)]
pub(super) struct Buttons {
    revision: u64,
    shown: Option<Rc<Captured>>,
    /// The typed confirmation the row shows fitted whole at its last draw,
    /// so its Confirm may act.
    whole: bool,
    /// A typed confirmation this row owns that its last draw couldn't show
    /// whole, by the row and the attempt it answered, until the poll
    /// settles it.
    unshown: Option<(String, Ticket)>,
}

impl Buttons {
    fn for_controls(&mut self, captured: Captured) -> (u64, Rc<Captured>) {
        if let Some(shown) = &self.shown
            && **shown == captured
        {
            return (self.revision, Rc::clone(shown));
        }
        self.revision += 1;
        let shown = Rc::new(captured);
        self.shown = Some(Rc::clone(&shown));
        (self.revision, shown)
    }
}

/// What the paired computer's row shows in pane `pane` of `which`, while
/// there is something to say: the poll has a link to it, so a read can
/// answer, or the rules know it as paired here.
pub(super) fn shown_row(
    s: &App,
    which: WindowId,
    pane: u64,
    computer: &str,
    name: &str,
) -> Option<Row> {
    let keys = &s.data.approval_keys;
    if !keys.routed(computer) {
        return None;
    }
    let view = keys.row_view(computer);
    let here = crate::dialog::presence::local_name(s);
    Some(match row_observer(s, which, computer, pane) {
        Some(observer) => observer.row(),
        None => words::paired_row(&view.facts(name, &here, keys.system), &view.permit()),
    })
}

/// The paired computer's row, while there is something to say.
pub(super) fn section(
    s: &InWindow,
    pane: u64,
    computer: &str,
    name: &str,
    room: Option<f32>,
) -> Option<El> {
    let mut shown = shown_row(s, s.id(), pane, computer, name)?;
    let here = crate::dialog::presence::local_name(s);
    let keys = &s.data.approval_keys;
    let view = keys.row_view(computer);
    let vault = words::vault_setup_row(&view.facts(name, &here, keys.system));
    if vault.is_some()
        && view.setup_failure.is_none()
        && view.turn_off_failure.is_none()
        && !view.typed_expired
    {
        shown.refusal = None;
    }
    let caption = format!("What {here} may do on {name}");
    draw(
        s,
        pane,
        computer,
        &caption,
        words::ROW_LABEL,
        Face {
            shown,
            vault,
            own: None,
        },
        room,
    )
}

/// This computer's own row, independent of the list of paired computers.
pub(super) fn here_section(s: &InWindow, pane: u64, room: Option<f32>, narrow: bool) -> Option<El> {
    let keys = &s.data.approval_keys;
    let view = keys.here_view();
    let (shown, own) = match row_observer(s, s.id(), LOCAL_ROW, pane) {
        Some(observer) => (observer.row(), None),
        None => {
            let own = here_approver(s);
            (
                words::here_row_with_approver(&view.here(keys.system), own.as_ref()),
                own,
            )
        }
    };
    let own = draw(
        s,
        pane,
        LOCAL_ROW,
        HERE_CAPTION,
        words::HERE_ROW_LABEL,
        Face {
            shown,
            vault: None,
            own,
        },
        room,
    )?;
    Some(
        col()
            .min_w(0.)
            .gap(S8)
            .child(own)
            .children(super::approvers::draw(s, pane, narrow))
            .children(settings_waiting(s, pane)),
    )
}

/// Own approvals precede the device list in Tab order when there is a
/// decision for this copy's key. Other states keep the usual row controls.
pub(super) fn own_controls(s: &App, window: WindowId, pane: u64) -> Vec<(String, String)> {
    let Some(own) = here_approver(s).filter(|_| row_observer(s, window, LOCAL_ROW, pane).is_none())
    else {
        return Vec::new();
    };
    let place = words_key(pane, LOCAL_ROW);
    let mut keys = Vec::new();
    if own.allow.is_some() {
        keys.push((allow_key(pane), place.clone()));
    }
    if own.status != OwnStatus::Verifying {
        keys.push((button_key(pane, LOCAL_ROW), place));
    }
    keys
}

/// The key of Review… beside the shared settings that wait.
pub(crate) fn review_key(pane: u64) -> String {
    format!("computers-{pane}-shared-settings")
}

/// The quiet line under this computer's key while shared settings that a
/// replaced key signed wait to be confirmed with this one.
fn settings_waiting(s: &InWindow, pane: u64) -> Option<El> {
    use alfonso_core::panes::approval_key::shared_settings::{REVIEW, row as waiting_words};
    let waiting = s.data.approval_keys.settings_waiting();
    if waiting == 0 {
        return None;
    }
    let p = &s.palette;
    let words = waiting_words(waiting);
    let review = control(REVIEW, &Control::Plain, Size::Compact, p)
        .key(review_key(pane))
        .label(spoken::about(REVIEW, &words, sentences::Language::English))
        .on_press(|s: &mut App, tx: &mut Tx| {
            crate::source::approval_key::renewal::review(s, tx);
        });
    Some(
        row()
            .min_w(0.)
            .flex_wrap()
            .gap(S10)
            .center_y()
            .child(
                styled(words, TEXT, p.ink_3)
                    .wrap_anywhere()
                    .w(0.)
                    .grow(1.)
                    .min_w(WORDS_LEAST),
            )
            .child(review),
    )
}

/// The width the words of row `computer` (a paired computer's fingerprint,
/// or this computer's own row) in pane `pane` had at the last layout, while
/// the row has a typed confirmation's summary to show: whether the summary
/// fits whole depends on it. It is read while the pane is built, so a
/// resize that changes it builds the pane again. None before that column's
/// first layout.
pub(super) fn room(s: &InWindow, pane: u64, computer: &str) -> Option<f32> {
    let keys = &s.data.approval_keys;
    let typed = if computer == LOCAL_ROW {
        keys.here_view().typed.is_some()
    } else {
        let view = keys.view(computer);
        view.typed.is_some() || view.again_typed.is_some()
    };
    if !typed {
        return None;
    }
    rune::memo::layout_with(&words_key(pane, computer), |rect| rect[2])
}

/// Whether `summary`, wrapped at its words, fits `room` across: no word is
/// wider than the room, so none would be cut or run under the controls.
fn shows_whole(summary: &str, room: f32) -> bool {
    rune::text::measure(summary, &[], TEXT, Some(0.)).0 <= room
}

pub(super) fn styled(words: impl Into<String>, style: TextStyle, colour: rune::Color) -> El {
    text(words.into()).font(style).color(colour)
}

/// How a row's controls were bound at a draw.
#[derive(Clone, Copy)]
pub(super) struct Bound {
    /// Changes whenever the controls act on something else.
    pub(super) revision: u64,
    /// A typed confirmation's words fitted whole, so its Confirm may act.
    pub(super) whole: bool,
}

/// Whether the row shows a typed confirmation's words with Confirm and
/// Cancel.
fn is_typed(shown: &Row) -> bool {
    shown.cancel && shown.action == RowAction::Confirm
}

/// Binds the controls of a row that shows `shown` to what they act on now,
/// for the presses that follow.
fn hold(
    s: &InWindow,
    pane: u64,
    computer: &str,
    shown: &Row,
    room: Option<f32>,
    own: Option<Own>,
) -> Option<(Bound, Rc<Captured>)> {
    let which = s.id();
    // A typed confirmation's Confirm acts only once its whole summary has
    // been measured to fit the words' column as last laid out.
    let typed = is_typed(shown);
    let whole = typed && room.is_some_and(|room| shows_whole(&shown.status, room));
    // Only a measured misfit counts, and only for the confirmation this row
    // owns: the first frame, before any layout, settles nothing.
    let unshown = (typed && room.is_some() && !whole)
        .then(|| s.data.approval_keys.owned_by_row(which, pane, computer))
        .flatten()
        .map(|(_, attempt)| (computer.to_owned(), attempt));
    let captured = Captured {
        button: RowPress::capture(s, which, computer, pane, Some(shown.action)),
        retry: RowPress::capture_vault_retry(s, which, computer, pane),
        cancel: shown
            .cancel
            .then(|| RowPress::capture(s, which, computer, pane, None)),
        turn_off: shown
            .turn_off
            .then(|| RowPress::capture(s, which, computer, pane, Some(RowAction::TurnOff))),
        own,
    };
    let (revision, captured) = {
        let held = s.window().panes.computers.panes.get(&pane)?;
        let mut buttons = held.approval_buttons.borrow_mut();
        buttons.whole = whole;
        buttons.unshown = unshown;
        let wake = buttons.unshown.is_some();
        let drawn = buttons.for_controls(captured);
        drop(buttons);
        if wake {
            s.wake_for_poll();
        }
        drawn
    };
    Some((Bound { revision, whole }, captured))
}

/// Binds the controls of the paired computer's row where a strip draws them
/// in the row's place. A typed confirmation counts as whole elsewhere.
pub(super) fn bind(
    s: &InWindow,
    pane: u64,
    computer: &str,
    name: &str,
    room: Option<f32>,
) -> Option<Bound> {
    let shown = shown_row(s, s.id(), pane, computer, name)?;
    let (bound, _) = hold(s, pane, computer, &shown, room, None)?;
    Some(Bound {
        whole: bound.whole || !is_typed(&shown),
        ..bound
    })
}

/// A press of the main control of `computer`'s row, or of its Cancel, as it
/// was last bound.
pub(super) fn press_shown(s: &mut App, pane: u64, computer: &str, cancel: bool, tx: &mut Tx) {
    let window = s.windows.get(tx.window_key());
    let held = window.panes.computers.panes.get(&pane);
    let Some(captured) = held.and_then(|held| held.approval_buttons.borrow().shown.clone()) else {
        return;
    };
    let (drawn, key) = if cancel {
        (captured.cancel.as_ref(), cancel_key(pane, computer))
    } else {
        (Some(&captured.button), button_key(pane, computer))
    };
    let Some(drawn) = drawn else {
        return;
    };
    let place = Place {
        key,
        pane,
        // A row has a Cancel only beside a typed confirmation's Confirm.
        confirm: !cancel && captured.cancel.is_some(),
        own_turn_off: false,
    };
    press(s, &place, drawn, tx);
}

/// The row: its caption, then its name and state line beside its controls
/// (a quiet Turn off, Cancel, then the main button), then any refusal and
/// note beneath.
struct Face {
    shown: Row,
    vault: Option<words::VaultRow>,
    own: Option<Own>,
}

fn draw(
    s: &InWindow,
    pane: u64,
    computer: &str,
    caption: &str,
    label: &str,
    Face { shown, vault, own }: Face,
    room: Option<f32>,
) -> Option<El> {
    let p = &s.palette;
    let tone = match shown.tone {
        Tone::Off => p.ink_3,
        Tone::On => p.ok,
        Tone::Warn => p.page_warning,
    };
    let typed = is_typed(&shown);
    let (Bound { revision, whole }, captured) = hold(s, pane, computer, &shown, room, own)?;
    // While something is under way, or a typed confirmation can't be shown
    // whole, the button is shown but takes no focus and no press; while
    // things are being checked there is none at all.
    let button = match shown.action {
        RowAction::Busy if shown.button.is_empty() => None,
        RowAction::Busy => Some(inert(shown.button.clone(), pane, computer, p)),
        RowAction::Confirm if !whole => Some(inert(shown.button.clone(), pane, computer, p)),
        action => Some(live(
            control(shown.button.clone(), &Control::Plain, Size::Compact, p),
            Place {
                key: button_key(pane, computer),
                pane,
                confirm: action == RowAction::Confirm,
                own_turn_off: computer == LOCAL_ROW && action == RowAction::TurnOff,
            },
            &captured,
            |captured| Some(&captured.button),
        )),
    };
    // The switches above have the same words, so a button that turns this on or
    // off says what it is for. A typed confirmation's own buttons don't repeat.
    let button = match shown.action {
        RowAction::Confirm => button,
        _ => button.map(|button| {
            button.label(spoken::about(
                &shown.button,
                label,
                sentences::Language::English,
            ))
        }),
    };
    let cancel = shown.cancel.then(|| {
        live(
            control(words::CANCEL, &Control::Plain, Size::Compact, p),
            Place {
                key: cancel_key(pane, computer),
                pane,
                confirm: false,
                own_turn_off: false,
            },
            &captured,
            |captured| captured.cancel.as_ref(),
        )
    });
    let turn_off = shown.turn_off.then(|| {
        live(
            control(words::TURN_OFF, &Control::Plain, Size::Compact, p),
            Place {
                key: turn_off_key(pane, computer),
                pane,
                confirm: false,
                own_turn_off: false,
            },
            &captured,
            |captured| captured.turn_off.as_ref(),
        )
        .label(spoken::about(
            words::TURN_OFF,
            label,
            sentences::Language::English,
        ))
    });
    let allow = captured
        .own
        .as_ref()
        .and_then(|own| own.allow.as_ref())
        .map(|_| {
            let captured = Rc::clone(&captured);
            let key = allow_key(pane);
            let control_key = key.clone();
            let action = Action::Allow.label();
            control(action, &Control::Plain, Size::Compact, p)
                .key(key)
                .label(spoken::about(action, label, sentences::Language::English))
                .on_press(move |s: &mut App, tx: &mut Tx| {
                    let window = s.windows.id_of(tx.window_key());
                    if super::approvers::shown(s, tx, pane)
                        && s.windows.get(window).dialog.is_none()
                        && row_observer(s, window, LOCAL_ROW, pane).is_none()
                        && here_approver(s) == captured.own
                        && let Some(press) =
                            captured.own.as_ref().and_then(|own| own.allow.as_ref())
                    {
                        crate::source::approvers::decide(s, &control_key, press, tx);
                    }
                })
        });
    let controls = (allow.is_some() || button.is_some() || cancel.is_some() || turn_off.is_some())
        .then(|| {
            row()
                .gap(S8)
                .center_y()
                .children(allow)
                .children(turn_off)
                .children(cancel)
                .children(button)
        });
    // A summary is wrapped only at its words, so a word too wide for the
    // row shows as a misfit above rather than being broken.
    let own_label = (computer == LOCAL_ROW).then(|| format!("{label}. {}", shown.status));
    let status = styled(shown.status, TEXT, tone);
    let status = if typed {
        status.wrap()
    } else {
        status.wrap_anywhere()
    };
    let words_column = col()
        .key(words_key(pane, computer))
        .w(0.)
        .grow(1.)
        .min_w(WORDS_LEAST);
    let title = styled(label, TITLE, p.ink).wrap_anywhere();
    let words_column = match own_label {
        Some(spoken) => words_column
            .role("group")
            .label(spoken)
            .child(title.a11y_hidden())
            .child(status.a11y_hidden()),
        None => words_column.child(title).child(status),
    };
    Some(
        col()
            .key(format!("approval-controls-{revision}"))
            .min_w(0.)
            .gap(S6)
            .child(
                super::super::flows::caption(caption, p)
                    .min_w(0.)
                    .wrap_anywhere(),
            )
            .child(
                row()
                    .min_w(0.)
                    .flex_wrap()
                    .gap(S10)
                    .center_y()
                    .child(words_column)
                    .children(controls),
            )
            .children(shown.refusal.map(|refusal| {
                let ink = if refusal.waits {
                    p.page_warning
                } else {
                    p.write_failure(&refusal.words)
                };
                let selectable = !s.windows.get(s.id()).gate.looks_only();
                crate::ui::refusal_text(&refusal.words, selectable, |words| {
                    styled(words, META, ink).wrap_anywhere()
                })
            }))
            .children(
                shown
                    .scope
                    .map(|scope| styled(scope, META, p.ink_3).wrap_anywhere()),
            )
            .children(
                shown
                    .note
                    .map(|note| styled(note, META, p.page_warning).wrap_anywhere()),
            )
            .children(vault.map(|vault| {
                let retry = vault.retry && captured.retry.is_some();
                row()
                    .w_full()
                    .min_w(0.)
                    .flex_wrap()
                    .gap(S10)
                    .center_y()
                    .pt(S6)
                    .child(
                        col()
                            .min_w(WORDS_LEAST)
                            .w(0.)
                            .grow(1.)
                            .gap(S6)
                            .child(
                                styled(words::SAVED_SIGN_INS_AND_KEYS, TITLE, p.ink)
                                    .wrap_anywhere(),
                            )
                            .child(styled(vault.status, TEXT, p.ink_2).wrap_anywhere()),
                    )
                    .children(retry.then(|| {
                        live(
                            control(words::TRY_VAULT_AGAIN, &Control::Plain, Size::Compact, p),
                            Place {
                                key: format!("computers-{pane}-vault-retry-{computer}"),
                                pane,
                                confirm: false,
                                own_turn_off: false,
                            },
                            &captured,
                            |captured| captured.retry.as_ref(),
                        )
                        .label(spoken::about(
                            words::TRY_VAULT_AGAIN,
                            words::SAVED_SIGN_INS_AND_KEYS,
                            sentences::Language::English,
                        ))
                    }))
            })),
    )
}

/// A control that shows what is under way but takes no focus and no press.
fn inert(label: String, pane: u64, computer: &str, p: &crate::palette::Palette) -> El {
    control_if(label, &Control::Plain, Size::Compact, false, p).key(button_key(pane, computer))
}

/// Where a control is drawn: its key, its pane, and whether it confirms a
/// typed confirmation.
struct Place {
    key: String,
    pane: u64,
    confirm: bool,
    own_turn_off: bool,
}

/// `look` drawn where `bound` says, pressing the control `pick` takes from
/// the row's controls as drawn.
fn live(
    look: El,
    bound: Place,
    captured: &Rc<Captured>,
    pick: fn(&Captured) -> Option<&RowPress>,
) -> El {
    let captured = Rc::clone(captured);
    look.key(bound.key.clone())
        .on_press(move |s: &mut App, tx: &mut Tx| {
            if (!bound.own_turn_off || here_approver(s) == captured.own)
                && let Some(drawn) = pick(&captured)
            {
                press(s, &bound, drawn, tx);
            }
        })
}

/// Even Cancel must still refer to the attempt the row showed. A Confirm
/// pressed after a resize left its summary no longer fitting whole does
/// nothing, even when the pointer went down on it before.
fn press(s: &mut App, bound: &Place, captured: &RowPress, tx: &mut Tx) {
    let press = s.press_kind(&bound.key, tx);
    let which = s.windows.id_of(tx.window_key());
    let whole = s
        .windows
        .get(which)
        .panes
        .computers
        .panes
        .get(&bound.pane)
        .is_some_and(|held| held.approval_buttons.borrow().whole);
    if bound.confirm && !whole {
        return;
    }
    captured.press(s, which, &bound.key, press);
    tx.instant();
}

/// Takes every typed confirmation an approvals row recorded at its last draw
/// as owned but not shown whole, in every window, for the poll to settle.
pub(crate) fn take_unshown(s: &App) -> Vec<Unshown> {
    let mut taken = Vec::new();
    for which in s.windows.ids() {
        for (&pane, held) in &s.windows.get(which).panes.computers.panes {
            if let Some((row, attempt)) = held.approval_buttons.borrow_mut().unshown.take() {
                taken.push(Unshown {
                    window: which,
                    pane,
                    row,
                    attempt,
                });
            }
        }
    }
    taken
}

#[cfg(test)]
tests_in! { computers: mod tests; }
