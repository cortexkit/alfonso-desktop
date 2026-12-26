//! Keeping the reader true to the run it opened on, in its window's poll.
//!
//! The reader stays with the execution, the connection to the daemon, the
//! place the service names for the run, and the name the run's chat is
//! read under, as they were when it opened. A change to any of them closes
//! it, wherever it stands among the window's dialogs, before anything more
//! is read for it.
//!
//! Until the reader reaches the row of the run's first message, that
//! message is worked out again from what the window holds, but only when
//! the detail's calls or the step feed changed since it was last worked
//! out, so a frame with nothing new does no work. The reader then looks
//! for the new message, and nothing more is read for the old one. Once the
//! row is reached it stays there, whatever is named later.

use alfonso_chat::list::messages::Messages;
use alfonso_chat::list::shared::{Kind, View};
use alfonso_chat::list::shown::{Edge, Place};
use alfonso_core::analytics::runs::live::Window;
use alfonso_core::history::RunView;
use alfonso_core::panes::work_side as hints;
use alfonso_core::wire::runs::v2::{DetailPages, ExecutionKey, Transcript};
use alfonso_core::wire::transcript::Key;
use rune::Tx;

use super::offer::{self, Offer, Opening, Target};
use super::{Dialog, Found, OPEN_KEY, Opened, PANE, held, run_detail};
use crate::chat::going::{self, Answer};
use crate::chat::subject::Subject;
use crate::shown::Shown;
use crate::source::runs_tab;
use crate::state::{App, WindowId};

/// What a run's first message is worked out from, by values that change
/// whenever it might: the number of the first-page answer the detail's
/// current calls start from, with how many calls there are, and how many
/// reads brought new steps to the step feed, with how many steps it holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Proof {
    calls: Option<(u64, usize)>,
    feed: (u64, usize),
}

/// What window `window` holds now for the first message of a run of
/// `execution`.
pub(super) fn proof(s: &App, window: WindowId, execution: &ExecutionKey) -> Proof {
    let calls = runs_tab::window(s, window)
        .and_then(Window::detail)
        .filter(|pages| pages.key() == execution)
        .and_then(DetailPages::current)
        .map(|(answer, detail)| (answer, detail.items.len()));
    Proof {
        calls,
        feed: (s.data.steps.revision, s.data.steps.len()),
    }
}

/// Whether the reader `opened`, in window `window`, still reads what it
/// opened on: the detail shows the same execution over the same connection
/// to the daemon, the service names the run's place as it did, and the
/// run's chat is read under the same name on this computer.
pub(super) fn holds(s: &App, window: WindowId, opened: &Opened) -> bool {
    let Some(runs) = runs_tab::window(s, window) else {
        return false;
    };
    let target = &opened.target;
    let same = runs
        .detail()
        .is_some_and(|pages| *pages.key() == target.execution)
        && super::Visit::current(s, window) == Some(opened.visit);
    if !same {
        return false;
    }
    // Until the detail or the list holds the execution's row there is
    // nothing newer to compare with.
    let Some(execution) = run_detail::shown(s, window) else {
        return true;
    };
    let named = matches!(
        &execution.transcript,
        Some(Transcript::Runs(locators)) if locators.contains(&target.locator)
    );
    named
        && offer::chat(&target.locator, &held(s, window, execution))
            .is_ok_and(|chat| chat == target.chat)
}

/// The reader in window `window`'s dialogs, wherever it stands: how many
/// dialogs cover it, the reader, and whether it stands right over a Runs
/// detail.
fn stacked(s: &App, window: WindowId) -> Option<(usize, &Opened, bool)> {
    let held = s.windows.get(window);
    let dialogs = held
        .covered_dialogs
        .iter()
        .map(|(dialog, _)| dialog)
        .chain(held.dialog.iter());
    let mut under: Option<&Dialog> = None;
    let mut found = None;
    let mut count = 0;
    for dialog in dialogs {
        count += 1;
        if let Dialog::RunTranscript(opened) = dialog {
            let over_detail = matches!(under, Some(Dialog::RunDetail(_)));
            found = Some((count, &**opened, over_detail));
        }
        under = Some(dialog);
    }
    let (at, opened, over_detail) = found?;
    Some((count - at, opened, over_detail))
}

/// Closes the reader in window `window` and the `above` dialogs over it.
fn close_reader(s: &mut App, window: WindowId, above: usize) {
    for _ in 0..=above {
        s.close_dialog(window);
    }
}

/// Keeps the reader in the window whose frame this is with its detail, in
/// that window's poll. When the detail no longer shows the reader's
/// execution, both close, with any dialog over them, the keyboard goes to
/// the list's selection and the window's history forgets both. When the
/// reader no longer reads what it opened on ([`holds`]), it closes alone,
/// with any dialog over it, the keyboard goes to Open transcript (or to
/// the detail's title when nothing can be opened now), and history forgets
/// the run's reader. Otherwise, while the reader is on top and hasn't
/// reached the row of the run's first message, it looks for that row and
/// reads the chat further back while the message isn't held. Returns
/// whether the dialogs changed.
pub(crate) fn poll(s: &mut App, tx: &mut Tx) -> bool {
    let window = s.windows.id_of(tx.window_key());
    let Some((above, opened, over_detail)) = stacked(s, window) else {
        return false;
    };
    let pane = opened.pane;
    let execution = opened.target.execution.clone();
    let still = over_detail
        && runs_tab::window(s, window)
            .and_then(Window::detail)
            .is_some_and(|pages| *pages.key() == execution);
    if !still {
        close_reader(s, window, above);
        if run_detail::opened(s, window).is_some() {
            s.close_dialog(window);
        }
        tx.instant();
        run_detail::closed(s, pane, tx);
        run_detail::history::forget(s, window, &execution);
        return true;
    }
    if !holds(s, window, opened) {
        let run = opened.run();
        close_reader(s, window, above);
        tx.instant();
        let offered = run_detail::shown(s, window)
            .map(|shown| super::detail_offer(s, window, shown))
            .is_some_and(|offer| !matches!(offer, Offer::Nothing(_)));
        crate::ui::focus_when_shown(
            tx,
            if offered {
                OPEN_KEY
            } else {
                run_detail::TITLE_KEY
            },
        );
        run_detail::history::forget_run(s, window, &run);
        return true;
    }
    if above > 0 {
        return false;
    }
    if matches!(opened.found, Found::At(_)) {
        note_view(s, window, tx);
        return false;
    }
    let changed = search(s, window);
    if super::opened(s, window).is_some_and(|opened| matches!(opened.found, Found::At(_))) {
        land(s, window, tx);
    }
    changed
}

/// One step of the search of the reader on top of window `window` for the
/// row of its run's first message. Returns whether the reader changed.
fn search(s: &mut App, window: WindowId) -> bool {
    let Some(opened) = super::opened(s, window) else {
        return false;
    };
    let seen = proof(s, window, &opened.target.execution);
    // Only when the calls or the steps changed is the message worked out
    // again: then it is the one named now, or none.
    let renamed = (seen != opened.seen)
        .then(|| run_detail::shown(s, window))
        .flatten()
        .map(|execution| {
            offer::target(
                execution,
                &opened.target.locator,
                &held(s, window, execution),
            )
            .ok()
            .filter(|target| target.chat == opened.target.chat)
            .map(|target| (target.message, target.opening))
        })
        .filter(|named| {
            let named = named.as_ref().map(|(message, at)| (message.as_str(), *at));
            named != opened_at(opened)
        });
    let named = opened.named;
    let found = match &renamed {
        // The chat of a message named anew is read under its own subject,
        // whose rows are looked through from the next poll on.
        Some(Some(_)) => Found::Finding,
        Some(None) => Found::Missing,
        None if named => locate(s, window),
        None => Found::Missing,
    };
    let changed =
        renamed.is_some() || super::opened(s, window).is_some_and(|opened| opened.found != found);
    if let Some(Dialog::RunTranscript(held)) = &mut *s.windows.get_mut(window).dialog {
        held.seen = seen;
        if let Some(named) = renamed {
            held.named = named.is_some();
            if let Some((message, opening)) = named {
                // The chat is read under a subject that names the message
                // the reader goes to: a reader that has not found its row
                // yet goes to the one named now, under its own subject.
                if let Subject::Run { speaker, .. } = &held.subject {
                    let target = Target {
                        message,
                        opening,
                        ..held.target.clone()
                    };
                    held.subject =
                        super::subject(&target, speaker.agent.clone(), speaker.workload.clone());
                    held.target = target;
                }
            }
        }
        if changed {
            held.found = found;
        }
    }
    changed
}

/// The message the reader `opened` looks for and what it is to the run,
/// while what the window holds still names it.
fn opened_at(opened: &Opened) -> Option<(&str, Opening)> {
    let target = &opened.target;
    opened
        .named
        .then_some((target.message.as_str(), target.opening))
}

/// Where the message the run opens at stands in the chat of the reader on
/// top of window `window`. A part of the chat around it is read while the
/// message isn't held, however far back it is.
fn locate(s: &mut App, window: WindowId) -> Found {
    let Some(Dialog::RunTranscript(opened)) =
        &mut *Shown::quiet(&mut s.windows.get_mut(window).dialog)
    else {
        return Found::Missing;
    };
    let mut search = std::mem::take(&mut opened.search);
    let (chat, subject) = (opened.target.chat.clone(), opened.subject.clone());
    let (message, opening) = (opened.target.message.clone(), opened.target.opening);
    let may_open = match first_kind(s, &chat, &message) {
        Some(kind) => offer::opens_at(kind, opening),
        None => !s.data.holds_all_of(&chat),
    };
    if !may_open {
        return Found::Missing;
    }
    let at = going::listed::At {
        window,
        pane: PANE,
        subject: &subject,
        chat: &chat,
    };
    let target = going::Target::Message(message);
    let answer = going::listed::look(s, &at, &target, None, &mut search);
    if let Some(Dialog::RunTranscript(opened)) =
        &mut *Shown::quiet(&mut s.windows.get_mut(window).dialog)
    {
        opened.search = search;
    }
    match answer {
        // The line marking the run's start may stand over the input right before
        // the message, so what stands right above it has to be there first.
        Answer::Here(_) if !holds_above(s, window) => Found::Finding,
        Answer::Here(here) => Found::At(here.row),
        Answer::Looking | Answer::Following(_) => Found::Finding,
        Answer::NotThere(_) => Found::Missing,
    }
}

/// The kind of the first entry of message `message`, where that is held.
fn first_kind(s: &App, chat: &Key, message: &str) -> Option<Kind> {
    let held = s.data.held_chat_list(chat)?.held();
    let runs = held.runs(View::Full);
    let mut entries = runs.iter().flat_map(|run| &run.entries);
    let first = entries.find(|entry| entry.message.as_deref() == Some(message))?;
    Some(first.kind)
}

/// The messages around the one the run opens at, as the list has them.
fn around(s: &App, opened: &Opened) -> Option<Messages> {
    let held = s.data.held_chat_list(&opened.target.chat)?.held();
    let runs = held.runs(View::Full);
    let mut entries = runs.iter().flat_map(|run| &run.entries);
    let message = Some(opened.target.message.as_str());
    let first = entries.find(|entry| entry.message.as_deref() == message)?;
    let mut messages = Messages::default();
    messages.take(held, 1, Place::Around(&first.id));
    Some(messages)
}

/// Whether something stands above the message the run opens at, or nothing in the
/// chat does.
fn holds_above(s: &App, window: WindowId) -> bool {
    let Some(messages) = super::opened(s, window).and_then(|opened| around(s, opened)) else {
        return false;
    };
    let target = super::opened(s, window).map(|opened| opened.target.message.as_str());
    let first = messages
        .all()
        .first()
        .map(|first| first.message_id.as_str());
    // A read that fails is tried again by itself. The reader doesn't wait for it.
    let fails = super::opened(s, window)
        .and_then(|opened| s.data.held_chat_list(&opened.target.chat))
        .is_some_and(|follow| follow.trouble().is_some());
    first != target || messages.above() == Edge::Whole || fails
}

/// Settles the reader on top of window `window`, whose search has just
/// found the row of its run's first message: whether an input is paired
/// with that message, which step the steps beside the chat pick first,
/// and, when history kept this very run at this very message, the step
/// and the control the person had there.
fn land(s: &mut App, window: WindowId, tx: &mut Tx) {
    let Some(opened) = super::opened(s, window) else {
        return;
    };
    let Found::At(anchor) = &opened.found else {
        return;
    };
    let chat = opened.target.chat.clone();
    let held = around(s, opened);
    let held = held.as_ref().map_or(&[][..], Messages::all);
    let paired = hints::paired_input(held, &opened.target.message)
        .map(|input| input.message_id.clone())
        .filter(|input| together(s, window, opened, input, anchor));
    let restore = opened.restore.clone().unwrap_or_default();
    // The person can have picked a step anywhere in the chat, not only near the
    // run's start.
    let is_step = |id: &str| first_kind(s, &chat, id).is_some();
    let pick = restore.pick.filter(|id| is_step(id)).unwrap_or_else(|| {
        paired
            .clone()
            .unwrap_or_else(|| opened.target.message.clone())
    });
    s.windows
        .get_mut(window)
        .panes
        .step_log
        .pick(PANE, &chat, &pick);
    if let Some(Dialog::RunTranscript(held)) = &mut *s.windows.get_mut(window).dialog {
        held.paired = paired;
    }
    if let Some(focus) = restore.focus {
        crate::ui::focus_when_shown(tx, focus);
    }
}

/// Whether the rows of the reader `opened`, in window `window`, keep
/// input `input` with the row `anchor` of the run's first message: the
/// same row, or the row right before it.
fn together(s: &App, window: WindowId, opened: &Opened, input: &str, anchor: &str) -> bool {
    let Some(chat) = s.chat_of(window, PANE, &opened.subject) else {
        return false;
    };
    s.row_for(window, PANE, &opened.subject, input)
        .is_some_and(|row| chat.follows(&row, anchor))
}

/// Notes where the person is in the reader on top of window `window`,
/// which has found its run, for history to keep with it: the chat's top
/// row in sight, the step picked beside it and the control holding the
/// keyboard. Nothing drawn reads it, so noting it builds nothing again.
fn note_view(s: &App, window: WindowId, tx: &Tx) {
    let Some(opened) = super::opened(s, window) else {
        return;
    };
    let view = RunView {
        top: s
            .chat_of(window, PANE, &opened.subject)
            .and_then(|chat| chat.first_in_sight())
            .map(str::to_owned),
        pick: s
            .windows
            .get(window)
            .panes
            .step_log
            .picked(PANE, &opened.target.chat)
            .map(str::to_owned),
        focus: tx.focused().map(str::to_owned),
    };
    if *opened.view.borrow() != view {
        *opened.view.borrow_mut() = view;
    }
}
