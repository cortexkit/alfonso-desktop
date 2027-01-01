//! An ask in a dialog. An ask is a question one of the
//! person's Alfonsos put to them: a question, options to pick from, the
//! reasons, sometimes a form of several questions, files and links, and a
//! thread where the person asks for clarification and the agent replies.
//!
//! The answers and the clarification thread scroll independently, side by
//! side or one above the other. `ask_dialog/parts.rs` draws the sections.
//!
//! The dialog answers: an option or Dismiss on a
//! second press within a short while of the first, which only readies it;
//! the person's own words, a form's answers and a question to the agent on
//! one press. Every send speaks for the person, so each passes the app's
//! input gate (`crate::gate`) with the operation the person saw, and what is
//! sent, kept and shown around a send is core's
//! (`alfonso_core::panes::ask_dialog::answer`); `ask_dialog/send.rs` runs
//! it. If the question closes elsewhere, what the person was writing stays
//! where it stands and goes to the Fonso's own chat instead
//! (`ask_dialog/closed_draft.rs`).
//!
//! A waiting ask is drawn from the fleet's asks the app already holds and
//! follows them as they change. A closed ask opens from its row and then
//! takes its whole read once, while its dialog is open.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};

use alfonso_core::attachments::Staged;
use alfonso_core::drafts::{Draft, Shared, ask_key};
use alfonso_core::history::Document;
use alfonso_core::model::{Ask, AskKind, ClosedAsk, Closing, QuestionKind, Secret};
use alfonso_core::panes::ask_dialog::answer::{self, Armed, Entered, Exchange};
use alfonso_core::panes::ask_dialog::approval::grants::{VaultAnswers, VaultChoices};
use alfonso_core::panes::ask_dialog::{
    self as rules, AskLayout, OpeningPosition, approval, file_news, file_news::FileNews,
    notes_with_answer as with_notes,
};
use alfonso_core::panes::lasting::{OnCard, Presented};
use alfonso_core::panes::newest::Conversation;
use alfonso_core::panes::words::LinkOrigin;
use alfonso_core::wire::asks::{self, PhotoSend};
use alfonso_core::wire::consent::{AnswerRequests, served_time::Clock};
use alfonso_core::wire::outbox::Upload;
use alfonso_core::wire::vault_answer::Stopped;
use rune::{El, Key, KeyEvent, Mods, TextEdit, Tx, col, el, row};

use super::newest::{self, AtEnd};
use crate::dialog::forms::QuestionOpens;
use crate::dialog::one_holder::{AskKey, By, Handed, Held, Landed};
use crate::dialog::{Dialog, Drawing, Foot, FootAction, Frame, Ground, Head, SURFACE};
use crate::drafts::DraftsFile;
use crate::fonts::SERIF;
use crate::shared_clock::Now;
use crate::source::ClosedRead;
use crate::source::reach::WritePlace;
use crate::state::{App, InWindow, Which, WindowId};
use crate::ui::{accent, avatar};

#[cfg(test)]
tests_in! { ask_dialog: mod answer_tests; }
#[cfg(test)]
tests_in! { ask_dialog: mod approval_tests; }
pub(in crate::panes) mod approval_view;
#[cfg(test)]
pub(crate) use approval_view::flow_key_study;
pub(crate) use approval_view::headline_lines;
#[cfg(test)]
pub(crate) use approval_view::permission::decline_as_drawn;
pub(crate) use approval_view::permission::setup_paint;
#[cfg(test)]
pub(crate) use approval_view::permission_scenes;
#[cfg(test)]
pub(crate) use send::option_as_drawn;
#[cfg(test)]
tests_in! { ask_dialog: mod chat_tests; }
mod calm_card_samples;
pub(crate) mod calm_card_scenes;
mod closed_draft;
pub(crate) mod closed_draft_scenes;
#[cfg(test)]
tests_in! { ask_dialog: mod closed_draft_tests; }
#[cfg(test)]
tests_in! { ask_dialog: mod composer_tests; }
pub(crate) mod connect_scenes;
pub(crate) mod email_scenes;
mod filed;
mod flow_keys;
mod keep;
pub(crate) mod keep_scenes;
#[cfg(test)]
tests_in! { ask_dialog: mod keep_tests; }
mod lasting;
#[cfg(test)]
tests_in! { ask_dialog: mod lasting_press_tests; }
pub(crate) mod lasting_scenes;
#[cfg(test)]
tests_in! { ask_dialog: mod lasting_sign_tests; }
#[cfg(test)]
tests_in! { ask_dialog: mod lasting_tests; }
#[cfg(test)]
tests_in! { ask_dialog: mod link_tests; }
pub(crate) mod media_scenes;
pub(crate) mod more_access_scenes;
mod notes_line;
pub(crate) mod notes_with_answer_scenes;
#[cfg(test)]
tests_in! { ask_dialog: mod notes_with_answer_tests; }
#[cfg(test)]
tests_in! { ask_dialog: mod review_news_tests; }
#[cfg(test)]
tests_in! { ask_dialog: mod opening_tests; }
mod parts;
mod passed_on;
#[cfg(test)]
tests_in! { ask_dialog: mod photo_tests; }
mod photos;
pub(crate) mod picks_scenes;
#[cfg(test)]
tests_in! { ask_dialog: mod picks_tests; }
pub(crate) mod preview;
pub(crate) mod preview_scenes;
#[cfg(test)]
tests_in! { ask_dialog: mod preview_tests; }
pub(crate) mod proposal;
pub(crate) use proposal::{
    proposal_answered, proposal_key, proposal_opening, proposal_poll, scene_answered,
    send_hold as send_proposal_hold,
};
pub(crate) mod choice_scenes;
pub(crate) mod fleet_scenes;
pub(crate) mod paired_fleet_scenes;
pub(crate) mod program_input_scenes;
mod question_box;
mod recovered;
pub(crate) mod recovery_transfer_scenes;
mod relink;
mod reopen;
pub(crate) mod reopen_scenes;
mod replaced;
#[cfg(test)]
tests_in! { ask_dialog: mod sandbox_always_tests; }
pub(crate) mod file_access_scenes;
pub(crate) mod sandbox_scenes;
#[cfg(test)]
tests_in! { ask_dialog: mod sandbox_tests; }
pub(crate) mod scenes;
#[cfg(test)]
tests_in! { ask_dialog: mod seen_tests; }
pub(crate) mod return_focus;
mod send;
mod sender;
pub(crate) use return_focus::{answered_close, return_to_chat};
pub(crate) mod settings_card;
pub(crate) use settings_card::{first_allow_ended, start_carried};
pub(crate) mod settings_card_scenes;
#[cfg(test)]
pub(crate) use send::{
    test_paired_allow_drawn, test_paired_allow_review, test_press_paired_allow, test_press_set_up,
    test_set_up_drawn,
};
pub(crate) mod form_sight;
#[cfg(test)]
tests_in! { ask_dialog: mod form_sight_tests; }
pub(crate) mod send_scenes;
#[cfg(test)]
tests_in! { ask_dialog: mod send_stable_tests; }
pub(crate) mod sight;
#[cfg(test)]
tests_in! { ask_dialog: mod sight_tests; }
mod sizing;
mod strip;
#[cfg(test)]
tests_in! { ask_dialog: mod tests; }
mod thread;
pub(crate) mod thread_photos;
pub(crate) mod tick_scenes;
#[cfg(test)]
tests_in! { ask_dialog: mod tick_tests; }
mod unsent;
#[cfg(test)]
tests_in! { ask_dialog: mod unsent_restart_tests; }
pub(crate) mod unsent_scenes;
#[cfg(test)]
tests_in! { ask_dialog: mod unsent_tests; }
pub(crate) mod vault_access_scenes;
mod vault_home;
#[cfg(test)]
tests_in! { ask_dialog: mod window_tests; }
pub(crate) mod with_fonso_scenes;
#[cfg(test)]
tests_in! { ask_dialog: mod with_fonso_tests; }

use crate::ui::action::Waiting;
use crate::ui::scale::{S4, S6, S8, S10};
use alfonso_core::panes::ask_dialog::composer::MentionField;
use closed_draft::Slot;
pub(crate) use closed_draft::marked as holds_draft;
use parts::{OWN_WORDS, QUESTION, Reached};
pub(crate) use photos::ready as photos_ready;
pub(crate) use send::answers_otherwise;
pub(crate) use send::with_notes::round_ended;
pub(crate) use sizing::edges;

/// The dialog's fields whose words a send carries, as a kept send and its
/// draft are found by: the answer in the person's own words, which a form's
/// answers are kept under too, and the question to the agent. A form's
/// fields keep their words under `form/<question id>` for a written answer
/// and `own/<question id>` for a choice's own words.
pub(crate) const ANSWER: &str = MentionField::OwnWords.draft_key();
pub(crate) const ASKED: &str = MentionField::Question.draft_key();

/// The key of the line under the question's box: what the box is for, or
/// why a question sent before its photos were ready waits.
const QUESTION_LINE: &str = "ask-question-note";

pub(crate) fn mention_key(field: MentionField) -> &'static str {
    match field {
        MentionField::OwnWords => OWN_WORDS,
        MentionField::Question => QUESTION,
    }
}

pub(crate) fn composer_key(field: MentionField) -> String {
    format!("{}-box", mention_key(field))
}

pub(crate) fn mention_field<'a>(
    s: &'a App,
    which: impl Which,
    ask: &str,
    field: MentionField,
) -> Option<&'a TextEdit> {
    let key = draft_at(ask, field.draft_key());
    Some(&s.windows.find(which)?.boxes.ask(&key)?.draft.after)
}

pub(crate) fn mention_edit<'a>(
    s: &'a mut App,
    which: impl Which,
    ask: &str,
    field: MentionField,
) -> Option<&'a mut TextEdit> {
    matches!(&*s.windows.get(which).dialog, Some(Dialog::Ask(opened)) if opened.id == ask)
        .then(|| &mut field_editor(s, which, ask, field.draft_key()).after)
}

pub(crate) fn keep_mention(s: &mut App, which: impl Which, ask: &str, field: MentionField) {
    keep_reading_position(s, which, ask);
    keep_field(s, which, ask, field.draft_key());
}

/// Passes the window `which`'s edit of a field that offers names on to the
/// field's shared draft, without keeping it for the drafts file.
pub(crate) fn publish_mention(s: &mut App, which: impl Which, ask: &str, field: MentionField) {
    publish_field(s, which, ask, field.draft_key());
}

/// The key of field `field` of ask `ask`, among the shared drafts and each
/// window's editors over them.
fn draft_at(ask: &str, field: &str) -> (String, String) {
    (ask.to_owned(), field.to_owned())
}

fn removals_mut<'a>(
    s: &'a mut App,
    ask: &str,
    field: &str,
) -> &'a mut alfonso_core::panes::chat_files::removals::History {
    let shared = crate::shown::Shown::quiet(&mut s.panes.ask_dialog)
        .drafts
        .entry(draft_at(ask, field))
        .or_insert_with(|| {
            Shared::new(
                s.drafts
                    .get(&ask_key(ask, field))
                    .cloned()
                    .unwrap_or_default(),
            )
        });
    &mut shared.removals
}

/// Only the live question and its displayed option labels can rank dictation hints.
pub(crate) fn words_for_speech(
    s: &App,
    which: impl Which,
    id: &str,
    agent: &str,
) -> Option<Vec<String>> {
    let Some(Dialog::Ask(opened)) = &*s.windows.get(which).dialog else {
        return None;
    };
    if opened.id != id
        || opened.closed.is_some()
        || opened.exchange.over.is_some()
        || opened.is_approval()
        || opened.is_proposal()
    {
        return None;
    }
    // A vanished or revised question can still be on screen for reading, but
    // its old wording must not go with a newly finished recording.
    let now = s.model.asks.iter().find(|ask| ask.id == id)?;
    let drawn = opened.held.borrow();
    let ordinary = |ask: &Ask| {
        ask.kind == AskKind::Ask
            && ask.agent == agent
            && ask.recipient.is_none()
            && ask.secret.is_none()
            && ask.vault.is_none()
            && ask.hire.is_none()
    };
    if !ordinary(now)
        || !ordinary(&drawn)
        || now.q != drawn.q
        || now.options != drawn.options
        || now.form.is_some() != drawn.form.is_some()
    {
        return None;
    }
    // Use the same plain text as the question and option controls, so hidden
    // Markdown link destinations cannot affect the hints. A form does not
    // display the ask's ordinary option labels at all.
    Some(
        std::iter::once(now.q.as_str())
            .chain(
                now.options
                    .iter()
                    .filter(|_| now.form.is_none())
                    .map(|option| option.label.as_str()),
            )
            .map(alfonso_core::panes::notices_panel::words_with_lines)
            .collect(),
    )
}

/// Puts a voice message's words into ask `ask`'s question, or with
/// `answer` its answer in the person's own words, with `put`, through the
/// window `which`'s editor, and keeps the field as typing does.
pub(crate) fn voice_words(
    s: &mut App,
    which: impl Which,
    ask: &str,
    answer: bool,
    put: impl FnOnce(&mut rune::TextEdit),
) {
    let field = if answer { ANSWER } else { ASKED };
    put(&mut field_editor(s, which, ask, field).after);
    parts::field_changed(s, which, ask, field, None);
}

/// The window `which`'s editors over field `field` of ask `ask`, made from
/// the field's shared draft, or caught up with it, first. Dictation can
/// finish after the ask closed and released its editors. In that case
/// start from the saved words, not an empty field.
pub(super) fn field_editor<'a>(
    s: &'a mut App,
    which: impl Which,
    ask: &str,
    field: &str,
) -> &'a mut crate::quote_box::Draft {
    let key = draft_at(ask, field);
    // Looked at through a shared borrow first: a mutable borrow of the
    // dialog's state is a write, and builds the dialog again.
    if !crate::shown::Shown::peek(&s.panes.ask_dialog)
        .drafts
        .contains_key(&key)
    {
        let saved = s
            .drafts
            .get(&ask_key(ask, field))
            .cloned()
            .unwrap_or_default();
        s.panes
            .ask_dialog
            .drafts
            .insert(key.clone(), Shared::new(saved));
    }
    let shared = &crate::shown::Shown::peek(&s.panes.ask_dialog).drafts[&key];
    let model = crate::shown::ShownBy::peek(&s.model);
    &mut s
        .windows
        .get_mut(which)
        .boxes
        .ask_mut(&key, shared, model)
        .draft
}

/// Passes the window `which`'s edit of a field on to the field's shared
/// draft and every other window. Returns whether the words changed.
fn publish_field(s: &mut App, which: impl Which, ask: &str, field: &str) -> bool {
    let key = draft_at(ask, field);
    let Some(shared) = crate::shown::Shown::quiet(&mut s.panes.ask_dialog)
        .drafts
        .get_mut(&key)
    else {
        return false;
    };
    let Some(window) = s.windows.live_mut(which) else {
        return false;
    };
    let Some(editor) = crate::shown::Shown::quiet(&mut window.boxes.asks).get_mut(&key) else {
        return false;
    };
    if !editor.publish(shared) {
        return false;
    }
    crate::shown::Shown::apply(&mut s.panes.ask_dialog, |_| true);
    follow_field(s, &key);
    true
}

/// Sets a field's shared draft from outside any one window's editors (a
/// send empties it, a refusal gives its words back), and brings every
/// window's editors along.
fn set_field(s: &mut App, ask: &str, field: &str, draft: Draft) -> bool {
    let key = draft_at(ask, field);
    let shared = crate::shown::Shown::quiet(&mut s.panes.ask_dialog)
        .drafts
        .entry(key.clone())
        .or_default();
    if !shared.set(draft) {
        return false;
    }
    crate::shown::Shown::apply(&mut s.panes.ask_dialog, |_| true);
    follow_field(s, &key);
    true
}

/// Catches every window's editors over one field up with its shared draft.
fn follow_field(s: &mut App, key: &(String, String)) {
    let Some(shared) = crate::shown::Shown::peek(&s.panes.ask_dialog)
        .drafts
        .get(key)
    else {
        return;
    };
    let model = crate::shown::ShownBy::peek(&s.model);
    for window in s.windows.iter_mut() {
        window.boxes.follow_ask(key, shared, model);
    }
}

/// Whether the window `which` last showed its person each of `fields` of
/// ask `ask` as it stands now, so a send from there sends what they saw. A
/// field never written in has nothing to have missed. When one changed in
/// another window since, this window catches up and draws the fields
/// again, and the caller sends nothing.
pub(super) fn showed_fields(
    s: &mut App,
    which: impl Which,
    ask: &str,
    fields: &[impl AsRef<str>],
) -> bool {
    let shared = &crate::shown::Shown::peek(&s.panes.ask_dialog).drafts;
    let Some(window) = s.windows.find(which) else {
        return false;
    };
    let showed = fields.iter().all(|field| {
        let key = draft_at(ask, field.as_ref());
        shared
            .get(&key)
            .is_none_or(|shared| window.boxes.ask(&key).is_some_and(|own| own.showed(shared)))
    });
    if !showed {
        sync_boxes(s, which);
        s.windows.get_mut(which).boxes.redraw_asks();
    }
    showed
}

/// The revision of field `field` of ask `ask`'s shared draft, if it has one.
pub(super) fn field_revision(s: &App, ask: &str, field: &str) -> Option<u64> {
    s.panes
        .ask_dialog
        .drafts
        .get(&draft_at(ask, field))
        .map(Shared::revision)
}

/// Empties a field after a send took it at revision `sent`, unless it
/// changed since, and brings every window's editors along. Returns whether
/// it did.
pub(super) fn consume_field(s: &mut App, ask: &str, field: &str, sent: u64) -> bool {
    let key = draft_at(ask, field);
    let Some(shared) = crate::shown::Shown::quiet(&mut s.panes.ask_dialog)
        .drafts
        .get_mut(&key)
    else {
        return false;
    };
    if !shared.consume(sent) {
        return false;
    }
    crate::shown::Shown::apply(&mut s.panes.ask_dialog, |_| true);
    follow_field(s, &key);
    true
}

/// Passes the window `which`'s edit of a field on, and keeps the field's
/// words for the drafts file.
pub(super) fn keep_field(s: &mut App, which: impl Which, ask: &str, field: &str) {
    publish_field(s, which, ask, field);
    s.panes.ask_dialog.save_field(&mut s.drafts, ask, field);
}

/// Gives a field the words `text`, keeping its quotes, in every window,
/// and keeps them for the drafts file.
pub(super) fn replace_field(s: &mut App, ask: &str, field: &str, text: &str) {
    s.panes
        .ask_dialog
        .replace_field(&mut s.drafts, ask, field, text);
    follow_field(s, &draft_at(ask, field));
}

/// The window's own editors over the ask fields' shared drafts, made for
/// those it has none for and caught up with the others, before it draws.
pub(crate) fn sync_boxes(s: &mut App, which: impl Which) -> bool {
    let shared = &crate::shown::Shown::peek(&s.panes.ask_dialog).drafts;
    let model = crate::shown::ShownBy::peek(&s.model);
    let window = s.windows.get_mut(which);
    let mut changed = false;
    crate::shown::Shown::apply(&mut window.boxes.asks, |held| {
        changed = !crate::state::window::boxes::sync(held, shared, |draft| draft, model).is_empty();
        changed
    });
    changed
}

/// The width the window `which` last drew its ask dialog at.
pub(super) fn drawn_width(s: &App, which: impl Which) -> f32 {
    s.windows
        .find(which)
        .map_or(0., |window| window.boxes.ask_width.get())
}

/// Changes a field's last box in the first window, as typing in it would,
/// and passes the change on to the shared draft.
#[cfg(test)]
fn edit_field(s: &mut App, ask: &str, field: &str, edit: impl FnOnce(&mut TextEdit)) {
    edit(&mut field_editor(s, crate::state::FIRST, ask, field).after);
    publish_field(s, crate::state::FIRST, ask, field);
}

/// A field's last box as the first window shows it.
#[cfg(test)]
fn shown_field<'a>(s: &'a App, ask: &str, field: &str) -> Option<&'a TextEdit> {
    let key = draft_at(ask, field);
    Some(&s.windows.first().boxes.ask(&key)?.draft.after)
}

/// The dialog's saved layout, field drafts, and sends the person can retry
/// if no answer came back. Each window edits the field drafts through its
/// own editors (`state::window::boxes`).
/// A command card's answer that waits on the computer's check: the round
/// it was sent for, the row of the answer pressed, and whether it carries
/// the box for the project's other worktrees ticked, so a dialog opened
/// again meanwhile shows the answer as it went.
#[derive(Clone, Copy)]
struct CommandCheck {
    round: u64,
    row: usize,
    worktrees: bool,
}

#[derive(Default)]
pub struct State {
    layout: AskLayout,
    layout_file: Option<std::path::PathBuf>,
    /// What is written in each field, by ask id and field, which every
    /// window shows.
    drafts: HashMap<(String, String), Shared>,
    /// The question that left each ask's box but isn't recorded yet, by ask
    /// id, even if the person closes the dialog ([`unsent`]) or the app
    /// restarts. The editor holds only the next draft.
    sent_questions: HashMap<String, OutgoingQuestion>,
    /// What each field's last send that Prefrontal didn't take left kept,
    /// by ask id and field ([`ANSWER`] or [`ASKED`]).
    kept: HashMap<(String, String), Kept>,
    /// The answers on their way with the notes on their questions' documents
    /// before them, and how the last such try stands, whether or not a
    /// dialog shows it.
    with_notes: send::with_notes::Chains,
    /// The answers on their way without notes, and why one wasn't taken,
    /// for a question that is closed meanwhile and opened again.
    after_closing: send::after_closing::Answers,
    next_photo_batch: u64,
    /// The first request sent for each approval round and choice.
    approval_requests: AnswerRequests,
    /// Command answers still waiting on Cingulate, by card. Closing the
    /// dialog does not end the computer’s check.
    command_checks: HashMap<String, CommandCheck>,
    /// Paired computers' cards whose Allow from this app that computer
    /// refused for want of the person's check: Allow stays off on each until
    /// the card changes, and the card says where it can be allowed.
    held_back: approval::HeldBack,
    next_approval_recheck: u64,
    /// Vault grants kept even when their dialog closes.
    vault_answers: VaultAnswers,
    next_vault_status: u64,
    /// Which fleet cards on this computer's list have an Allow under way,
    /// for every window, so no two presses start two, with each Allow a
    /// press issued and the window that pressed it, for the vault commit
    /// that carries it to take.
    fleet_attempts: alfonso_core::fleet_secret_card::local::Attempts<crate::state::WindowId>,
    /// Which fleet cards on paired computers' lists had their one Decline
    /// handed on, or have a signed Allow held from its press on, with what
    /// Approvals' refusal of such an Allow leaves, for every window, so no
    /// two presses send two.
    fleet_paired: alfonso_core::fleet_secret_card::paired::Attempts,
    /// Fleet Declines whose reply proved nothing, on either route, each with
    /// the filing it answered, for the read of its list that alone may tell
    /// what became of it. Nothing more is sent for any of them.
    fleet_unresolved: alfonso_core::fleet_secret_card::decline::Unresolved,
    /// The reads of a fleet filing's own list under way, each after an
    /// answer whose reply proved nothing, for the whole app.
    fleet_readbacks: send::fleet_readback::Readbacks,
    /// The signed Allows of fleet cards on paired computers' lists whose
    /// envelope a press issued and this computer's check of the person now
    /// has, each with the window that pressed it. Nothing of one goes
    /// unless that window's review is still the one it was issued from when
    /// the signature comes back.
    fleet_paired_issued: Vec<(
        crate::state::WindowId,
        alfonso_core::fleet_secret_card::paired::Issued,
    )>,
    /// How a test sees what would be sent, and answers it, in place of the
    /// connection. No window but a test's has one.
    #[cfg(test)]
    pub(crate) wire: Option<send::Wire>,
    /// How a test sees a keep for later, or a stop, and answers it.
    #[cfg(test)]
    pub(crate) keep_wire: Option<keep::Wire>,
    #[cfg(test)]
    last_answer_operation: Option<alfonso_core::gate::Operation>,
    /// The test wire for Cingulate, at the same point as the ask's wire.
    #[cfg(test)]
    pub(crate) approval_wire: Option<send::ApprovalWire>,
    #[cfg(test)]
    approval_read: Option<send::ApprovalRead>,
    #[cfg(test)]
    vault_wire: Option<send::VaultWire>,
    /// The get of a vault card after it left the list, as recorded by a test.
    #[cfg(test)]
    vault_status_wire: Option<send::VaultWire>,
    /// The test wire for the pending list read again after a fleet answer
    /// proved nothing; without it a test reads no list.
    #[cfg(test)]
    fleet_list_wire: Option<send::VaultWire>,
    #[cfg(test)]
    vault_home_read: Option<vault_home::TestRead>,
    next_vault_home: u64,
    #[cfg(test)]
    vault_calls: Vec<send::VaultCall>,
    /// The cards whose Allow Approvals refused because each had changed
    /// under its temporary preview, which aren't read again until the list
    /// shows them anew.
    preview_refused: alfonso_core::panes::ask_dialog::approval::preview::Refused,
    /// How a test stands in for Approvals' `consent.preview_open`.
    #[cfg(test)]
    pub(crate) preview_wire: Option<preview::OpenWire>,
    /// How a test stands in for Approvals' `consent.picked_grants`.
    #[cfg(test)]
    pub(crate) picked_wire: Option<Box<dyn FnMut(crate::source::approval_key::lasting::Asked)>>,
    /// A number for each ask and field ([`ANSWER`] or [`ASKED`]), taken
    /// afresh whenever what goes with the field's words changes: a photo
    /// starts being prepared or is removed, a form's pick changes, or a
    /// send is kept or given back to edit. A press waiting for the
    /// computer check holds the number it saw, so such a change ends the
    /// check even when it is undone.
    edits: HashMap<(String, String), u64>,
    /// The forms that closed while they held something: once closed, an ask
    /// may no longer say that it was one.
    ended_forms: HashSet<String>,
    /// The asks that hold words or pictures the person hasn't sent. A cell
    /// of its own, so the rows that show the mark aren't built again for
    /// every key typed in a box.
    marks: crate::shown::Shown<HashSet<String>>,
}

struct OutgoingQuestion {
    /// The words and quotes as they stood in the box, for its Edit.
    draft: Draft,
    /// How many entries the thread held when it was first sent.
    length: usize,
    /// The request, which every try sends unchanged: its words, its photos
    /// and the time of the first press.
    send: PhotoSend,
    /// How it stands, and when it goes again by itself.
    state: rules::unsent::Unsent,
    /// The connection and link its last try used.
    route: unsent::Route,
}

impl OutgoingQuestion {
    /// When it was first sent, in epoch milliseconds, which is also the time
    /// its thread entry gets.
    fn at(&self) -> Option<i64> {
        answer::question_at(&self.send)
    }

    /// The words of the button that sends it now; none before a try came
    /// back.
    fn offers(&self) -> Option<&'static str> {
        self.state.line(None).map(|line| line.send)
    }
}

/// What a send that Prefrontal didn't take leaves for the next one: the
/// send itself while no answer came back to it, and its uploads.
#[derive(Default)]
pub(crate) struct Kept {
    send: Option<PhotoSend>,
    upload_computer: Option<String>,
    uploads: Vec<(Staged, Upload)>,
    staged: Vec<Staged>,
    lost: Vec<alfonso_core::wire::outbox::SavedFile>,
    preparing: std::collections::VecDeque<photos::Batch>,
}

impl State {
    #[cfg(test)]
    pub(crate) fn set_test_vault_home_read(
        &mut self,
        read: impl FnMut(u64) -> Option<crate::source::VaultHomeReply> + 'static,
    ) {
        self.vault_home_read = Some(Box::new(read));
    }

    /// Has `answer` stand in for the vault and for Approvals after it.
    #[cfg(test)]
    pub(crate) fn set_test_vault_wire(
        &mut self,
        answer: impl Fn(
            alfonso_core::wire::Op,
            Vec<u8>,
        )
            -> tokio::sync::oneshot::Receiver<Result<Vec<u8>, subc_client_rs::CallError>>
        + 'static,
    ) {
        self.vault_wire = Some(std::rc::Rc::new(answer));
    }

    /// Holds the paired fleet filing `key` for an Allow `owner` pressed, as
    /// another window's press would, for a test.
    #[cfg(test)]
    pub(crate) fn test_hold_paired_allow(
        &mut self,
        key: &alfonso_core::fleet_secret_card::paired::AttemptKey,
        owner: alfonso_core::fleet_secret_card::paired::Owner,
    ) -> bool {
        self.fleet_paired.reserve(key, owner)
    }

    /// What field `field` of ask `ask` holds, as every window shows it;
    /// none before it was ever made.
    fn composer(&self, ask: &str, field: &str) -> Option<&Draft> {
        self.drafts.get(&draft_at(ask, field)).map(Shared::draft)
    }

    fn restore_field(&mut self, drafts: &DraftsFile, ask: &str, field: &str) {
        if let Some(held) = drafts.get(&ask_key(ask, field)) {
            self.drafts
                .entry(draft_at(ask, field))
                .or_insert_with(|| Shared::new(held.clone()));
        }
    }

    /// Keeps a field's shared words for the drafts file.
    fn save_field(&self, drafts: &mut DraftsFile, ask: &str, field: &str) {
        if field != ASKED {
            drafts.set_text(&ask_key(ask, field), self.written(ask, field));
            return;
        }
        self.keep_question(drafts, ask);
        self.save_photos(drafts, ask, ASKED);
        // The entry's own words are those of the outgoing question and any
        // typed after Send: an earlier Alfonso reads nothing else of it.
        let draft = self.composer(ask, field).cloned().unwrap_or_default();
        let draft = match self.sent_questions.get(ask) {
            Some(sent) => rules::composer::restore_question(sent.draft.clone(), draft),
            None => draft,
        };
        drafts.set(&ask_key(ask, field), draft);
    }

    /// Makes the drafts file hold the question about ask `ask` that wasn't
    /// taken yet as it stands now, apart from what its box holds since; or
    /// none, once there is none.
    fn keep_question(&self, drafts: &mut DraftsFile, ask: &str) {
        let later = Draft::default();
        let question = self.sent_questions.get(ask).map(|question| {
            rules::unsent::SavedQuestion::of(
                &question.draft,
                self.composer(ask, ASKED).unwrap_or(&later),
                question.length,
                &question.send,
                &question.state,
            )
        });
        drafts.set_question(ask, question);
    }

    /// The words field `field` of ask `ask` holds.
    fn written(&self, ask: &str, field: &str) -> String {
        self.composer(ask, field)
            .map(|draft| draft.text.clone())
            .unwrap_or_default()
    }

    /// Gives a field the words `text`, keeping its quotes, and keeps them
    /// for the drafts file. Each window's editors take the words before it
    /// next draws or edits the field.
    fn replace_field(&mut self, drafts: &mut DraftsFile, ask: &str, field: &str, text: &str) {
        self.restore_field(drafts, ask, field);
        let shared = self.drafts.entry(draft_at(ask, field)).or_default();
        let mut draft = shared.draft().clone();
        draft.text = text.to_owned();
        shared.set(draft);
        self.save_field(drafts, ask, field);
    }

    /// The send kept for field `field` of ask `ask`, if one is.
    fn kept_send(&self, ask: &str, field: &str) -> Option<&PhotoSend> {
        self.kept
            .get(&(ask.to_string(), field.to_string()))
            .and_then(|kept| kept.send.as_ref())
    }

    /// An ended ask that keeps nothing in the dialog no longer needs
    /// editors, uploads or retry state. Its local text and quotes in the
    /// drafts file outlive all three.
    fn release(&mut self, ask: &str) {
        self.after_closing.forget(ask);
        self.drafts.retain(|(held, _), _| held != ask);
        self.sent_questions.remove(ask);
        self.kept.retain(|(held, _), _| held != ask);
        self.edits.retain(|(held, _), _| held != ask);
    }

    /// This desktop's answer or dismissal of ask `ask` was accepted, so what
    /// the person wrote in its boxes is done with. Only a question that
    /// wasn't taken keeps its words and photos, which nobody has seen.
    fn answered(&mut self, drafts: &mut DraftsFile, ask: &str) {
        let unsent = self.sent_questions.remove(ask);
        self.forget(drafts, ask);
        if let Some(question) = unsent {
            drafts.set(&ask_key(ask, ASKED), question.draft);
            if !question.send.files.is_empty() {
                self.kept.entry(draft_at(ask, ASKED)).or_default().staged = question.send.files;
                self.save_photos(drafts, ask, ASKED);
            }
        }
    }

    /// What the box for an answer in the person's own words holds that an
    /// answer of `text` doesn't say. The answer is then an option's label, and
    /// the words went to nobody.
    fn left_by(&self, ask: &str, text: &str) -> Option<Draft> {
        let draft = self.composer(ask, ANSWER)?;
        let words = draft.text.trim();
        (!words.is_empty() && words != text.trim()).then(|| draft.clone())
    }

    /// Keeps `words` with ask `ask`, which was answered without them. The
    /// closed question then shows them as a draft, as one does that the Fonso
    /// closed while the person was writing.
    fn leave_behind(&mut self, drafts: &mut DraftsFile, ask: &str, words: Draft) {
        self.drafts
            .insert(draft_at(ask, ANSWER), Shared::new(words.clone()));
        drafts.set(&ask_key(ask, ANSWER), words);
    }

    /// The number [`State::edits`] holds for field `field` of ask `ask`:
    /// 0 before anything besides its words ever changed.
    fn edited_at(&self, ask: &str, field: &str) -> u64 {
        self.edits
            .get(&draft_at(ask, field))
            .copied()
            .unwrap_or_default()
    }

    /// Notes that what goes with field `field` of ask `ask` changed.
    fn edited(&mut self, ask: &str, field: &str) {
        self.edits.insert(draft_at(ask, field), fresh());
    }

    fn forget(&mut self, drafts: &mut DraftsFile, ask: &str) {
        self.release(ask);
        drafts.forget_ask(ask);
    }
}

/// A number never taken before, for the numbers a press waiting for the
/// computer check holds: [`Opened::serial`], [`Opened::taken_as`] and
/// [`State::edits`].
fn fresh() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

/// An ask open in the dialog.
pub struct Opened {
    return_focus: Option<return_focus::Origin>,
    quiet_approval_focus: bool,
    /// The ask's id, by which it is found among the fleet's asks.
    pub id: String,
    /// Taken afresh for every dialog opened, so a press made in one never
    /// acts in another, on the same question or not.
    serial: u64,
    /// Taken afresh whenever the dialog takes the ask as its Alfonso asks
    /// it: when it opens, and when the agent's edit reaches it
    /// ([`Opened::taken`]). A press holds the number it saw, so it never
    /// acts on what the question asks after such an edit.
    taken_as: u64,
    issuer_key: Option<AskKey>,
    /// The computer and session the waiting ask's controls act on.
    write_at: Option<crate::source::reach::ChatAt>,
    /// Set for an ask that had closed before it was opened, which the
    /// dialog shows read only.
    closed: Option<Closed>,
    /// The chat card's words stay readable when the ask it names is gone.
    words_if_unreadable: Option<(
        std::sync::Arc<alfonso_core::panes::words::Page>,
        Option<String>,
    )>,
    /// The time of the newest thread entry on screen when this ask was last
    /// open on this computer. Keep it for this opening so its new marks
    /// don't disappear while the person reads the thread.
    seen: Option<i64>,
    /// The ask as it was last drawn, which stays on screen once it leaves
    /// the fleet's asks. A draw has the app only to read, so it keeps this
    /// behind a cell.
    held: RefCell<Ask>,
    /// When the agent changed what the ask asks while it was open, by the
    /// model's clock, and the form questions it changed or added, by id.
    changed: RefCell<Option<(i64, HashSet<String>)>>,
    /// Where the arrow keys stand in a form.
    reached: Reached,
    /// Number shortcuts work only when the dialog itself has keyboard focus.
    surface_focused: crate::shown::Shown<bool>,
    /// How the dialog's sends stand: whether the ask is over, what is on
    /// its way, and what the last send was told.
    exchange: Exchange,
    own_answer_feedback: Option<OwnAnswerFeedback>,
    approval_choice_feedback: Option<(Waiting, bool)>,
    vault_retry_wait: Waiting,
    /// Which listed edition a pending answer belongs to. A late reply
    /// cannot release a newer send after the dialog is opened again.
    answering: Option<u64>,
    /// What stays of the person's writing once the question closed.
    after: closed_draft::After,
    /// A send pressed while photos it would carry were still being
    /// prepared, for the answer's photos and for the question's, which say
    /// so until those photos are ready.
    photo_waits: [alfonso_core::panes::ask_dialog::photos::Wait; 2],
    /// The option or Dismiss a first press readied, and when on the
    /// window's clock, in seconds, it stops waiting for the second.
    armed: Option<(Armed, f64)>,
    /// Dangerous choices start folded.
    danger_open: bool,
    /// The version of the approval the person saw, not a newer one.
    approval_round: Option<u64>,
    pub(in crate::panes) approval_card: RefCell<Option<alfonso_core::wire::consent::Card>>,
    approval_expiry_words: approval_view::spoken::Expiry,
    /// Keep a space for a sign-in name if its list hadn't arrived when the
    /// dialog opened, so a late name cannot move the answers under a press.
    reserve_sign_in: bool,
    permission_visit: Option<RefCell<crate::source::approval_key::card_demand::Visits>>,
    // A picture of the available controls belongs to this opening, never
    // to the next card listed under the same id.
    #[cfg(test)]
    permission_study: Option<approval_view::permission::Study>,
    /// A look-only picture's stand-ins for what this build can't know about
    /// an automation install's key uses, drawn on this opening alone.
    #[cfg(test)]
    flow_key_study: Option<approval_view::flow_key_study::Study>,
    /// A permission review's answer rows as its footer last drew them and
    /// whether a frame painted them, which its number keys answer. A draw
    /// has the app only to read, so it keeps them behind a cell.
    permission_rows: RefCell<approval_view::permission::PaintedRows>,
    /// Set up approvals and a grant can share a number shortcut. Neither
    /// a held click nor the first of two presses may cross that change.
    paired_target: RefCell<Option<approval_view::Target>>,
    /// Where an automation install's card is listed, as the dialog's poll
    /// last found it: the paired computer whose list holds it (none for this
    /// computer's own), with its route as far as that can be vouched for;
    /// none while no list holds it. And the card's key uses, checked against
    /// that route. A change of either is a new revision of the card.
    flow_filing: Option<(
        Option<String>,
        Option<crate::source::approval_key::filing::Filing>,
    )>,
    flow_keys: Option<alfonso_core::panes::ask_dialog::approval::flow_keys::CheckedFlowKeys>,
    approval_revision: Cell<u64>,
    /// The focused command option whose press started approval setup.
    /// Consumed when the replacement button first mounts in the renewed footer.
    command_setup_focus: Option<(usize, Option<String>)>,
    folders: approval_view::folder::State,
    /// How far the person has come with reading the card in this window.
    pub(crate) sight: sight::Sight,
    /// Which questions of its form were in sight.
    form_sight: form_sight::FormSight,
    /// The first painted position of this approval at the current window size.
    approval_top: RefCell<Option<ApprovalTop>>,
    armed_revision: u64,
    armed_epoch: Option<u64>,
    sandbox_may_allow: bool,
    /// Whether the box under a command card's "Always allow these programs
    /// for this project" is ticked, extending that answer to the project's
    /// other worktrees. Unticked when the dialog opens, unless such an
    /// answer is still waiting on the computer's check.
    sandbox_worktrees: bool,
    access_expanded: HashMap<approval_view::access::CodeSlot, String>,
    vault_home: vault_home::Read,
    /// The connection to this computer that `vault_home` was read over.
    home_over: vault_home::Over,
    /// The Allow a fleet card on this computer's list last drew as one a
    /// press can act on, at its row's index, with the review it was drawn
    /// from; none while no such Allow is drawn. A press acts only on this
    /// review, and only while the current one is the same.
    fleet_drawn: RefCell<Option<(usize, alfonso_core::fleet_secret_card::local::Review)>>,
    /// The Decline a fleet card last drew as one a press can act on, on
    /// either route, at its row's index, with the review it was drawn from;
    /// none while no such Decline is drawn. A press acts only on this
    /// review, and only while the current one is the same.
    fleet_decline_drawn: RefCell<Option<(usize, alfonso_core::fleet_secret_card::decline::Review)>>,
    /// The signed Allow a fleet card on a paired computer's list last drew
    /// as one a press can act on, at its row's index, with the review it
    /// was drawn from; none while no such Allow is drawn. A press acts only
    /// on this review, and only while the current one is the same.
    fleet_paired_drawn: RefCell<Option<(usize, alfonso_core::fleet_secret_card::paired::Review)>>,
    /// The Approve a settings card on this computer's list last drew as one
    /// a press can act on, at its row's index, with the card it was drawn
    /// from; none while no such Approve is drawn.
    settings_drawn: RefCell<Option<(usize, alfonso_core::settings_card_approval::Review)>>,
    recovery_transfer_drawn: RefCell<Option<approval_view::recovery_transfer::Drawn>>,
    recovery_transfer_picture: Option<recovery_transfer_scenes::Picture>,
    /// The same for an Approve whose press sets this computer's approvals up
    /// first.
    settings_first: RefCell<
        Option<(
            usize,
            alfonso_core::approval_registration::first_allow::FirstAllow<
                alfonso_core::settings_card_approval::Reviewed,
            >,
        )>,
    >,
    /// The exact settings request whose answer or follow-up read is pending.
    settings_sent: Option<Box<settings_card::Pending>>,
    approval_folds: approval::sheet::Folds,
    /// What the person picked on a card's lists, and the lists they were
    /// picked on.
    card_picks: approval::picks::Chosen,
    /// The card's lasting permissions that count on several computers.
    lasting: Presented<OnCard>,
    /// What its ticks as they stand would sign, once Approvals prepared it.
    lasting_picked: Option<Vec<alfonso_core::permission_sign::permission::Permission>>,
    /// What each answer last drawn as one a press can act on would sign, at
    /// its row's index. A press signs only this, and only while it is still
    /// so.
    lasting_drawn: RefCell<Vec<(usize, alfonso_core::permission_sign::answer::Answer)>>,
    approval_features_drawn: Cell<u64>,
    explanation_height: Option<f32>,
    /// The natural height of an ordinary card's dry run, as last laid out,
    /// which says whether it is long enough to fold.
    dry_run_height: Option<f32>,
    /// The answer row and round whose request is in flight.
    approval_sending: Option<(usize, u64)>,
    /// How this page stands towards a card that takes its card's place.
    change: replaced::Change,
    approval_recheck: Option<send::Recheck>,
    /// The masked field belongs only to this open round, never to drafts.
    secret: Option<TextEdit>,
    secret_revision: u64,
    /// The requests, duration and cursor chosen in the open vault card.
    vault: VaultChoices,
    /// What each form question's field holds besides its words, which live
    /// in the drafts: what is picked.
    picks: Vec<Entered>,
    /// The temporary preview this opening of the card shows, which only it
    /// holds and which goes with it.
    preview: preview::Preview,
    /// The ask as the dialog's form fields were last made for, so an edit
    /// of the agent's that reaches the open dialog is taken once.
    taken: Ask,
    /// A question to the agent, on its way or waiting: its words, shown at
    /// the end of the thread until the thread holds it, how long the thread
    /// was when it left, and the time it was sent with, in epoch
    /// milliseconds.
    pending: Option<(String, usize, i64)>,
    thread_photos: thread_photos::Photos,
    follow_send: Cell<bool>,
    /// Where each layout left the thread. An attachment can replace its
    /// viewport without closing the ask.
    thread_scroll: [Rc<Cell<Option<ThreadPosition>>>; 2],
    thread_first: [Rc<Cell<Option<usize>>>; 2],
    thread_mounted: [Cell<bool>; 2],
    thread_end: [AtEnd; 2],
    loose_answer_seen: RefCell<Option<(String, i64)>>,
    strip_expanded: Rc<Cell<bool>>,
    /// The first stored thread may arrive after the dialog itself. A scroll
    /// or edit gives the reading position to the person instead.
    opening: Rc<Cell<bool>>,
    /// Where a chat card opens the thread, once the thread arrives.
    place: Option<crate::chat::items::ThreadPlace>,
    pub(crate) document: Option<super::document::Opened>,
    reading_at: Option<usize>,
    resizing: Option<sizing::Drag>,
    split_hovered: bool,
    /// A head's hire or retire proposal: how the person's answer stands.
    proposal: proposal::State,
    /// Keeping the question for later: its note step and its send.
    keep: keep::Step,
    reopen: reopen::Step,
    /// Another Fonso had the question when this opening began, so it can become the
    /// person's own, or get that Fonso's answer, while they read it. Through both the
    /// dialog keeps its size and its arrangement.
    stays: bool,
    /// When it became the person's own.
    passed_on: Option<std::time::Instant>,
}

#[derive(Clone, Copy)]
enum ThreadPosition {
    End,
    Offset(f32),
    Entry { at: usize, inset: f32 },
}

/// Where in `Opened::photo_waits` the wait for field `field`'s photos is.
fn photo_slot(field: &str) -> Option<usize> {
    [ANSWER, ASKED].iter().position(|held| *held == field)
}

fn thread_column(two: bool) -> &'static str {
    if two { "ask-details" } else { "ask-sections" }
}

const CONVERSATION_AND_COMPOSER: &str = "ask-conversation-and-composer";

/// A closed ask: the Alfonso it was opened under, its row in that
/// Alfonso's list of closed asks, and how far its whole read has come.
struct Closed {
    agent: String,
    row: ClosedAsk,
    read: Read,
    /// The whole ask as the app had it before this read, shown until the read lands.
    last: Option<Box<(Ask, Closing)>>,
}

/// How far the whole read of a closed ask has come. The dialog that asked
/// for it keeps the answer, so another closed ask, open in another window,
/// has its own.
enum Read {
    /// Not asked for yet: the app's next poll asks, if there is a link.
    Due,
    /// Asked for; the answer is on its way. With it is the number of the
    /// connection to the ask's computer it was asked over: once that is
    /// replaced, a read still under way is never answered.
    Asked(Option<u64>),
    /// There was no link to read it through.
    NoLink,
    /// What it answered.
    Landed(Box<ClosedRead>),
}

const HEADER: &str = "ask-header";
const BODY_PADDING: f32 = 16.;

struct ApprovalTop {
    window: [f32; 2],
    rect: rune::Live<[f32; 4]>,
    first_top: Option<f32>,
    exact_top: Option<f32>,
}

/// A send may clear a refusal from the exchange, but it does not clear a
/// line from the window before a new answer can take its place.
struct OwnAnswerFeedback {
    wait: Waiting,
    kept: bool,
    failure: Option<String>,
    changed: Option<(i64, HashSet<String>)>,
}

impl Opened {
    /// Whether the ask had closed before it was opened, so the dialog is read only.
    pub(crate) fn read_only(&self) -> bool {
        self.closed.is_some()
    }

    /// Centre the first painted frame, then keep the top of the sheet as
    /// answers and notes arrive. The spacer may give way at the bottom edge.
    pub(crate) fn keep_approval_top(
        &self,
        window: [f32; 2],
        margin: f32,
        panel: El,
    ) -> (Option<f32>, El) {
        let mut held = self.approval_top.borrow_mut();
        if held.as_ref().is_some_and(|top| top.window != window) {
            *held = None;
        }
        let held = held.get_or_insert_with(|| ApprovalTop {
            window,
            rect: rune::Live::new([0.; 4]),
            first_top: None,
            exact_top: None,
        });
        let [_, top, _, high] = held.rect.get();
        if high > 0. && held.first_top.is_none() {
            held.first_top = Some(top);
        }
        // A settings disclosure keeps the top where the card is now, even
        // if earlier content had already pushed it above its first top.
        let panel = if held.first_top.is_none()
            || self
                .approval_card
                .borrow()
                .as_ref()
                .is_some_and(|card| card.plan.is_some())
        {
            panel.drawn_rect_into(&held.rect)
        } else {
            panel
        };
        if let Some(top) = held.exact_top.or(held.first_top) {
            (Some((top - margin).max(0.)), panel.shrink_by(0.))
        } else {
            (None, panel)
        }
    }

    fn toggle_exact_setting(&mut self, at: usize) {
        let open = &mut self.approval_folds.exact_settings;
        let held = self.approval_top.get_mut();
        if open.remove(&at) {
            if open.is_empty()
                && let Some(held) = held
            {
                held.exact_top = None;
            }
        } else {
            open.insert(at);
            if let Some(held) = held {
                let [_, top, _, high] = held.rect.get();
                if high > 0. {
                    held.exact_top = Some(top);
                }
            }
        }
    }

    /// The room for an expanded settings card below the top it keeps. A
    /// resize lays the card out afresh rather than keeping that top.
    pub(crate) fn exact_approval_room(&self, window: [f32; 2], margin: f32) -> Option<f32> {
        let held = self.approval_top.borrow();
        let held = held.as_ref().filter(|held| held.window == window)?;
        held.exact_top.map(|top| (window[1] - margin - top).max(0.))
    }

    /// Stands in for what the card's last press came back with, as a write
    /// failure: a window test's way to give a card a line of its own.
    #[cfg(test)]
    pub(crate) fn test_failed(&mut self, words: &str) {
        self.exchange.failure = Some(words.into());
    }

    /// A waiting ask can be reopened from its card. A closed ask that was
    /// opened read-only has no waiting card, so history leaves it alone.
    pub(crate) fn reading(&self) -> Option<alfonso_core::history::Shown> {
        self.closed
            .is_none()
            .then(|| alfonso_core::history::Shown::Ask {
                id: self.id.clone(),
                reading: self.reading_at.filter(|_| {
                    !self
                        .document
                        .as_ref()
                        .is_some_and(super::document::Opened::is_paired_persona)
                }),
            })
    }

    fn new(id: &str, ask: Ask, closed: Option<Closed>, seen: Option<i64>) -> Opened {
        let picks = ask
            .form
            .iter()
            .flat_map(|form| &form.questions)
            .map(|question| form_start(&ask, question))
            .collect();
        Opened {
            return_focus: None,
            quiet_approval_focus: false,
            id: id.to_string(),
            serial: fresh(),
            taken_as: fresh(),
            issuer_key: None,
            write_at: None,
            closed,
            words_if_unreadable: None,
            seen,
            held: RefCell::new(ask.clone()),
            changed: RefCell::new(None),
            reached: Reached::default(),
            surface_focused: true.into(),
            exchange: Exchange::default(),
            own_answer_feedback: None,
            approval_choice_feedback: None,
            vault_retry_wait: Waiting::Ready,
            answering: None,
            after: Default::default(),
            photo_waits: Default::default(),
            armed: None,
            danger_open: false,
            approval_round: None,
            approval_card: RefCell::new(None),
            approval_expiry_words: Default::default(),
            reserve_sign_in: false,
            permission_visit: None,
            #[cfg(test)]
            permission_study: None,
            #[cfg(test)]
            flow_key_study: None,
            permission_rows: RefCell::default(),
            paired_target: RefCell::default(),
            flow_filing: None,
            flow_keys: None,
            approval_revision: Cell::new(0),
            command_setup_focus: None,
            folders: approval_view::folder::State::default(),
            sight: Default::default(),
            form_sight: Default::default(),
            approval_top: RefCell::default(),
            armed_revision: 0,
            armed_epoch: None,
            sandbox_may_allow: true,
            sandbox_worktrees: false,
            access_expanded: HashMap::new(),
            vault_home: vault_home::Read::Due,
            home_over: vault_home::Over::default(),
            fleet_drawn: RefCell::new(None),
            fleet_decline_drawn: RefCell::new(None),
            fleet_paired_drawn: RefCell::new(None),
            settings_drawn: RefCell::default(),
            recovery_transfer_drawn: RefCell::default(),
            recovery_transfer_picture: None,
            settings_first: RefCell::default(),
            settings_sent: None,
            approval_folds: Default::default(),
            card_picks: Default::default(),
            lasting: Presented::default(),
            lasting_picked: None,
            lasting_drawn: RefCell::default(),
            approval_features_drawn: Cell::default(),
            explanation_height: None,
            dry_run_height: None,
            approval_sending: None,
            change: Default::default(),
            approval_recheck: None,
            secret: secret_editor(&ask),
            secret_revision: 0,
            vault: VaultChoices::of(&ask),
            preview: Default::default(),
            picks,
            taken: ask,
            pending: None,
            thread_photos: Default::default(),
            follow_send: Cell::new(false),
            thread_scroll: Default::default(),
            thread_first: Default::default(),
            thread_mounted: Default::default(),
            thread_end: Default::default(),
            loose_answer_seen: Default::default(),
            strip_expanded: Default::default(),
            opening: Rc::new(Cell::new(true)),
            place: None,
            document: None,
            reading_at: None,
            resizing: None,
            split_hovered: false,
            proposal: proposal::State::new(),
            keep: Default::default(),
            reopen: Default::default(),
            stays: false,
            passed_on: None,
        }
    }

    /// Shows `question` and its photos at the end of the thread.
    fn show_question(&mut self, question: &OutgoingQuestion, cache: &crate::chat::files::Files) {
        let words = answer::question_of(&question.send).unwrap_or_default();
        self.pending = question
            .at()
            .map(|at| (words.to_owned(), question.length, at));
        self.thread_photos.sending(&question.send.files, cache);
    }

    /// Takes the bubble of a question that wasn't recorded off the thread:
    /// its words are back in the box, or in the drafts of an ended ask.
    fn take_bubble_away(&mut self) {
        self.pending = None;
        self.thread_photos.taken_away();
        self.follow_send.set(false);
    }

    /// Whether a send of field `field`'s photos ([`ANSWER`] or [`ASKED`])
    /// was pressed while they were still being prepared.
    fn photo_wait(&self, field: &str) -> alfonso_core::panes::ask_dialog::photos::Wait {
        photo_slot(field)
            .map(|at| self.photo_waits[at])
            .unwrap_or_default()
    }

    fn photo_wait_mut(
        &mut self,
        field: &str,
    ) -> Option<&mut alfonso_core::panes::ask_dialog::photos::Wait> {
        photo_slot(field).map(|at| &mut self.photo_waits[at])
    }

    /// What a first press readied, while it still waits for the second. Its
    /// time is on the clock all windows share: the dialog takes it along
    /// when it moves to another window.
    fn readied(&self, clock: Now) -> Option<Armed> {
        self.current_arm()
            .filter(|(_, until)| clock.seconds() < *until)
            .map(|(what, _)| what)
    }

    fn current_arm(&self) -> Option<(Armed, f64)> {
        self.armed
            .filter(|_| self.armed_revision == self.approval_revision.get())
    }

    pub(crate) fn is_approval(&self) -> bool {
        self.taken.kind == AskKind::Approval
    }

    pub(crate) fn quiet_approval_focus(&self) -> bool {
        self.quiet_approval_focus
    }

    /// Approvals can remove a card from the list before replying to the
    /// answer that settled it. Keep the review visible, never actionable,
    /// during that gap. A replacement or a lost reply ends this state.
    fn awaiting_receipt(&self, s: &App) -> bool {
        !s.data.approvals.cards.contains_key(&self.id)
            && s.data.approval_keys.reply_is_due(&self.id)
    }

    /// Whether this opening may offer to connect what its card needs on
    /// this computer: it opened on this computer's own card, so its answers
    /// go here, and the list that holds the card now is still this
    /// computer's. An opening made for a paired computer's card, or one
    /// waiting for that computer's link, never does, even once a card under
    /// the same id is listed here.
    pub(crate) fn connects_here(&self, s: &App) -> bool {
        self.opened_here()
            // The dialog keeps a withdrawn card to explain its outcome.
            // A missing card, like a local one, has no paired computer.
            && s.data.approvals.cards.contains_key(&self.id)
            && s.data.approvals.computer_of(&self.id).is_none()
    }

    /// Whether this opening is of this computer's own approval, also once the
    /// card has left the list.
    pub(crate) fn opened_here(&self) -> bool {
        self.closed.is_none()
            && self.is_approval()
            && matches!(
                self.write_at.as_ref().map(|at| &at.place),
                Some(crate::source::reach::WritePlace::Here)
            )
    }

    pub(crate) fn has_permission_visit(&self) -> bool {
        self.permission_visit.is_some()
    }

    /// The number this opening of the dialog alone holds ([`Opened::serial`]).
    pub(crate) fn serial(&self) -> u64 {
        self.serial
    }

    /// Where the answer to the permission or automation review open here goes, while the
    /// dialog still shows the very card listed under its id and that card's
    /// place is the one it opened with. None for any other dialog, a closed
    /// ask, or a review whose card was replaced or left the list.
    pub(crate) fn permission_place(&self, s: &App) -> Option<&crate::source::reach::WritePlace> {
        let reviewed = self
            .approval_card
            .borrow()
            .as_ref()
            .is_some_and(|card| card.answers_by_review() || card.offers_records());
        if self.closed.is_some()
            || !self.is_approval()
            || !reviewed
            || approval_view::permission::stale(s, self)
        {
            return None;
        }
        self.write_at.as_ref().map(|at| &at.place)
    }

    /// The signed record that Allow answers with now, on a card that offers a
    /// choice of them; none while a duration is picked that no record is
    /// behind.
    fn picked_record(&self, s: &App) -> Option<&alfonso_core::vault_view::RecordView> {
        let vault = self.taken.vault.as_ref();
        self.vault.record_at(vault, self.card_now(s))
    }

    /// [`Self::picked_record`] by its ID, or the first record the card offers
    /// while none is picked, and whether it is the picked one.
    pub(crate) fn offered_record(&self, s: &App) -> Option<(&str, bool)> {
        if let Some(picked) = self.picked_record(s) {
            return Some((&picked.grant_id, true));
        }
        let mut items = self.taken.vault.as_ref()?.items.iter();
        let first = items.find_map(|item| item.records.first())?;
        Some((&first.grant_id, false))
    }

    /// Whether the page shows everything an Allow of `card` would sign: a
    /// permission's always does, an automation's once its keys and
    /// connections were matched to the computer that holds this very card.
    pub(crate) fn shows_all_signed(&self, card: &alfonso_core::wire::consent::Card) -> bool {
        card.is_grant() || self.flow_keys.as_ref().is_some_and(|keys| keys.binds(card))
    }

    pub(crate) fn permission_visit(
        &self,
        s: &App,
        now: i64,
    ) -> Option<std::cell::RefMut<'_, crate::source::approval_key::card_demand::Visit>> {
        let mut visits = self.permission_visit.as_ref()?.borrow_mut();
        if visits.ended() {
            return None;
        }
        let version = crate::shown::Shown::version(&s.data.approvals);
        let same_card = self.is_approval()
            && s.data.approvals.cards.get(&self.id).is_some_and(|card| {
                card.id == self.id
                    && Some(card.round) == self.approval_round
                    && card.state == "pending"
                    && s.data.approvals.can_verify_filing(
                        s.data.approvals.computer_of(&self.id),
                        &self.id,
                        now,
                    )
            })
            && self.write_at.as_ref() == Some(&s.data.ask_at(&self.id))
            && (visits.list_version == version || !approval_view::permission::stale(s, self));
        if !same_card {
            visits.end();
            return None;
        }
        visits.list_version = version;
        let place = &self.write_at.as_ref()?.place;
        std::cell::RefMut::filter_map(visits, |visits| {
            visits.current(s, &self.id, place, || {
                !approval_view::permission::stale(s, self)
            })
        })
        .ok()
    }

    pub(crate) fn held_key(&self) -> Option<AskKey> {
        (!self.proposal_observer())
            .then(|| self.issuer_key.clone())
            .flatten()
    }

    /// The clock of the computer whose list holds the card this dialog
    /// opened on. Every end that card and its requests name is on it, also
    /// once the card has left the list.
    pub(in crate::panes) fn card_clock(&self, s: &App) -> Clock {
        s.data.approvals.clock_on(self.card_computer())
    }

    /// The paired computer whose list held the card this dialog opened on,
    /// also once the card has left it; none for this computer's own.
    fn card_computer(&self) -> Option<&str> {
        self.write_at.as_ref()?.place.computer()
    }

    /// The model's time as that clock says it: what rules that look at this
    /// one card judge it by.
    pub(in crate::panes) fn card_now(&self, s: &App) -> i64 {
        self.card_clock(s).their_time(s.model.now)
    }

    /// Whether the card this opening last drew is a fleet card. Such a
    /// card takes nothing a legacy vault grant left under its id and round:
    /// not its hidden Decline, its stopped note, its retry, its wait or its
    /// progress. Those stay kept for the legacy filing they were made for.
    fn drawn_fleet(&self) -> bool {
        self.approval_card
            .borrow()
            .as_ref()
            .is_some_and(|card| card.fleet.is_some())
    }

    /// The paired computer's fleet card this opening shows in window
    /// `which`, as that list's watch delivery served it, when every check
    /// of its signed Allow at `now` passes but this desktop's readiness
    /// there: the card whose readiness the app asks that computer about.
    pub(crate) fn paired_fleet_awaiting(
        &self,
        s: &App,
        which: crate::state::WindowId,
        now: i64,
    ) -> Option<alfonso_core::fleet_secret_card::paired::Served> {
        send::paired_fleet_readiness(s, which, self, now).ok()?;
        s.data.approvals.fleet_paired_served(&self.id).cloned()
    }

    fn hides_decline(&self, state: &State) -> bool {
        !self.drawn_fleet()
            && (self
                .approval_round
                .is_some_and(|round| state.vault_answers.hides_decline(&self.id, round))
                || self.vault.hides_decline())
    }

    fn vault_stop<'a>(&'a self, state: &'a State) -> Option<&'a Stopped> {
        if self.drawn_fleet() {
            let card = self.approval_card.borrow();
            return Some(state.fleet_attempts.stopped(card.as_ref()?)?.1);
        }
        self.approval_round
            .and_then(|round| state.vault_answers.stopped(&self.id, round))
            .or(self.vault.stopped.as_ref())
    }

    fn vault_check_ready(&self, state: &State, now_ms: i64) -> bool {
        self.drawn_fleet()
            || self
                .approval_round
                .is_none_or(|round| state.vault_answers.check_ready(&self.id, round, now_ms))
    }
}

impl State {
    /// Keeps every vault grant that isn't answered yet in `under_way`, and
    /// brings back the ones from before the start ([`take_back`]).
    pub(crate) fn keep_grants_in(
        &mut self,
        under_way: alfonso_core::approvals_under_way::UnderWay,
    ) {
        self.vault_answers.keep_in(under_way.clone());
        self.fleet_attempts.keep_in(under_way);
    }
}

/// Brings back each vault card's and each fleet card's grant from before the
/// start whose card is listed again. Returns whether any came back.
pub(crate) fn take_back(s: &mut App) -> bool {
    let approvals = &s.data.approvals;
    let mut back = false;
    crate::shown::Shown::apply(&mut s.panes.ask_dialog, |state| {
        back = state.vault_answers.take_back(approvals);
        back |= state.fleet_attempts.take_back(approvals);
        back
    });
    back
}

fn keep_reading_position(s: &App, which: impl Which, ask: &str) {
    if let Some(Dialog::Ask(opened)) = &*s.windows.get(which).dialog
        && opened.id == ask
    {
        opened.opening.set(false);
    }
}

fn secret_editor(ask: &Ask) -> Option<TextEdit> {
    matches!(ask.secret, Some(Secret::Field { .. })).then(|| TextEdit::new("").secure())
}

/// Shows the file at `at` without replacing the ask or its answer fields.
/// In the window `tx` runs in; with no `Tx`, a scene's or a test's one
/// window.
pub(crate) fn set_reading(s: &mut App, at: Option<usize>, tx: Option<&mut Tx>) {
    change_reading(s, at, None, None, tx);
}

/// Shows the copy `artifact`, which the file at `at` replaced, as
/// [`set_reading`] shows the file itself.
fn read_earlier(s: &mut App, at: usize, artifact: String, tx: &mut Tx) {
    change_reading(s, Some(at), Some(artifact), None, Some(tx));
}

fn read_loose(s: &mut App, review: &str, artifact: &str, tx: &mut Tx) {
    let which = s.windows.id_of(tx.window_key());
    let Some(Dialog::Ask(opened)) = &*s.windows.get(which).dialog else {
        return;
    };
    if floating_proposal_read(s, opened)
        || !opened
            .held
            .borrow()
            .reviews
            .iter()
            .any(|answer| answer.id == review && answer.artifact.as_deref() == Some(artifact))
    {
        return;
    }
    let ask = opened.id.clone();
    let document = super::document::Opened::with_question_notes(
        s,
        artifact.to_owned(),
        ask,
        review.to_owned(),
    );
    place_reading(s, which, None, Some(document), Some(tx));
}

/// A row without a document is the only place to read its answer in the
/// question. Count it once it is in sight, not when it is below the scroll.
fn saw_loose_answer(
    s: &InWindow,
    opened: &Opened,
    answer: &file_news::LooseAnswer<'_>,
    viewport: &str,
) {
    let window = s.windows.get(s.id());
    if !answer.is_new
        || answer.review.artifact.is_some()
        || opened.document.is_some()
        || !*window.window_active
        || window.gate.looks_only()
        || !matches!(&*window.dialog, Some(Dialog::Ask(top)) if top.serial() == opened.serial())
    {
        return;
    }
    let Some([_, top, _, height]) = rune::memo::window_layout(viewport) else {
        return;
    };
    let Some([_, y, _, h]) = rune::memo::window_layout(parts::LOOSE_ANSWER) else {
        return;
    };
    let visible_top =
        rune::memo::window_layout("ask-pinned-strip").map_or(top, |[_, y, _, h]| top.max(y + h));
    if h > 0. && y >= visible_top && y + h <= top + height {
        let mut saw = opened.loose_answer_seen.borrow_mut();
        if saw.is_none() {
            *saw = Some((answer.review.id.clone(), answer.at));
            s.wake_for_poll();
        }
    }
}

pub(super) fn take_loose_answers_seen(s: &App) -> Vec<(String, i64)> {
    s.windows
        .iter()
        .filter(|window| *window.window_active && !window.gate.looks_only())
        .filter_map(|window| match &*window.dialog {
            Some(Dialog::Ask(opened)) => opened.loose_answer_seen.take(),
            _ => None,
        })
        .collect()
}

fn set_paired_reading(s: &mut App, at: Option<usize>, place: WritePlace, tx: &mut Tx) {
    change_reading(s, at, None, Some(place), Some(tx));
}

fn change_reading(
    s: &mut App,
    at: Option<usize>,
    earlier: Option<String>,
    place: Option<WritePlace>,
    tx: Option<&mut Tx>,
) {
    let which = match tx.as_deref() {
        Some(tx) => s.windows.id_of(tx.window_key()),
        None => s.windows.first_id(),
    };
    let Some(Dialog::Ask(opened)) = &*s.windows.get(which).dialog else {
        return;
    };
    let document = match (at, place) {
        (None, _) => None,
        (Some(at), Some(place)) => {
            let Some((expected, document, review)) = paired_persona(s, opened) else {
                return;
            };
            if expected != at || review.at.place != place {
                return;
            }
            let opening = review.opening.clone();
            let Some(view) = super::document::Opened::new_paired(s, document, place, opening)
            else {
                return;
            };
            Some(view)
        }
        (Some(at), None) => {
            // History and generic attachment actions do not name a paired computer.
            if floating_proposal_read(s, opened) {
                return;
            }
            let document = alfonso_core::panes::document::attachment_at(&opened.held.borrow(), at);
            let Some(mut document) = document else {
                return;
            };
            if let (Some(earlier), Document::Attachment { artifact, .. }) = (earlier, &mut document)
            {
                *artifact = earlier;
            }
            Some(super::document::Opened::new(s, document))
        }
    };
    place_reading(s, which, at, document, tx);
}

fn place_reading(
    s: &mut App,
    which: crate::state::WindowId,
    at: Option<usize>,
    document: Option<super::document::Opened>,
    mut tx: Option<&mut Tx>,
) {
    if document.is_some()
        && let Some(tx) = tx.as_deref_mut()
    {
        thread::remember(s, tx);
    }
    if let Some(Dialog::Ask(opened)) = &mut *s.windows.get_mut(which).dialog {
        opened.strip_expanded.set(false);
        opened.document = document;
        opened.reading_at = at;
    }
    if let Some(tx) = tx {
        tx.instant();
        crate::ui::focus(tx, SURFACE);
    }
}

fn floating_proposal_read(s: &App, opened: &Opened) -> bool {
    opened.is_proposal()
        && (proposal::paired(opened) || (opened.issuer_key.is_none() && !s.sample()))
}

fn persona_text(ask: &Ask, unique: bool) -> Option<usize> {
    let mut markdown = ask.attachments.iter().enumerate().filter(|(_, attachment)| {
        matches!(
            &attachment.what,
            alfonso_core::model::Attached::File { mime: Some(mime), .. } if mime == "text/markdown"
        )
    });
    let (at, _) = markdown.next()?;
    (!unique || markdown.next().is_none()).then_some(at)
}

fn paired_persona<'a>(
    s: &App,
    opened: &'a Opened,
) -> Option<(usize, Document, &'a proposal::Review)> {
    use alfonso_core::panes::document::attachment_at;
    use alfonso_core::wire::hire::Decision;
    use alfonso_core::wire::hire::Persona;

    let review = opened.proposal.review.as_ref()?;
    let fingerprint = review.at.place.fingerprint()?;
    if review.key.issuer.as_deref() != Some(fingerprint)
        || proposal::blocked(s, opened).is_some()
        || !matches!(&opened.taken.hire, Some(Decision::Hire(hire)) if matches!(hire.persona, Persona::Composed(_)))
    {
        return None;
    }
    let held = opened.held.borrow();
    let at = persona_text(&held, true)?;
    let document = attachment_at(&held, at)?;
    if matches!(&document, Document::Attachment { artifact, .. } if artifact.trim().is_empty()) {
        return None;
    }
    let listed = &s
        .data
        .asks
        .listed_on(Some(fingerprint), &review.key.id)?
        .ask;
    let current = attachment_at(listed, persona_text(listed, true)?)?;
    (document == current).then_some((at, document, review))
}

pub(super) fn paired_reader_stale(
    s: &App,
    opened: &Opened,
    place: &WritePlace,
    opening: &str,
    document: &Document,
) -> Option<&'static str> {
    proposal::blocked(s, opened).or_else(|| {
        (!paired_persona(s, opened).is_some_and(|(_, current, review)| {
            review.opening == opening && &review.at.place == place && &current == document
        }))
        .then_some(proposal::REOPEN)
    })
}

/// Whose words the ask's are, for the links and the files in it: the Fonso
/// that asked, on the computer that listed the ask.
pub(super) fn origin(s: &App, opened: &Opened) -> LinkOrigin {
    let listed = s.data.ask_computer(&opened.id);
    let written = opened.write_at.as_ref().and_then(|at| at.place.computer());
    LinkOrigin {
        chat: None,
        agent: Some(opened.held.borrow().agent.clone()),
        computer: listed.or(written).map(str::to_owned),
        written_on: None,
    }
}

/// Opens the link `href` of the ask on top of the window `tx` runs in.
fn open_link(s: &mut App, href: &str, tx: &mut Tx) {
    let origin = match &*s.windows.get(tx.window_key()).dialog {
        Some(Dialog::Ask(opened)) => origin(s, opened),
        _ => LinkOrigin::default(),
    };
    super::document::open_link(s, href, origin, None, tx);
}

fn press_attachment(s: &mut App, at: usize, tx: &mut Tx) {
    let Some(Dialog::Ask(opened)) = &*s.windows.get(tx.window_key()).dialog else {
        return;
    };
    if floating_proposal_read(s, opened) {
        return;
    }
    let held = opened.held.borrow();
    let Some(attachment) = held.attachments.get(at) else {
        return;
    };
    let destination = rules::attachment_row(attachment, None, s.zone()).link;
    let at = alfonso_core::panes::document::toggle_attachment(opened.reading_at, at);
    drop(held);
    if let Some(href) = destination {
        thread::remember(s, tx);
        open_link(s, &href, tx);
    } else {
        set_reading(s, at, Some(tx));
    }
}

/// Show the selected file first so the command's result has a reader to
/// appear in, including when the person asks which apps can open it.
fn attachment_command(
    s: &mut App,
    at: usize,
    command: alfonso_core::panes::document::FileCommand,
    tx: &mut Tx,
) {
    let Some(Dialog::Ask(opened)) = &*s.windows.get(tx.window_key()).dialog else {
        return;
    };
    if opened.reading_at != Some(at) {
        set_reading(s, Some(at), Some(tx));
    }
    if matches!(&*s.windows.get(tx.window_key()).dialog, Some(Dialog::Ask(opened)) if opened.reading_at == Some(at) && opened.document.is_some())
    {
        super::document::outside::file(s, command, None, tx);
    }
}

/// The key form question `question`'s field keeps its words under: `form/`
/// for a written answer, `own/` for a choice's own words.
fn field_name(question: &alfonso_core::model::Question) -> Option<String> {
    match question.kind {
        QuestionKind::Text | QuestionKind::LongText | QuestionKind::Number { .. } => {
            Some(format!("form/{}", question.id))
        }
        QuestionKind::Single(_) | QuestionKind::Multi(_) => Some(format!("own/{}", question.id)),
        QuestionKind::Unknown(_) => None,
    }
}

/// Makes the fields of `ask`'s form that have no words kept from earlier in
/// the run, each starting at what core says it starts with, and picks a
/// choice's own words again where its field holds some, as typing them did.
fn make_fields(state: &mut State, drafts: &DraftsFile, ask: &Ask, picks: &mut [Entered]) {
    for field in [ANSWER, ASKED] {
        if let Some(saved) = drafts.get(&ask_key(&ask.id, field)) {
            state
                .drafts
                .entry(draft_at(&ask.id, field))
                .or_insert_with(|| Shared::new(saved.clone()));
        }
    }
    let Some(form) = &ask.form else { return };
    // What the person picked the last time this ask was open.
    let record = drafts
        .get(&ask_key(&ask.id, answer::kept_form::FIELD))
        .map(|draft| draft.text.clone());
    for (question, picked) in form.questions.iter().zip(picks) {
        let Some(name) = field_name(question) else {
            continue;
        };
        let kept = record
            .as_deref()
            .and_then(|record| answer::kept_form::restored(record, question));
        let start = form_start(ask, question);
        state.restore_field(drafts, &ask.id, &name);
        let draft = state.drafts.entry(draft_at(&ask.id, &name)).or_default();
        // A suggestion the person cleared stays cleared. Every window's
        // editors take the words before they next draw or edit.
        if draft.text.trim().is_empty() && kept != Some(answer::kept_form::Kept::Cleared) {
            let suggested = Draft {
                text: start.typed().unwrap_or_default().to_owned(),
                ..draft.draft().clone()
            };
            draft.set(suggested);
        }
        let typed = !draft.text.trim().is_empty();
        match kept {
            Some(kept) => kept.put_back(picked),
            // With nothing kept, own words in the field pick themselves.
            None if matches!(question.kind, QuestionKind::Single(_)) => picked.typed_own(typed),
            None => {}
        }
    }
}

fn form_start(ask: &Ask, question: &alfonso_core::model::Question) -> Entered {
    if ask.reopening.previous.is_some() {
        answer::unpicked(question)
    } else {
        answer::first_entered(question)
    }
}

/// Opens waiting ask or approval `id` over the window `by` names, in place
/// of any open dialog, or brings the window already showing it to the
/// person ([`App::open_held`]). Returns whether it is open now.
pub fn open(s: &mut App, by: By<'_>, id: &str) -> bool {
    open_landed(s, by, id).is_some()
}

pub(crate) fn settings_card_busy(s: &App, id: &str) -> bool {
    settings_card::busy(s, id)
}

/// Opens waiting ask `id` as [`open`] does, and says where it is.
fn open_landed(s: &mut App, by: By<'_>, id: &str) -> Option<Landed> {
    let ask = s.model.asks.iter().find(|ask| ask.id == id)?;
    let key = waiting_key(s, ask);
    let here = by.window(s);
    let (handed, observe) = hand_ask(s, by, key.as_ref(), ask.hire.is_some());
    let (landed, dialog) = match handed {
        Handed::There(owner) if !observe => return Some(Landed::There(owner)),
        Handed::Moved(here, dialog) => (Landed::Moved(here), dialog),
        Handed::There(_) | Handed::Here(_) => {
            (Landed::Here(here), waiting_dialog(s, id, key, observe)?)
        }
    };
    s.place_dialog(here, dialog);
    crate::source::approval_key::retry_key_for_review(s, here);
    Some(landed)
}

/// Opens waiting ask or approval `id` for a press outside the dialogs of the
/// window `tx` runs in, such as a click on its notification. Nobody chose to
/// leave a form that is open there, so the ask stands over it, and the form
/// comes back as it was once the ask closes. An open dialog that has to stay
/// in front keeps the ask from opening. Returns whether it is open now.
pub(crate) fn open_from_outside(s: &mut App, id: &str, tx: &mut Tx) -> bool {
    let here = s.windows.id_of(tx.window_key());
    match s.question_opens(here) {
        QuestionOpens::Not => return false,
        QuestionOpens::Alone => return open(s, By::Press(tx), id),
        QuestionOpens::Over => {}
    }
    if matches!(&*s.windows.get(here).dialog, Some(Dialog::Ask(opened)) if opened.id == id) {
        return true;
    }
    let Some(ask) = s.model.asks.iter().find(|ask| ask.id == id) else {
        return false;
    };
    let (key, proposal) = (waiting_key(s, ask), ask.hire.is_some());
    let (handed, observe) = hand_ask(s, By::Press(tx), key.as_ref(), proposal);
    let dialog = match handed {
        Handed::There(_) if !observe => return true,
        Handed::Moved(_, dialog) => dialog,
        Handed::There(_) | Handed::Here(_) => match waiting_dialog(s, id, key, observe) {
            Some(dialog) => dialog,
            None => return false,
        },
    };
    s.cover_forms(dialog, tx);
    crate::source::approval_key::retry_key_for_review(s, here);
    true
}

fn waiting_key(s: &App, ask: &Ask) -> Option<AskKey> {
    if ask.hire.is_some() {
        return Some(AskKey {
            issuer: s.data.asks.computer_of(&ask.id)?.map(str::to_owned),
            id: ask.id.clone(),
        });
    }
    Some(AskKey::at(&s.data.ask_place(&ask.id), &ask.id))
}

fn hand_ask(s: &mut App, by: By<'_>, key: Option<&AskKey>, proposal: bool) -> (Handed, bool) {
    let here = by.window(s);
    let Some(key) = key else {
        return (Handed::Here(here), false);
    };
    if !proposal {
        // Settings may have opened this change before the matching approval
        // arrived. Keep it in its window so that a second window cannot
        // answer the card while the person reviews or confirms the file.
        if key.issuer.is_none()
            && s.data.settings_waiting.waiting.reviewing_change()
            && matches!(crate::source::settings_waiting::decision(s),
                Some(alfonso_core::panes::settings::file_change::Decision::Card(id)) if id == key.id)
            && let Some(owner) = s.window_holding_dialog(|d| matches!(d, Dialog::SettingsChange))
        {
            if let By::Press(tx) = by {
                s.forward_to_holder(&Held::SettingsChange, tx);
            }
            return (Handed::There(owner), false);
        }
        return (s.hand_over(&Held::Ask(key.clone()), by), false);
    }
    if s.window_holds(&Held::Ask(key.clone()), here) {
        return (Handed::There(here), false);
    }
    s.hand_over_ask(key, by)
}

/// The lists the approval card `id` asks the person to choose from, as the
/// card has them now; `None` for a card without them, or whose lists this
/// app can't use.
fn card_picks<'a>(s: &'a App, id: &str) -> Option<&'a alfonso_core::wire::card_picks::CardPicks> {
    s.data
        .approvals
        .cards
        .get(id)?
        .picks
        .as_ref()?
        .as_ref()
        .ok()
}

fn waiting_dialog(s: &mut App, id: &str, key: Option<AskKey>, observe: bool) -> Option<Dialog> {
    let mut ask = s.model.asks.iter().find(|ask| ask.id == id).cloned()?;
    let seen = s.panes.needs.seen_replies.get(id);
    let write_at = s.data.ask_at(id);
    let mut proposal = proposal::State::new();
    if ask.hire.is_some()
        && let Some(key) = &key
    {
        if let Some(row) = s.data.asks.listed_on(key.issuer.as_deref(), id)
            && let Some(frozen) = proposal.freeze(key.clone(), write_at.clone(), row)
        {
            ask = frozen;
            proposal.capture_caption(s);
        }
        if observe {
            proposal.read_only();
        } else if proposal::guarded(s, key) {
            proposal.wait_for_kept();
        }
    }
    let mut opened = Opened::new(id, ask.clone(), None, seen);
    opened.issuer_key = key;
    opened.proposal = proposal;
    if let Some(key) = opened.proposal_reply_key() {
        s.panes
            .ask_dialog
            .restore_field(&s.drafts, key, proposal::REPLY_FIELD);
    }
    opened.approval_round = s.data.approvals.cards.get(id).map(|card| card.round);
    // An approval card answers, as an ask does, on the computer whose list
    // holds it.
    opened.write_at = Some(write_at);
    if opened.is_approval() {
        opened.vault = VaultChoices::at(&ask, opened.card_now(s));
        *opened.approval_card.get_mut() = s.data.approvals.cards.get(id).cloned();
        opened.reserve_sign_in = opened.card_computer().is_none()
            && s.data.settings.credential_keys.list().is_none()
            && s.data.approvals.cards.get(id).is_some_and(|card| {
                card.spend_scope.as_ref().is_some_and(|scope| {
                    matches!(&scope.kind, alfonso_core::wire::consent::Spending::Limit(kind) if kind == "sign_in")
                        && scope.credential_id.as_deref().is_some_and(|id| !id.is_empty())
                })
            });
        if s.data.approvals.can_verify_filing(
            s.data.approvals.computer_of(id),
            id,
            s.app_clock_ms(),
        ) {
            opened.permission_visit = opened.write_at.as_ref().and_then(|at| {
                crate::source::approval_key::card_demand::Visits::opened(
                    s,
                    id,
                    opened.serial,
                    &at.place,
                )
                .map(RefCell::new)
            });
        }
        opened.card_picks.take(card_picks(s, id));
        if settings_card::listed_here(s, id) {
            s.data.approval_keys.settings_card_opened();
        } else if settings_card::asks_for_settings(s, id)
            && let Some(computer) = s.data.approvals.computer_of(id).map(str::to_owned)
        {
            s.data.approval_keys.paired_settings_opened(&computer);
        }
        if let Some(&check) = s.panes.ask_dialog.command_checks.get(id)
            && opened
                .approval_card
                .get_mut()
                .as_ref()
                .is_some_and(|card| card.sandbox_escape.is_some())
        {
            opened.exchange.start(true);
            opened.approval_sending = Some((check.row, check.round));
            opened.sandbox_worktrees = check.worktrees;
        }
    }
    make_fields(&mut s.panes.ask_dialog, &s.drafts, &ask, &mut opened.picks);
    if ask.answer_photos && ask.secret.is_none() && !opened.is_approval() {
        photos::restore(s, id);
    }
    send::with_notes::resume(s, &mut opened);
    send::after_closing::resume(s, &mut opened);
    if let Some(question) = s.panes.ask_dialog.sent_questions.get(id) {
        opened.show_question(question, &s.chat_files);
        if question.state.trying_on_a_press() {
            opened.exchange.question_again();
        }
    }
    Some(Dialog::Ask(Box::new(opened)))
}

/// Follows what became of the cards open in every window. An approval whose
/// card a newer one replaces shows the newer one. Any other permission review
/// belongs to one exact card and closes with it: a dialog above it must stay
/// open, but closing that dialog must not uncover a replacement card.
fn close_replaced_permissions(s: &mut App) -> bool {
    if !s.windows.iter().any(|held| {
        matches!(&*held.dialog, Some(Dialog::Ask(_))) || !held.covered_dialogs.is_empty()
    }) {
        return false;
    }
    // First, so a card that a newer one replaces goes over to it, or waits a
    // moment for it, instead of closing.
    let mut changed = replaced::settle(s);
    let replaced = |s: &App, dialog: &Dialog| {
        matches!(dialog, Dialog::Ask(opened) if !opened.change.waits()
            && !opened.awaiting_receipt(s)
            && approval_view::permission::replaced(s, opened))
    };
    for window in s.windows.ids() {
        let held = s.windows.get(window);
        let close = held
            .dialog
            .as_ref()
            .is_some_and(|dialog| replaced(s, dialog));
        let covered: Vec<_> = held
            .covered_dialogs
            .iter()
            .enumerate()
            .rev()
            .filter_map(|(i, (dialog, _))| replaced(s, dialog).then_some(i))
            .collect();
        for i in covered {
            s.windows.get_mut(window).covered_dialogs.remove(i);
            changed = true;
        }
        if close {
            s.close_dialog(window);
            changed = true;
        }
    }
    changed
}

pub(crate) fn poll(s: &mut App, tx: &mut Tx) -> bool {
    let replaced = close_replaced_permissions(s) | land_closed_reads(s);
    let reopened = reopen::poll(s, tx);
    let passed_on = passed_on::poll(s);
    if let Some(Dialog::Ask(opened)) = &*s.windows.get(tx.window_key()).dialog
        && let Some((page, card)) = &opened.words_if_unreadable
        && let Some(closed) = &opened.closed
        && match &closed.read {
            Read::Landed(read) => !matches!(**read, Ok(Some(_))),
            Read::NoLink => !s.sample(),
            Read::Due | Read::Asked(_) => false,
        }
    {
        let (page, card) = (page.clone(), card.clone());
        s.close_dialog(tx.window_key());
        crate::dialog::words::open(s, page, card, tx);
        return true;
    }
    // Taken only when a draw queued a mark: a mutable borrow of the Needs
    // pane's state is a write, and builds that pane again.
    let seen = s.panes.needs.seen_replies.has_marks()
        && s.panes.needs.seen_replies.record(
            &s.saves,
            s.windows.get(tx.window_key()).gate.looks_only(),
            |id| {
                !s.model.asks.iter().any(|ask| ask.id == id)
                    && s.model
                        .closed_asks
                        .values()
                        .flatten()
                        .any(|ask| ask.id == id)
            },
        );
    let sent = send::poll(s, tx);
    // The poll above takes a question its agent changed into the dialog.
    // Only then does what the dialog shows compare with what is listed.
    let relinked = relink::poll(s);
    // A reply to a recheck can itself replace the card before this frame draws.
    let refreshed = sent && close_replaced_permissions(s);
    let changed = replaced
        | reopened
        | passed_on
        | seen
        | sent
        | relinked
        | refreshed
        | vault_home::poll(s, tx.window_key())
        | flow_keys::poll(s, tx.window_key())
        | preview::poll(s, s.windows.id_of(tx.window_key()))
        | sight::poll(s, tx.window_key())
        | closed_draft::mark(s);
    // A refusal can arrive in the send's own frame. Land it before asking
    // the viewport to show a question that may never reach the thread.
    if let Some(Dialog::Ask(opened)) = &*s.windows.get(tx.window_key()).dialog
        && opened.follow_send.replace(false)
        && opened.document.is_none()
    {
        let two = rules::two_columns(drawn_width(s, tx.window_key()));
        tx.scroll_to_bottom_instant(thread_column(two));
    }
    replaced::shown(s, tx);
    return_focus::poll(s, tx) | changed
}

/// [`close_replaced_permissions`], for a card that changed after this
/// frame's [`poll`].
pub(crate) fn follow_replaced(s: &mut App, tx: &mut Tx) {
    close_replaced_permissions(s);
    replaced::shown(s, tx);
}

/// Takes back, at the app's start, the questions about asks the drafts file
/// kept because Agent Coordination hadn't taken them.
pub(crate) fn restore_questions(s: &mut App) {
    unsent::restore(s);
}

/// The person came back to a window: questions about asks that wait for
/// Agent Coordination go now, not at their next try.
pub(crate) fn try_waiting_now(s: &mut App) {
    unsent::try_waiting_now(s);
}

/// Whether the dialog over the window `which` shows an approval card that
/// names a package, whose logo the Catalog has.
pub(crate) fn names_a_package(s: &App, which: impl Which) -> bool {
    let Some(Dialog::Ask(opened)) = &*s.windows.get(which).dialog else {
        return false;
    };
    let card = opened.approval_card.borrow();
    card.as_ref().is_some_and(|card| card.target_id.is_some())
}

fn card_check_key() -> alfonso_core::wire::settings::DraftKey {
    use alfonso_core::wire::settings::{DraftKey, Level};
    DraftKey::new("cingulate", Level::User)
}

/// Follow this computer's effective approval setting as soon as a card
/// that can sign lasting permissions opens, without waiting for a press.
pub(crate) fn card_check_level(
    s: &App,
    which: WindowId,
) -> Option<alfonso_core::wire::settings::DraftKey> {
    let window = s.windows.get(which);
    let Some(Dialog::Ask(opened)) = &*window.dialog else {
        return None;
    };
    (!window.gate.looks_only()
        && opened.closed.is_none()
        && s.data
            .approvals
            .cards
            .get(&opened.id)
            .is_some_and(|card| matches!(card.lasting, Some(Ok(_)))))
    .then(card_check_key)
}

/// For a picture of the dialog: shows option `index` of the open ask
/// readied, as a first press leaves it, for as long as the picture takes.
/// Nothing is sent, and a press still goes through the input gate.
pub(crate) fn picture_readied(s: &mut App, which: impl Which, index: usize) {
    if let Some(Dialog::Ask(opened)) = &mut *s.windows.get_mut(which).dialog {
        opened.armed = Some((Armed::Option(index), f64::INFINITY));
    }
}

/// Draws the sample fold open or a sample answer that got no reply. Pinned
/// requests and replies stay in the window for the picture; it sends none.
pub(crate) fn picture_approval(s: &mut App, which: impl Which, danger_open: bool, lost: bool) {
    let Some(Dialog::Ask(opened)) = &mut *s.windows.get_mut(which).dialog else {
        return;
    };
    opened.danger_open = danger_open;
    if lost
        && let Some(card) = s.data.approvals.cards.get(&opened.id)
        && let Some(choice) = card.options.first()
        && let Ok(request) =
            approval::request(card, &choice.id, &s.panes.ask_dialog.approval_requests)
    {
        let _ = s.panes.ask_dialog.approval_requests.keep(card, request);
        opened.exchange.failure = Some(approval::sheet::NOT_ANSWERED.into());
    }
}

pub(crate) fn picture_approval_folds(
    s: &mut App,
    which: impl Which,
    source: bool,
    explanation: bool,
) {
    if let Some(Dialog::Ask(opened)) = &mut *s.windows.get_mut(which).dialog {
        opened.approval_folds = approval::sheet::Folds {
            details: Some(true),
            dry_run: source,
            source,
            explanation,
            dry_run_all: false,
            exact_settings: Default::default(),
        };
    }
}

pub(crate) fn picture_approval_sending(s: &mut App, which: impl Which) {
    if let Some(Dialog::Ask(opened)) = &mut *s.windows.get_mut(which).dialog {
        opened.exchange.start(true);
        opened.approval_sending = opened.approval_round.map(|round| (0, round));
    }
}

/// Draws a vault sample's switches or a lost reply without running any call.
pub(crate) fn picture_vault(s: &mut App, which: impl Which, omit: Option<usize>, lost: bool) {
    if !s.sample() {
        return;
    }
    let Some(Dialog::Ask(opened)) = &mut *s.windows.get_mut(which).dialog else {
        return;
    };
    if let Some(at) = omit {
        opened.vault.toggle(opened.taken.vault.as_ref(), at);
    }
    if lost
        && let Some(card) = s.data.approvals.cards.get(&opened.id)
        && let Some(option) = opened.taken.options.iter().find(|option| option.grant)
        && let Some(Ok(selection)) = opened.vault.selection(&opened.taken, option, true)
    {
        let authority = opened.vault_home.authority();
        let kept = &mut s.panes.ask_dialog.vault_answers;
        if let Ok(answer) = kept.begin(card, selection, s.model.now, authority) {
            let lost = Err(Stopped::Unconfirmed);
            kept.finish(answer, &lost, s.model.now);
        }
    }
}

/// Opens closed ask `row` of `agent`'s, read only, from what its row in the
/// list says, or brings the window already showing it to the person. The
/// rest of it is read once the dialog is open ([`read_due`]).
pub fn open_closed(s: &mut App, by: By<'_>, agent: &str, row: &ClosedAsk) -> Option<Landed> {
    let key = closed_key(s, agent, &row.id);
    s.open_held(&Held::Ask(key), by, |s| Some(closed_dialog(s, agent, row)))
}

fn closed_key(s: &App, agent: &str, id: &str) -> AskKey {
    AskKey::at(&s.data.write_place(agent), id)
}

fn closed_dialog(s: &mut App, agent: &str, row: &ClosedAsk) -> Dialog {
    let (ask, _) = asks::listed_closed(agent, row);
    let closed = Closed {
        agent: agent.to_string(),
        row: row.clone(),
        read: Read::Due,
        last: s
            .data
            .ask_calls
            .with_fonso(&row.id)
            .map(|ask| Box::new((ask.clone(), Closing::WithFonso))),
    };
    closed_draft::restore(s, &row.id);
    let mut opened = Opened::new(&row.id, ask, Some(closed), None);
    opened.stays = opened.is_with_fonso();
    opened.issuer_key = Some(closed_key(s, agent, &row.id));
    Dialog::Ask(Box::new(opened))
}

/// Opens the ask a card in `agent`'s chat names (`opens`), which asked
/// `question`: to answer while it waits on the person, else read only, from
/// its row in the Alfonso's closed asks or, while that list doesn't hold
/// it, from what the card knows of how it ended.
pub fn open_from_chat(
    s: &mut App,
    by: By<'_>,
    agent: &str,
    opens: &crate::chat::items::Opens,
    question: &str,
) -> Option<Landed> {
    if s.model.asks.iter().any(|ask| ask.id == opens.ask) {
        return open_landed(s, by, &opens.ask);
    }
    let listed = listed_closed(s, &opens.ask).map(|(agent, row)| (agent.to_owned(), row.clone()));
    let (agent, row) = listed.unwrap_or_else(|| {
        let row = ClosedAsk {
            id: opens.ask.clone(),
            question: question.to_string(),
            outcome: opens.outcome.clone(),
            answer: opens.answer.clone(),
            closed_at: opens.closed_at,
            ..ClosedAsk::default()
        };
        (agent.to_string(), row)
    });
    open_closed(s, by, &agent, &row)
}

/// Has the closed ask `ask`, open in the window `which`, show the chat
/// card's words instead once it turns out it can't be read.
pub(crate) fn fallback_to_words(
    s: &mut App,
    which: impl Which,
    ask: &str,
    page: std::sync::Arc<alfonso_core::panes::words::Page>,
    card: Option<String>,
) {
    if let Some(Dialog::Ask(opened)) = &mut *s.windows.get_mut(which).dialog
        && opened.id == ask
        && opened.closed.is_some()
    {
        opened.words_if_unreadable = Some((page, card));
    }
}

fn listed_closed<'a>(s: &'a App, id: &str) -> Option<(&'a str, &'a ClosedAsk)> {
    s.model.closed_asks.iter().find_map(|(agent, rows)| {
        rows.iter()
            .find(|row| row.id == id)
            .map(|row| (agent.as_str(), row))
    })
}

pub(crate) fn can_open_from_view(s: &App, id: &str) -> bool {
    s.model.asks.iter().any(|ask| ask.id == id) || listed_closed(s, id).is_some()
}

/// Open a listed ask over a call without replacing the call or its reading
/// history. Another window already showing the ask is brought to the person
/// instead; where the system won't, the ask moves over this window's call.
pub(crate) fn open_from_view_over(s: &mut App, id: &str, tx: &mut Tx) -> bool {
    let waiting = s.model.asks.iter().find(|ask| ask.id == id);
    let (key, proposal) = if let Some(ask) = waiting {
        (waiting_key(s, ask), ask.hire.is_some())
    } else if let Some((agent, _)) = listed_closed(s, id) {
        (Some(closed_key(s, agent, id)), false)
    } else {
        return false;
    };
    let (handed, observe) = hand_ask(s, By::Press(tx), key.as_ref(), proposal);
    let dialog = match handed {
        Handed::There(_) if !observe => return true,
        Handed::Moved(_, dialog) => dialog,
        Handed::There(_) | Handed::Here(_) => {
            if let Some(waiting) = waiting_dialog(s, id, key, observe) {
                waiting
            } else if let Some((agent, row)) = listed_closed(s, id) {
                let (agent, row) = (agent.to_owned(), row.clone());
                closed_dialog(s, &agent, &row)
            } else {
                return false;
            }
        }
    };
    s.cover_with_reader(tx.window_key(), dialog, tx.focused().map(str::to_owned));
    tx.instant();
    crate::ui::focus(tx, SURFACE);
    true
}

/// Opens the ask a chat card names, as [`open_from_chat`] does, and has the
/// dialog bring one entry of its thread into sight once the thread is
/// drawn: the one `place` finds, which an Alfonso wrote with the card's
/// call. Opening reads; it sends nothing.
pub fn open_at_from_chat(
    s: &mut App,
    by: By<'_>,
    agent: &str,
    opens: &crate::chat::items::Opens,
    question: &str,
    place: crate::chat::items::ThreadPlace,
) {
    let Some(window) = open_from_chat(s, by, agent, opens, question).map(Landed::window) else {
        return;
    };
    if let Some(Dialog::Ask(opened)) = &mut *s.windows.get_mut(window).dialog
        && opened.id == opens.ask
    {
        opened.place = Some(place);
    }
}

/// The id of the closed ask open in the dialog whose whole read is due, and
/// the Alfonso it is of, if one is: once per opening, while the dialog is
/// open, and once more over a connection that replaced the one it was still
/// being read over.
pub(crate) fn read_due(s: &App, which: impl Which) -> Option<(String, String)> {
    let Some(Dialog::Ask(opened)) = &*s.windows.get(which).dialog else {
        return None;
    };
    let closed = opened.closed.as_ref()?;
    let due = match closed.read {
        Read::Due => true,
        // Without a connection it waits for the next one.
        Read::Asked(Some(over)) => s
            .data
            .binding_number(&closed.agent)
            .is_some_and(|now| now != over),
        Read::Asked(None) | Read::NoLink | Read::Landed(_) => false,
    };
    due.then(|| (closed.row.id.clone(), closed.agent.clone()))
}

/// Hands each whole read of a closed ask that arrived to its dialog.
fn land_closed_reads(s: &mut App) -> bool {
    if crate::shown::Shown::peek(&s.data.closed_ask_reads).is_empty() {
        return false;
    }
    let mut landed = false;
    for (id, read) in std::mem::take(&mut *s.data.closed_ask_reads) {
        landed |= land_closed(s, &id, read);
    }
    landed
}

/// Gives what the whole read of the closed ask `id` answered to the dialog
/// that shows it, in whichever window, also under another dialog. Once that
/// dialog is gone nothing keeps it. Returns whether one took it.
pub(crate) fn land_closed(s: &mut App, id: &str, read: ClosedRead) -> bool {
    let shows = |dialog: &Dialog| match dialog {
        Dialog::Ask(opened) => opened.id == id && opened.closed.is_some(),
        _ => false,
    };
    for window in s.windows.iter_mut() {
        let dialog = if window.dialog.as_ref().is_some_and(shows) {
            window.dialog.as_mut()
        } else if window.covered_dialogs.iter().any(|(under, _)| shows(under)) {
            window
                .covered_dialogs
                .iter_mut()
                .map(|(under, _)| under)
                .find(|under| shows(under))
        } else {
            continue;
        };
        if let Some(Dialog::Ask(opened)) = dialog
            && let Some(closed) = &mut opened.closed
        {
            // A read that left before another Fonso's answer can land after it.
            let ended = |read: &ClosedRead| matches!(read, Ok(Some((_, closing))) if *closing != Closing::WithFonso);
            if matches!(&closed.read, Read::Landed(held) if ended(held)) && !ended(&read) {
                return false;
            }
            closed.read = Read::Landed(Box::new(read));
            return true;
        }
    }
    false
}

/// What the whole read of the closed ask in the window `which` answered.
#[cfg(test)]
pub(crate) fn landed_read(s: &App, which: impl Which) -> Option<&ClosedRead> {
    let Some(Dialog::Ask(opened)) = &*s.windows.get(which).dialog else {
        return None;
    };
    match &opened.closed.as_ref()?.read {
        Read::Landed(read) => Some(read),
        _ => None,
    }
}

/// Records that the whole read of the closed ask open in the dialog was
/// asked for, or that there was no link to ask through.
pub(crate) fn read_asked(s: &mut App, which: impl Which, asked: bool) {
    let window = s.windows.id_of(which);
    let over = match &*s.windows.get(window).dialog {
        Some(Dialog::Ask(opened)) => opened
            .closed
            .as_ref()
            .and_then(|closed| s.data.binding_number(&closed.agent)),
        _ => None,
    };
    if let Some(Dialog::Ask(opened)) = &mut *s.windows.get_mut(window).dialog
        && let Some(closed) = &mut opened.closed
    {
        closed.read = if asked {
            Read::Asked(over)
        } else {
            Read::NoLink
        };
    }
}

/// Whether `now` asks the person something else than `was` did, so that
/// what they readied, picked or began on it no longer stands. A fleet card
/// on a paired computer's list whose computer the app has only learned
/// another name for asks the same.
fn asks_anew(s: &App, was: &Ask, now: &Ask) -> bool {
    rules::asks_differently(was, now)
        && !(s
            .data
            .approvals
            .cards
            .get(&now.id)
            .is_some_and(|card| card.fleet.is_some())
            && alfonso_core::fleet_secret_card::naming::only_renamed(was, now))
}

/// What the dialog says once the ask `opened` left every list: that the
/// person allowed it here, that they gave the access an approval asked for or
/// stopped the Fonso that asked, or that the request ended without an answer, where its card or its list
/// said so; or that it was answered or ended.
fn left_words(s: &App, opened: &Opened) -> &'static str {
    let id = opened.id.as_str();
    let allowed_here = opened
        .approval_round
        .is_some_and(|round| s.panes.ask_dialog.fleet_attempts.allowed(id, round));
    if allowed_here {
        alfonso_core::wire::consent::ALLOWED_HERE
    } else if s.data.moved_question_gone(id) {
        asks::NO_LONGER_OPEN
    } else if s.data.approvals.access_added(id) {
        alfonso_core::wire::consent::ACCESS_ADDED
    } else if s.data.approvals.person_stopped(id) {
        alfonso_core::wire::consent::PERSON_STOPPED
    } else if s.data.approvals.ended_unanswered(id) {
        alfonso_core::settings_card_approval::ENDED_UNANSWERED
    } else if opened.is_approval()
        && opened.change.unanswered()
        && s.data.approvals.was_withdrawn(id, opened.card_computer())
    {
        rules::approval::replaced::WITHDRAWN
    } else {
        rules::NO_LONGER_WAITING
    }
}

/// What the dialog shows of the ask `opened`: the ask, how it closed for a
/// closed one, the note the footer carries about it, and whether a waiting
/// ask left the fleet's asks since it opened.
fn shown(s: &App, opened: &Opened) -> (Ask, Option<Closing>, Option<String>, bool) {
    if let Some(ack) = &opened.reopen.ack {
        let mut ask = opened.held.borrow().clone();
        ask.reopening.previous = Some(Box::new(ack.previous.clone()));
        ask.answer = None;
        return (ask, None, None, false);
    }
    if let Some(closed) = &opened.closed {
        let (listed, closing) = asks::listed_closed(&closed.agent, &closed.row);
        let read = match &closed.read {
            Read::Landed(read) => Some(&**read),
            _ => None,
        };
        let whole = match read {
            Some(Ok(Some(read))) => Some(read),
            _ => closed.last.as_deref(),
        };
        if let Some((ask, closing)) = whole {
            // Prefrontal names the session that asked; the list it was
            // opened from already placed it on its Alfonso.
            let mut ask = ask.clone();
            ask.agent = closed.agent.clone();
            let name = |id: &str| s.model.agent(id).map(|agent| agent.name.clone());
            ask.recipient = ask.recipient.map(|fonso| fonso.named(name));
            // A press on an attachment, a file chip or the reader finds
            // its file in what the dialog holds. The closed list's row it
            // was opened from has no attachments, so the dialog holds the
            // whole read it shows.
            if *opened.held.borrow() != ask {
                *opened.held.borrow_mut() = ask.clone();
            }
            return (ask, Some(closing.clone()), None, false);
        }
        return match (read, &closed.read) {
            (Some(Ok(None)), _) => (listed, Some(closing), Some(rules::PRUNED.into()), false),
            (Some(Err(reason)), _) => (
                listed,
                Some(closing),
                Some(format!("{}{reason}", rules::UNREAD)),
                false,
            ),
            (None, Read::Asked(_)) => (
                listed,
                Some(closing),
                Some(rules::READING_REST.into()),
                false,
            ),
            (None, Read::NoLink) => (
                listed,
                Some(closing),
                Some(rules::unread_without_link()),
                false,
            ),
            (Some(Ok(Some(_))), _) | (None, Read::Due | Read::Landed(_)) => {
                (listed, Some(closing), None, false)
            }
        };
    }
    let Some(now) = s.model.asks.iter().find(|ask| ask.id == opened.id) else {
        // It left every list: it was answered or ended elsewhere, and what
        // it asked stays on screen. A card withdrawn a moment ago says
        // nothing yet: a newer one may take its place.
        let held = opened.held.borrow().clone();
        if s.data.question_move_pending(&opened.id)
            || opened.exchange.sending
            || opened.keep.sending
        {
            return (held, None, None, false);
        }
        let waits = opened.change.waits() || s.data.approval_keys.answer_under_way(&opened.id);
        let note = (!waits).then(|| left_words(s, opened).into());
        return (held, None, note, true);
    };
    let mut held = opened.held.borrow_mut();
    if asks_anew(s, &held, now) {
        // The agent edited what it asks while the dialog was open: the
        // edit shows at once, its changed form questions marked.
        let mut changed = opened.changed.borrow_mut();
        let mut ids = changed.take().map(|(_, ids)| ids).unwrap_or_default();
        let before = held.form.as_ref();
        for question in now.form.iter().flat_map(|form| &form.questions) {
            if !before.is_some_and(|before| before.questions.contains(question)) {
                ids.insert(question.id.clone());
            }
        }
        *changed = Some((s.model.now, ids));
    }
    *held = now.clone();
    (now.clone(), None, None, false)
}

/// The dialog's surface for the ask `opened`, in a window `window` points
/// wide and high.
pub(crate) fn draw(
    s: &InWindow,
    opened: &Opened,
    window: [f32; 2],
    width_for: impl FnOnce(f32) -> f32,
    exact_room: Option<f32>,
) -> Drawing {
    let this_window = s.id();
    if opened.is_proposal() {
        return proposal::draw(s, opened).into();
    }
    if opened.is_approval() {
        return approval_view::draw(s, opened, window, width_for, exact_room);
    }
    let p = &s.palette;
    let layout = s.panes.ask_dialog.layout;
    let width = layout.width_in(window[0]);
    s.window().boxes.ask_width.set(width);
    let (q, closing, note, gone) = shown(s, opened);
    let closed = closing.is_some();
    // Another Fonso has it: it hasn't ended, and there is nothing here to do with it.
    let with_fonso = closing == Some(Closing::WithFonso);
    let agent = s.model.agent(&q.agent);
    let name = rules::asker_name(&q, agent);
    let exchange = &opened.exchange;
    let over = gone || exchange.over.is_some() || opened.reopen.ack.is_some();
    // While the question's computer has no link, the ways to answer stand
    // where they were, dimmed, and take up again over its next one.
    let reach = opened.reach(s);
    let between = opened.between(s);
    let feedback = opened.own_answer_feedback.as_ref();
    let held = feedback.filter(|feedback| {
        exchange.sending
            && !exchange.sending_question
            && !matches!(feedback.wait, Waiting::Finishing { .. })
    });
    let destination_ready = reach != relink::Reach::Moved;
    let looks_live = destination_ready
        && rules::looks_live(
            over,
            closed,
            exchange.sending && held.is_none(),
            exchange.sending_question,
        );
    let armed = opened.armed.filter(|_| !over).map(|(what, _)| what);
    // An answer on its way shows on the control that sent it.
    let answering = exchange.sending && !exchange.sending_question;
    let asking = exchange.sending && exchange.sending_question;
    // The unsent notes on the question's documents that an answer takes
    // along, which the controls that send one name.
    let notes = send::with_notes::going(s, &q);
    // Words in the box for the person's own answer, which no option takes.
    let text = !(s.panes.ask_dialog.written(&opened.id, ANSWER))
        .trim()
        .is_empty();
    let kept_answers = answer::kept_answers(s.panes.ask_dialog.kept_send(&opened.id, ANSWER));
    let two = rules::two_columns(width);
    let (left_width, right_width) = rules::column_widths(width, layout);
    let changed = held.map_or_else(
        || opened.changed.borrow().clone(),
        |held| held.changed.clone(),
    );
    let mut head = Head::new(s, rules::asker_line(&name, closed && !with_fonso)).key_title(HEADER);
    head.tile = agent.map(|agent| avatar(s, agent, 32.).key("ask-creature").a11y_hidden());
    head.close_last = true;
    form_sight::follow(opened);
    let mut foot = key_foot(
        s,
        s.id(),
        opened,
        &q,
        closed || over || !destination_ready,
        looks_live,
    );
    if form_sight::left(s, s.id()).is_some() {
        for (_, words) in &mut foot.hints {
            if *words == rules::SEND_ANSWERS {
                *words = rules::NEXT_QUESTIONS;
            }
        }
    }
    // A paired computer too old to check the revision shown gets no Dismiss.
    let withheld = rules::offers_dismiss(&q, looks_live)
        .then(|| send::dismiss_withheld(s, opened))
        .flatten();
    let park_action = |action: FootAction| {
        if held.is_some() {
            action.bind(crate::ui::action::dim_waiting)
        } else {
            action
        }
    };
    if closed {
        reopen::foot(s, opened, &q, &mut foot);
    } else if rules::offers_dismiss(&q, looks_live) {
        // While the person writes the note to keep the question with, the
        // foot offers only to cancel that or to keep it.
        if opened.keep.note.is_some() {
            foot.actions.extend(
                keep::note_actions(s, opened.keep.sending)
                    .into_iter()
                    .map(park_action),
            );
        } else {
            if rules::offers_keep(&q, looks_live) {
                foot.actions.push(park_action(keep::keep_action(s)));
            }
            if rules::offers_stop_keeping(&q, looks_live) {
                foot.actions
                    .push(park_action(keep::stop_action(s, opened.keep.sending)));
            }
            foot.actions.push(parts::dismiss(
                s,
                armed == Some(Armed::Dismiss),
                withheld.is_some(),
                held.is_some(),
            ));
        }
    }
    if destination_ready && !over && rules::offers_send_answers(&q, closed) {
        foot.actions.push(parts::send_answers(s, answering, notes));
    }
    if q.form.is_some() && foot.hints.iter().any(|hint| hint.1 == "New line") {
        // Give the field's own keys priority over Back, without making
        // Back appear and disappear as the person types.
        let reserve = (!foot.hints.iter().any(|hint| hint.1 == rules::SEND_QUESTION)).then(|| {
            (
                crate::chat::composer::message_keys(s).0,
                rules::SEND_QUESTION,
            )
        });
        foot.fit_field_hints(width, reserve, &["Back", "New line"]);
    }
    if between {
        let dim = |action: FootAction| action.bind(|control| control.opacity(0.5));
        foot.actions = foot.actions.into_iter().map(dim).collect();
    }
    let option_sending = answering && q.form.is_none() && held.is_none();
    if let Some((words, ink)) = exchange
        .over
        .clone()
        .or(note)
        .map(|note| (note, p.ink_2))
        // Photos being prepared change none of the controls. An answer sent
        // before its photos are ready says why it waits, where a refused send
        // says why it didn't go, until they are ready.
        .or_else(|| {
            opened
                .photo_wait(ANSWER)
                .shows(photos::preparing(s, &q.id, ANSWER))
                .then(|| {
                    let words = alfonso_core::panes::ask_dialog::photos::WAIT_FOR_PHOTOS;
                    (words.to_owned(), p.write_failure(words))
                })
        })
        .or_else(|| {
            held.map_or(&exchange.failure, |held| &held.failure)
                .clone()
                .map(|words| {
                    let ink = p.write_failure(answer::reason(&words));
                    (words, ink)
                })
        })
        .or_else(|| reopen::footer_note(opened, &q).map(|words| (words.to_owned(), p.ink_3)))
        .or_else(|| {
            withheld.map(|words| {
                let ink = p.write_failure(&words);
                (words, ink)
            })
        })
        .or_else(|| {
            changed
                .as_ref()
                .filter(|_| !over && !closed)
                .map(|(at, ids)| {
                    (
                        rules::changed_note(&name, *at, !ids.is_empty(), s.model.now, s.zone()),
                        p.ink,
                    )
                })
        })
        .or_else(|| option_sending.then(|| (rules::SENDING_ANSWER.into(), p.ink_2)))
    {
        foot.note = Some(words);
        foot.note_ink = Some(ink);
        foot.note_key = Some("ask-status");
        // A refusal names what to do next; it takes a second line rather
        // than losing its end.
        foot.note_wraps = true;
    }
    // Keep the column viewport when the frame fits in the former height.
    // A shorter sheet (no footer buttons) leaves less room for its new foot.
    let old_head = if agent.is_some() { 26. } else { 18. };
    // A question that closed under the person's hands loses the foot's
    // buttons, but not the dialog's size: their room goes to the row under
    // the box the person is writing in, and nothing else moves.
    // Neither does a question that another Fonso has change its size once it becomes
    // the person's own, or gets an answer.
    let holds_still =
        (closed_draft::holds_still(opened) || opened.stays) && foot.actions.is_empty();
    let foot_height = if holds_still {
        Foot::WITH_ACTIONS
    } else {
        foot.standard_height()
    };
    let old_foot = 13.
        + if foot.actions.is_empty() && !holds_still {
            0.
        } else {
            28.
        };
    let head_height = head.height(width);
    let extra_chrome = head_height + foot_height - old_head - old_foot - 2. * BODY_PADDING;
    let height = (rules::columns_height(window[1]) - extra_chrome.max(0.)).max(0.);
    let has_thread = !q.thread.is_empty();
    let strip_eligible = has_thread && q.kind == AskKind::Ask && q.vault.is_none();
    let opening = (opened.opening.get() && has_thread).then(|| {
        let named = opened.place.as_ref().and_then(|place| {
            alfonso_core::wire::ask_calls::written_entry(
                &q.thread,
                place.text.as_deref(),
                place.position,
                place.at_ms,
            )
        });
        rules::opening_position(&q, closed, opened.seen, named)
    });

    // The left column: the question and how to answer it.
    let answer_width = if two {
        left_width
    } else {
        width - rules::SURFACE
    };
    // While the person writes the note to park the question with, its
    // section stands where the question box stands, at the bottom of the
    // column right above the foot's Cancel and Park for later: next to the
    // buttons that opened it and send it. The question box comes back once
    // the step is over.
    let detail_width = if two {
        right_width
    } else {
        width - rules::SURFACE
    };
    // A paired computer that holds the ask must be reachable before the
    // question can be parked there, as for answering it.
    let keep_note = opened
        .keep
        .note
        .as_ref()
        .filter(|_| !over && destination_ready);
    let note_room = keep_note.map_or(0., |_| {
        keep::note_height(&s.kit, &name, detail_width) + parts::COMPOSER_GAP
    });
    let parking = keep_note.map(|note| keep::note_section(s, note, &name));
    let mut answers = vec![parts::question(s, &q, closed, with_fonso)];
    if !closed && let Some(previous) = &q.reopening.previous {
        answers.push(reopen::previous_line(s, previous));
    }
    if with_fonso {
        answers.extend(parts::to_read(s, &q, &name, answer_width));
    } else if let Some(closing) = &closing {
        let tint = accent(agent, p).color();
        let outcome = rules::outcome(&q, closing, s.model.now);
        answers.push(parts::outcome(
            s,
            &q,
            outcome,
            if agent.is_some() { tint } else { p.ink_2 },
            answer_width,
        ));
        if closed_draft::keeps(opened, Slot::Answer) {
            answers.push(parts::section(
                rules::answer_caption(q.kind),
                col()
                    .w_full()
                    .gap(S10)
                    .children(own_words_box(s, opened, &q, &name, notes, false)),
                p,
            ));
        }
    } else if destination_ready
        && !over
        && let Some(form) = &q.form
    {
        let changed_note = |question: &alfonso_core::model::Question| {
            changed
                .as_ref()
                .filter(|(_, ids)| ids.contains(&question.id))
                .map(|_| rules::changed_question(&name))
        };
        let body = match &kept_answers {
            Some(kept) => parts::kept_form(s, form, kept),
            None => parts::form_body(
                s,
                &opened.id,
                form,
                answer_width,
                opened.reached,
                &opened.picks,
                &exchange.marked,
                &changed_note,
            ),
        };
        let body = if q.answer_photos {
            photos::drop_target(body, &q.id, photos::Destination::FormWide)
        } else {
            body
        };
        answers.push(parts::section(rules::FORM_CAPTION, body, p));
    } else if (destination_ready && !over) || closed_draft::keeps(opened, Slot::Answer) {
        // The options stay, dimmed, over an answer kept as the question
        // closed: without them the box would jump up from under the person.
        let mut answer = Vec::new();
        if !q.options.is_empty() {
            let options = col()
                .w_full()
                .gap(S8)
                .children(approval::choices(&q, false, false).map(|(at, choice)| {
                    parts::option_row(
                        s,
                        at,
                        choice,
                        armed == Some(Armed::Option(at)),
                        text,
                        notes,
                        answer_width,
                    )
                }));
            answer.push(if looks_live && !between {
                options
            } else {
                options.opacity(0.5)
            });
        }
        if rules::takes_own_words(&q) {
            answer.extend(own_words_box(s, opened, &q, &name, notes, answering));
        }
        if !answer.is_empty() {
            if !over {
                answer.extend(notes_line::draw(s, opened, &q, notes));
            }
            answers.push(parts::section(
                rules::answer_caption(q.kind),
                col().w_full().gap(S10).children(answer),
                p,
            ));
        }
    }
    if !closed && !over && destination_ready && q.form.is_some() && q.answer_photos {
        answers.push(parts::section(
            rules::FORM_PHOTOS_CAPTION,
            photos::drop_target(
                col()
                    .w_full()
                    .min_w(0.)
                    .gap(S6)
                    .children(photos::tray(s, &q.id, ANSWER))
                    .children(photos::attach(
                        s,
                        &q.id,
                        photos::Destination::FormWide,
                        "form-photos".into(),
                        30.,
                    )),
                &q.id,
                photos::Destination::FormWide,
            ),
            p,
        ));
    }
    // Under the whole form, whose answers go together.
    if !closed && !over && destination_ready && q.form.is_some() {
        answers.extend(notes_line::draw(s, opened, &q, notes));
    }
    if !closed && !q.answer_attachments.is_empty() {
        answers.push(parts::section(
            rules::SAVED_ANSWER_CAPTION,
            col()
                .w_full()
                .gap(S6)
                .children(
                    q.answer
                        .as_ref()
                        .map(|text| parts::prose(s, text, 13.5, p.ink)),
                )
                .child(thread_photos::stored_row(
                    s,
                    &q,
                    &q.answer_attachments,
                    "answer",
                    answer_width,
                )),
            p,
        ));
    }

    // The right column: what the agent says about the ask, what the person
    // asked it, and asking more.
    // An answer that arrives while the person reads takes no section away over what
    // they read.
    let passages = if with_fonso || (closed && opened.stays) {
        rules::passages_with_fonso(&q)
    } else {
        rules::passages(&q, closed)
    };
    let title = alfonso_core::panes::notices_panel::preview_words(&q.q);
    let description = approval_view::spoken::describe(
        &title,
        std::iter::once(approval_view::spoken::asks(&name))
            .chain(q.label.iter().cloned())
            .chain(
                passages
                    .iter()
                    .map(|p| format!("{}: {}", p.caption, p.text)),
            ),
    );
    let mut details: Vec<El> = passages
        .into_iter()
        .map(|passage| {
            parts::section(
                passage.caption,
                parts::card(
                    question_box::passage(
                        parts::explanation(s, &passage.text, passage.key, detail_width),
                        format!("ask-passage-{}", passage.key),
                        &passage.text,
                    ),
                    p,
                ),
                p,
            )
        })
        .collect();
    let loose_answer = file_news::loose_answer(&q, &s.data.seen_reviews);
    let can_open = !floating_proposal_read(s, opened);
    if let Some(answer) = &loose_answer {
        saw_loose_answer(s, opened, answer, thread_column(two));
    }
    if !q.attachments.is_empty() || loose_answer.is_some() {
        let behind = notes_line::behind(s, &q);
        let name = s.agent(&q.agent).map_or(&*q.agent, |agent| &*agent.name);
        let attachments = parts::section(
            rules::ATTACHMENTS_CAPTION,
            col()
                .w_full()
                .px(14.)
                .py(S4)
                .radius(12.)
                .fill(p.sheet)
                .border(1., p.rule)
                .border_layout()
                .children(q.attachments.iter().enumerate().map(|(at, attachment)| {
                    let last = crate::panes::document::last(s, &q.id, attachment.index);
                    let news = FileNews::of_file(&q, attachment, last, &s.data.seen_reviews);
                    let mut answered = file_news::answered_on(news, attachment, name);
                    if let Some(answered) = &mut answered
                        && !can_open
                    {
                        answered.earlier = None;
                    }
                    parts::attachment_row(
                        (at, attachment, last),
                        &notes_line::row_words(s, &q, (at, attachment), &behind, can_open),
                        answered,
                        s.zone(),
                        p,
                    )
                }))
                .children(loose_answer.as_ref().map(|answer| {
                    parts::loose_answer_row(answer, name, can_open, !q.attachments.is_empty(), p)
                })),
            p,
        )
        .key(strip::ATTACHMENTS);
        let attachments = if opened.strip_expanded.get() {
            let expanded = opened.strip_expanded.clone();
            attachments.on_drawn_layout_tx(move |s: &mut App, _, tx| {
                // The scroll observer clears the flag before this report of
                // where the attachments moved. Rebuild only to collapse the strip.
                if expanded.get() {
                    tx.live_only();
                } else {
                    let _ = &mut *s.windows.get_mut(tx.window_key()).dialog;
                }
            })
        } else {
            attachments
        };
        details.push(attachments);
    }
    let pending = opened.pending.as_ref().map(|(words, ..)| words);
    // Keep the questions separate even before the first reply arrives. A
    // late reply must not move the context the person is already reading.
    let stacked = !two
        && (!closed || opened.stays)
        && (!details.is_empty() || has_thread || pending.is_some());
    let shared_scroll = !two && !stacked;
    let conversation_inset = if two { BODY_PADDING } else { 0. };
    // At minimum window height both readers need the room normally left
    // outside the sheet. Use the same margins as the surrounding frame.
    let height = if stacked && opened.document.is_none() {
        let frame = 2. * (crate::dialog::MARGIN + BODY_PADDING) + head_height + foot_height;
        height.max((window[1] - frame).min(500.))
    } else {
        height
    };
    let height = height + foot_height - foot.standard_height();
    if has_thread || pending.is_some() {
        let viewport = thread_column(two);
        let layout = usize::from(two);
        let resume = opened.thread_scroll[layout].get();
        let id = opened.id.clone();
        let list = thread::list(s.id(), &q, opened, closed, detail_width, layout).on_mount(
            move |s: &mut App, tx| {
                // A late first thread adds estimated height below the existing
                // sections. Keep their offset instead of following that estimate.
                if let Some(Dialog::Ask(opened)) = &*s.windows.get(tx.window_key()).dialog
                    && opened.id == id
                    && !opened.thread_mounted[layout].replace(true)
                    && opening.is_none()
                    && let Some(ThreadPosition::Offset(y)) = resume
                {
                    tx.scroll_to_y(viewport, y);
                }
            },
        );
        let mut section = parts::section(rules::THREAD_CAPTION, list, p);
        if let Some(opening) = opening {
            let id = opened.id.clone();
            let inset = if matches!(opening, OpeningPosition::Entry(_))
                && strip_eligible
                && (shared_scroll || strip::has_files(&q) || loose_answer.is_some())
            {
                rune::memo::window_layout_with(viewport, |[_, _, _, height]| height).map(|height| {
                    strip::opening_inset(
                        s,
                        &q,
                        (shared_scroll, loose_answer.as_ref()),
                        detail_width,
                        height - conversation_inset,
                    ) + conversation_inset
                })
            } else {
                Some(conversation_inset)
            };
            if let Some(inset) = inset {
                section = section.key(format!("ask-thread-opening-{id}")).on_mount(
                    move |s: &mut App, tx| {
                        if let Some(Dialog::Ask(opened)) =
                            &mut *s.windows.get_mut(tx.window_key()).dialog
                            && opened.id == id
                            && opened.opening.replace(false)
                        {
                            opened.place = None;
                            match opening {
                                OpeningPosition::Top => tx.scroll_to_y(viewport, 0.),
                                OpeningPosition::End => tx.scroll_to_bottom_instant(viewport),
                                // The qualified key finds the row in the list's
                                // positions even if its bubble is not mounted.
                                OpeningPosition::Entry(at) => {
                                    tx.scroll_key_to(thread::entry_target(&id, at), inset)
                                }
                            }
                        }
                    },
                );
            }
        }
        details.push(section);
    }
    // Asking the agent something leaves the ask open, so it sits with the
    // details rather than with the answer, and stays in view under them.
    let kept = closed_draft::keeps(opened, Slot::Question);
    let composer = (kept
        || (keep_note.is_none() && destination_ready && rules::takes_questions(&q, closed, over)))
    .then(|| {
        // A question sent before its photos are ready says why it waits in
        // the line under its box, in place of what the box is for, until
        // they are ready.
        let wait = alfonso_core::panes::ask_dialog::photos::WAIT_FOR_PHOTOS;
        let sent = s.panes.ask_dialog.sent_questions.get(&q.id);
        let above = sent.and_then(|question| question.state.above());
        let (note, ink) = if opened
            .photo_wait(ASKED)
            .shows(photos::preparing(s, &q.id, ASKED))
        {
            (wait, p.write_failure(wait))
        } else if let Some(above) = above {
            (above, p.ink_3)
        } else {
            (rules::QUESTION_NOTE, p.ink_3)
        };
        let line = if kept {
            closed_draft::under(s, opened, Slot::Question, &name)
        } else {
            let pictures = closed_draft::pictures_alone(s, &q.id);
            closed_draft::line(QUESTION_LINE, note, ink, &name, pictures)
        };
        parts::section(
            &rules::question_caption(&name),
            col()
                .w_full()
                .gap(S6)
                .child(parts::composer(
                    s,
                    (&opened.id, &q.agent),
                    parts::Which::Question,
                    rules::QUESTION_PLACEHOLDER,
                    q.answer_photos || kept,
                    stacked.then_some(height),
                    (
                        rules::SEND_QUESTION,
                        &rules::send_question_tip(crate::chat::composer::message_key_labels(s).0),
                    ),
                    parts::ComposerWait::other(asking.then_some(answer::SENDING_QUESTION_LABEL)),
                    kept.then_some(opened),
                    p,
                ))
                .child(line),
            p,
        )
        .key(parts::QUESTION_SECTION)
    });

    let composer = composer.or_else(|| {
        let sent = opened.after.sent(Slot::Question);
        sent.then(|| closed_draft::sent_line(s, opened, Slot::Question, &name))
    });
    let below = parts::Below {
        card: recovered::section(s, opened, height, &name),
        composer,
    };

    // A file replaces the conversation until the reader closes.
    let reader = opened.document.as_ref().map(|document| {
        super::document::in_ask(
            s,
            document,
            detail_width,
            // The note step's section is pinned under an open document,
            // which gives up the section's room for it.
            height - note_room,
            opened.reading_at,
            &q,
        )
    });
    let reading = reader.is_some();
    if !reading
        && !s.windows.get(this_window).gate.looks_only()
        && let Some(entry) = q.thread.last()
        && s.panes.needs.seen_replies.drew(&q.id, entry.at_ms)
    {
        s.wake_for_poll();
    }
    let answers = if reading {
        answers.into_iter().map(selection_menu).collect()
    } else {
        answers
    };
    let conversation = |sections| {
        let key = thread_column(two);
        let position = opened.thread_scroll[usize::from(two)].clone();
        // A resize can mount this layout for the first time. The thread's
        // end is the same at either width, but a pixel offset is not.
        let resume = position.get().or_else(|| {
            opened.thread_scroll[usize::from(!two)]
                .get()
                .filter(|at| (has_thread || pending.is_some()) && matches!(at, ThreadPosition::End))
        });
        let id = opened.id.clone();
        let unplaced = opened.opening.clone();
        let expanded = opened.strip_expanded.clone();
        // An empty column can have no scroll extent yet. Do not let a late
        // first thread inherit a bottom pin from that empty viewport.
        let spec = if has_thread || pending.is_some() {
            rune::ScrollSpec::stick_bottom()
        } else {
            rune::ScrollSpec::default()
        };
        let scroller = parts::scrolling(key, sections, None, conversation_inset);
        // Growing a photo above the reading position must not move the entry
        // the conversation opened at (or the one the person scrolled to).
        let scroller = if q.thread.iter().any(|entry| !entry.attachments.is_empty())
            || (shared_scroll && !q.answer_attachments.is_empty())
            // What the Fonso that had it wrote under the context comes with it.
            || opened.stays
        {
            scroller.scroll_anchor()
        } else {
            scroller
        };
        let scroller = scroller
            .scroll(spec)
            .on_scroll_offset(move |at| {
                if at.source == rune::ScrollSource::Direct {
                    unplaced.set(false);
                    expanded.set(false);
                }
                let offset = at.offset[1];
                position.set(Some(if at.max[1] - offset <= 1. {
                    ThreadPosition::End
                } else {
                    ThreadPosition::Offset(offset)
                }));
            })
            .on_mount(move |_: &mut App, tx| {
                if opening.is_none() {
                    match resume {
                        Some(ThreadPosition::End) => tx.scroll_to_bottom_instant(key),
                        Some(ThreadPosition::Offset(y)) => tx.scroll_to_y(key, y),
                        Some(ThreadPosition::Entry { at, inset }) => {
                            tx.scroll_key_to(thread::entry_target(&id, at), inset);
                        }
                        None => tx.scroll_to_y(key, 0.),
                    }
                }
            });
        let scroller = if has_thread || pending.is_some() {
            opened.thread_end[usize::from(two)].watch(scroller)
        } else {
            scroller
        };
        if shared_scroll {
            opened.form_sight.watch(key, scroller)
        } else {
            scroller
        }
    };
    let strip = || {
        strip_eligible
            .then(|| {
                strip::draw(
                    s,
                    &q,
                    opened,
                    thread_column(two),
                    shared_scroll,
                    conversation_inset,
                    (loose_answer.as_ref(), can_open),
                )
            })
            .flatten()
    };
    let newest = || {
        if !(has_thread || pending.is_some()) || !opened.thread_end[usize::from(two)].offered() {
            return None;
        }
        let key = thread_column(two);
        let bottom = |[_, y, _, h]: [f32; 4]| y + h;
        let body_end = rune::memo::window_layout_with(CONVERSATION_AND_COMPOSER, bottom)?;
        let list_end = rune::memo::window_layout_with(key, bottom)?;
        // The pinned siblings share a column with the composer, but the
        // button sits against the scroll viewport, not against the composer.
        Some(newest::draw(
            p,
            "ask-newest",
            key,
            (Conversation::Ask, body_end - list_end),
            move |s, tx| {
                if let Some(Dialog::Ask(opened)) = &*s.windows.get(tx.window_key()).dialog {
                    crate::ui::focus(tx, SURFACE);
                    go_to_end(opened, key, tx);
                }
            },
        ))
    };
    let answer_pane = |key: &'static str, answers, height, top_inset| {
        let unplaced = opened.opening.clone();
        let answer_column = parts::scrolling(key, answers, Some(height), top_inset);
        let answer_column = if q.answer_attachments.is_empty() {
            answer_column
        } else {
            answer_column.scroll_anchor()
        };
        let answer_column = answer_column.on_scroll_offset(move |at| {
            if at.source == rune::ScrollSource::Direct {
                unplaced.set(false);
            }
        });
        opened.form_sight.watch(key, answer_column)
    };
    let body = if two {
        let answer_column = answer_pane("ask-sections", answers, height, BODY_PADDING);
        row()
            .w_full()
            .items_start()
            .child(el().w(left_width).child(answer_column))
            .child(sizing::split(s, opened, height, left_width + right_width))
            .child(el().w(right_width).min_w(0.).child(match reader {
                Some(reader) => match parking {
                    Some(note) => parts::with_composer(reader, note.into(), None, None, height),
                    None => reader,
                },
                None => parts::with_composer(
                    conversation(details),
                    parking.map_or(below, Into::into),
                    strip(),
                    newest(),
                    height,
                ),
            }))
    } else if let Some(reader) = reader {
        let mut answers = answers;
        answers.push(reader);
        let sections = "ask-sections";
        let watched = |column| opened.form_sight.watch(sections, column);
        match parking {
            // The note stays in sight under the scrolling column, as the
            // question box does when no document is open.
            Some(note) => parts::with_composer(
                watched(parts::scrolling(sections, answers, None, 0.)),
                note.into(),
                None,
                None,
                height,
            ),
            None => watched(parts::scrolling(sections, answers, Some(height), 0.)),
        }
    } else if stacked {
        parts::stacked(
            answer_pane("ask-answers", answers, height * 0.45, 0.),
            conversation(details),
            parking.map_or(below, Into::into),
            strip(),
            newest(),
            height,
            p,
        )
    } else {
        let mut answers = answers;
        answers.extend(details);
        parts::with_composer(
            conversation(answers),
            parking.map_or(below, Into::into),
            strip(),
            newest(),
            height,
        )
    };

    // The window's ground, with the asking Alfonso's colour washing down
    // from the top to just below the header, as the phone's ask sheet does.
    let top = agent.map_or(p.paper, |agent| p.ask_dialog_wash(agent));
    // The ask's own surface, also when a dialog opened over it stands first.
    let level = crate::dialog::level_of(
        s,
        s.id(),
        |dialog| matches!(dialog, Dialog::Ask(drawn) if drawn.id == opened.id),
    );
    let end = rune::memo::layout_size_in(&level, SURFACE)
        .map_or(rules::WASH_BEFORE_DRAWN, |[_, height]| {
            rules::wash_end(head_height, height)
        });
    let content = col()
        .key("ask-body")
        .w_full()
        .min_w(0.)
        .min_h(0.)
        .shrink()
        .padding(BODY_PADDING)
        .child(body);
    Drawing::described_frame(
        Frame {
            width,
            label: title,
            ground: Ground::Wash {
                top,
                bottom: p.paper,
                end,
            },
            focus_surface: true,
            scroll: false,
            head,
            foot,
            body: if reading {
                content.on_middle_press(question_box::quote_selection)
            } else {
                selection_menu(content).on_middle_press(question_box::quote_selection)
            },
        },
        description,
    )
}

/// The box for an answer in the person's own words, and once its question
/// closed, what stands under it then. The caller puts both into its own
/// column: an element made round them only as the question closes would build
/// the box anew, and the box would lose the keyboard.
fn own_words_box(
    s: &InWindow,
    opened: &Opened,
    q: &Ask,
    name: &str,
    notes: alfonso_core::wire::notes::Waiting,
    answering: bool,
) -> Vec<El> {
    let kept = closed_draft::keeps(opened, Slot::Answer);
    let composer = parts::composer(
        s,
        (&opened.id, &q.agent),
        parts::Which::Answer,
        rules::own_words_placeholder(q),
        q.answer_photos || kept,
        None,
        (
            &with_notes::with_notes(rules::SEND_ANSWER, notes),
            &rules::send_answer_tip(notes, crate::chat::composer::message_key_labels(s).0),
        ),
        opened.own_answer_feedback.as_ref().map_or_else(
            || parts::ComposerWait::other(answering.then_some(answer::SENDING_ANSWER_LABEL)),
            |feedback| parts::ComposerWait::Here(feedback.wait),
        ),
        kept.then_some(opened),
        &s.palette,
    );
    let under = kept.then(|| closed_draft::under(s, opened, Slot::Answer, name));
    std::iter::once(composer).chain(under).collect()
}

pub(crate) fn surface_focus_changed(s: &mut App, focused: bool, tx: &mut Tx) {
    // Focus changes the foot's hints, not the replies kept inside the ask.
    if let Some(Dialog::Ask(opened)) =
        crate::shown::Shown::quiet(&mut s.windows.get_mut(tx.window_key()).dialog)
        && !opened.is_approval()
        && *opened.surface_focused != focused
    {
        *opened.surface_focused = focused;
    } else {
        tx.live_only();
    }
}

/// The foot's key hints for the ask `ask` open as `opened`: `closed` for a
/// closed ask, and `looks_live` while its ways to answer are drawn as
/// usable ([`rules::looks_live`]).
fn key_foot(
    s: &App,
    which: impl Which,
    opened: &Opened,
    ask: &Ask,
    closed: bool,
    looks_live: bool,
) -> Foot {
    use crate::composer_mentions::{self as mentions, BoxAt};
    use rules::FootFocus;

    let own = &s.windows.get(which).boxes.asks;
    let mut names_open = false;
    let focus = if *opened.surface_focused {
        FootFocus::Surface
    } else if opened.keep.note.as_ref().is_some_and(|note| note.focused) {
        FootFocus::KeepNote
    } else if let Some((ask_field, draft)) = own.iter().find_map(|((id, field), editor)| {
        (id == &opened.id && editor.draft.focused_field().is_some())
            .then_some((field.as_str(), &editor.draft))
    }) {
        names_open = MentionField::from_draft_key(ask_field).is_some_and(|field| {
            mentions::is_open(
                s,
                which,
                &BoxAt::Ask {
                    ask: opened.id.clone(),
                    field,
                },
            )
        });
        match ask_field {
            ANSWER => FootFocus::Answer {
                ready: !draft.after.text.trim().is_empty(),
            },
            ASKED => FootFocus::Question {
                ready: closed_draft::question_holds(s, &opened.id)
                    && !s.panes.ask_dialog.sent_questions.contains_key(&opened.id),
            },
            _ => FootFocus::FormField,
        }
    } else {
        FootFocus::Other
    };
    let note_escape = opened
        .document
        .as_ref()
        .and_then(super::document::Opened::notes_escape);
    let (mut hints, escape) = rules::foot_keys(rules::FootKeys {
        ask,
        closed,
        can_answer: send::can_act(s, which)
            || opened.between(s)
            || (opened.exchange.sending && opened.own_answer_feedback.is_some()),
        looks_live,
        armed: opened.armed.map(|(what, _)| what),
        can_go_back: s.can_go(which, false),
        focus,
        expanded_files: opened.strip_expanded.get(),
        names_open,
        note_escape,
        note_writing: note_escape == Some(alfonso_core::panes::document::notes::KEEP_DRAFT),
        keeping: opened.keep.note.is_some(),
        reading: opened.reading_at,
        find: opened.document.as_ref().map_or(
            alfonso_core::panes::document::find::Hints::Unavailable,
            |view| view.find_hints(view.field_focused()),
        ),
    });
    let message = match focus {
        FootFocus::Question { .. } => Some(Slot::Question),
        FootFocus::Answer { .. } => Some(Slot::Answer),
        _ => None,
    };
    if let Some(slot) = message.filter(|_| !names_open) {
        let (send, newline) = crate::chat::composer::message_keys(s);
        if closed_draft::keeps(opened, slot) && closed_draft::button(s, opened, slot).ready {
            hints.insert(0, (send, "Send"));
        } else if let Some((keys, _)) = hints
            .iter_mut()
            .find(|(_, words)| matches!(*words, rules::SEND_ANSWER | rules::SEND_QUESTION))
        {
            *keys = send;
        }
        if ask.form.is_some() && slot == Slot::Question {
            // The bar drops hints from the left. Keep both send shortcuts
            // ahead of New line in priority when the window is narrow.
            hints.insert(0, (newline, "New line"));
        } else {
            hints.push((newline, "New line"));
        }
    }
    let mut foot = Foot::new(hints);
    foot.escape_action(escape);
    foot
}

pub(crate) fn selection_menu(element: El) -> El {
    element.on_secondary_press(|s: &mut App, point, tx| {
        use crate::menu::{Item, Opened};
        use alfonso_core::menus::{self, TextAction, TextTarget};
        let Some(words) = crate::menu::selection(tx) else {
            return;
        };
        let Some(Dialog::Ask(opened)) = &*s.windows.get(tx.window_key()).dialog else {
            return;
        };
        let ask = opened.id.clone();
        let rows = menus::text(
            TextTarget::AskDialog,
            true,
            question_box::offers_quote(s, tx.window_key()),
        );
        Opened::show_at(
            s,
            tx,
            point,
            "Selection commands",
            rows,
            |action| match action {
                TextAction::Copy => Item::copy(action.label(), words.clone()),
                TextAction::Quote => question_box::quote_item(&ask, action, words.clone()),
                _ => unreachable!("ask selection menu command"),
            },
        );
        tx.clear_text_selection();
    })
}

pub(super) fn attachment_quote(
    s: &App,
    which: impl Which,
    words: &str,
) -> Option<crate::menu::Item> {
    let ask = question_box::quote_target(s, which)?;
    Some(question_box::quote_item(
        ask,
        alfonso_core::menus::TextAction::Quote,
        words.to_owned(),
    ))
}

/// Esc while the person writes the note to keep the question with: it
/// leaves the note step, before the dialog would take Esc to close.
pub(crate) fn keep_escape(s: &mut App, ev: &KeyEvent, tx: &mut Tx) -> bool {
    keep::escape(s, ev, tx)
}

pub(crate) fn approval_before_key(s: &mut App, ev: &KeyEvent, tx: &mut Tx) -> bool {
    approval_view::before_key(s, ev, tx)
}

/// The dialog's keys that work wherever the keyboard is in it, a field
/// included: Cmd+Return (Ctrl+Return off macOS) sends a form. Returns
/// whether the key was one.
fn key_anywhere(s: &mut App, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if sizing::key(s, tx.window_key(), ev) {
        return true;
    }
    let chord = ev.key == Key::Enter && ev.mods.cmd && !ev.mods.alt && !ev.mods.shift;
    let form = matches!(
        &*s.windows.get(tx.window_key()).dialog,
        Some(Dialog::Ask(opened)) if opened.closed.is_none() && opened.taken.form.is_some()
    );
    if !(chord && form) {
        return false;
    }
    let press = send::key_press(s, send::SEND_ANSWERS, tx);
    send::send_form(s, press, tx);
    true
}

pub(crate) fn fold_strip_key(s: &mut App, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if ev.key != Key::Escape || ev.mods != Mods::default() {
        return false;
    }
    if let Some(Dialog::Ask(opened)) = &*s.windows.get(tx.window_key()).dialog
        && opened.strip_expanded.get()
    {
        if let Some(Dialog::Ask(opened)) = &mut *s.windows.get_mut(tx.window_key()).dialog {
            opened.strip_expanded.set(false);
        }
        if tx.focus_within("ask-pinned-strip") {
            crate::ui::focus(tx, SURFACE);
        }
        return true;
    }
    false
}

fn go_to_end(opened: &Opened, viewport: &str, tx: &mut Tx) {
    opened.opening.set(false);
    opened.strip_expanded.set(false);
    newest::go(tx, viewport);
}

/// A key pressed while the keyboard is in the ask's dialog. Returns whether
/// the dialog took it. The dialog's own keys act
/// only while the dialog itself holds the keyboard: a number key presses
/// its option, d presses Dismiss, k presses Park for later or Stop
/// keeping, q reaches the question to the agent,
/// Return reaches the own-words field or, in a form, picks the choice
/// reached or reaches its field, Space picks a form's choice, and the
/// arrows move through a form.
pub fn key(s: &mut App, ev: &KeyEvent, tx: &mut Tx) -> bool {
    // A proposal's card takes its keys before the ask's own, and has none of
    // an ask's numbered options or fields.
    if matches!(&*s.windows.get(tx.window_key()).dialog, Some(Dialog::Ask(opened)) if opened.is_proposal())
    {
        return false;
    }
    if matches!(&*s.windows.get(tx.window_key()).dialog, Some(Dialog::Ask(opened)) if opened.is_approval())
    {
        return approval_view::key(s, ev, tx);
    }
    // The send chord in a file sends only its notes, not the ask's form.
    if super::document::notes_key(s, ev, tx) {
        return true;
    }
    if key_anywhere(s, ev, tx) {
        return true;
    }
    if (ev.mods.cmd || tx.focused() == Some(SURFACE) || tx.focus_within("ask-document"))
        && super::document::key(s, ev, tx)
    {
        return true;
    }
    if matches!(ev.key, Key::Home | Key::End) && ev.mods == Mods::default() {
        let two = rules::two_columns(drawn_width(s, tx.window_key()));
        let viewport = thread_column(two);
        if (tx.focused() == Some(SURFACE)
            || tx.focus_within(viewport)
            || tx.focus_within("ask-pinned-strip")
            || tx.focused() == Some("ask-newest"))
            && let Some(Dialog::Ask(opened)) = &*s.windows.get(tx.window_key()).dialog
            && opened.document.is_none()
        {
            if ev.key == Key::End {
                go_to_end(opened, viewport, tx);
            } else {
                opened.opening.set(false);
                opened.strip_expanded.set(false);
                tx.scroll_to_y(viewport, 0.);
            }
            return true;
        }
    }
    if ev.mods == Mods::default()
        && matches!(ev.key, Key::Left | Key::Right)
        && (super::document::picture_has_focus(s, tx) || super::document::pdf_has_focus(s, tx))
        && step_attachment(s, if ev.key == Key::Left { "left" } else { "right" }, tx)
    {
        return true;
    }
    if ev.mods != Mods::default() || tx.focused() != Some(SURFACE) {
        return false;
    }
    if reopen::key(s, ev, tx) {
        return true;
    }
    let attachment_key = match &ev.key {
        Key::Text(letter) if letter == "o" => Some("o"),
        Key::Left => Some("left"),
        Key::Right => Some("right"),
        Key::Escape => Some("escape"),
        _ => None,
    };
    if attachment_key.is_some_and(|key| step_attachment(s, key, tx)) {
        return true;
    }
    let Some(Dialog::Ask(opened)) = &mut *s.windows.get_mut(tx.window_key()).dialog else {
        return false;
    };
    let ask = opened.taken.clone();
    let closed = opened.closed.is_some() || opened.exchange.over.is_some();
    let kept_answer = s.panes.ask_dialog.kept_send(&opened.id, ANSWER).is_some();
    let form = ask.form.as_ref().filter(|_| !closed);
    let options_at = |at: usize| match form
        .and_then(|form| form.questions.get(at))
        .map(|question| &question.kind)
    {
        Some(QuestionKind::Single(options) | QuestionKind::Multi(options)) => options.len(),
        _ => 0,
    };
    let reached = opened.reached;
    match &ev.key {
        // q reaches the field for a question to the agent.
        Key::Text(letter) if letter == "q" => {
            if rules::takes_questions(&ask, closed, opened.exchange.over.is_some()) {
                crate::ui::focus(tx, QUESTION);
            }
        }
        Key::Text(digit) if form.is_none() && rules::option_by_key(digit).is_some() => {
            if !closed {
                let index = rules::option_by_key(digit).unwrap_or_default();
                let press = send::key_press(s, &send::option_key(index), tx);
                send::option_pressed(s, index, press, tx);
            }
        }
        // k keeps the question for later, or stops keeping a kept one.
        Key::Text(letter) if letter == "k" && ask.kind == AskKind::Ask => {
            if !closed {
                keep::key_k(s, tx);
            }
        }
        Key::Text(letter) if letter == "d" && ask.kind == AskKind::Ask => {
            if !closed {
                let press = send::key_press(s, send::DISMISS, tx);
                send::dismiss(s, press, tx);
            }
        }
        // Return moves into the field for an answer in the person's own
        // words; in a form, on a choice it picks, and on a field it moves
        // into it. Space picks a form's choice.
        Key::Enter if form.is_none() => {
            if rules::takes_own_words(&ask) && !closed {
                crate::ui::focus(
                    tx,
                    if kept_answer {
                        format!("retry-{ANSWER}")
                    } else {
                        OWN_WORDS.to_string()
                    },
                );
            }
        }
        Key::Enter => form_pick(s, reached, options_at(reached.question), true, tx),
        Key::Text(space) if space == " " => {
            if form.is_some() {
                if let Some(Dialog::Ask(opened)) = &mut *s.windows.get_mut(tx.window_key()).dialog {
                    opened.reached.keyed = true;
                }
                form_pick(s, reached, options_at(reached.question), false, tx);
            }
        }
        Key::Up | Key::Down if form.is_some() => {
            let count = form.map_or(0, |form| form.questions.len());
            let reached = &mut opened.reached;
            reached.keyed = true;
            if count > 0 {
                reached.question =
                    rules::next_question(reached.question, count, ev.key == Key::Down);
                reached.option = 0;
                tx.scroll_key_to(format!("form-question-{}", reached.question), 0.);
            }
        }
        Key::Left | Key::Right if form.is_some() => {
            let options = options_at(opened.reached.question);
            let reached = &mut opened.reached;
            reached.keyed = true;
            reached.option = rules::next_option(reached.option, options, ev.key == Key::Right);
            if options != 0 {
                let at = if reached.option == options {
                    "own".to_owned()
                } else {
                    reached.option.to_string()
                };
                tx.scroll_into_view(format!("choice-{}-{at}", reached.question));
            }
        }
        _ => return false,
    }
    true
}

fn step_attachment(s: &mut App, key: &str, tx: &mut Tx) -> bool {
    use alfonso_core::panes::document::{AttachmentKey, attachment_key};

    let Some(Dialog::Ask(opened)) = &*s.windows.get(tx.window_key()).dialog else {
        return false;
    };
    if key == "escape" && opened.reading_at.is_none() && opened.document.is_some() {
        set_reading(s, None, Some(tx));
        return true;
    }
    match attachment_key(&opened.taken, opened.reading_at, key) {
        Some(AttachmentKey::Details) => set_reading(s, None, Some(tx)),
        Some(AttachmentKey::Step(Some(at))) => set_reading(s, Some(at), Some(tx)),
        Some(AttachmentKey::Step(None)) => {}
        None => return false,
    }
    true
}

/// Return (`into_fields`) or Space on the form question `reached`, which
/// has `options` options: picks the option reached, or the own words after
/// them, and with Return moves into a question's field.
fn form_pick(s: &mut App, reached: Reached, options: usize, into_fields: bool, tx: &mut Tx) {
    let Some(Dialog::Ask(opened)) = &*s.windows.get(tx.window_key()).dialog else {
        return;
    };
    let Some(question) = opened
        .taken
        .form
        .as_ref()
        .and_then(|form| form.questions.get(reached.question))
    else {
        return;
    };
    match question.kind {
        QuestionKind::Single(_) | QuestionKind::Multi(_) if reached.option == options => {
            send::choose_own(s, reached.question, tx)
        }
        QuestionKind::Single(_) | QuestionKind::Multi(_) => {
            send::choose(s, tx.window_key(), reached.question, reached.option)
        }
        QuestionKind::Text | QuestionKind::LongText | QuestionKind::Number { .. }
            if into_fields =>
        {
            crate::ui::focus(tx, parts::form_field(reached.question))
        }
        _ => {}
    }
}

/// A key pressed while the keyboard is in one of the dialog's fields, which
/// takes the text: Escape gives the keyboard back to the dialog, whose own
/// keys then work, and Cmd+Return sends a form.
fn field_key(s: &mut App, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if question_box::key(s, ev, tx) {
        return true;
    }
    if key_anywhere(s, ev, tx) {
        return true;
    }
    match ev.key {
        Key::Escape if ev.mods == Mods::default() => {
            crate::ui::focus(tx, SURFACE);
            true
        }
        _ => false,
    }
}
