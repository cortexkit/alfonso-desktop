//! The dialog that asks the person to answer one device approval.

use alfonso_core::panes::device_approvals::{self, dialog as rules};
use alfonso_core::wire::device_approvals::{Answer, Card, Decision};
use rune::{Cursor, Key, KeyEvent, Mods, TextEdit, Tx, WakeKey, col};
use tokio::sync::oneshot::{Receiver, error::TryRecvError};

use super::code_entry::code_entry;
use super::own_request;
use crate::dialog::one_holder::By;
use crate::dialog::{
    CLOSE_BUTTON, Dialog, Foot, FootAction, Frame, Ground, Head, Hint, SURFACE, Weight, foot_action,
};
use crate::panes::room_list::words;
use crate::state::{App, InWindow, Which, WindowId};
use crate::ui::REGULAR;
use crate::ui::action::{self, Size, Waiting};
use crate::ui::scale::{S10, S16};

const FIELD: &str = "device-answer-code";
const SEND: &str = "device-answer-send";
const SEND_WAKE: WakeKey = WakeKey::new(0x4445_5649_4345_534e);

/// A refusal shown under the dialog's question, with whether it was
/// `setup_required` on this computer.
#[derive(PartialEq, Eq)]
struct FailureLine {
    words: String,
    setup_required: bool,
}

/// The picked card, the person's typing and the reply meant for this dialog.
pub struct Opened {
    card: Card,
    decision: Decision,
    field: TextEdit,
    reply: Option<Receiver<Answer>>,
    wait: Waiting,
    failure: Option<FailureLine>,
}

/// Opens the question for this card; opening it sends nothing. Another
/// window holding this card's question is brought to the person instead
/// ([`App::open_dialog_by`]).
pub(crate) fn open(s: &mut App, by: By<'_>, card: Card, decision: Decision) {
    if device_approvals::offers(&card, decision, &s.data.device_approvals) {
        s.open_dialog_by(
            Dialog::DeviceApproval(Box::new(Opened {
                card,
                decision,
                field: TextEdit::new(""),
                reply: None,
                wait: Waiting::Ready,
                failure: None,
            })),
            by,
        );
    }
}

impl Opened {
    /// The id of the card this question answers.
    pub(crate) fn card_id(&self) -> &str {
        &self.card.id
    }
}

fn opened_mut(s: &mut App, which: impl Which) -> Option<&mut Opened> {
    match &mut *s.windows.get_mut(which).dialog {
        Some(Dialog::DeviceApproval(opened)) => Some(opened),
        _ => None,
    }
}

/// The code field's editor, for its edit and key handlers, which Rune may
/// call once the dialog has closed.
fn field_mut(s: &mut App, which: WindowId) -> &mut TextEdit {
    s.editor_or_spare(|s| opened_mut(s, which).map(|opened| &mut opened.field))
}

/// Shows a recorded refusal without sending, for pictures of the dialog. The
/// field keeps only the digits of `typed`, as it does of typing.
pub(crate) fn recorded_refusal(s: &mut App, typed: &str, answer: Answer) {
    let first = s.windows.first_id();
    if let Some(opened) = opened_mut(s, first) {
        opened.field = TextEdit::new(super::code_entry::digits(typed));
    }
    landed(s, first, answer);
}

fn send(s: &mut App, tx: &mut Tx) {
    let own = own_request(s);
    let Some(card) = opened_mut(s, tx.window_key())
        .filter(|opened| !opened.wait.busy())
        .map(|opened| opened.card.clone())
    else {
        return;
    };
    let again = device_approvals::joins_again(&card, &s.data.device_approvals);
    let Some(opened) = opened_mut(s, tx.window_key()) else {
        return;
    };
    // The device asked to join while this question was open.
    if again && opened.decision == Decision::Approve {
        opened.failure = Some(FailureLine {
            words: device_approvals::JOINS_AGAIN.into(),
            setup_required: false,
        });
        tx.instant();
        return;
    }
    let code = match rules::code(
        &opened.card,
        opened.decision,
        &opened.field.text,
        own.as_ref(),
        again,
    ) {
        Ok(code) => code,
        Err(reason) => {
            opened.failure = Some(FailureLine {
                words: reason.into(),
                setup_required: false,
            });
            tx.instant();
            return;
        }
    };
    let decision = opened.decision;
    if !s.allows(SEND, &rules::operation(&card, decision), tx) {
        return;
    }
    tx.instant();
    let reply = s.answer_device(card, decision, code);
    let now = crate::gate::now(s);
    if let Some(opened) = opened_mut(s, tx.window_key()) {
        if reply.is_some() {
            opened.wait = Waiting::start(now);
            opened.wait.wake(now, SEND_WAKE, tx);
        } else {
            opened.failure = Some(FailureLine {
                words: rules::NO_LINK.into(),
                setup_required: false,
            });
        }
        opened.reply = reply;
    }
}

/// Return in the field or on the dialog sends; Escape is left to the modal.
pub(crate) fn key(s: &mut App, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if ev.key != Key::Enter || ev.mods != Mods::default() {
        return false;
    }
    match tx.focused() {
        // Return on Close must not take the dialog's send action.
        Some(CLOSE_BUTTON) => {
            if !tx.key_repeat() {
                tx.instant();
                s.close_dialog(tx.window_key());
            }
        }
        Some(FIELD | SURFACE | SEND) => {
            if !tx.key_repeat() {
                send(s, tx);
            }
        }
        _ => return false,
    }
    true
}

/// The answer to what the dialog in the window `window` sent.
fn landed(s: &mut App, window: WindowId, answer: Answer) {
    let setup_required = matches!(&answer, Answer::RefusedSetup(_));
    match rules::disposition(answer) {
        rules::Disposition::Close => s.close_dialog(window),
        rules::Disposition::Stay(reason) => {
            let now = crate::gate::now(s);
            if let Some(opened) = opened_mut(s, window) {
                opened.reply = None;
                let failure = FailureLine {
                    words: reason,
                    setup_required,
                };
                opened.wait =
                    opened
                        .wait
                        .answered(now, opened.failure.as_ref() == Some(&failure), true);
                opened.failure = Some(failure);
            }
        }
    }
}

/// Applies the reply belonging to each window's open dialog, if any has
/// arrived. The reply waits in the dialog that sent it, so it lands in
/// that window whichever window polls.
pub(super) fn poll(s: &mut App, tx: &mut Tx) -> bool {
    let mut landed_any = false;
    for window in s.windows.ids() {
        landed_any |= poll_in(s, window);
    }
    let now = crate::gate::now(s);
    let old = match &*s.windows.get(tx.window_key()).dialog {
        Some(Dialog::DeviceApproval(opened)) => opened.wait,
        _ => Waiting::Ready,
    };
    let next = old.advance(now);
    next.wake(now, SEND_WAKE, tx);
    if next != old
        && let Some(opened) = opened_mut(s, tx.window_key())
    {
        opened.wait = next;
        landed_any = true;
    }
    landed_any
}

fn poll_in(s: &mut App, window: WindowId) -> bool {
    // A shared look first: a mutable borrow of the dialog's cell is a write.
    if !matches!(&*s.windows.get(window).dialog, Some(Dialog::DeviceApproval(opened)) if opened.reply.is_some())
    {
        return false;
    }
    let Some(reply) = opened_mut(s, window).and_then(|opened| opened.reply.as_mut()) else {
        return false;
    };
    match reply.try_recv() {
        Ok(answer) => landed(s, window, answer),
        Err(TryRecvError::Empty) => return false,
        Err(error @ TryRecvError::Closed) => {
            landed(
                s,
                window,
                alfonso_core::wire::device_approvals::lost_answer(error),
            );
        }
    }
    true
}

/// Draws the question and, when the answer needs one, the code entry; never
/// the device's own code.
pub(crate) fn draw(s: &InWindow, opened: &Opened) -> Frame {
    let p = &s.palette;
    let own = own_request(s);
    let again = device_approvals::joins_again(&opened.card, &s.data.device_approvals);
    let prompt = rules::prompt(&opened.card, opened.decision, own.as_ref(), again);
    // The answer can go once every digit it needs is there; Return in the
    // field still says what is missing.
    let ready = rules::code(
        &opened.card,
        opened.decision,
        &opened.field.text,
        own.as_ref(),
        again,
    )
    .is_ok();
    let weight = if ready {
        Weight::Primary
    } else {
        Weight::Preparing
    };
    let button = if opened.wait.busy() {
        let label = opened.wait.words(prompt.button, rules::SENDING);
        let (control, width) =
            action::waiting_face(p, prompt.button, label, Weight::Primary, Size::Form, 240.);
        FootAction::fixed(control.key(SEND).preserve_focus_on_press(true), width)
    } else {
        foot_action(s, SEND, prompt.button, weight).bind(|button| {
            if ready {
                button
                    .focusable(true)
                    .keyboard_focus_only()
                    .preserve_focus_on_press(true)
                    .cursor(Cursor::Pointer)
                    .on_press(send)
            } else {
                button.disabled(true)
            }
        })
    };
    let hints: [Hint; 1] = [(&["Return"], rules::SEND_HINT)];
    let mut foot = Foot::new(hints);
    foot.cancel = true;
    foot.actions.push(button);
    Frame {
        width: 480.,
        label: prompt.title.clone(),
        ground: Ground::Flat(p.sheet),
        focus_surface: !prompt.needs_code,
        scroll: true,
        head: Head::new(s, prompt.title),
        body: col()
            .min_w(0.)
            .padding(S16)
            .gap(S10)
            .child(words(prompt.instructions, 12.5, REGULAR, p.ink_2).wrap_anywhere())
            .children(
                prompt
                    .needs_code
                    .then(|| code_entry(s, FIELD, &opened.field, s.id(), field_mut, key)),
            )
            .children(opened.failure.as_ref().map(|reason| {
                let line =
                    crate::ui::setup_offer::confirmation(s, &reason.words, reason.setup_required);
                crate::ui::setup_offer::element(
                    s,
                    "device-answer-setup-operator-prompt",
                    &line,
                    |text| words(text, 12., REGULAR, p.write_failure(text)).wrap_anywhere(),
                )
            })),
        foot,
    }
}

#[cfg(test)]
mod tests;

/// Clears a `setup_required` refusal on an open or covered device-answer
/// dialog once the service says it can ask. Returns whether one was cleared.
pub(crate) fn clear_setup_refusal(opened: &mut Opened) -> bool {
    let clear = opened
        .failure
        .as_ref()
        .is_some_and(|failure| failure.setup_required);
    if clear {
        opened.failure = None;
    }
    clear
}

/// The digits typed into the device-answer dialog open in `window`, for tests
/// checking that a sheet opened over it kept what the person typed.
#[cfg(test)]
pub(crate) fn typed_digits(s: &App) -> Option<String> {
    let window = s.windows.first_id();
    match &*s.windows.get(window).dialog {
        Some(crate::dialog::Dialog::DeviceApproval(opened)) => Some(opened.field.text.to_string()),
        _ => None,
    }
}
