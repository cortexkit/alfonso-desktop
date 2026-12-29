//! The actions on a closed question, and the change to its new open revision.

use std::cell::RefCell;

use alfonso_core::gate::{Operation, Press};
use alfonso_core::model::{Ask, Closing};
use alfonso_core::panes::ask_dialog::{answer, reopen as words};
use alfonso_core::wire::ask_keep::Keep;
use alfonso_core::wire::ask_reopen::{Previous, Refused, Reopened};
use alfonso_core::wire::{Op, asks};
use rune::{Cursor, El, Key, KeyEvent, TextEdit, Tx};

use super::{Dialog, Opened, Read, keep};
use crate::dialog::{Foot, Weight, foot_action};
use crate::source::closed_questions::{Action, Reply, State, Target};
use crate::source::reach::WritePlace;
use crate::source::screen_reader::{self, Target as Check};
use crate::state::{App, InWindow, Which};

const OPEN: &str = "ask-open-again";
const PREVIOUS_TEXT: f32 = 12.;

#[derive(Clone, Debug, PartialEq, Eq)]
struct Buttons {
    target: Target,
    open: bool,
    park: bool,
}

#[derive(Default)]
pub(super) struct Step {
    drawn: RefCell<Option<Buttons>>,
    note_for: Option<Target>,
    sending: Option<Target>,
    refusal: Option<Refused>,
    pub(super) ack: Option<Box<Reopened>>,
}

fn buttons(s: &App, opened: &Opened, q: &Ask) -> Option<Buttons> {
    let closed = opened.closed.as_ref()?;
    if opened.reopen.sending.is_some()
        || matches!(&closed.read, Read::Landed(read) if matches!(**read, Ok(None)))
        || matches!(
            opened.reopen.refusal,
            Some(Refused::Blocked(_) | Refused::Missing | Refused::NotUser)
        )
        || q.recipient.is_some()
    {
        return None;
    }
    let revision = words::revision(&q.reopening)?;
    let place = s.data.write_place(&closed.agent);
    if matches!(place, WritePlace::Waiting(_))
        || opened
            .issuer_key
            .as_ref()
            .is_some_and(|key| key.issuer.as_deref() != place.computer())
        || s.data
            .asks
            .listed_on(place.computer(), &q.id)
            .is_some_and(|row| row.revision > revision)
    {
        return None;
    }
    let offers = |op| {
        place
            .computer()
            .is_none_or(|computer| s.data.offers_question_write(computer, op) == Some(true))
    };
    let (open, park) = (offers(Op::CoreAskReopen), offers(Op::CoreAskKeepForLater));
    (open || park).then_some(Buttons {
        target: Target {
            id: q.id.clone(),
            agent: closed.agent.clone(),
            place,
            revision,
        },
        open,
        park,
    })
}

pub(super) fn foot(s: &InWindow, opened: &Opened, q: &Ask, foot: &mut Foot) {
    let buttons = buttons(s, opened, q);
    if *opened.reopen.drawn.borrow() != buttons {
        *opened.reopen.drawn.borrow_mut() = buttons.clone();
    }
    if opened.keep.note.is_some() {
        foot.actions
            .extend(keep::note_actions(s, opened.reopen.sending.is_some()));
    } else if let Some(buttons) = buttons {
        if buttons.park {
            foot.actions.push(keep::keep_action(s));
        }
        if buttons.open {
            foot.actions
                .push(
                    foot_action(s, OPEN, words::OPEN_AGAIN, Weight::Plain).bind(|button| {
                        button
                            .help(words::OPEN_TIP)
                            .focusable(true)
                            .keyboard_focus_only()
                            .cursor(Cursor::Pointer)
                            .on_press(|s: &mut App, tx: &mut Tx| {
                                let press = s.press_kind(OPEN, tx);
                                open_again(s, press, tx);
                            })
                    }),
                );
        }
    }
}

pub(super) fn footer_note<'a>(opened: &'a Opened, q: &'a Ask) -> Option<&'a str> {
    if let Some(refusal) = &opened.reopen.refusal {
        words::refusal(refusal)
    } else {
        opened.closed.as_ref()?;
        q.reopening
            .blocked
            .as_deref()
            .map(|reason| words::blocked(Some(reason)))
    }
}

pub(super) fn previous_line(s: &InWindow, previous: &Previous) -> El {
    crate::ui::label(
        words::previous(previous, s.model.now),
        PREVIOUS_TEXT,
        crate::ui::REGULAR,
        s.palette.ink_3,
    )
    .key("ask-previous")
    .wrap_anywhere()
}

fn drawn(s: &App, window: impl Which, op: Op) -> Option<Target> {
    let Some(Dialog::Ask(opened)) = &*s.windows.get(window).dialog else {
        return None;
    };
    let painted = opened.reopen.drawn.borrow();
    let painted = painted.as_ref()?;
    let (q, closing, _, _) = super::shown(s, opened);
    if matches!(closing, None | Some(Closing::WithFonso))
        || buttons(s, opened, &q).as_ref() != Some(painted)
    {
        return None;
    }
    let offered = if op == Op::CoreAskReopen {
        painted.open
    } else {
        painted.park
    };
    offered.then(|| painted.target.clone())
}

pub(super) fn key(s: &mut App, event: &KeyEvent, tx: &mut Tx) -> bool {
    let Key::Text(letter) = &event.key else {
        return false;
    };
    match letter.as_str() {
        "o" if drawn(s, tx.window_key(), Op::CoreAskReopen).is_some() => {
            let press = super::send::key_press(s, OPEN, tx);
            open_again(s, press, tx);
            true
        }
        "k" => start_note(s, tx),
        _ => false,
    }
}

pub(super) fn start_note(s: &mut App, tx: &mut Tx) -> bool {
    let Some(target) = drawn(s, tx.window_key(), Op::CoreAskKeepForLater) else {
        return false;
    };
    if let Some(Dialog::Ask(opened)) = &mut *s.windows.get_mut(tx.window_key()).dialog
        && opened.keep.note.is_none()
    {
        opened.reopen.note_for = Some(target);
        opened.reopen.refusal = None;
        opened.keep.set_note(Some(TextEdit::new("")));
        crate::ui::focus_when_shown(tx, keep::NOTE);
    }
    true
}

fn open_again(s: &mut App, press: Press, tx: &mut Tx) {
    let Some(target) = drawn(s, tx.window_key(), Op::CoreAskReopen) else {
        return;
    };
    submit(s, tx, target, Action::Reopen, press);
}

pub(super) fn submit_note(s: &mut App, press: Press, tx: &mut Tx) -> bool {
    let Some(Dialog::Ask(opened)) = &*s.windows.get(tx.window_key()).dialog else {
        return false;
    };
    if opened.closed.is_none() {
        return false;
    }
    if let (Some(target), Some(note)) = (&opened.reopen.note_for, &opened.keep.note) {
        submit(
            s,
            tx,
            target.clone(),
            Action::Park(Keep::with_note(&note.text)),
            press,
        );
    }
    true
}

fn submit(s: &mut App, tx: &mut Tx, target: Target, action: Action, press: Press) {
    let (kind, summary, operation, note) = match &action {
        Action::Reopen => (
            OPEN,
            "Open the selected question again",
            Operation {
                kind: Op::CoreAskReopen.name(),
                target: target.id.clone(),
                choice: target.revision.to_string(),
            },
            None,
        ),
        Action::Park(keep) => (
            keep::KEEP_SEND,
            "Park the selected question for later",
            answer::keeping_at(&target.id, keep, Some(target.revision)),
            Some(keep.clone()),
        ),
    };
    let operation = target.place.operation(None, operation);
    let painted = target.clone();
    let guarded = target.clone();
    let op = action.op();
    screen_reader::perform(
        s,
        tx,
        kind,
        summary.into(),
        press,
        Check::new(
            move |s: &App, window| {
                if drawn(s, window, op).as_ref() != Some(&painted) {
                    return None;
                }
                let Some(Dialog::Ask(opened)) = &*s.windows.get(window).dialog else {
                    return None;
                };
                if opened
                    .keep
                    .note
                    .as_ref()
                    .map(|edit| Keep::with_note(&edit.text))
                    != note
                {
                    return None;
                }
                Some(operation.clone())
            },
            move |data, _| guarded.current(data),
        ),
        move |s, tx| {
            let sent = s.live.as_ref().is_some_and(|live| {
                live.change_closed_question(&mut s.data, target.clone(), action)
            });
            let live = !s.sample();
            if let Some(Dialog::Ask(opened)) = &mut *s.windows.get_mut(tx.window_key()).dialog {
                if sent {
                    opened.reopen.sending = Some(target);
                    opened.reopen.refusal = None;
                } else if live {
                    opened.reopen.refusal = Some(Refused::Unconfirmed);
                }
            }
        },
    );
}

fn land(opened: &mut Opened, reply: &Reply) -> bool {
    let Some(closed) = &mut opened.closed else {
        return false;
    };
    if opened.reopen.sending.as_ref() != Some(&reply.target) {
        return false;
    }
    match &reply.state {
        State::Acknowledged(ack) => opened.reopen.ack = Some(ack.clone()),
        State::Refused(why) => {
            opened.reopen.sending = None;
            opened.reopen.refusal = Some(why.clone());
            if matches!(
                why,
                Refused::Blocked(_) | Refused::Missing | Refused::NotUser
            ) {
                opened.keep.set_note(None);
            }
        }
        State::Readback {
            read,
            refusal,
            parked,
        } => {
            opened.reopen.sending = None;
            let confirmed = matches!(read, Ok(asks::Record::Open(row))
                if row.revision > reply.target.revision && (!parked || row.ask.kept.is_some()));
            if !confirmed {
                opened.reopen.refusal = Some(match (read, refusal) {
                    (_, Some(Refused::Revised)) => Refused::Revised,
                    (Ok(asks::Record::Missing), _) => Refused::Missing,
                    _ => Refused::Unconfirmed,
                });
            } else {
                opened.reopen.refusal = refusal.clone().filter(|why| *why == Refused::Revised);
            }
            if let Ok(asks::Record::Closed(record)) = read
                && record.0.id == reply.target.id
                && record
                    .0
                    .reopening
                    .revision
                    .is_some_and(|revision| revision >= reply.target.revision)
            {
                closed.read = Read::Landed(Box::new(Ok(Some((**record).clone()))));
            }
            if matches!(refusal, Some(Refused::Revised | Refused::Unconfirmed)) {
                opened.keep.set_note(None);
                opened.reopen.note_for = None;
            }
        }
    }
    true
}

fn closed_revision(opened: &Opened) -> Option<u64> {
    let closed = opened.closed.as_ref()?;
    if let Read::Landed(read) = &closed.read
        && let Ok(Some((ask, _))) = &**read
    {
        return ask.reopening.revision;
    }
    closed.row.revision
}

fn open_copy(s: &App, opened: &Opened) -> Option<Ask> {
    let closed = opened.closed.as_ref()?;
    let place = s.data.write_place(&closed.agent);
    let computer = place.computer();
    if s.data.asks.computer_of(&opened.id) != Some(computer)
        || opened
            .issuer_key
            .as_ref()
            .is_some_and(|key| key.issuer.as_deref() != computer)
    {
        return None;
    }
    let row = s.data.asks.listed_on(computer, &opened.id)?;
    let revision = closed_revision(opened).unwrap_or_default();
    if row.revision <= revision
        || (row.ask.reopening.previous.is_none()
            && row.ask.kept.is_none()
            && opened.reopen.ack.is_none())
    {
        return None;
    }
    s.model
        .asks
        .iter()
        .find(|ask| ask.id == opened.id && ask.agent == closed.agent)
        .cloned()
}

pub(super) fn poll(s: &mut App, tx: &mut Tx) -> bool {
    let mut changed = false;
    if !s.data.closed_changes.is_empty() {
        let replies = std::mem::take(&mut *s.data.closed_changes);
        for reply in &replies {
            for window in s.windows.iter_mut() {
                if let Some(Dialog::Ask(opened)) = window.dialog.as_mut() {
                    changed |= land(opened, reply);
                }
                for (dialog, _) in window.covered_dialogs.iter_mut() {
                    if let Dialog::Ask(opened) = dialog {
                        changed |= land(opened, reply);
                    }
                }
            }
        }
    }
    let mut ready = Vec::new();
    for window in s.windows.ids() {
        let held = s.windows.get(window);
        let mut check = |dialog: &Dialog, covered| {
            if let Dialog::Ask(opened) = dialog
                && let Some(ask) = open_copy(s, opened)
            {
                ready.push((
                    window,
                    covered,
                    ask,
                    opened
                        .reopen
                        .refusal
                        .as_ref()
                        .and_then(words::refusal)
                        .map(str::to_owned),
                ));
            }
        };
        if let Some(dialog) = held.dialog.as_ref() {
            check(dialog, None);
        }
        for (index, (dialog, _)) in held.covered_dialogs.iter().enumerate() {
            check(dialog, Some(index));
        }
    }
    for (window, covered, ask, refusal) in ready {
        let id = ask.id.clone();
        let at = s.data.ask_at(&id);
        let key = super::AskKey::at(&at.place, &id);
        let mut opened = Opened::new(&id, ask.clone(), None, s.panes.needs.seen_replies.get(&id));
        opened.write_at = Some(at);
        opened.issuer_key = Some(key);
        opened.stays = true;
        opened.exchange.failure = refusal;
        super::make_fields(&mut s.panes.ask_dialog, &s.drafts, &ask, &mut opened.picks);
        if ask.answer_photos {
            super::photos::restore(s, &id);
        }
        let dialog = Dialog::Ask(Box::new(opened));
        let held = s.windows.get_mut(window);
        if let Some(index) = covered {
            held.covered_dialogs[index].0 = dialog;
        } else {
            *held.dialog = Some(dialog);
            if window == s.windows.id_of(tx.window_key()) {
                crate::ui::focus_when_shown(tx, super::SURFACE);
            }
        }
        changed = true;
    }
    changed
}
