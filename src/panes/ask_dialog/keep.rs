//! Keeping a question for later from its dialog. Park for later, beside
//! Dismiss, opens a note step: a field for an optional note in the question
//! box's place at the bottom of the column, with Cancel and Park for later
//! in the foot right under it. A kept question's foot offers Unpark
//! instead. The k key presses whichever the foot offers; in the note,
//! Return keeps and Esc cancels.
//!
//! Keeping and stopping are writes the person makes, so each passes the
//! window's input gate with exactly the operation core names for it
//! ([`answer::keeping`]), once, and leaves through the connection
//! ([`crate::source::Live::keep_for_later`]). Nothing is sent again but by
//! the person's next press. Opening the note step sends nothing. A press
//! that may not be the person's own, a screen reader's or a key with no
//! physical key behind it, first asks the computer to confirm it
//! ([`check`]).

use std::sync::atomic::{AtomicU64, Ordering};

use alfonso_core::gate::Press;
use alfonso_core::model::{AskKind, KeptForLater};
use alfonso_core::panes::ask_dialog::{self as rules, answer};
use alfonso_core::wire::ask_keep::{self, Keep};
use alfonso_core::wire::asks::Refused;
use rune::{Cursor, El, Key, KeyEvent, Mods, TextEdit, TextStyle, Tx, col, text, text_input};

use super::{Dialog, Opened, SURFACE, parts, sender};
use crate::dialog::{FootAction, Weight, foot_action, foot_action_with_icon};
use crate::icons;
use crate::source::KeepReply;
use crate::state::{App, InWindow, Which, WindowId, now_ms};
use crate::ui::{REGULAR, SEMIBOLD};

mod check;

/// The controls a keep's press is recorded under, by the gate and by the
/// run of clicks that tells a double click.
pub(super) const KEEP: &str = "keep-for-later";
pub(super) const KEEP_SEND: &str = "keep-for-later-send";
pub(super) const KEEP_CANCEL: &str = "keep-for-later-cancel";
pub(super) const STOP: &str = "stop-keeping";
/// The key of the note's field.
pub(super) const NOTE: &str = "keep-for-later-note";
/// The key of the note step's section: its caption, field and help line.
pub(super) const SECTION: &str = "keep-for-later-section";

/// The note step's caption and help line, and the room between them and
/// the field. [`note_height`] measures the section from these, so the
/// section and its measure cannot drift apart.
const CAPTION_LINE: f32 = 14.;
const GAP: f32 = 8.;
fn help_style() -> TextStyle {
    TextStyle::new(11.5, REGULAR).lh(16.)
}

/// How a test sees a keep or a stop that would be sent, and answers it in
/// place of the connection: given the question and what was asked, it
/// returns the reply as Prefrontal would send it, or nothing yet.
#[cfg(test)]
pub(crate) type Wire =
    Box<dyn FnMut(&str, &Keep) -> Option<Result<Vec<u8>, subc_client_rs::CallError>>>;

/// How keeping the open question for later stands in its dialog.
pub(super) struct Step {
    /// The note's field, while the note step is open.
    pub(super) note: Option<TextEdit>,
    /// A keep or a stop is on its way: its reply lands before another goes.
    pub(super) sending: bool,
    /// The listed edition whose Park or Unpark is waiting for its reply.
    sent_for: Option<u64>,
    /// Taken afresh from one counter for every dialog, whenever the note
    /// step opens or closes, and whenever the person changes the note's
    /// words. A press waiting for the computer check holds the number it
    /// saw, so an edit undone, or a note step cancelled and opened again,
    /// still ends the check though the words look the same.
    revision: u64,
    /// The note's words when the field's edit handler or a press last
    /// looked, which tells an edit from a caret move or a redraw.
    seen: String,
}

impl Default for Step {
    fn default() -> Self {
        Self {
            note: None,
            sending: false,
            sent_for: None,
            revision: next_revision(),
            seen: String::new(),
        }
    }
}

impl super::Opened {
    /// Whether the note of Park for later holds words.
    pub(crate) fn writes_a_parking_note(&self) -> bool {
        let note = self.keep.note.as_ref();
        note.is_some_and(|note| !note.text.trim().is_empty())
    }
}

/// The next of the revisions every dialog's [`Step`] takes from. A new
/// dialog never starts at a number an earlier one had.
fn next_revision() -> u64 {
    static REVISIONS: AtomicU64 = AtomicU64::new(1);
    REVISIONS.fetch_add(1, Ordering::Relaxed)
}

impl Step {
    /// Opens the note step with an empty note, or closes it with `None`.
    pub(super) fn set_note(&mut self, note: Option<TextEdit>) {
        self.seen.clear();
        self.note = note;
        self.revision = next_revision();
    }

    /// Whether the note's words differ from those last looked at.
    fn edited(&self) -> bool {
        self.note
            .as_ref()
            .is_some_and(|note| note.text != self.seen)
    }

    /// Takes the note's words as they stand, moving the revision when
    /// they changed since the last look.
    fn notice(&mut self) {
        if let Some(note) = &self.note
            && note.text != self.seen
        {
            self.seen.clone_from(&note.text);
            self.revision = next_revision();
        }
    }

    /// The note's editor, for the field's edit handler. Rune asks for it
    /// before it applies each key, paste or input method's change, so the
    /// words differing from the last look mean the change before this one
    /// edited them; an undo straight after an edit moves the revision too.
    fn editor(&mut self) -> &mut TextEdit {
        if self.note.is_none() {
            self.set_note(Some(TextEdit::new("")));
        }
        self.notice();
        self.note.get_or_insert_with(|| TextEdit::new(""))
    }
}

/// The ask open in the window's dialog, still waiting on the person.
fn waiting(s: &mut App, which: impl Which) -> Option<&mut Opened> {
    match &mut *s.windows.get_mut(which).dialog {
        Some(Dialog::Ask(opened)) if opened.closed.is_none() => Some(opened),
        _ => None,
    }
}

/// Whether the question open in the window may be kept or stopped now: it
/// is an ordinary question still listed and still waiting in the dialog,
/// with nothing on its way, and `kept` says whether it is kept now.
fn can_keep(s: &App, which: impl Which) -> Option<(String, bool)> {
    let Some(Dialog::Ask(opened)) = &*s.windows.get(which).dialog else {
        return None;
    };
    let ask = s.model.asks.iter().find(|ask| ask.id == opened.id)?;
    let open = opened.closed.is_none()
        && opened
            .write_at
            .as_ref()
            .is_none_or(|at| s.data.ask_ready(&opened.id, at))
        && ask.kind == AskKind::Ask
        && opened.exchange.over.is_none()
        && !opened.exchange.sending
        && !opened.keep.sending;
    open.then(|| (opened.id.clone(), ask.kept.is_some()))
}

/// The k key on the dialog: Unpark on a kept question, else Keep for
/// later.
pub(super) fn key_k(s: &mut App, tx: &mut Tx) {
    match can_keep(s, tx.window_key()) {
        Some((_, true)) => {
            let press = super::send::key_press(s, STOP, tx);
            stop(s, press, tx);
        }
        Some((_, false)) => open_note(s, tx),
        None => {}
    }
}

/// Park for later beside Dismiss: opens the note step, its field taking the
/// keyboard. Nothing is sent yet.
fn open_note(s: &mut App, tx: &mut Tx) {
    if super::reopen::start_note(s, tx) {
        return;
    }
    if !matches!(can_keep(s, tx.window_key()), Some((_, false))) {
        return;
    }
    if let Some(opened) = waiting(s, tx.window_key()) {
        opened.keep.set_note(Some(TextEdit::new("")));
        // A readied option or Dismiss stops waiting for its second press.
        opened.armed = None;
        opened.exchange.failure = None;
    }
    crate::ui::focus_when_shown(tx, NOTE);
}

/// Cancel, or Esc in the note: leaves the note step, sending nothing.
fn cancel(s: &mut App, tx: &mut Tx) {
    if let Some(Dialog::Ask(opened)) = &mut *s.windows.get_mut(tx.window_key()).dialog
        && opened.keep.note.is_some()
    {
        opened.keep.set_note(None);
    }
    crate::ui::focus(tx, SURFACE);
}

/// Park for later in the note step, or Return in its note: keeps the
/// question with the note as it stands, on `press` ([`check::submit`]).
fn send_keep(s: &mut App, press: Press, tx: &mut Tx) {
    if super::reopen::submit_note(s, press, tx) {
        return;
    }
    check::submit(s, check::Action::Keep, press, tx);
}

/// Unpark, or k on a kept question, on `press` ([`check::submit`]).
fn stop(s: &mut App, press: Press, tx: &mut Tx) {
    check::submit(s, check::Action::Stop, press, tx);
}

/// Sends `keep` about question `id`, whose press the gate let through, and
/// shows it on its way. The design sample sends nothing: it marks its own
/// question at once.
fn go(s: &mut App, which: impl Which, id: String, keep: Keep, revision: Option<u64>) {
    let edition = s.data.asks.edition_of(&id);
    let from = s.data.ask_place(&id);
    if let Some(opened) = waiting(s, which) {
        opened.keep.sending = true;
        opened.keep.sent_for = edition;
        opened.exchange.failure = None;
    }
    if s.sample() {
        let kept = match &keep {
            Keep::Keep { note } => Some(KeptForLater {
                note: note.clone(),
                at: Some(now_ms()),
            }),
            Keep::Stop => None,
        };
        s.data.keep_replies.push(KeepReply {
            ask: id,
            from,
            edition,
            result: Ok(kept),
        });
        return;
    }
    #[cfg(test)]
    if let Some(wire) = &mut s.panes.ask_dialog.keep_wire {
        if let Some(result) = wire(&id, &keep) {
            let result = ask_keep::outcome(&keep, result);
            s.data.keep_replies.push(KeepReply {
                ask: id,
                from,
                edition,
                result,
            });
        }
        return;
    }
    if !s.keep_for_later(id.clone(), keep.clone(), revision) {
        s.data.keep_replies.push(KeepReply {
            ask: id,
            from,
            edition,
            result: Err(Refused::new(answer::NO_LINK)),
        });
    }
}

/// Lands what came back from keeps and stops, at the start of a frame: the
/// question's mark changes in the asks held and on the boards that wait on
/// it, and the dialog open on it, in whichever window, leaves the note step
/// or says why nothing changed. Returns whether anything changed to draw.
pub(super) fn poll(s: &mut App, here: WindowId, tx: &mut Tx) -> bool {
    if s.data.keep_replies.is_empty() {
        return false;
    }
    for reply in std::mem::take(&mut *s.data.keep_replies) {
        land(s, here, reply, tx);
    }
    true
}

fn land(s: &mut App, here: WindowId, reply: KeepReply, tx: &mut Tx) {
    let KeepReply {
        ask,
        from,
        mut result,
        edition,
    } = reply;
    if let Err(refused) = &mut result
        && sender::find(s, |opened| opened.id == ask).is_some_and(|(_, opened)| {
            opened.keep.sending
                && opened.keep.sent_for == edition
                && opened.write_at.as_ref().is_some_and(|at| at.place == from)
        })
    {
        super::send::move_refusal(s, &ask, from.computer(), edition, refused);
    }
    let current = s.data.asks.edition_of(&ask) == edition;
    if current && let Ok(kept) = &result {
        s.data.asks.set_kept(&ask, kept.clone());
        if let Some(held) = s.model.asks.iter_mut().find(|held| held.id == ask)
            && held.kept != *kept
        {
            held.kept = kept.clone();
            s.model.mark_kept_waits();
        }
    }
    let Some((window, _)) = sender::find(s, |opened| opened.id == ask) else {
        return;
    };
    let in_front = matches!(&*s.windows.get(window).dialog, Some(Dialog::Ask(opened))
        if opened.id == ask);
    let Some(opened) = sender::in_window_mut(&mut s.windows, window, &ask) else {
        return;
    };
    if !opened.keep.sending || opened.keep.sent_for != edition {
        return;
    }
    opened.keep.sending = false;
    opened.keep.sent_for = None;
    if !current
        && !result
            .as_ref()
            .is_err_and(|r| r.missing || r.move_refusal.is_some())
        && !result
            .as_ref()
            .is_ok_and(|mark| s.model.asks.iter().any(|q| q.id == ask && &q.kept == mark))
    {
        return;
    }
    let left_note = opened.keep.note.is_some();
    match result {
        Ok(_) => opened.keep.set_note(None),
        Err(refused) => {
            // A refusal keeps the note as written, for the person to keep
            // it again; a question that is over offers nothing more.
            if opened.exchange.turned_away(refused).over {
                opened.keep.set_note(None);
            }
        }
    }
    // The note's field left the dialog with the keyboard in it: the
    // keyboard goes back to the dialog.
    if left_note && opened.keep.note.is_none() && window == here && in_front {
        crate::ui::focus(tx, SURFACE);
    }
}

/// Park for later beside Dismiss.
pub(super) fn keep_action(s: &App) -> FootAction {
    foot_action_with_icon(
        s,
        KEEP,
        rules::KEEP_FOR_LATER,
        Weight::Plain,
        Some(&icons::BOOKMARK),
    )
    .bind(|button| {
        button
            .help(rules::KEEP_TIP)
            .focusable(true)
            .keyboard_focus_only()
            .cursor(Cursor::Pointer)
            .on_press(|s: &mut App, tx: &mut Tx| {
                // Opening the step sends nothing, but a click that only
                // brought the window forward still does nothing.
                if s.press_kind(KEEP, tx) != Press::Refused {
                    open_note(s, tx);
                }
            })
    })
}

/// Unpark, in Park for later's place on a kept question; shown on
/// its way while its reply hasn't landed.
pub(super) fn stop_action(s: &App, sending: bool) -> FootAction {
    foot_action_with_icon(
        s,
        STOP,
        rules::STOP_KEEPING,
        if sending {
            Weight::Preparing
        } else {
            Weight::Plain
        },
        Some(&icons::BOOKMARK),
    )
    .bind(|button| {
        button
            .help(rules::STOP_KEEPING_TIP)
            .focusable(true)
            .keyboard_focus_only()
            .cursor(Cursor::Pointer)
            .on_press(|s: &mut App, tx: &mut Tx| {
                let press = s.press_kind(STOP, tx);
                stop(s, press, tx);
            })
    })
}

/// The note step's foot: Cancel, then Park for later, which sends.
pub(super) fn note_actions(s: &App, sending: bool) -> [FootAction; 2] {
    let cancel = foot_action(s, KEEP_CANCEL, rules::CANCEL_KEEPING, Weight::Plain).bind(|button| {
        button
            .focusable(true)
            .keyboard_focus_only()
            .cursor(Cursor::Pointer)
            .on_press(|s: &mut App, tx: &mut Tx| cancel(s, tx))
    });
    let keep = foot_action_with_icon(
        s,
        KEEP_SEND,
        rules::KEEP_FOR_LATER,
        Weight::Primary,
        Some(&icons::BOOKMARK),
    )
    .bind(move |button| {
        let button = button
            .focusable(true)
            .focus_on_press()
            .cursor(Cursor::Pointer);
        if sending {
            crate::ui::action::dim_waiting(button)
        } else {
            button.on_press(|s: &mut App, tx: &mut Tx| {
                let press = s.press_kind(KEEP_SEND, tx);
                send_keep(s, press, tx);
            })
        }
    });
    [cancel, keep]
}

/// The note step's section, which stands in the question box's place at
/// the bottom of the column, right above the foot's Cancel and Park for
/// later, the buttons that open and send it: its caption, the note's field,
/// and what keeping does. `name` is the Alfonso that asked.
pub(super) fn note_section(s: &InWindow, note: &TextEdit, name: &str) -> El {
    let p = &s.palette;
    let window = s.id();
    // The words of the dialog's message boxes, as far in from the edge as
    // theirs, so the field stands as tall as a message box with one line.
    let (words, inset) = parts::box_words(&s.kit);
    let field = text_input(note, words)
        .key(NOTE)
        .label(rules::KEEP_NOTE_LABEL)
        .single_line()
        .max_len(ask_keep::NOTE_LIMIT)
        .color(p.ink)
        .caret(p.ink, p.text_selection)
        .w_full()
        .min_w(0.)
        .padding(inset)
        .on_edit(move |s: &mut App| {
            s.editor_or_spare(|s| match &mut *s.windows.get_mut(window).dialog {
                Some(Dialog::Ask(opened)) => Some(opened.keep.editor()),
                _ => None,
            })
        })
        // The step opens for writing the note, so the note takes the
        // keyboard as it appears.
        .autofocus()
        .on_submit(|s: &mut App, tx: &mut Tx| {
            let press = super::send::key_press(s, KEEP_SEND, tx);
            send_keep(s, press, tx);
        });
    // The same face as the question box whose place it takes, and as the
    // box for an answer in the person's own words beside it.
    let field = parts::box_face(field, parts::BOX_RADIUS, p);
    col()
        .key(SECTION)
        .w_full()
        .gap(GAP)
        .child(
            text(rules::KEEP_CAPTION.to_uppercase())
                .font(TextStyle::new(11., SEMIBOLD).lh(CAPTION_LINE))
                .color(p.ink_3),
        )
        .child(field)
        .child(
            text(rules::keep_help(name))
                .font(help_style())
                .color(p.ink_3)
                .wrap(),
        )
}

/// How tall [`note_section`] stands in a column `width` points wide, with
/// its help line wrapped to that width, drawn with `kit`. An open document
/// in the column gives up this much of its height, so the section fits
/// under it without the column measuring the section first.
pub(super) fn note_height(kit: &rune_kit::Kit, name: &str, width: f32) -> f32 {
    let (words, inset) = parts::box_words(kit);
    let field = words.line_height + 2. * (inset + parts::BOX_EDGE);
    let (_, help) = rune::text::measure(&rules::keep_help(name), &[], help_style(), Some(width));
    CAPTION_LINE + GAP + field + GAP + help
}

/// Esc while the note step is open, with the keyboard in the note or on
/// the dialog itself: it leaves the note step and keeps the dialog open,
/// where Esc would otherwise close it with the note written. In another of
/// the dialog's fields, Esc still leaves that field. Returns whether the
/// key was taken.
pub(super) fn escape(s: &mut App, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if ev.key != Key::Escape || ev.mods != Mods::default() {
        return false;
    }
    let Some(Dialog::Ask(opened)) = &*s.windows.get(tx.window_key()).dialog else {
        return false;
    };
    let Some(note) = &opened.keep.note else {
        return false;
    };
    let focused = tx.focused();
    if !(note.focused || focused == Some(NOTE) || focused == Some(SURFACE)) {
        return false;
    }
    cancel(s, tx);
    true
}
