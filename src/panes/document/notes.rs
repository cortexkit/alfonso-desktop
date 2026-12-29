//! A document's note fields, selection and exchange with its review.

mod check;
#[cfg(test)]
pub(crate) mod check_support;
mod draw;
mod quote;
pub(super) mod scene;
#[cfg(test)]
tests_in! { document: mod tests; }
pub(crate) mod with_answer;
pub(crate) use check::{DrawnSend, Origin};
pub(super) use draw::{frame_footer, panels};

use std::collections::HashMap;

use alfonso_core::gate::{Operation, Press};
use alfonso_core::history::Document;
use alfonso_core::model::Model;
use alfonso_core::panes::ask_dialog::notes_with_answer as with_notes;
use alfonso_core::panes::document::{
    self,
    notes::{self as rules, KeyAction, sending},
};
use alfonso_core::wire::notes::Notes;
use alfonso_core::wire::reviews::{Kind, MarkState, NotSent, Sent, Subject, Unread};
use rune::{Key, KeyEvent, Mods, SelectionChange, TextEdit, Tx};

use super::{Body, active, active_mut};
use crate::drafts::DraftsFile;
use crate::source::reach::WritePlace;
use crate::source::{Data, DocumentNotesReply};
use crate::state::{App, InWindow, Which};

const SEND: &str = "send-notes";
/// Said when the computer the notes were to go to is no longer the one.
const MOVED: &str = "The connection changed. Your notes weren\u{2019}t sent.";
/// The field that writes a reply under a sent note.
const REPLY_FIELD: &str = "note-reply";

#[cfg(test)]
pub(crate) type Wire =
    Box<dyn FnMut(&Operation, alfonso_core::wire::Op, Vec<u8>) -> Result<Sent, NotSent>>;

#[derive(Default)]
pub(super) struct State {
    activity: sending::Activity,
    /// Where each round on its way went and whose notes it carries, until
    /// it ends.
    sent_to: HashMap<String, SentTo>,
    /// The rounds a computer answered with no such review, while the app
    /// asks where their Fonso lives now.
    unlisted: Vec<UnlistedRound>,
    #[cfg(test)]
    wire: Option<Wire>,
    #[cfg(test)]
    hold_lookup: bool,
    #[cfg(test)]
    held_lookup: Option<(Operation, WritePlace)>,
    /// Keeps each round's answer back for the test to land later.
    #[cfg(test)]
    hold_round: bool,
    #[cfg(test)]
    held_rounds: Vec<DocumentNotesReply>,
}

/// A round for the document under `key`, whose computer `sent_to` knows no
/// such review, with its reason. The notes stay on their way until it is
/// known whether the review of the Fonso `agent` is there no more.
struct UnlistedRound {
    key: String,
    review: String,
    agent: String,
    from: Option<String>,
}

struct SentTo {
    place: WritePlace,
    agent: Option<String>,
    review: Option<String>,
}

pub(super) struct View {
    subject: Subject,
    key: String,
    /// The answer selected from a question; no lookup by file is needed.
    known_review: Option<String>,
    /// The opening of the document these notes are on ([`super::Opened`]).
    serial: u64,
    /// The chat session a file came from, which names whom its notes go
    /// to; none for an attachment.
    from: Option<(String, String)>,
    root: String,
    addressee: String,
    opened: bool,
    editing: Option<Editing>,
    writing: bool,
    selected: bool,
    pointer: Option<[f32; 2]>,
    bar: Option<[f32; 2]>,
    lit: Option<u64>,
    selection_error: Option<&'static str>,
    // A fictional selection drawn by a sample scene, never a clipboard selection.
    sample_selection: Option<std::ops::Range<usize>>,
    // Sample cards are drawn without putting notes in the person's drafts.
    sample_notes: Option<Notes>,
    sample_scroll: bool,
    /// The reply field open under a sent note.
    replying: Option<Replying>,
}

/// The reply field under sent note `note` of review `review`. `editing`
/// names the waiting reply Edit opened it for, whose words `was` Add reply
/// replaces.
struct Replying {
    review: String,
    note: String,
    editing: Option<String>,
    was: String,
    text: TextEdit,
}

impl Replying {
    /// Whether it holds words that are nowhere else yet.
    fn holds_words(&self) -> bool {
        !self.text.text.trim().is_empty() && self.text.text != self.was
    }
}

/// What a reply field held when it went without Add reply or Cancel. Those
/// are the person's own word on it; a field that closes for any other reason
/// must not take their words with it.
pub(crate) struct Unfinished {
    pub(crate) on: OnReview,
    pub(crate) note: String,
    /// The waiting reply the field was opened on.
    pub(crate) editing: Option<String>,
    pub(crate) text: String,
}

impl Unfinished {
    /// Puts the words with the person's other drafts, as Add reply does.
    pub(crate) fn keep(self, s: &mut App, which: impl Which) -> bool {
        let at = s.app_clock_ms();
        change_drafts(s, which, &self.on.key, &self.on.subject, |notes| {
            let to = (self.on.review.as_str(), self.note.as_str());
            notes.put_reply(self.editing.as_deref(), to, &self.text, at)
        })
    }
}

/// Which of a window's dialogs go.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Closing {
    OnTop,
    /// Only the covered one at this index of the window's covered dialogs.
    Under(usize),
    /// The one on top and those it covers.
    Every,
}

/// The documents that `closing` takes from the window `which` go: a reply
/// still being written in one of them becomes a waiting one.
pub(crate) fn keep_replies(s: &mut App, which: impl Which, closing: Closing) {
    let window = s.windows.get(which);
    let writes = super::writes_a_reply;
    let on_top =
        !matches!(closing, Closing::Under(_)) && window.dialog.as_ref().is_some_and(writes);
    let goes = |at: usize| match closing {
        Closing::OnTop => false,
        Closing::Under(only) => at == only,
        Closing::Every => true,
    };
    let mut under = window.covered_dialogs.iter().enumerate();
    let covered = under.any(|(at, (under, _))| goes(at) && writes(under));
    let mut taken = Vec::new();
    let mut take = |dialog: &mut crate::dialog::Dialog| {
        let notes = super::opened_mut(dialog).and_then(|opened| opened.notes.as_mut());
        taken.extend(notes.and_then(View::take_reply));
    };
    // Reached only where there is something to take: a mutable look builds
    // the dialog again.
    if on_top && let Some(dialog) = &mut *s.windows.get_mut(which).dialog {
        take(dialog);
    }
    if covered {
        let under = s.windows.get_mut(which).covered_dialogs.iter_mut();
        for (_, (under, _)) in under.enumerate().filter(|(at, _)| goes(*at)) {
            take(under);
        }
    }
    for unfinished in taken {
        unfinished.keep(s, which);
    }
}

struct Editing {
    id: String,
    text: TextEdit,
    replacement: Option<TextEdit>,
}

impl View {
    pub(super) fn new(
        document: &Document,
        serial: u64,
        bytes: &[u8],
        (data, drafts): (&Data, &DraftsFile),
        model: &Model,
    ) -> Option<Self> {
        let subject = rules::subject(document, bytes, |harness, session| {
            alfonso_core::live_context::agent_of_session(
                harness,
                session,
                &data.residences,
                &data.owners,
            )
        })?;
        let from = match document {
            Document::File { from, .. } => from.clone(),
            _ => None,
        };
        Some(Self::for_subject(
            subject,
            serial,
            from,
            None,
            (data, drafts),
            model,
        ))
    }

    pub(super) fn for_question(
        (ask, artifact, review): (&str, &str, &str),
        serial: u64,
        bytes: &[u8],
        data: (&Data, &DraftsFile),
        model: &Model,
    ) -> Self {
        let subject = rules::artifact_subject(ask, artifact, bytes);
        Self::for_subject(subject, serial, None, Some(review.to_owned()), data, model)
    }

    fn for_subject(
        subject: Subject,
        serial: u64,
        from: Option<(String, String)>,
        known_review: Option<String>,
        (data, drafts): (&Data, &DraftsFile),
        model: &Model,
    ) -> Self {
        Self {
            key: drafts.notes_key_of(&subject, data.reviews_computer(&subject).as_deref()),
            known_review,
            serial,
            from,
            root: format!("document-note-markdown-{serial}"),
            addressee: rules::addressee(&subject, model),
            subject,
            opened: false,
            editing: None,
            writing: false,
            selected: false,
            pointer: None,
            bar: None,
            lit: None,
            selection_error: None,
            sample_selection: None,
            sample_notes: None,
            sample_scroll: false,
            replying: None,
        }
    }

    fn review<'a>(&'a self, activity: &'a sending::Activity) -> Option<&'a str> {
        self.known_review
            .as_deref()
            .or_else(|| activity.review(&self.key))
    }

    fn selection(
        &self,
        source: &str,
        selection: Option<&rune::TextSelection>,
    ) -> Option<std::ops::Range<usize>> {
        let selection = selection?;
        let markdown = document::markdown_line::formatted_source(source);
        rune_kit::markdown::selection_source(&markdown, selection, &self.root)
    }

    pub(super) fn hint_body(&self, can_send: bool) -> document::ReaderBody {
        document::ReaderBody::Notes {
            writing: self.writing,
            selected: self.selected,
            can_send,
        }
    }

    /// Whether the reply field holds words.
    pub(super) fn writes_a_reply(&self) -> bool {
        self.replying.as_ref().is_some_and(Replying::holds_words)
    }

    /// Takes the reply field away, and what it held to keep.
    fn take_reply(&mut self) -> Option<Unfinished> {
        let field = self.replying.take_if(|field| field.holds_words())?;
        Some(Unfinished {
            on: on_review(self, &field.review),
            note: field.note,
            editing: field.editing,
            text: field.text.text.clone(),
        })
    }

    pub(super) fn escape_action(&self) -> Option<&'static str> {
        if self.writing {
            Some(rules::KEEP_DRAFT)
        } else {
            self.bar.is_some().then_some("Clear selection")
        }
    }
}

fn shown(s: &App, which: impl Which) -> Option<(&View, &str)> {
    let view = active(s, which)?;
    let Body::Markdown(source) = &view.body else {
        return None;
    };
    view.compare_from
        .is_none()
        .then_some((view.notes.as_ref()?, source))
}

/// The review whose sent notes stand beside the document open in window
/// `which`, once it is found: the poll reads it again while it shows, as it
/// does a review in the reader.
pub(crate) fn review_in_sight(s: &App, which: impl Which) -> Option<&str> {
    let (view, _) = shown(s, which)?;
    view.review(&s.documents.notes.activity)
}

fn shown_mut(s: &mut App, which: impl Which) -> Option<&mut View> {
    let view = active_mut(&mut s.windows.get_mut(which).dialog)?;
    if view.compare_from.is_some() || !matches!(view.body, Body::Markdown(_)) {
        return None;
    }
    view.notes.as_mut()
}

fn save(s: &mut App, which: impl Which, key: &str, notes: Notes) -> bool {
    if s.windows.get(which).gate.looks_only() {
        return false;
    }
    s.drafts.set_notes(key, notes);
    true
}

/// A fresh opening, not another frame, can try again after a failed read.
#[derive(Default)]
pub(super) enum Recipient {
    #[default]
    NotAsked,
    Waiting,
    Settled,
}

/// A former chat may no longer be anyone's home. Only the visible file
/// can start its lookup, and only that file's own session can supply the
/// recipient. Don't hash the document on every frame while waiting.
pub(super) fn recipient(
    view: &mut super::Opened,
    data: &mut Data,
    drafts: &DraftsFile,
    model: &Model,
) -> bool {
    if view.notes.is_some() || !view.screen.get_mut().visible {
        return false;
    }
    let (
        Some(markdown),
        Document::File {
            from: Some(key), ..
        },
    ) = (&mut view.markdown, &view.document)
    else {
        return false;
    };
    if matches!(markdown.recipient, Recipient::Settled) {
        return false;
    }
    if key.0.trim().is_empty() || key.1.trim().is_empty() || data.chat_elsewhere(key) {
        markdown.recipient = Recipient::Settled;
        return false;
    }
    if matches!(markdown.recipient, Recipient::NotAsked) {
        markdown.recipient = Recipient::Waiting;
        crate::shown::Shown::quiet(&mut data.owners).want([(key.0.as_str(), key.1.as_str())]);
    }
    if data.owners.pending(key) {
        return false;
    }
    markdown.recipient = Recipient::Settled;
    if data.owners.agent(&key.0, &key.1).is_none() {
        return false;
    }
    let Some(source) = (match &view.body {
        Body::Markdown(source) => Some(source),
        Body::Source { .. } => markdown.formatted.as_ref(),
        _ => None,
    }) else {
        return false;
    };
    view.notes = View::new(
        &view.document,
        view.serial,
        source.as_bytes(),
        (data, drafts),
        model,
    );
    view.notes.is_some()
}

pub(super) fn poll(s: &mut App, which: impl Which) -> bool {
    let Some((view, source)) = shown(s, which).filter(|(view, _)| !view.opened) else {
        return false;
    };
    let (key, subject, known) = (
        view.key.clone(),
        view.subject.clone(),
        view.known_review.clone(),
    );
    let moved = if let Some(mut notes) = s.drafts.notes(&key).cloned()
        && notes.rebase(&subject, source)
    {
        save(s, which, &key, notes)
    } else {
        false
    };
    let Some(live) = &*s.live else { return moved };
    if !live.can_read_document_notes() {
        return moved;
    }
    let sending::Opening { read, find } = s.documents.notes.activity.opening(&key);
    if let Some(id) = known.as_deref().or(read) {
        live.read_document_review(&mut s.data, id.to_owned(), false);
    }
    if known.is_none() && find && live.find_document_review(&s.data, key.clone(), subject, None) {
        s.documents.notes.activity.looking(&key);
    }
    if let Some(view) = shown_mut(s, which) {
        view.opened = true;
    }
    moved
}

fn selected(s: &mut App, change: &SelectionChange, tx: &mut Tx) {
    let Some((view, source)) = shown(s, tx.window_key()) else {
        return;
    };
    let selected = rules::has_selection(view.selection(source, change.selection()));
    let bar = (!change.dragging() && selected).then(|| view.pointer.unwrap_or([0., 0.]));
    let framed = matches!(
        *s.windows.get(tx.window_key()).dialog,
        Some(crate::dialog::Dialog::Document(_))
    );
    let selected = framed && selected;
    if view.bar != bar || view.selected != selected {
        let view = shown_mut(s, tx.window_key()).expect("the selected document still shows");
        view.bar = bar;
        view.selected = selected;
    } else {
        tx.live_only();
    }
}

pub(super) fn key(s: &mut App, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let Some((view, source)) = shown(s, tx.window_key()) else {
        return false;
    };
    let alt_letter;
    let key = match &ev.key {
        Key::Enter => "enter",
        Key::Escape => "escape",
        // Option-C may type “ç”; the shortcut follows the layout's C key.
        Key::Text(_) if ev.mods.alt && tx.key_base() == Some('c') => "c",
        Key::Text(key) => key,
        Key::Command(letter) => {
            alt_letter = letter.to_ascii_lowercase().to_string();
            &alt_letter
        }
        _ => return false,
    };
    let writing = tx.focus_within("note-fields");
    let selection = view.selection(source, tx.text_selection());
    let Some(action) = rules::key(
        key,
        ev.mods.cmd,
        ev.mods.alt,
        ev.mods != Mods::default(),
        writing,
        view.bar.is_some(),
        rules::has_selection(selection),
    ) else {
        return false;
    };
    match action {
        KeyAction::Send => {
            let press = s.key_press(tx);
            send(s, tx, press);
        }
        KeyAction::Keep => keep(s, tx),
        KeyAction::Whole => whole(s, tx),
        KeyAction::Passage(kind) => start(s, kind, tx),
        KeyAction::ClearSelection => {
            if let Some(view) = shown_mut(s, tx.window_key()) {
                view.bar = None;
            }
            tx.clear_text_selection();
        }
    }
    true
}

fn start(s: &mut App, kind: Kind, tx: &mut Tx) {
    let Some((view, source)) = shown(s, tx.window_key()) else {
        return;
    };
    let selection = view.selection(source, tx.text_selection());
    match rules::passage(source, selection) {
        Ok(Some(passage)) => {
            if add(s, kind, Some(passage), tx) {
                tx.clear_text_selection();
                if let Some(view) = shown_mut(s, tx.window_key()) {
                    view.bar = None;
                }
            }
        }
        Ok(None) => {}
        Err(words) => {
            if let Some(view) = shown_mut(s, tx.window_key()) {
                view.selection_error = Some(words);
            }
        }
    }
}

pub(super) fn whole(s: &mut App, tx: &mut Tx) {
    add(s, rules::WHOLE_KIND, None, tx);
}

fn add(
    s: &mut App,
    kind: Kind,
    passage: Option<alfonso_core::wire::reviews::Passage>,
    tx: &mut Tx,
) -> bool {
    let Some((view, _)) = shown(s, tx.window_key()) else {
        return false;
    };
    let key = view.key.clone();
    let mut notes = s
        .drafts
        .notes(&key)
        .cloned()
        .unwrap_or_else(|| Notes::new(view.subject.clone()));
    let id = notes.add(kind, passage);
    if !save(s, tx.window_key(), &key, notes) {
        return false;
    }
    edit(s, &id, tx);
    true
}

fn edit(s: &mut App, id: &str, tx: &mut Tx) {
    let Some((view, _)) = shown(s, tx.window_key()) else {
        return;
    };
    let Some(draft) = s
        .drafts
        .notes(&view.key)
        .filter(|notes| !notes.in_flight(id))
        .and_then(|notes| notes.drafts.iter().find(|d| d.client_id == id))
    else {
        return;
    };
    let editing = Editing {
        id: id.to_string(),
        text: crate::drafts::words(&draft.text),
        replacement: rules::fields(draft.kind)
            .replacement
            .map(|_| crate::drafts::words(draft.replacement.as_deref().unwrap_or_default())),
    };
    let field = if editing.replacement.is_some() {
        "note-replacement"
    } else {
        "note-text"
    };
    tx.instant();
    tx.scroll_into_view(field);
    crate::ui::focus_when_shown(tx, field);
    if let Some(view) = shown_mut(s, tx.window_key()) {
        view.editing = Some(editing);
        view.selection_error = None;
        s.windows.get_mut(tx.window_key()).work_search.leave();
    }
}

fn edited(s: &mut App, which: impl Which) {
    s.windows.get_mut(which).work_search.leave();
    let Some((view, _)) = shown(s, which) else {
        return;
    };
    let Some(editing) = &view.editing else { return };
    let key = view.key.clone();
    let Some(mut notes) = s.drafts.notes(&key).cloned() else {
        return;
    };
    if notes.edit(
        &editing.id,
        Some(editing.text.text.clone()),
        editing.replacement.as_ref().map(|r| r.text.clone()),
    ) {
        save(s, which, &key, notes);
    }
}

/// Puts a voice message's words into note `note`'s text with `put`, while
/// the window `which` writes it, and keeps the draft as typing does.
pub(crate) fn voice_words(
    s: &mut App,
    which: impl Which,
    note: &str,
    put: impl FnOnce(&mut TextEdit),
) {
    let Some(editing) = shown_mut(s, which)
        .and_then(|view| view.editing.as_mut())
        .filter(|editing| editing.id == note)
    else {
        return;
    };
    put(&mut editing.text);
    edited(s, which);
}

/// Where note `editing` of the notes `view` shows records a voice message.
fn voice_spot(s: &InWindow, view: &View, editing: &Editing) -> crate::voice::Spot {
    crate::voice::Spot {
        at: crate::voice::VoiceBox::Note {
            window: s.id(),
            note: editing.id.clone(),
        },
        alfonso: rules::agent_of(&view.subject, &s.model),
        prefix: "note".into(),
        field: "note-text".into(),
    }
}

fn keep(s: &mut App, tx: &mut Tx) {
    if let Some(view) = shown_mut(s, tx.window_key()) {
        view.editing = None;
        crate::ui::focus(tx, crate::dialog::SURFACE);
    }
}

/// Where the margin's drafts on sent notes of review `review` go.
fn on_review(view: &View, review: &str) -> OnReview {
    OnReview {
        review: review.to_owned(),
        key: view.key.clone(),
        subject: view.subject.clone(),
    }
}

/// Opens the reply field under sent note `note` of review `review`. One open
/// under another note leaves its words there as a waiting reply.
fn open_reply(s: &mut App, review: &str, note: &str, tx: &mut Tx) {
    keep_replies(s, tx.window_key(), Closing::OnTop);
    if let Some(view) = shown_mut(s, tx.window_key()) {
        view.replying = Some(Replying {
            review: review.to_owned(),
            note: note.to_owned(),
            editing: None,
            was: String::new(),
            text: TextEdit::new(""),
        });
        tx.instant();
        crate::ui::focus_when_shown(tx, REPLY_FIELD);
    }
}

/// Opens the reply field on waiting reply `id`, with its words `text`.
fn edit_reply(s: &mut App, id: &str, text: &str, tx: &mut Tx) {
    keep_replies(s, tx.window_key(), Closing::OnTop);
    let Some((view, _)) = shown(s, tx.window_key()) else {
        return;
    };
    let Some((review, note)) = s
        .drafts
        .notes(&view.key)
        .and_then(|notes| notes.replies.iter().find(|r| r.id == id))
        .map(|reply| (reply.review.clone(), reply.note.clone()))
    else {
        return;
    };
    if let Some(view) = shown_mut(s, tx.window_key()) {
        view.replying = Some(Replying {
            review,
            note,
            editing: Some(id.to_owned()),
            was: text.to_owned(),
            text: crate::drafts::words(text),
        });
        tx.instant();
        crate::ui::focus_when_shown(tx, REPLY_FIELD);
    }
}

/// Puts the reply field's words at the end of its note's thread, or in
/// place of the waiting reply it edits, and closes it.
fn add_reply(s: &mut App, tx: &mut Tx) {
    let Some((view, _)) = shown(s, tx.window_key()) else {
        return;
    };
    let Some(replying) = &view.replying else {
        return;
    };
    let on = on_review(view, &replying.review);
    let (note, editing, text) = (
        replying.note.clone(),
        replying.editing.clone(),
        replying.text.text.clone(),
    );
    if text.trim().is_empty() {
        return;
    }
    if editing.is_some() && !replying.holds_words() {
        return close_reply(s, tx);
    }
    let at = s.app_clock_ms();
    if change_drafts(s, tx.window_key(), &on.key, &on.subject, |notes| {
        notes.put_reply(editing.as_deref(), (&on.review, &note), &text, at)
    }) {
        close_reply(s, tx);
    }
}

/// Closes the reply field, keeping nothing it held.
fn close_reply(s: &mut App, tx: &mut Tx) {
    if let Some(view) = shown_mut(s, tx.window_key()) {
        view.replying = None;
        crate::ui::focus(tx, crate::dialog::SURFACE);
    }
}

/// Removes waiting reply `id`.
fn remove_reply(s: &mut App, id: &str, tx: &mut Tx) {
    let Some((view, _)) = shown(s, tx.window_key()) else {
        return;
    };
    let (key, subject) = (view.key.clone(), view.subject.clone());
    change_drafts(s, tx.window_key(), &key, &subject, |notes| {
        notes.remove_reply(id)
    });
}

/// Gives sent note `note` of review `review` a state that waits with the
/// person's other drafts.
fn mark(s: &mut App, review: &str, note: &str, state: MarkState, tx: &mut Tx) {
    let Some((view, _)) = shown(s, tx.window_key()) else {
        return;
    };
    let on = on_review(view, review);
    change_drafts(s, tx.window_key(), &on.key, &on.subject, |notes| {
        notes.mark(&on.review, note, state, None)
    });
}

/// Takes back the state waiting on sent note `note` of review `review`.
fn unmark(s: &mut App, review: &str, note: &str, tx: &mut Tx) {
    let Some((view, _)) = shown(s, tx.window_key()) else {
        return;
    };
    let (key, subject) = (view.key.clone(), view.subject.clone());
    change_drafts(s, tx.window_key(), &key, &subject, |notes| {
        notes.unmark(review, note)
    });
}

fn remove(s: &mut App, id: &str, tx: &mut Tx) {
    let Some((view, _)) = shown(s, tx.window_key()) else {
        return;
    };
    let key = view.key.clone();
    let editing = view.editing.as_ref().is_some_and(|fields| fields.id == id);
    if let Some(mut notes) = s.drafts.notes(&key).cloned()
        && notes.remove(id)
        && save(s, tx.window_key(), &key, notes)
        && editing
    {
        keep(s, tx);
    }
}

/// The margin's Send, pressed as `press`, from the keys or from a press on
/// it as drawn ([`DrawnSend`]).
fn send(s: &mut App, tx: &mut Tx, press: Press) {
    let Some((view, _)) = shown(s, tx.window_key()) else {
        return;
    };
    let origin = Origin::Margin {
        serial: view.serial,
    };
    send_round(s, tx, origin, press);
}

/// Sends everything the person wrote on the document `origin` shows (new
/// notes, replies and marks) as one round, once the press, of kind
/// `press` and counted once by the control or key that took it, passes
/// the input gate. A press that may not be the person's own waits for the
/// computer check first ([`check`]). A round kept from an unanswered send
/// is sent again as it was. The Artifacts reader's Send and the notes
/// margin's both come here, by pointer and by key.
pub(crate) fn send_round(s: &mut App, tx: &mut Tx, origin: Origin, press: Press) {
    check::send(s, tx, origin, press);
}

/// Prepares and sends the round of the document under `key`, which a
/// press authorized as `operation` and just passed the input gate for in
/// the window `which`, which showed the drafts with review `on`. Until this
/// runs nothing is frozen, saved, looked up or sent.
fn go(s: &mut App, which: impl Which, key: String, on: Option<String>, operation: Operation) {
    let Some(mut notes) = s.drafts.notes(&key).cloned() else {
        return;
    };
    notes.freeze_round(on.as_deref());
    save(s, which, &key, notes.clone());
    #[cfg(test)]
    if s.documents.notes.wire.is_some() {
        let review = s.documents.notes.activity.begin(&key, &notes);
        if review.is_none() && std::mem::take(&mut s.documents.notes.hold_lookup) {
            // The test delivers the lookup's reply through the normal arrival queue.
            s.documents.notes.held_lookup =
                Some((operation, s.data.draft_round_place(&notes, None)));
        } else {
            dispatch(s, which, key, review.flatten(), None, Some(&operation));
        }
        return;
    }
    let Some(live) = s
        .live
        .as_ref()
        .filter(|live| live.can_read_document_notes())
    else {
        settle(
            s,
            which,
            &key,
            Err(sending::Failed::Unsent(sending::NO_LINK.into())),
        );
        return;
    };
    match s.documents.notes.activity.begin(&key, &notes) {
        Some(review) => dispatch(s, which, key, review, None, Some(&operation)),
        None => {
            let place = s.data.draft_round_place(&notes, None);
            let subject = notes.subject.clone();
            let to = Some(place.clone());
            if !live.find_document_review(&s.data, key.clone(), subject, to) {
                let why = unreached(s, &place, false);
                settle(s, which, &key, Err(sending::Failed::Unsent(why)));
            }
        }
    }
}

/// Why nothing could be handed over for `place`, in words for the person. A
/// round `kept` from an earlier try may have arrived then.
fn unreached(s: &App, place: &WritePlace, kept: bool) -> String {
    use alfonso_core::panes::ask_dialog::approval::ANOTHER_COMPUTER;

    let Some(computer) = place.computer() else {
        return sending::NO_LINK.into();
    };
    let mut name = s.data.approval_computer_name(computer);
    // The name starts the sentence. One the person gave stays as they wrote it.
    if name == ANOTHER_COMPUTER {
        name = alfonso_core::phrases::capitalized(&name);
    }
    sending::unreached(&name, kept)
}

fn dispatch(
    s: &mut App,
    which: impl Which,
    key: String,
    review: Option<String>,
    lookup_place: Option<WritePlace>,
    _operation: Option<&Operation>,
) {
    let Some(mut notes) = s.drafts.notes(&key).cloned() else {
        s.documents.notes.activity.empty(&key);
        return;
    };
    let kept = notes.round.is_some();
    let round = if let Some(round) = &notes.round {
        Some(round.clone())
    } else {
        let (_, send_id) = alfonso_core::wire::attempt();
        notes.round_to_send(review.as_deref(), &send_id)
    };
    let Some(round) = round else {
        s.documents.notes.activity.empty(&key);
        return;
    };
    // The lookup can turn a new review into a reply to an existing one.
    // Check where that exact request would go before keeping it as a retry
    // or accepting the lookup as the document's current review.
    if let Some(place) = lookup_place
        && (matches!(place, WritePlace::Waiting(_)) || s.data.prepared_round_place(&round) != place)
    {
        #[cfg(test)]
        {
            s.documents.notes.held_lookup = None;
        }
        settle(s, which, &key, Err(sending::Failed::Unsent(MOVED.into())));
        return;
    }
    let place = s.data.draft_round_place(&notes, review.as_deref());
    let agent = s.data.notes_agent(&notes.subject).map(str::to_owned);
    let sent_to = SentTo {
        place: place.clone(),
        agent,
        review: round.review().map(str::to_owned),
    };
    s.documents.notes.sent_to.insert(key.clone(), sent_to);
    s.documents.notes.activity.prepared(&key, review);
    save(s, which, &key, notes);
    #[cfg(test)]
    if let State {
        wire: Some(wire),
        held_lookup,
        ..
    } = &mut s.documents.notes
    {
        let operation = held_lookup.take().map(|(operation, _)| operation);
        let op = round.op();
        let (_, _, bytes) = alfonso_core::wire::request(op, &round.params);
        let result = wire(
            _operation
                .or(operation.as_ref())
                .expect("operation admitted by the gate"),
            op,
            bytes,
        );
        let reply = DocumentNotesReply::Sent { key, result };
        if s.documents.notes.hold_round {
            s.documents.notes.held_rounds.push(reply);
            return;
        }
        s.data.document_notes.push(reply);
        s.wake_for_poll();
        return;
    }
    if !s.send_document_notes(key.clone(), round, &place) {
        // Nothing left this computer: a round built for this press alone
        // goes with it, or its drafts would stay locked for a retry.
        if !kept && let Some(mut notes) = s.drafts.notes(&key).cloned() {
            notes.take_back_round();
            save(s, which, &key, notes);
        }
        let why = unreached(s, &place, kept);
        settle(s, which, &key, Err(sending::Failed::Unsent(why)));
    }
}

/// Takes how a send of the document under `key` ended. An unknown review is
/// told apart first: from a computer the Fonso no longer lives on, it means
/// that the review moved along, and the round is kept to go there. Where the
/// Fonso lives is asked again before the review is said to be gone.
fn settle(s: &mut App, which: impl Which, key: &str, result: Result<Sent, sending::Failed>) {
    let sent_to = s.documents.notes.sent_to.remove(key);
    let result = match (result, sent_to) {
        (Ok(sent), Some(SentTo { place, agent, .. })) => {
            s.data
                .review_found(&sent.review, place.computer(), agent.as_deref());
            Ok(sent)
        }
        (Err(sending::Failed::Round(NotSent::MoveRefusal(refusal, generic))), Some(sent)) => {
            let reason = sent.agent.as_deref().map_or(generic, |agent| {
                if matches!(
                    refusal,
                    alfonso_core::wire::change_move::Refusal::Moved { .. }
                ) {
                    s.data.refresh_holder(agent);
                }
                s.data
                    .change_move_words(agent, &refusal, sent.place.computer())
            });
            Err(sending::Failed::Round(NotSent::Moved(reason)))
        }
        (
            Err(sending::Failed::Round(NotSent::NoReview(reason))),
            Some(SentTo {
                place,
                agent: Some(agent),
                review: Some(review),
            }),
        ) => {
            s.data
                .find_missing_review(review.clone(), agent.clone(), &place, reason);
            s.documents.notes.unlisted.push(UnlistedRound {
                key: key.to_owned(),
                review,
                agent,
                from: place.computer().map(str::to_owned),
            });
            return;
        }
        (Err(sending::Failed::Round(NotSent::NoReview(_))), _) => Err(sending::Failed::Round(
            NotSent::Moved(alfonso_core::panes::change_move::cannot_read("review")),
        )),
        (result, _) => result,
    };
    finish(s, which, key, result);
}

/// Ends the rounds that waited to hear where their Fonso lives, once that is
/// known. Reports whether any did.
fn settle_unlisted(s: &mut App, which: impl Which) -> bool {
    let mut settled = false;
    let mut at = 0;
    // This runs in every poll, so a round that still waits is only looked at: a
    // write would have the documents drawn anew each time.
    while let Some(round) = s.documents.notes.unlisted.get(at) {
        let Some(read) = s.data.take_round_review(&round.review) else {
            at += 1;
            continue;
        };
        let round = s.documents.notes.unlisted.remove(at);
        let refusal = match read {
            Err(Unread::NoReview(reason)) => NotSent::NoReview(reason),
            Err(why) => NotSent::Moved(why.words()),
            Ok(()) => NotSent::Moved(s.data.change_move_words(
                &round.agent,
                &alfonso_core::wire::change_move::Refusal::Moved { holder: None },
                round.from.as_deref(),
            )),
        };
        finish(s, which, &round.key, Err(sending::Failed::Round(refusal)));
        settled = true;
    }
    settled
}

fn finish(s: &mut App, which: impl Which, key: &str, result: Result<Sent, sending::Failed>) {
    let receipt = with_notes::receipt(&result);
    // The answer holds the review as the round left it, so the notes show
    // their new states and replies before the next read.
    if let Ok(Sent {
        detail: Some(detail),
        ..
    }) = &result
    {
        s.data.reviews.apply_sent((**detail).clone());
    }
    let mut notes = s.drafts.notes(key).cloned();
    let after = sending::settle_drafts(result, notes.as_mut(), s.app_clock_ms());
    if let Some(notes) = notes {
        save(s, which, key, notes);
    }
    s.documents.notes.activity.settle(key, &after);
    if let Some(id) = after.review
        && let Some(live) = &*s.live
    {
        live.read_document_review(&mut s.data, id, true);
    }
    crate::panes::ask_dialog::round_ended(s, key, receipt);
}

/// Whether the notes on the document under `key` are on their way, on their
/// own or before a question's answer.
pub(crate) fn sending(s: &App, key: &str) -> bool {
    s.documents.notes.activity.sending(key)
}

/// How the last round of the document under `key` ended, for the line
/// beside its Send.
pub(crate) fn last<'a>(s: &'a App, key: &str) -> Option<&'a alfonso_core::wire::notes::Last> {
    s.documents.notes.activity.last(key, s.drafts.notes(key))
}

/// Where the person's drafts on one review go: the review, which their
/// replies and marks are on, and the drafts of the document it is of, kept
/// under the document's notes key with the document as their subject.
#[derive(Clone, Debug)]
pub(crate) struct OnReview {
    pub(crate) review: String,
    pub(crate) key: String,
    pub(crate) subject: Subject,
}

/// Changes the person's drafts on the document under `key`, starting them
/// for `subject` when there are none. A window that only looks keeps
/// nothing. Reports whether `change` changed them.
pub(crate) fn change_drafts(
    s: &mut App,
    which: impl Which,
    key: &str,
    subject: &Subject,
    change: impl FnOnce(&mut Notes) -> bool,
) -> bool {
    let mut notes = s
        .drafts
        .notes(key)
        .cloned()
        .unwrap_or_else(|| Notes::new(subject.clone()));
    change(&mut notes) && save(s, which, key, notes)
}

/// Has a test answer the rounds only once it lands them, or at once again.
#[cfg(test)]
pub(crate) fn hold_rounds(s: &mut App, hold: bool) {
    s.documents.notes.hold_round = hold;
}

/// Has the next lookup of a review stay unanswered in a test.
#[cfg(test)]
pub(crate) fn hold_lookup(s: &mut App) {
    s.documents.notes.hold_lookup = true;
}

/// The computer the held lookup is for, to answer it with in a test.
#[cfg(test)]
pub(crate) fn held_lookup(s: &App) -> Option<WritePlace> {
    let (_, place) = s.documents.notes.held_lookup.as_ref()?;
    Some(place.clone())
}

/// The computer the round of `key` on its way went to, for a test.
#[cfg(test)]
pub(crate) fn sent_to(s: &App, key: &str) -> Option<WritePlace> {
    Some(s.documents.notes.sent_to.get(key)?.place.clone())
}

/// Lands every round's answer a test held back.
#[cfg(test)]
pub(crate) fn land_held_rounds(s: &mut App) {
    let held = std::mem::take(&mut s.documents.notes.held_rounds);
    s.data.document_notes.extend(held);
    s.wake_for_poll();
}

/// Lets a test answer every round sent, as Prefrontal would.
#[cfg(test)]
pub(crate) fn answer_rounds(s: &mut App, wire: Wire) {
    s.documents.notes.wire = Some(wire);
}

pub(super) fn land(s: &mut App, which: impl Which) -> bool {
    let mut changed = settle_unlisted(s, which);
    // Looked at before it is taken: taking an empty queue is still a write.
    if s.data.document_notes.is_empty() {
        return changed;
    }
    for reply in std::mem::take(&mut *s.data.document_notes) {
        changed = true;
        let reply = match reply {
            // What was found still says which review the document has.
            DocumentNotesReply::Found {
                key,
                for_send: Some(_),
                result,
            } if s.documents.notes.activity.was_given_up(&key) => DocumentNotesReply::Found {
                key,
                for_send: None,
                result,
            },
            reply => reply,
        };
        match reply {
            DocumentNotesReply::Found {
                key,
                for_send: Some(place),
                result,
            } => match result {
                Ok(review) => dispatch(s, which, key, review, Some(place), None),
                Err(reason) => {
                    #[cfg(test)]
                    {
                        s.documents.notes.held_lookup = None;
                    }
                    settle(s, which, &key, Err(sending::lookup_failure(&reason)));
                }
            },
            DocumentNotesReply::Found {
                key,
                for_send: None,
                result,
            } => {
                s.documents.notes.activity.found(&key, &result);
                match result {
                    Ok(Some(id)) => {
                        if let Some(live) = &*s.live {
                            live.read_document_review(&mut s.data, id, false);
                        }
                    }
                    Ok(None) => {}
                    Err(reason) => {
                        alfonso_core::log_line!("notes: couldn't find {key}'s review: {reason}")
                    }
                }
            }
            DocumentNotesReply::Sent { key, result } => {
                settle(s, which, &key, result.map_err(sending::Failed::Round))
            }
        }
    }
    changed
}
