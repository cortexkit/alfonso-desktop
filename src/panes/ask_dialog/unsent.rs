//! The person's questions about asks that Agent Coordination hasn't taken.
//! Each keeps its bubble at the end of its ask's thread, with one line under
//! it that says why and offers to send it now or to take it back into the
//! box (`alfonso_core::panes::ask_dialog::unsent`). One that certainly wasn't
//! taken for now goes again by itself while its ask is open, whether or not
//! a dialog shows it.
//!
//! What waits belongs to the app, not to a dialog
//! ([`super::State::sent_questions`]), so an ask opened again, in any window,
//! shows its question as it stands. The drafts file holds each one from
//! before its first request leaves, so a restart changes nothing for it.

use alfonso_core::drafts::Shared;
use alfonso_core::gate::Press;
use alfonso_core::panes::ask_dialog::unsent::{self as rules, Due};
use alfonso_core::panes::ask_dialog::{answer, composer};
use alfonso_core::wire::outbox::Tone;
use rune::{Cursor, El, LiveRegion, TextStyle, Tx, WakeKey, row, text};

use super::send;
use super::send::check::{self, Drawn, Kind};
use super::{ASKED, Dialog, Opened, OutgoingQuestion, QUESTION, draft_at, parts};
use crate::shared_clock;
use crate::shown::Shown;
use crate::source::reach::WritePlace;
use crate::state::{App, InWindow, WindowId};
use crate::ui::{REGULAR, pressable, scale};

/// Each window's one wake for the next waiting question's try. Any number no
/// other wake in the window uses.
const WAKE: WakeKey = WakeKey::new(0x4153_4b51_5741_4954);

/// The keys of the line under the bubble and its two buttons.
pub(super) const LINE: &str = "ask-unsent-line";
pub(super) const SEND: &str = "ask-unsent-send";
pub(super) const EDIT: &str = "ask-unsent-edit";

/// What a question would leave by: this app's connection, by its number,
/// and the link of the computer that holds the ask.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Route {
    connection: Option<u64>,
    place: WritePlace,
}

impl Route {
    /// The route of a question kept from before the app's start: none, so it
    /// goes at once when the app first has a link to send it by.
    fn none() -> Self {
        Self {
            connection: None,
            place: WritePlace::Here,
        }
    }

    pub(super) fn now(s: &App, ask: &str) -> Self {
        Self {
            // 0 stands for a connection that dropped.
            connection: s.data.sign_ins_transport_epoch.filter(|epoch| *epoch != 0),
            place: s.data.ask_place(ask),
        }
    }

    fn can_leave(&self) -> bool {
        match self.place {
            WritePlace::Here => self.connection.is_some(),
            WritePlace::Waiting(_) => false,
            WritePlace::Paired { .. } => true,
        }
    }
}

/// Takes back, at the app's start, the questions the drafts file kept. One
/// whose photo is gone from the disk can't go as the person sent it: its
/// words are the draft in the box then.
pub(super) fn restore(s: &mut App) {
    let state = Shown::quiet(&mut s.panes.ask_dialog);
    for (ask, saved) in Shown::peek(&s.drafts).questions() {
        let Some(rules::Restored {
            draft,
            later,
            length,
            send,
            state: stands,
        }) = saved.restored()
        else {
            alfonso_core::log_line!("asks: a photo of the question about {ask} is gone");
            continue;
        };
        state
            .drafts
            .insert(draft_at(ask, ASKED), Shared::new(later));
        state.sent_questions.insert(
            ask.clone(),
            OutgoingQuestion {
                draft,
                length,
                send,
                state: stands,
                route: Route::none(),
            },
        );
    }
}

/// Makes the drafts file hold every question that wasn't taken yet as it
/// stands now; the file saves a change at once.
fn keep(s: &mut App) {
    let state = Shown::peek(&s.panes.ask_dialog);
    let drafts = Shown::quiet(&mut s.drafts);
    let gone: Vec<String> = drafts
        .questions()
        .keys()
        .filter(|ask| !state.sent_questions.contains_key(*ask))
        .cloned()
        .collect();
    for ask in &gone {
        drafts.set_question(ask, None);
    }
    for ask in state.sent_questions.keys() {
        state.keep_question(drafts, ask);
    }
}

/// Before a request of the question about ask `ask` leaves: writes the file
/// with the question on its way, so that the app ending before the answer
/// leaves it as one that may have arrived. With nothing to leave by, no
/// request goes, and the file stays as it is.
pub(super) fn keep_before_it_leaves(s: &mut App, ask: &str) {
    if Route::now(s, ask).can_leave() {
        keep(s);
        // The press passed the input gate, or no script drives the window
        // whose poll let it go.
        Shown::quiet(&mut s.drafts).flush_pending(false);
    }
}

/// The computer that holds ask `ask` now, by fingerprint; none for this one.
pub(super) fn holder(s: &App, ask: &str) -> Option<String> {
    s.data.asks.computer_of(ask).flatten().map(str::to_owned)
}

/// The question about ask `ask` first sent at `at`, unless it was recorded
/// or taken back since.
fn question<'a>(s: &'a App, ask: &str, at: i64) -> Option<&'a OutgoingQuestion> {
    s.panes
        .ask_dialog
        .sent_questions
        .get(ask)
        .filter(|question| question.at() == Some(at))
}

/// Changes every dialog that shows ask `ask`, in any window, covered by
/// another dialog or not.
pub(super) fn each_dialog(s: &mut App, ask: &str, mut change: impl FnMut(&mut Opened)) {
    let shows = |dialog: &Dialog| matches!(dialog, Dialog::Ask(opened) if opened.id == ask);
    for window in s.windows.iter_mut() {
        // Looked at first: borrowing a dialog mutably is a write, which
        // builds every pane that reads it again.
        if window.dialog.as_ref().is_some_and(shows)
            && let Some(Dialog::Ask(opened)) = &mut *window.dialog
        {
            change(opened);
        }
        if window
            .covered_dialogs
            .iter()
            .any(|(dialog, _)| shows(dialog))
        {
            for (dialog, _) in window.covered_dialogs.iter_mut() {
                if let Dialog::Ask(opened) = dialog
                    && opened.id == ask
                {
                    change(opened);
                }
            }
        }
    }
}

/// Whether an answer or a dismissal of ask `ask` is on its way: a question
/// put off until now waits for it, since it may end the ask.
fn answer_on_its_way(s: &App, ask: &str) -> bool {
    send::with_notes::running(s, ask)
        || send::after_closing::out(s, ask)
        || s.windows.iter().any(|window| {
            window
                .dialog
                .iter()
                .chain(window.covered_dialogs.iter().map(|(dialog, _)| dialog))
                .any(|dialog| {
                    matches!(dialog, Dialog::Ask(opened) if opened.id == ask
                    && opened.exchange.sending
                    && !opened.exchange.sending_question)
                })
        })
}

/// Whether the thread of ask `ask` holds `question`: the person's entry with
/// its words and its time, after what the thread held when it first left.
pub(super) fn recorded(s: &App, ask: &str, question: &OutgoingQuestion) -> bool {
    let (words, at) = (answer::question_of(&question.send), question.at());
    let ask = s.model.asks.iter().find(|held| held.id == ask);
    ask.is_some_and(|ask| {
        ask.thread.iter().skip(question.length).any(|entry| {
            entry.who == "user" && Some(entry.at_ms) == at && Some(entry.text.as_str()) == words
        })
    })
}

/// At each frame: lets go of every question the thread holds by now or
/// whose ask ended, sends each that waited long enough, and wakes the window
/// for the next. A window a script drives sends and saves nothing. Returns
/// whether anything drawn changed.
pub(super) fn poll(s: &mut App, here: WindowId, tx: &mut Tx) -> bool {
    let mut changed = settle(s);
    if s.windows.get(here).gate.looks_only() || s.sample() {
        return changed;
    }
    let now = shared_clock::now(s, tx);
    // Again until nothing is due: a try that found no connection comes back
    // at once, and its next wait starts from now.
    let next = loop {
        let (due, next) = due(s, now.seconds());
        if due.is_empty() {
            break next;
        }
        for ask in due {
            // The line stays as it is through the try, so nothing drawn
            // changes and an idle window draws no frame for it.
            let state = Shown::quiet(&mut s.panes.ask_dialog);
            if let Some(question) = state.sent_questions.get_mut(&ask) {
                question.state.goes_by_itself();
            }
            send::question_leaves(s, &ask);
        }
        changed |= send::land_replies(s, here);
    };
    keep(s);
    tx.wake_at_key(WAKE, now.wake(next.unwrap_or(f64::INFINITY)));
    changed
}

/// Lets go of the questions no try is needed for any more. Returns whether
/// there were any.
fn settle(s: &mut App) -> bool {
    let mut done: Vec<(String, bool)> = Vec::new();
    for (ask, question) in &Shown::peek(&s.panes.ask_dialog).sent_questions {
        // The answer to a try on its way settles it.
        if question.state.trying() {
            continue;
        }
        if recorded(s, ask, question) {
            done.push((ask.clone(), true));
        } else if !s.model.asks.iter().any(|held| held.id == *ask)
            && over(s, ask, question.send.computer.as_deref())
        {
            done.push((ask.clone(), false));
        }
    }
    for (ask, recorded) in &done {
        if *recorded {
            let state = &mut s.panes.ask_dialog;
            state.sent_questions.remove(ask);
            state.save_field(&mut s.drafts, ask, ASKED);
        } else {
            // Its words and photos stay, for the ended ask to show.
            super::closed_draft::close(s, ask);
        }
    }
    !done.is_empty()
}

/// Whether ask `ask`, whose question is for `computer`, is known to have
/// ended. After a start this computer's list can be read before a paired
/// one's, so the ask is over only once its own computer's list is here, or
/// that computer is known not to be paired any more.
fn over(s: &App, ask: &str, computer: Option<&str>) -> bool {
    s.data.asks.over(ask)
        && computer.is_none_or(|computer| {
            s.data.asks.read_on(Some(computer))
                || (s.data.links.pairings_known()
                    && !s.data.links.paired_computers().contains(computer))
        })
}

/// The questions that go again by themselves at `now`, by ask, and when the
/// next one does.
fn due(s: &mut App, now: f64) -> (Vec<String>, Option<f64>) {
    let mut open: Vec<(String, bool)> = Vec::new();
    for (ask, question) in &Shown::peek(&s.panes.ask_dialog).sent_questions {
        let route = Route::now(s, ask);
        // Only to the computer the person sent it to, and only while the ask
        // is open there and no answer to it is on its way.
        if s.data.asks.computer_of(ask) == Some(question.send.computer.as_deref())
            && s.model.asks.iter().any(|held| held.id == *ask)
            && !answer_on_its_way(s, ask)
        {
            open.push((ask.clone(), route != question.route && route.can_leave()));
        }
    }
    let held = &mut Shown::quiet(&mut s.panes.ask_dialog).sent_questions;
    let (mut due, mut next) = (Vec::new(), None::<f64>);
    for (ask, link_is_back) in open {
        let Some(question) = held.get_mut(&ask) else {
            continue;
        };
        if link_is_back {
            question.state.go_now();
        }
        match question.state.due(now) {
            Due::Now => due.push(ask),
            Due::At(at) => next = Some(next.map_or(at, |next| next.min(at))),
            Due::Never => {}
        }
    }
    (due, next)
}

/// The person came back to a window: every question that waits goes at the
/// next frame.
pub(super) fn try_waiting_now(s: &mut App) {
    for question in Shown::quiet(&mut s.panes.ask_dialog)
        .sent_questions
        .values_mut()
    {
        question.state.go_now();
    }
}

/// A press on the line's first button, which sends the question about ask
/// `ask` first sent at `at` once more, as the same question.
fn send_now(s: &mut App, ask: &str, at: i64, tx: &mut Tx) {
    let press = s.press_kind(SEND, tx);
    let which = tx.window_key();
    if s.sample() || press == Press::Refused || !send::can_act(s, which) {
        return;
    }
    let Some(question) = question(s, ask, at).filter(|question| !question.state.trying()) else {
        return;
    };
    // A question that may have arrived on one computer isn't asked again on
    // another the ask moved to since.
    if !question.state.certainly_not_taken() && question.send.computer != holder(s, ask) {
        return;
    }
    let words = answer::question_of(&question.send).unwrap_or_default();
    let operation = send::bound(s, which, answer::asking(ask, words));
    let Some(pressed) = check::Pressed::of(s, which, Kind::QuestionAgain, &[], None) else {
        return;
    };
    let ask = ask.to_owned();
    #[cfg(test)]
    let recorded = operation.clone();
    check::perform(s, tx, pressed, press, operation, move |s, tx| {
        #[cfg(test)]
        {
            s.panes.ask_dialog.last_answer_operation = Some(recorded);
        }
        send::question_pressed_again(s, tx.window_key(), &ask);
    });
}

/// A press on Edit: the words, quotes and photos go back into the box, in
/// front of what it holds by now, and the bubble goes.
fn take_back(s: &mut App, ask: &str, at: i64, tx: &mut Tx) {
    if question(s, ask, at).is_none_or(|question| question.state.trying()) {
        return;
    }
    tx.instant();
    let state = &mut s.panes.ask_dialog;
    let Some(question) = state.sent_questions.remove(ask) else {
        return;
    };
    let written = state.composer(ask, ASKED).cloned().unwrap_or_default();
    let kept = state.kept.entry(draft_at(ask, ASKED)).or_default();
    kept.upload_computer = question.send.computer;
    kept.uploads = question
        .send
        .files
        .iter()
        .cloned()
        .zip(question.send.uploads)
        .collect();
    kept.staged.splice(0..0, question.send.files);
    state.edited(ask, ASKED);
    super::set_field(
        s,
        ask,
        ASKED,
        composer::restore_question(question.draft, written),
    );
    s.panes.ask_dialog.save_field(&mut s.drafts, ask, ASKED);
    super::photos::draw_again(s, ask, ASKED);
    each_dialog(s, ask, Opened::take_bubble_away);
    crate::ui::focus(tx, QUESTION);
}

/// The line under the bubble of the question about the ask open in
/// `opened`, once a try came back without it being taken.
pub(super) fn line(s: &InWindow, opened: &Opened) -> Option<El> {
    let ask = opened.id.as_str();
    let question = s.panes.ask_dialog.sent_questions.get(ask)?;
    let at = question.at()?;
    let computer = question.send.computer.as_deref();
    let computer = computer.map(|computer| send::shown_computer(s, computer));
    let line = question.state.line(computer.as_deref())?;
    let p = &s.palette;
    let words = text(line.words)
        .key(LINE)
        .font(TextStyle::new(parts::TIME_SIZE, REGULAR))
        .color(match line.tone {
            Tone::Danger => p.danger,
            _ => p.page_warning,
        })
        .wrap()
        .wrap_anywhere()
        .min_w(0.)
        .shrink()
        .live_region(LiveRegion::Polite);
    // While the computer that holds the ask can't be reached there is
    // nothing to send it to, nor a box to edit it in.
    let reachable = opened
        .write_at
        .as_ref()
        .is_none_or(|shown| s.data.ask_ready(ask, shown));
    let busy = question.state.trying_on_a_press();
    let drawn = Drawn::of(s, s.id(), Kind::QuestionAgain, &[], None);
    // The key around the buttons names the question and what they do. Rune
    // hands a pointer's release to whatever stands where the press began, so
    // a press begun on Try now must find nothing once a lost answer has
    // turned the button into Send again.
    let around = Drawn::parent(drawn.as_ref(), SEND);
    let button = |label: &'static str, key: &'static str, act: fn(&mut App, &str, i64, &mut Tx)| {
        let (ask, drawn) = (ask.to_owned(), drawn.clone());
        let control = row()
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
            .hover(p.sheet_2)
            .child(
                text(label)
                    .font(scale::LABEL)
                    .color(p.ink)
                    .nowrap()
                    .a11y_hidden(),
            );
        pressable(
            if busy { control.opacity(0.5) } else { control },
            move |s: &mut App, tx: &mut Tx| {
                if Drawn::still(
                    drawn.as_ref(),
                    s,
                    tx.window_key(),
                    (Kind::QuestionAgain, &[], None),
                ) {
                    act(s, &ask, at, tx)
                }
            },
        )
    };
    let buttons = reachable.then(|| {
        row()
            .key(around)
            .center_y()
            .child(button(line.send, SEND, send_now))
            .child(button(rules::EDIT, EDIT, take_back))
    });
    Some(
        row()
            .w_full()
            .min_w(0.)
            .flex_wrap()
            .justify_end()
            .center_y()
            .child(words)
            .children(buttons),
    )
}
