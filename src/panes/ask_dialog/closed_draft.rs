//! What the person was writing to a question when it closed. A Fonso can
//! close a question at any moment, also between two keys, so each box that
//! holds words, quotes or pictures stays where it stands and goes on taking
//! them. Its button then sends an ordinary message to the Fonso's own chat,
//! never to the closed question, and Copy and Discard stand under it. A
//! form's answers have no message box, and a closed form may have lost its
//! questions, so they show as they were written, on a card
//! ([`super::recovered`]).
//!
//! Opened again, the question shows the same: the words from the drafts
//! file, the pictures for as long as the app runs.

use std::collections::HashSet;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::time::Instant;

use alfonso_core::attachments::Staged;
use alfonso_core::drafts::{Draft, ask_key};
use alfonso_core::gate::DWELL;
use alfonso_core::input::Does;
use alfonso_core::panes::ask_dialog::closed_draft::{self as rules, Holds};
use alfonso_core::panes::ask_dialog::{asker_name, composer, photos as photo_rules};
use rune::{Color, Cursor, El, KeyEvent, LiveRegion, Tx, col, row, text};

use super::{ANSWER, ASKED, App, Dialog, InWindow, OWN_WORDS, Opened, QUESTION, SURFACE};
use super::{draft_at, photos, send};
use crate::shown::Shown;
use crate::source::reach::ChatDestination;
use crate::state::chat_writes::ClosedDraft;
use crate::state::{Which, WindowId};
use crate::ui::{pressable, scale};

/// One place in the dialog that keeps what the person wrote.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum Slot {
    /// The box for a question to the Fonso.
    Question,
    /// The box for an answer in the person's own words.
    Answer,
    /// A form's answers and their pictures, on one card.
    Form,
}

impl Slot {
    /// The field its words are kept under, and its pictures.
    fn field(self) -> &'static str {
        match self {
            Slot::Question => ASKED,
            Slot::Answer | Slot::Form => ANSWER,
        }
    }

    pub(super) fn of_field(field: &str) -> Self {
        if field == ASKED {
            Slot::Question
        } else {
            Slot::Answer
        }
    }

    /// The key of its control `control`: two slots can stand in one dialog.
    pub(super) fn key(self, control: &str) -> String {
        match self {
            Slot::Question => control.to_owned(),
            Slot::Answer => format!("{control}-answer"),
            Slot::Form => format!("{control}-form"),
        }
    }
}

/// The controls under a kept box, by the names their keys start with.
pub(super) const COPY: &str = "ask-copy-draft";
pub(super) const DISCARD: &str = "ask-discard-draft";
pub(super) const DISCARD_CANCEL: &str = "ask-discard-draft-cancel";
pub(super) const DISCARD_CONFIRM: &str = "ask-discard-draft-confirm";
pub(super) const CHAT: &str = "ask-closed-draft-chat";
/// The line that takes a sent box's place, and its button.
pub(super) const SENT: &str = "ask-closed-draft-sent";
pub(super) const OPEN_CHAT: &str = "ask-closed-draft-open-chat";
/// The line under a kept answer. The question's keeps the key it has while
/// the question waits.
const ANSWER_LINE: &str = "ask-answer-note";

/// What one opening of the dialog keeps after its question closed.
#[derive(Default)]
pub(super) struct After {
    /// The kept places, each with when it began to send to the chat. A press
    /// meant for the question can land just after that.
    kept: Vec<(Slot, Instant)>,
    /// The places whose message is on its way in the Fonso's chat.
    sent: Vec<Slot>,
    /// Why the last press sent nothing.
    failure: Option<(Slot, String)>,
    /// What Discard asks about, by [`seen`]: it drops only what the person
    /// was asked about, never a later edit.
    discarding: Option<(Slot, u64)>,
}

impl After {
    pub(super) fn sent(&self, slot: Slot) -> bool {
        self.sent.contains(&slot)
    }
}

/// Whether the ask `opened` shows no longer waits on the person.
fn ended(s: &App, opened: &Opened) -> bool {
    opened.closed.is_some()
        || opened.exchange.over.is_some()
        || (!s.data.question_move_pending(&opened.id)
            && !opened.exchange.sending
            && !opened.keep.sending
            && !s.model.asks.iter().any(|ask| ask.id == opened.id))
}

/// Whether the dialog keeps `slot` on the screen now that its question
/// closed.
pub(super) fn keeps(opened: &Opened, slot: Slot) -> bool {
    opened.after.kept.iter().any(|(held, _)| *held == slot)
        && rules::keeps(&opened.taken)
        && rules::keeps(&opened.held.borrow())
}

/// Whether a dialog whose question closed while it was open keeps its size,
/// so what stays in it doesn't move under the person's hands.
pub(super) fn holds_still(opened: &Opened) -> bool {
    opened.closed.is_none() && !(opened.after.kept.is_empty() && opened.after.sent.is_empty())
}

/// Whether the box of field `field` can be changed after its question
/// closed, also by adding a picture or taking one out.
pub(super) fn writable(s: &App, which: impl Which, ask: &str, field: &str) -> bool {
    matches!(&*s.windows.get(which).dialog, Some(Dialog::Ask(opened))
        if opened.id == ask && keeps(opened, Slot::of_field(field)))
}

/// Whether ask `ask` is a form: its questions may be gone, but not what was
/// written in them, nor that they were seen here.
fn is_form(s: &App, ask: &str) -> bool {
    let shows = |dialog: &Dialog| {
        matches!(dialog, Dialog::Ask(opened) if opened.id == ask
            && (opened.taken.form.is_some() || opened.held.borrow().form.is_some()))
    };
    Shown::peek(&s.panes.ask_dialog).ended_forms.contains(ask)
        || Shown::peek(&s.drafts).held().wrote_in_form(ask)
        || s.windows.iter().any(|window| {
            window
                .dialog
                .iter()
                .chain(window.covered_dialogs.iter().map(|(dialog, _)| dialog))
                .any(shows)
        })
}

/// What `slot` of ask `ask` holds now.
fn held(s: &App, ask: &str, slot: Slot) -> Holds {
    let state = &s.panes.ask_dialog;
    let words = match slot {
        Slot::Question | Slot::Answer => state
            .composer(ask, slot.field())
            .is_some_and(|draft| !alfonso_core::drafts::is_empty(&draft.text, &draft.quotes)),
        Slot::Form => s.drafts.held().ask_answers(ask).is_some(),
    };
    let pictures = state
        .kept
        .get(&draft_at(ask, slot.field()))
        .map_or(0, |kept| kept.pictures());
    Holds { words, pictures }
}

/// What the person sees in `slot`, as one number: a press on Discard or
/// Send stands only for this.
fn seen(s: &App, ask: &str, slot: Slot) -> u64 {
    let mut hasher = DefaultHasher::new();
    let state = &s.panes.ask_dialog;
    let field = slot.field();
    match slot {
        Slot::Question | Slot::Answer => super::field_revision(s, ask, field).hash(&mut hasher),
        Slot::Form => s.drafts.held().ask_answers(ask).hash(&mut hasher),
    }
    state.edited_at(ask, field).hash(&mut hasher);
    if let Some(kept) = state.kept.get(&draft_at(ask, field)) {
        kept.preparing.len().hash(&mut hasher);
        for photo in &kept.staged {
            crate::chat::files::picture_key(photo).hash(&mut hasher);
        }
    }
    hasher.finish()
}

/// Whether something about the ask is on its way, whose answer still
/// decides what becomes of the words here.
fn busy(s: &App, opened: &Opened) -> bool {
    opened.exchange.sending || send::with_notes::running(s, &opened.id) || trying(s, &opened.id)
}

/// Whether a try of the person's question about ask `ask` is on its way.
fn trying(s: &App, ask: &str) -> bool {
    Shown::peek(&s.panes.ask_dialog)
        .sent_questions
        .get(ask)
        .is_some_and(|question| question.state.trying())
}

/// At each frame: once the question open in the window `which` closed, takes
/// back into its box a question of the person's that wasn't recorded, and
/// keeps each place that holds something. An empty box goes away. Returns
/// whether the dialog changed.
pub(super) fn settle(s: &mut App, which: impl Which) -> bool {
    let which = s.windows.id_of(which);
    let Some(Dialog::Ask(opened)) = &*s.windows.get(which).dialog else {
        return false;
    };
    if !ended(s, opened) || !rules::keeps(&opened.taken) || !rules::keeps(&opened.held.borrow()) {
        return false;
    }
    let id = opened.id.clone();
    // An answer of the person's own can be what closed the question, before
    // its reply is here: its words are not left over then.
    let answering = send::with_notes::running(s, &id)
        || (opened.exchange.sending && !opened.exchange.sending_question);
    let returned = !trying(s, &id)
        && !answering
        && Shown::peek(&s.panes.ask_dialog)
            .sent_questions
            .contains_key(&id);
    if returned {
        give_back(s, &id);
    }
    let Some(Dialog::Ask(opened)) = &*s.windows.get(which).dialog else {
        return returned;
    };
    let answer = if is_form(s, &id) {
        Slot::Form
    } else {
        Slot::Answer
    };
    let kept = &opened.after.kept;
    let new: Vec<Slot> = [Slot::Question, answer]
        .into_iter()
        .filter(|slot| *slot == Slot::Question || !answering)
        .filter(|slot| !kept.iter().any(|(held, _)| held == slot))
        .filter(|slot| !held(s, &id, *slot).is_empty())
        .collect();
    if new.is_empty() {
        return returned;
    }
    let now = crate::gate::now(s);
    if let Some(Dialog::Ask(opened)) = &mut *s.windows.get_mut(which).dialog {
        opened.after.sent.retain(|slot| !new.contains(slot));
        opened
            .after
            .kept
            .extend(new.into_iter().map(|slot| (slot, now)));
    }
    true
}

/// Puts the person's question about ask `ask` that wasn't recorded back into
/// its box, before what they wrote since, with its pictures.
fn give_back(s: &mut App, ask: &str) {
    let key = draft_at(ask, ASKED);
    // The new words go in front of what the person is writing, so each
    // window's caret keeps its distance from the end.
    let carets: Vec<(WindowId, usize, usize)> = s
        .windows
        .ids()
        .into_iter()
        .filter_map(|window| {
            let boxes = &s.windows.find(window)?.boxes;
            let after = &Shown::peek(&boxes.asks).get(&key)?.draft.after;
            let end = after.text.len();
            Some((
                window,
                end.saturating_sub(after.anchor),
                end.saturating_sub(after.focus),
            ))
        })
        .collect();
    let state = &mut s.panes.ask_dialog;
    let Some(question) = state.sent_questions.remove(ask) else {
        return;
    };
    let written = state.composer(ask, ASKED).cloned().unwrap_or_default();
    if !question.send.files.is_empty() {
        let kept = state.kept.entry(key.clone()).or_default();
        kept.staged.splice(0..0, question.send.files);
        state.edited(ask, ASKED);
    }
    let restored = composer::restore_question(question.draft, written);
    super::set_field(s, ask, ASKED, restored);
    s.panes.ask_dialog.save_field(&mut s.drafts, ask, ASKED);
    for (window, anchor, focus) in carets {
        if let Some(window) = s.windows.live_mut(window)
            && let Some(editor) = Shown::quiet(&mut window.boxes.asks).get_mut(&key)
        {
            let after = &mut editor.draft.after;
            let end = after.text.len();
            after.set_selection(end.saturating_sub(anchor), end.saturating_sub(focus));
        }
    }
    super::unsent::each_dialog(s, ask, Opened::take_bubble_away);
}

/// Question `ask` closed. What a send of it needed goes; the words and
/// pictures the person hasn't sent stay, for as long as the app runs.
pub(super) fn close(s: &mut App, ask: &str) {
    give_back(s, ask);
    let form = is_form(s, ask);
    let state = &mut *s.panes.ask_dialog;
    if form {
        state.ended_forms.insert(ask.to_owned());
    }
    state.kept.retain(|(held, _), kept| {
        if held != ask {
            return true;
        }
        kept.send = None;
        kept.uploads.clear();
        kept.upload_computer = None;
        kept.pictures() > 0
    });
    state.drafts.retain(|(held, field), draft| {
        held != ask
            || ((field == ASKED || (field == ANSWER && !form))
                && !alfonso_core::drafts::is_empty(&draft.text, &draft.quotes))
    });
}

/// Before a closed question opens: the boxes take their words from the
/// drafts file again, unless the app still holds them.
pub(super) fn restore(s: &mut App, ask: &str) {
    let form = is_form(s, ask);
    let state = &mut s.panes.ask_dialog;
    state.restore_field(&s.drafts, ask, ASKED);
    if !form {
        state.restore_field(&s.drafts, ask, ANSWER);
    }
}

/// Forgets the words and the pictures of `slot`, and nothing else the
/// person wrote to the ask.
fn forget(s: &mut App, ask: &str, slot: Slot) {
    let state = &mut *s.panes.ask_dialog;
    state.kept.remove(&draft_at(ask, slot.field()));
    match slot {
        Slot::Question | Slot::Answer => {
            state.drafts.remove(&draft_at(ask, slot.field()));
            s.drafts.set(&ask_key(ask, slot.field()), Draft::default());
        }
        Slot::Form => {
            state
                .drafts
                .retain(|(held, field), _| held != ask || field == ASKED);
            s.drafts.forget_ask_but(ask, ASKED);
        }
    }
    s.panes.ask_dialog.edited(ask, slot.field());
}

/// Notes which asks hold something of the person's, for the mark in the
/// list of closed questions. Returns whether that changed.
pub(super) fn mark(s: &mut App) -> bool {
    let drafts = Shown::peek(&s.drafts).held();
    let state = Shown::peek(&s.panes.ask_dialog);
    let now: HashSet<&str> = drafts
        .asks_with_writing()
        .chain(
            state
                .kept
                .iter()
                .filter(|(_, kept)| kept.pictures() > 0)
                .map(|((ask, _), _)| ask.as_str()),
        )
        .collect();
    let marks = Shown::peek(&state.marks);
    if marks.len() == now.len() && now.iter().all(|ask| marks.contains(*ask)) {
        return false;
    }
    let now: HashSet<String> = now.into_iter().map(str::to_owned).collect();
    Shown::apply(&mut Shown::quiet(&mut s.panes.ask_dialog).marks, |marks| {
        *marks = now;
        true
    });
    true
}

/// Whether closed question `ask` still holds words or pictures the person
/// hasn't sent.
pub(crate) fn marked(s: &App, ask: &str) -> bool {
    Shown::peek(&s.panes.ask_dialog).marks.contains(ask)
}

/// What the send control of a kept place was drawn for: the dialog, the
/// place and what it holds, the Fonso's chat as it is reached, and whether
/// the message would wake the Fonso.
#[derive(Clone, PartialEq, Eq, Hash)]
pub(super) struct ToChat {
    opening: u64,
    pub(super) slot: Slot,
    agent: String,
    destination: ChatDestination,
    wake: bool,
    seen: u64,
}

impl ToChat {
    /// What `slot` of the dialog in the window `which` sends now; none once
    /// it isn't kept.
    pub(super) fn of(s: &App, which: impl Which, slot: Slot) -> Option<Self> {
        match &*s.windows.find(which)?.dialog {
            Some(Dialog::Ask(opened)) => Self::from(s, opened, slot),
            _ => None,
        }
    }

    pub(super) fn from(s: &App, opened: &Opened, slot: Slot) -> Option<Self> {
        let agent = opened.held.borrow().agent.clone();
        keeps(opened, slot).then(|| Self {
            opening: opened.serial,
            slot,
            destination: ChatDestination::of(&s.data, &agent),
            wake: s.person_sleeping(&agent),
            seen: seen(s, &opened.id, slot),
            agent,
        })
    }

    /// The key of the element round the control. Rune hands the end of a
    /// press to whatever stands where it began. This key is another one than
    /// round the button that sent to the question, and changes with all the
    /// button sends, so a press begun before that ends on nothing.
    pub(super) fn parent(&self, control: &str) -> String {
        let mut hasher = DefaultHasher::new();
        (self, control).hash(&mut hasher);
        format!("{control}-to-chat-{:x}", hasher.finish())
    }

    /// Whether both go to the same chat from the same place; what they
    /// carry can differ, as it does after each key typed.
    fn same_way(&self, other: &Self) -> bool {
        let mut other = other.clone();
        other.seen = self.seen;
        *self == other
    }
}

/// Why `slot`'s button is off, in words where there are some to say.
fn withheld(s: &App, opened: &Opened, slot: Slot) -> Option<String> {
    let agent = opened.held.borrow().agent.clone();
    s.chat_withholds(&agent, staged(s, &opened.id, slot))
}

fn staged<'a>(s: &'a App, ask: &str, slot: Slot) -> &'a [Staged] {
    s.panes
        .ask_dialog
        .kept
        .get(&draft_at(ask, slot.field()))
        .map_or(&[], |kept| &kept.staged)
}

/// How the send button of a kept place is drawn.
pub(super) struct Button {
    /// It has something to send, and somewhere to send it.
    pub(super) ready: bool,
    /// The chat takes no message now.
    pub(super) off: bool,
    pub(super) label: String,
    pub(super) help: String,
}

pub(super) fn button(s: &App, opened: &Opened, slot: Slot) -> Button {
    let name = name(s, opened);
    let withheld = withheld(s, opened, slot);
    let off = withheld.is_some() || busy(s, opened);
    let mac = cfg!(target_os = "macos");
    Button {
        ready: !off && !held(s, &opened.id, slot).is_empty(),
        off,
        label: rules::send_label(&name),
        help: withheld.unwrap_or_else(|| rules::send_tip(&name, mac, s.input.keys())),
    }
}

/// The name of the Fonso that asked.
pub(super) fn name(s: &App, opened: &Opened) -> String {
    let ask = opened.held.borrow();
    asker_name(&ask, s.model.agent(&ask.agent))
}

/// Return in a kept box, plain or with another key, does what the person set
/// it to do in a chat's message box. `before` is the quote whose field took
/// it. Returns whether it was such a key.
pub(super) fn key(
    s: &mut App,
    drawn: &ToChat,
    ev: &KeyEvent,
    before: Option<usize>,
    tx: &mut Tx,
) -> bool {
    let Some(does) = crate::chat::composer::chord_does(s, ev) else {
        return false;
    };
    // A held key acts once.
    if !tx.key_repeat() {
        act_on_key(s, drawn, does, before, tx);
    }
    true
}

/// Plain Return, which the text field hands to its submit.
pub(super) fn submit(s: &mut App, drawn: &ToChat, before: Option<usize>, tx: &mut Tx) {
    let does = crate::chat::composer::return_does(s);
    if !(tx.key_repeat() && matches!(does, Does::Send { .. })) {
        act_on_key(s, drawn, does, before, tx);
    }
}

fn act_on_key(s: &mut App, drawn: &ToChat, does: Does, before: Option<usize>, tx: &mut Tx) {
    let field = match drawn.slot {
        Slot::Question => QUESTION,
        Slot::Answer | Slot::Form => OWN_WORDS,
    };
    match does {
        Does::Send { steer } => {
            // A key typed just before is drawn only with the next frame, so
            // the words are compared as the window's editors showed them.
            let now = ToChat::of(s, tx.window_key(), drawn.slot);
            if now.is_some_and(|now| now.same_way(drawn)) {
                press(s, drawn.slot, field, steer, tx);
            }
        }
        // A new line; no reply is stopped from here.
        Does::NewLine | Does::HoldToInterrupt => {
            let which = s.windows.id_of(tx.window_key());
            let Some(Dialog::Ask(opened)) = &*s.windows.get(which).dialog else {
                return;
            };
            let id = opened.id.clone();
            let draft = super::field_editor(s, which, &id, drawn.slot.field());
            match before {
                Some(index) => draft.field(index).insert("\n"),
                None => draft.after.insert("\n"),
            }
            super::keep_field(s, which, &id, drawn.slot.field());
        }
    }
}

/// A press on the button drawn for `drawn`.
pub(super) fn pressed(s: &mut App, drawn: &ToChat, control: &str, tx: &mut Tx) {
    if ToChat::of(s, tx.window_key(), drawn.slot).as_ref() == Some(drawn) {
        press(s, drawn.slot, control, true, tx);
    }
}

/// Sends what `slot` holds to the Fonso's own chat, once the press on
/// `control` passes the input gate.
fn press(s: &mut App, slot: Slot, control: &str, steer: bool, tx: &mut Tx) {
    let press = s.press_kind(control, tx);
    let which = s.windows.id_of(tx.window_key());
    let now = crate::gate::now(s);
    let Some(Dialog::Ask(opened)) = &*s.windows.get(which).dialog else {
        return;
    };
    let since = opened.after.kept.iter().find(|(held, _)| *held == slot);
    // The person may have meant this press for the question, which closed
    // under their finger.
    if since.is_none_or(|(_, since)| now.saturating_duration_since(*since) < DWELL)
        || busy(s, opened)
        || withheld(s, opened, slot).is_some()
    {
        return;
    }
    let id = opened.id.clone();
    if slot != Slot::Form && !super::showed_fields(s, which, &id, &[slot.field()]) {
        tx.instant();
        return;
    }
    if !photos_ready(s, which, &id, slot, tx) || held(s, &id, slot).is_empty() {
        return;
    }
    let (Some(to), Some(draft)) = (ToChat::of(s, which, slot), message(s, which, slot, steer))
    else {
        return;
    };
    let expected = to.clone();
    s.send_closed_draft(
        draft,
        press,
        move |s, window| ToChat::of(s, window, slot).as_ref() == Some(&expected),
        tx,
        move |s, result, tx| landed(s, to, &id, result, tx),
    );
}

/// The message `slot` of the dialog in the window `which` becomes.
fn message(s: &App, which: WindowId, slot: Slot, steer: bool) -> Option<ClosedDraft> {
    let Some(Dialog::Ask(opened)) = &*s.windows.get(which).dialog else {
        return None;
    };
    let to = ToChat::from(s, opened, slot)?;
    let written = match slot {
        Slot::Question | Slot::Answer => s
            .panes
            .ask_dialog
            .composer(&opened.id, slot.field())
            .cloned()
            .unwrap_or_default(),
        Slot::Form => Draft {
            text: s.drafts.held().ask_answers(&opened.id).unwrap_or_default(),
            ..Draft::default()
        },
    };
    Some(ClosedDraft {
        agent: to.agent,
        text: rules::message(&opened.held.borrow().q, &written),
        files: staged(s, &opened.id, slot).to_vec(),
        steer,
        to: to.destination,
        wake: to.wake,
    })
}

/// Whether the pictures of `slot` are ready. While one is still being
/// prepared the press sends nothing, and the line says so until it is.
fn photos_ready(s: &mut App, which: WindowId, ask: &str, slot: Slot, tx: &mut Tx) -> bool {
    let preparing = photos::preparing(s, ask, slot.field());
    let Some(Dialog::Ask(opened)) = &*s.windows.get(which).dialog else {
        return false;
    };
    let held = opened.photo_wait(slot.field());
    let mut wait = held;
    if wait.press(preparing) {
        return true;
    }
    if wait != held
        && let Some(Dialog::Ask(opened)) = &mut *s.windows.get_mut(which).dialog
        && let Some(held) = opened.photo_wait_mut(slot.field())
    {
        *held = wait;
    }
    tx.announce(photo_rules::WAIT_FOR_PHOTOS, LiveRegion::Polite);
    false
}

/// What became of the press `pressed` stands for, on ask `ask`.
fn landed(s: &mut App, pressed: ToChat, ask: &str, result: Result<(), String>, tx: &mut Tx) {
    let slot = pressed.slot;
    if result.is_ok() {
        tx.instant();
        crate::composer_mentions::blurred(
            s,
            tx.window_key(),
            &crate::composer_mentions::BoxAt::Ask {
                ask: ask.to_owned(),
                field: match slot {
                    Slot::Question => super::MentionField::Question,
                    Slot::Answer | Slot::Form => super::MentionField::OwnWords,
                },
            },
        );
        forget(s, ask, slot);
        crate::ui::focus(tx, SURFACE);
    }
    if let Some(Dialog::Ask(opened)) = &mut *s.windows.get_mut(tx.window_key()).dialog
        && opened.id == ask
    {
        opened.after.discarding = None;
        opened.after.failure = None;
        match result {
            Ok(()) => {
                opened.after.kept.retain(|(held, _)| *held != slot);
                opened.after.sent.push(slot);
            }
            Err(reason) => opened.after.failure = Some((slot, reason)),
        }
    }
}

/// Opens the chat of the Fonso that asked, in place of the dialog. What the
/// box holds stays with the question.
fn open_chat(s: &mut App, agent: &str, tx: &mut Tx) {
    if s.agent(agent).is_none() {
        return;
    }
    s.close_dialog(tx.window_key());
    crate::notices_panel::chat::show_own_chat(s, agent, tx);
}

#[derive(Clone, Copy)]
enum Action {
    Copy,
    Discard,
    Cancel,
    Confirm,
}

fn act(s: &mut App, tx: &mut Tx, id: &str, slot: Slot, shown: u64, action: Action) {
    let which = s.windows.id_of(tx.window_key());
    let Some(Dialog::Ask(opened)) = &*s.windows.get(which).dialog else {
        return;
    };
    if opened.id != id
        || opened.document.is_some()
        || s.windows.get(which).gate.looks_only()
        || !keeps(opened, slot)
        || seen(s, id, slot) != shown
    {
        return;
    }
    let confirming = opened.after.discarding == Some((slot, shown));
    if let (Action::Copy, false) = (action, confirming) {
        let words = match slot {
            Slot::Question | Slot::Answer => s
                .panes
                .ask_dialog
                .composer(id, slot.field())
                .map(Draft::copied),
            Slot::Form => s.drafts.held().ask_answers(id),
        };
        crate::panes::document::copy_text(s, words.unwrap_or_default(), tx);
        return;
    }
    if let (Action::Confirm, true) = (action, confirming) {
        forget(s, id, slot);
        crate::ui::focus(tx, SURFACE);
    }
    let Some(Dialog::Ask(opened)) = &mut *s.windows.get_mut(which).dialog else {
        return;
    };
    match (action, confirming) {
        (Action::Discard, false) => {
            opened.after.discarding = Some((slot, shown));
            crate::ui::focus_when_shown(tx, slot.key(DISCARD_CANCEL));
        }
        (Action::Cancel, true) => {
            opened.after.discarding = None;
            crate::ui::focus_when_shown(tx, slot.key(DISCARD));
        }
        (Action::Confirm, true) => {
            opened.after.discarding = None;
            opened.after.failure = None;
            opened.after.kept.retain(|(held, _)| *held != slot);
        }
        _ => {}
    }
}

fn small(key: String, label: &'static str, ink: Color, hover: Color) -> El {
    row()
        .key(key)
        .role("button")
        .label(label)
        .focusable(true)
        .keyboard_focus_only()
        .cursor(Cursor::Pointer)
        .h(scale::CONTROL_SMALL)
        .px(scale::S8)
        .center_y()
        .radius(scale::RADIUS_CONTROL)
        .hover(hover)
        .child(
            text(label)
                .font(scale::LABEL)
                .color(ink)
                .nowrap()
                .a11y_hidden(),
        )
}

/// Whether `slot` asks before it discards, as it stands now.
pub(super) fn discarding(s: &App, opened: &Opened, slot: Slot) -> bool {
    opened.after.discarding == Some((slot, seen(s, &opened.id, slot)))
}

/// Copy and Discard for `slot`, or Discard's question. A box with nothing in
/// it any more has neither.
pub(super) fn actions(s: &App, opened: &Opened, slot: Slot) -> Vec<El> {
    let holds = held(s, &opened.id, slot);
    if holds.is_empty() {
        return Vec::new();
    }
    let shown = seen(s, &opened.id, slot);
    let p = &s.palette;
    let button = |label, key: &str, action| {
        let id = opened.id.clone();
        let ink = if matches!(action, Action::Confirm) {
            p.danger
        } else {
            p.ink
        };
        pressable(
            small(slot.key(key), label, ink, p.sheet_2),
            move |s: &mut App, tx: &mut Tx| act(s, tx, &id, slot, shown, action),
        )
    };
    if discarding(s, opened, slot) {
        return vec![
            button("Cancel", DISCARD_CANCEL, Action::Cancel),
            button("Discard draft", DISCARD_CONFIRM, Action::Confirm),
        ];
    }
    holds
        .words
        .then(|| button("Copy", COPY, Action::Copy))
        .into_iter()
        .chain([button("Discard", DISCARD, Action::Discard)])
        .collect()
}

/// What Discard asks about `slot`.
pub(super) fn discard_question(s: &App, opened: &Opened, slot: Slot) -> El {
    text(rules::discard_question(held(s, &opened.id, slot)))
        .font(scale::LABEL)
        .color(s.palette.ink)
        .truncate()
        .grow(1.)
        .shrink()
        .min_w(0.)
        .live_region(LiveRegion::Polite)
}

/// The row under a kept box's line: the Fonso's chat, then Copy and Discard.
fn controls(s: &InWindow, opened: &Opened, slot: Slot, name: &str) -> El {
    let p = &s.palette;
    let start = if discarding(s, opened, slot) {
        discard_question(s, opened, slot).px(scale::S4)
    } else {
        let chat = s.model.agent(&opened.held.borrow().agent).map(|agent| {
            let id = agent.id.clone();
            let words = rules::chat_of(name);
            pressable(
                row()
                    .key(slot.key(CHAT))
                    .role("button")
                    .label(format!("Open {words}"))
                    .focusable(true)
                    .keyboard_focus_only()
                    .cursor(Cursor::Pointer)
                    .h(scale::CONTROL_SMALL)
                    .min_w(0.)
                    .shrink()
                    .px(scale::S4)
                    .center_y()
                    .radius(scale::RADIUS_CONTROL)
                    .hover(p.sheet_2)
                    .child(
                        text(words)
                            .font(scale::LABEL)
                            .color(p.ink_2)
                            .truncate()
                            .min_w(0.)
                            .shrink()
                            .a11y_hidden(),
                    ),
                move |s: &mut App, tx: &mut Tx| open_chat(s, &id, tx),
            )
        });
        row().min_w(0.).grow(1.).shrink().children(chat)
    };
    row()
        .w_full()
        .h(scale::CONTROL_SMALL)
        .center_y()
        .gap(scale::S4)
        .child(start)
        .children(actions(s, opened, slot))
}

/// What the line of `slot` says, and in which ink.
fn line_words(s: &App, opened: &Opened, slot: Slot, name: &str) -> (String, Color) {
    let p = &s.palette;
    if let Some((_, reason)) = opened.after.failure.as_ref().filter(|(at, _)| *at == slot) {
        return (reason.clone(), p.write_failure(reason));
    }
    let wait = photo_rules::WAIT_FOR_PHOTOS;
    if opened
        .photo_wait(slot.field())
        .shows(photos::preparing(s, &opened.id, slot.field()))
    {
        return (wait.to_owned(), p.write_failure(wait));
    }
    let holds = held(s, &opened.id, slot);
    // The chat's box says these beside itself, where this dialog has only
    // the one line.
    let words = if let Some(reason) = withheld(s, opened, slot) {
        format!("{} {reason}", rules::still_here(holds))
    } else if s.person_sleeping(&opened.held.borrow().agent) {
        let wake = crate::chat::pane::wake_note(name);
        match slot {
            Slot::Form => format!("{} {wake}", rules::still_here(holds)),
            _ => format!("{} {wake}", rules::note(holds, name)),
        }
    } else if slot == Slot::Form {
        // The button beside it names the Fonso.
        rules::still_here(holds).to_owned()
    } else {
        rules::note(holds, name)
    };
    (words, p.ink_3)
}

/// The line beside the button of a form's kept answers.
pub(super) fn card_line(s: &App, opened: &Opened, name: &str) -> (String, Color) {
    line_words(s, opened, Slot::Form, name)
}

/// The line under a message box, keyed `key`, in the room its words need once
/// the question closes, which can be a second line in a narrow dialog. So
/// the box doesn't move when they take the line's place.
pub(super) fn line(key: &'static str, words: &str, ink: Color, name: &str, pictures: bool) -> El {
    let style = |words: &str| {
        text(words.to_owned())
            .font(scale::TEXT)
            .color(ink)
            .wrap()
            .wrap_anywhere()
            .w_full()
            .px(scale::S4)
    };
    let room = rules::note(
        Holds {
            words: !pictures,
            pictures: 2,
        },
        name,
    );
    let room = if words.chars().count() > room.chars().count() {
        words
    } else {
        &room
    };
    col()
        .w_full()
        .child(style(room).opacity(0.).a11y_hidden())
        .child(
            style(words)
                .key(key)
                .pin(Some(0.), Some(0.), Some(0.), None),
        )
}

/// Whether the question's box of ask `ask` holds pictures and no words.
pub(super) fn pictures_alone(s: &App, ask: &str) -> bool {
    let holds = held(s, ask, Slot::Question);
    !holds.words && holds.pictures > 0
}

/// What stands under a kept box: its line and its controls.
pub(super) fn under(s: &InWindow, opened: &Opened, slot: Slot, name: &str) -> El {
    let (words, ink) = line_words(s, opened, slot, name);
    let holds = held(s, &opened.id, slot);
    let key = match slot {
        Slot::Question => super::QUESTION_LINE,
        Slot::Answer | Slot::Form => ANSWER_LINE,
    };
    col()
        .w_full()
        .gap(scale::S2)
        .child(
            line(key, &words, ink, name, !holds.words && holds.pictures > 0)
                .live_region(LiveRegion::Polite),
        )
        .child(controls(s, opened, slot, name))
}

/// The line in the place of a box whose message went to the Fonso's chat.
pub(super) fn sent_line(s: &InWindow, opened: &Opened, slot: Slot, name: &str) -> El {
    let p = &s.palette;
    let agent = s.model.agent(&opened.held.borrow().agent);
    let open = agent.map(|agent| {
        let id = agent.id.clone();
        pressable(
            small(slot.key(OPEN_CHAT), rules::OPEN_CHAT, p.ink, p.sheet_2),
            move |s: &mut App, tx: &mut Tx| open_chat(s, &id, tx),
        )
    });
    row()
        .key(slot.key(SENT))
        .w_full()
        .min_w(0.)
        .gap(scale::S6)
        .center_y()
        .px(scale::S4)
        .child(
            text(rules::sent(name))
                .font(scale::LABEL)
                .color(p.ink_2)
                .truncate()
                .min_w(0.)
                .shrink()
                .live_region(LiveRegion::Polite),
        )
        .children(open)
}

/// For a picture: the open dialog as it stands once the message from
/// `slot` went. Nothing is sent.
pub(super) fn picture_sent(s: &mut App, slot: Slot) {
    let Some(Dialog::Ask(opened)) = &*s.windows.scene().dialog else {
        return;
    };
    let id = opened.id.clone();
    forget(s, &id, slot);
    if let Some(Dialog::Ask(opened)) = &mut *s.windows.scene_mut().dialog {
        opened.after.kept.retain(|(held, _)| *held != slot);
        opened.after.sent.push(slot);
    }
}

/// For a picture: Discard's question on what `slot` holds.
pub(super) fn picture_discarding(s: &mut App, slot: Slot) {
    let Some(Dialog::Ask(opened)) = &*s.windows.scene().dialog else {
        return;
    };
    let shown = seen(s, &opened.id, slot);
    if let Some(Dialog::Ask(opened)) = &mut *s.windows.scene_mut().dialog {
        opened.after.discarding = Some((slot, shown));
    }
}
