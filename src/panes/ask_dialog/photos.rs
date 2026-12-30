//! The ask's photo fields use the chat's picker, clipboard and picture cache.

use std::path::PathBuf;

use alfonso_core::attachments::Staged;
use alfonso_core::drafts::ask_key;
use alfonso_core::history::Document;
use alfonso_core::model::{Ask, Form, QuestionKind};
use alfonso_core::panes::chat_files::removals::{Item, Step};
use alfonso_core::panes::{
    ask_dialog::{asker_name, composer::MentionField, photos as rules},
    chat_files::{self, Paste, Target},
};
use alfonso_core::wire::outbox::SavedFile;
use rune::{ClipboardContent, Cursor, El, Tx, col, row};

use super::{ANSWER, Dialog, parts, send};
use crate::state::{InWindow, Which};
use crate::ui::scale::S10;
use crate::{
    chat::files,
    icons,
    state::App,
    ui::{icon, pressable},
};

pub(super) struct Batch {
    id: u64,
    count: usize,
    result: Option<Vec<Result<Staged, String>>>,
}

/// The side of a photo's square tile in an ask's trays, ready or not.
const TILE: f32 = 52.;

fn can_stage(s: &App, which: impl Which, ask: &str, field: &str) -> bool {
    let which = s.windows.id_of(which);
    // Once the question closed, the box writes to a chat, which takes
    // pictures whether the question did or not.
    super::closed_draft::writable(s, which, ask, field)
        || writable(s, which, ask, field).is_some_and(|ask| ask.answer_photos)
}

fn writable<'a>(s: &'a App, which: impl Which, ask: &str, field: &str) -> Option<&'a Ask> {
    let Some(Dialog::Ask(opened)) = &*s.windows.get(which).dialog else {
        return None;
    };
    let which = s.windows.id_of(which);
    (opened.id == ask
        && (super::closed_draft::writable(s, which, ask, field)
            || rules::can_write(
                send::can_act(s, which),
                s.panes.ask_dialog.kept_send(ask, field).is_some(),
            )))
    .then_some(&opened.taken)
}

impl super::State {
    pub(super) fn save_photos(
        &self,
        drafts: &mut crate::drafts::DraftsFile,
        ask: &str,
        field: &str,
    ) {
        let files = self
            .kept
            .get(&super::draft_at(ask, field))
            .map(|kept| {
                kept.staged
                    .iter()
                    .map(SavedFile::of)
                    .chain(kept.lost.iter().cloned())
                    .collect()
            })
            .unwrap_or_default();
        drafts.set_files(&ask_key(ask, field), files);
    }

    pub(crate) fn loading_photos(&self) -> std::collections::BTreeMap<&str, usize> {
        let mut waiting = std::collections::BTreeMap::new();
        for ((id, _), draft) in &self.kept {
            let count: usize = draft.preparing.iter().map(|batch| batch.count).sum();
            if count != 0 {
                *waiting.entry(id.as_str()).or_default() += count;
            }
        }
        waiting
    }
}

impl super::Kept {
    /// How many photos go with the field's words, ready or still being
    /// prepared.
    pub(super) fn pictures(&self) -> usize {
        self.staged.len()
            + self.lost.len()
            + self
                .preparing
                .iter()
                .map(|batch| batch.count)
                .sum::<usize>()
    }
}

/// Only the two photo trays belong here. In particular this never looks at
/// a secret editor, a pending upload or an answer's authorization.
pub(super) fn restore(s: &mut App, ask: &str) {
    for field in [ANSWER, super::ASKED] {
        let files = s.drafts.files(&ask_key(ask, field));
        if files.is_empty() {
            continue;
        }
        s.panes
            .ask_dialog
            .kept
            .entry(super::draft_at(ask, field))
            .or_insert_with(|| {
                let mut kept = super::Kept::default();
                for file in files {
                    if file.is_missing() {
                        kept.lost.push(file.clone());
                    } else {
                        kept.staged.push(file.staged());
                    }
                }
                kept
            });
        draw_again(s, ask, field);
    }
}

pub(super) fn missing(s: &App, ask: &str, field: &str, tx: &mut Tx) -> bool {
    if s.panes
        .ask_dialog
        .kept
        .get(&super::draft_at(ask, field))
        .is_some_and(|kept| !kept.lost.is_empty())
    {
        tx.announce(
            "Remove the missing photo before sending.".to_owned(),
            rune::LiveRegion::Polite,
        );
        return true;
    }
    false
}

/// Has the photos of field `field` of ask `ask` drawn that have no picture
/// here: those that came back into the box with a question from before the
/// app's start.
pub(super) fn draw_again(s: &App, ask: &str, field: &str) {
    let kept = s.panes.ask_dialog.kept.get(&(ask.into(), field.into()));
    for photo in kept.iter().flat_map(|kept| &kept.staged) {
        if s.chat_files.picture(files::picture_key(photo)).is_none() {
            let digest = alfonso_core::wire::upload::sha256(&photo.bytes);
            s.chat_files.reader_picture(&digest, &photo.bytes);
        }
    }
}

/// Whether a photo for field `field` of ask `ask` ([`ANSWER`] or [`super::ASKED`])
/// is still being prepared. A send carries only its own field's photos, so
/// it waits only for those.
pub(super) fn preparing(s: &App, ask: &str, field: &str) -> bool {
    s.panes
        .ask_dialog
        .kept
        .get(&(ask.into(), field.into()))
        .is_some_and(|draft| !draft.preparing.is_empty())
}

pub(super) fn removable_count(s: &App, which: impl Which, ask: &str, field: &str) -> usize {
    if !can_stage(s, which, ask, field) {
        return 0;
    }
    s.panes
        .ask_dialog
        .kept
        .get(&(ask.into(), field.into()))
        .map_or(0, |draft| draft.staged.len() + draft.lost.len())
}

#[cfg(test)]
pub(super) fn remove(s: &mut App, which: impl Which, ask: &str, field: &str, index: usize) {
    if take(s, which, ask, field, index).is_some() {
        changed(s, which, ask, field);
    }
}

fn take(s: &mut App, which: impl Which, ask: &str, field: &str, index: usize) -> Option<Item> {
    if !can_stage(s, which, ask, field) {
        return None;
    }
    let draft = s
        .panes
        .ask_dialog
        .kept
        .get_mut(&super::draft_at(ask, field))?;
    if let Some(file) = draft.staged.get(index).cloned() {
        rules::remove(&mut draft.staged, &mut draft.uploads, index);
        return Some(Item::File { index, file });
    }
    let index = index - draft.staged.len();
    (index < draft.lost.len()).then(|| Item::Lost {
        index,
        file: draft.lost.remove(index),
    })
}

fn changed(s: &mut App, which: impl Which, ask: &str, field: &str) {
    // A send waiting for the computer to confirm it can take the answer
    // was pressed with a different set of photos.
    s.panes.ask_dialog.edited(ask, field);
    s.panes.ask_dialog.save_photos(&mut s.drafts, ask, field);
    failure(s, which, ask, None);
}

pub(super) fn remove_in_box(
    s: &mut App,
    ask: &str,
    field: &'static str,
    index: usize,
    tx: &mut Tx,
) {
    let which = s.windows.id_of(tx.window_key());
    let Some(item) = take(s, which, ask, field, index) else {
        return;
    };
    let (keys, editor) = editor_for_tray(s, ask, field, tx);
    let draft = super::field_editor(s, which, ask, &editor);
    draft.break_typing();
    if !draft.has_keyboard(&keys, tx) {
        draft.focus(&keys, draft.quotes.len(), tx);
    }
    let words = draft.saved();
    super::removals_mut(s, ask, field).record(words, item);
    changed(s, which, ask, field);
}

pub(super) fn editor_for_tray(
    s: &App,
    ask: &str,
    field: &str,
    tx: &Tx,
) -> (crate::quote_box::Keys, String) {
    if field == super::ASKED {
        return (super::question_box::keys(), field.into());
    }
    if let Some(opened) = writable(s, tx.window_key(), ask, field)
        && let Some(form) = &opened.form
        && !super::closed_draft::writable(s, tx.window_key(), ask, field)
    {
        let picked = Destination::FormWide.editor(Some(form), tx).or_else(|| {
            form.questions
                .iter()
                .enumerate()
                .find(|(_, question)| {
                    matches!(question.kind, QuestionKind::Text | QuestionKind::LongText)
                })
                .and_then(|(index, _)| Destination::FormField(index).editor(Some(form), tx))
        });
        if let Some(editor) = picked {
            return (
                crate::quote_box::Keys::new(
                    "ask-form",
                    0,
                    parts::form_field(editor.form_index.expect("form field")),
                ),
                editor.draft,
            );
        }
    }
    (
        crate::quote_box::Keys::new(
            "ask-answer",
            0,
            super::mention_key(MentionField::OwnWords).into(),
        ),
        field.into(),
    )
}

pub(super) fn file_history(
    s: &mut App,
    ask: &str,
    field: &'static str,
    step: Step,
    item: Item,
    tx: &mut Tx,
) -> Option<Item> {
    let which = s.windows.id_of(tx.window_key());
    if !can_stage(s, which, ask, field) {
        not_taken(s, which, ask);
        return None;
    }
    let kept = s
        .panes
        .ask_dialog
        .kept
        .get_mut(&super::draft_at(ask, field))?;
    let item = if step == Step::Redo {
        let at = match item {
            Item::File { file, .. } => kept
                .staged
                .iter()
                .position(|other| std::sync::Arc::ptr_eq(&other.bytes, &file.bytes))?,
            Item::Lost { index, .. } => kept.staged.len() + index,
            _ => return None,
        };
        take(s, which, ask, field, at)?
    } else {
        let room = rules::room(
            kept.staged.len() + kept.lost.len(),
            kept.preparing.iter().map(|batch| batch.count).sum(),
        );
        if room == 0 {
            failure(s, which, ask, Some(rules::TOO_MANY.into()));
            return None;
        }
        match &item {
            Item::File { index, file } => {
                kept.staged
                    .insert((*index).min(kept.staged.len()), file.clone());
                files::announce_file(tx, &file.name);
            }
            Item::Lost { index, file } => {
                kept.lost
                    .insert((*index).min(kept.lost.len()), file.clone());
                files::announce_file(tx, file.name());
            }
            _ => return None,
        }
        item
    };
    changed(s, which, ask, field);
    Some(item)
}

/// Has the question say `reason` if the window `which` shows it, also while
/// another dialog, such as one of its photos opened large, covers it.
fn failure(s: &mut App, which: impl Which, ask: &str, reason: Option<String>) {
    let which = s.windows.id_of(which);
    let shows = |dialog: &Dialog| matches!(dialog, Dialog::Ask(opened) if opened.id == ask);
    // Looked at first: borrowing a dialog mutably is a write, which builds
    // every pane that reads it again.
    let window = s.windows.get(which);
    let dialog = if window.dialog.as_ref().is_some_and(shows) {
        s.windows.get_mut(which).dialog.as_mut()
    } else {
        let covered = window
            .covered_dialogs
            .iter()
            .position(|(dialog, _)| shows(dialog));
        covered.map(|at| &mut s.windows.get_mut(which).covered_dialogs[at].0)
    };
    if let Some(Dialog::Ask(opened)) = dialog {
        opened.exchange.failure = reason;
    }
}

/// Says why files chosen in the system's dialog weren't taken: the question
/// took files when that dialog opened, and no longer does.
fn not_taken(s: &mut App, which: impl Which, ask: &str) {
    let which = s.windows.id_of(which);
    let computer = super::relink::between(s, which)
        .then(|| match &*s.windows.get(which).dialog {
            Some(Dialog::Ask(opened)) => opened.write_at.as_ref()?.place.computer(),
            _ => None,
        })
        .flatten()
        .map(|computer| send::shown_computer(s, computer));
    failure(
        s,
        which,
        ask,
        Some(rules::not_attached(computer.as_deref())),
    );
}

pub(super) fn prepare<T: Send + 'static>(
    s: &mut App,
    which: impl Which,
    ask: &str,
    field: &'static str,
    mut files: Vec<T>,
    stage: impl FnMut(T) -> Result<Staged, String> + Send + 'static,
) {
    if files.is_empty() || !can_stage(s, which, ask, field) {
        return;
    }
    let state = &mut *s.panes.ask_dialog;
    let draft = state.kept.entry((ask.into(), field.into())).or_default();
    let room = rules::room(
        draft.staged.len() + draft.lost.len(),
        draft.preparing.iter().map(|batch| batch.count).sum(),
    );
    let refused = files.len() > room;
    files.truncate(room);
    if !files.is_empty() {
        let batch = state.next_photo_batch;
        state.next_photo_batch += 1;
        draft.preparing.push_back(Batch {
            id: batch,
            count: files.len(),
            result: None,
        });
        // A send of this field waiting for the computer check was pressed
        // without these photos, which it would now carry once ready; it
        // ends here, even if they never get ready.
        state.edited(ask, field);
        files::prepare_ask_photos(s, ask, field, batch, move || {
            files.into_iter().map(stage).collect()
        });
    }
    if refused {
        failure(s, which, ask, Some(rules::TOO_MANY.into()));
    }
}

/// Each batch has already reserved its places. Take finished batches from
/// the front so a quick paste cannot overtake an earlier, larger drop.
pub(crate) fn ready(
    s: &mut App,
    ask: &str,
    field: &'static str,
    id: u64,
    files: Vec<Result<Staged, String>>,
) -> bool {
    let Some(draft) = s.panes.ask_dialog.kept.get_mut(&(ask.into(), field.into())) else {
        return false;
    };
    let Some(batch) = draft.preparing.iter_mut().find(|batch| batch.id == id) else {
        return false;
    };
    batch.result = Some(files);
    let mut refused = None;
    while draft
        .preparing
        .front()
        .is_some_and(|batch| batch.result.is_some())
    {
        for file in draft.preparing.pop_front().unwrap().result.unwrap() {
            match file {
                Ok(photo) => draft.staged.push(photo),
                Err(reason) => refused = Some(reason),
            }
        }
    }
    let done = draft.preparing.is_empty();
    s.panes.ask_dialog.save_photos(&mut s.drafts, ask, field);
    if let Some(reason) = refused {
        // The window that hears of the photos first needn't be the one that
        // shows the question.
        for window in s.windows.ids() {
            failure(s, window, ask, Some(reason.clone()));
        }
    }
    if done {
        settle_waits(s, ask, field);
    }
    true
}

/// None of field `field`'s photos is being prepared any more: a send that
/// was pressed while they were stops saying it waits, in every window that
/// shows the ask, so photos added later don't bring that line back.
fn settle_waits(s: &mut App, ask: &str, field: &str) {
    for window in s.windows.ids() {
        // Looked at first: borrowing the dialog mutably is a write, which
        // builds every pane that reads it again.
        let settled = match &*s.windows.get(window).dialog {
            Some(Dialog::Ask(opened)) if opened.id == ask => {
                let mut wait = opened.photo_wait(field);
                wait.settle(false).then_some(wait)
            }
            _ => None,
        };
        if let Some(wait) = settled
            && let Some(Dialog::Ask(opened)) = &mut *s.windows.get_mut(window).dialog
            && let Some(held) = opened.photo_wait_mut(field)
        {
            *held = wait;
        }
    }
}

#[derive(Clone, Copy)]
pub(super) enum Destination {
    Composer(MentionField),
    FormField(usize),
    FormWide,
}

impl Destination {
    fn photo_field(self) -> &'static str {
        match self {
            Self::Composer(field) => field.draft_key(),
            Self::FormField(_) | Self::FormWide => ANSWER,
        }
    }

    fn editor(self, form: Option<&Form>, tx: &Tx) -> Option<Editor> {
        if let Self::Composer(field) = self {
            return Some(Editor {
                draft: field.draft_key().into(),
                focused: tx.focus_within(super::mention_key(field)),
                form_index: None,
            });
        }
        form?
            .questions
            .iter()
            .enumerate()
            .find_map(|(index, question)| {
                if matches!(question.kind, QuestionKind::Number { .. }) {
                    return None;
                }
                let focused = tx.focus_within(&parts::form_field(index));
                match self {
                    Self::FormField(at) if at == index => {}
                    Self::FormWide if focused => {}
                    _ => return None,
                }
                Some(Editor {
                    draft: super::field_name(question)?,
                    focused,
                    form_index: Some(index),
                })
            })
    }
}

struct Editor {
    draft: String,
    focused: bool,
    form_index: Option<usize>,
}

fn paths(s: &mut App, ask: &str, target: Destination, paths: Vec<PathBuf>, tx: &Tx) {
    let field = target.photo_field();
    let Some(opened) = writable(s, tx.window_key(), ask, field) else {
        return;
    };
    let editor = target.editor(opened.form.as_ref(), tx);
    let place = editor
        .as_ref()
        .and_then(|_| chat_files::elsewhere(s.data.place_of(&opened.agent), &s.data.machines()));
    let name = place
        .as_ref()
        .map(|_| asker_name(opened, s.model.agent(&opened.agent)));
    let takes = can_stage(s, tx.window_key(), ask, field);
    let split = rules::split_paths(paths, takes, name.as_deref().zip(place.as_deref()));
    prepare(s, tx.window_key(), ask, field, split.photos, |path| {
        let (name, bytes) = rules::read(&path)?;
        rules::stage(&name, bytes)
    });
    if let Some(note) = split.note {
        failure(s, tx.window_key(), ask, Some(note));
    } else if !split.text.is_empty() {
        if let Some(editor) = editor {
            let draft = &mut super::field_editor(s, tx.window_key(), ask, &editor.draft).after;
            files::insert_paths(draft, editor.focused, |before, after| {
                chat_files::path_words(
                    split.text.iter().map(|p| p.display().to_string()),
                    before,
                    after,
                )
            });
            parts::field_changed(s, tx.window_key(), ask, &editor.draft, editor.form_index);
        } else if can_stage(s, tx.window_key(), ask, field) {
            failure(s, tx.window_key(), ask, Some(rules::ONLY_PHOTOS.into()));
        }
    }
}

pub(super) fn drop_target(body: El, ask: &str, target: Destination) -> El {
    let ask = ask.to_string();
    body.on_drop_files(move |s: &mut App, dropped, tx| paths(s, &ask, target, dropped.to_vec(), tx))
}

pub(super) fn paste(
    s: &mut App,
    ask: &str,
    destination: Destination,
    content: &ClipboardContent,
    tx: &Tx,
) -> bool {
    if !content.files().is_empty() {
        paths(s, ask, destination, content.files().to_vec(), tx);
        return true;
    }
    let field = destination.photo_field();
    let target = Target {
        writes_chat: can_stage(s, tx.window_key(), ask, field),
        accepts: None,
        elsewhere: None,
    };
    match chat_files::paste(target, files::clipboard(content)) {
        Paste::Picture => prepare(
            s,
            tx.window_key(),
            ask,
            field,
            vec![files::pasted_picture(content)],
            |(name, bytes)| rules::stage(&name, bytes),
        ),
        _ => return false,
    }
    true
}

pub(super) fn attach(
    s: &InWindow,
    ask: &str,
    target: Destination,
    key: String,
    size: f32,
) -> Option<El> {
    let field = target.photo_field();
    let Some(Dialog::Ask(opened)) = &*s.windows.get(s.id()).dialog else {
        return None;
    };
    // The paperclip of a box whose question closed keeps its place. One
    // opened again has it whether the question took photos or not, since
    // its message goes to a chat.
    let kept = super::closed_draft::writable(s, s.id(), ask, field);
    let between = super::relink::between(s, s.id());
    if opened.id != ask
        || !rules::shows_paperclip(
            opened.taken.answer_photos || (kept && opened.closed.is_some()),
            kept || send::can_act(s, s.id()) || between,
            opened.exchange.sending,
            s.panes.ask_dialog.kept_send(ask, field).is_some(),
        )
    {
        return None;
    }
    // While a send is on its way the paperclip keeps its place and a press
    // on it adds nothing. It dims with the ways to answer while an answer
    // is on its way or there is no link to answer over, and looks as it did
    // while a question is.
    let live = kept || (!between && opened.exchange.looks_live(opened.closed.is_some()));
    let ask = ask.to_string();
    let button = row()
        .key(key)
        .role("button")
        .label(format!("Attach photos to your {field}"))
        .focusable(true)
        .preserve_focus_on_press(true)
        .size(size, size)
        .center()
        .radius(size / 2.)
        .cursor(Cursor::Pointer)
        .child(icon(&icons::PAPERCLIP, 16., s.palette.ink_3));
    Some(pressable(
        if live { button } else { button.opacity(0.5) },
        move |s: &mut App, tx| {
            if !can_stage(s, tx.window_key(), &ask, field) {
                return;
            }
            let ask = ask.clone();
            use alfonso_core::panes::picker::{Kind, unavailable};
            let window = s.windows.id_of(tx.window_key());
            if !s.windows.get(window).gate.looks_only()
                && matches!(&*s.windows.get(window).dialog, Some(Dialog::Ask(opened))
                if opened.exchange.failure.as_deref().is_some_and(|reason| {
                    Kind::File.is_notice(reason)
                }))
            {
                failure(s, window, &ask, None);
            }
            files::pick_files(s, tx, "Attach photos", move |s, answer, tx| match answer {
                Ok(Some(picked)) => {
                    if writable(s, tx.window_key(), &ask, field).is_some() {
                        paths(s, &ask, target, picked, tx);
                    } else if !picked.is_empty() {
                        not_taken(s, tx.window_key(), &ask);
                    }
                }
                Ok(None) => {}
                Err(error) => failure(
                    s,
                    tx.window_key(),
                    &ask,
                    Some(unavailable(Kind::File, &error).into()),
                ),
            });
        },
    ))
}

pub(super) fn tray(s: &InWindow, ask: &str, field: &'static str) -> Option<El> {
    let draft = s.panes.ask_dialog.kept.get(&(ask.into(), field.into()))?;
    if draft.pictures() == 0 {
        return None;
    }
    let removable = can_stage(s, s.id(), ask, field);
    let preparing = draft.preparing.iter().map(|batch| batch.count).sum();
    Some(
        col()
            .key(format!("ask-{field}-photo-tray"))
            .w_full()
            .min_w(0.)
            .child(tiles(
                s,
                field,
                &draft.staged,
                preparing,
                removable.then_some(ask),
            ))
            .children(draft.lost.iter().enumerate().map(|(index, file)| {
                let at = draft.staged.len() + index;
                let p = &s.palette;
                let ask = ask.to_owned();
                let button = removable.then(|| {
                    files::take_out(
                        p,
                        format!("ask-{field}-remove-photo-{at}"),
                        file.name(),
                        move |s, tx| remove_in_box(s, &ask, field, at, tx),
                    )
                });
                row()
                    .min_w(0.)
                    .child(files::named_tile(
                        p,
                        file.name(),
                        "Remove the missing photo before sending.".into(),
                        p.danger,
                    ))
                    .children(button)
            })),
    )
}

/// The tray's tiles: the photos ready to send, then a quiet square for each
/// photo still being prepared, in the place and at the size its tile will
/// have. A photo that is ready takes over the same place, so nothing in the
/// dialog moves or changes size when it arrives.
fn tiles(
    s: &InWindow,
    field: &'static str,
    staged: &[Staged],
    preparing: usize,
    remove: Option<&str>,
) -> El {
    let p = &s.palette;
    let waiting = |index: usize| {
        files::preparing_tile(p, TILE).key(format!("ask-{field}-preparing-photo-{index}"))
    };
    row()
        .min_w(0.)
        .flex_wrap()
        .gap(S10)
        .children(staged.iter().enumerate().map(|(index, file)| {
            let place = row().key(format!("ask-photo-{index}"));
            if s.chat_files
                .picture(files::picture_key(file))
                .is_some_and(|image| !s.picture_decodes.ready(image))
            {
                return place.child(waiting(index));
            }
            let photo = file.clone();
            let tile = pressable(
                files::photo_tile(s, file, TILE)
                    .role("button")
                    .label(format!("Open {}", file.name))
                    .focusable(true)
                    .cursor(Cursor::Pointer),
                move |s: &mut App, tx| {
                    super::thread::remember(s, tx);
                    super::super::document::open(
                        s,
                        Document::Held {
                            known: None,
                            name: photo.name.clone(),
                            mime: photo.mime.clone(),
                            bytes: photo.bytes.clone(),
                        },
                        Some(tx),
                    )
                },
            );
            place.child(tile).children(remove.map(|ask| {
                let ask = ask.to_string();
                pressable(
                    row()
                        .key(format!("ask-{field}-remove-photo-{index}"))
                        .role("button")
                        .label(chat_files::remove_label(&file.name))
                        .focusable(true)
                        .preserve_focus_on_press(true)
                        .cursor(Cursor::Pointer)
                        .pin(None, Some(-5.), Some(-5.), None)
                        .size(18., 18.)
                        .radius(9.)
                        .center()
                        .fill(p.sheet)
                        .border(1., p.rule_2)
                        .border_layout()
                        .child(icon(&icons::X, 10., p.ink_2)),
                    move |s: &mut App, tx| remove_in_box(s, &ask, field, index, tx),
                )
            }))
        }))
        .children((staged.len()..staged.len() + preparing).map(|index| {
            row()
                .key(format!("ask-photo-{index}"))
                .child(waiting(index))
        }))
}
