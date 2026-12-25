//! The status line under a chat message, the reason it couldn't be sent, and
//! the actions the person can take. Sharing these rules keeps the wording and
//! choices consistent wherever the message is shown.
//!
//! A message Occipital hasn't taken reads as the phone's outbox reads it,
//! in the words a room's posts use ([`crate::wire::unsent`]): one that waits
//! for Occipital says so after a moment and offers Try now; one refused for
//! a reason waiting won't change says it couldn't be sent and offers Edit
//! and Delete; one whose answer was lost says it may not have arrived and
//! offers Send again and Delete.

use super::{Promote, Promoted, SendState, Sent, released_words};
use crate::clock::Zone;
use crate::wire::transcript::{Key, ModelList, Transcript, computer_label};
use crate::wire::unsent::{
    COULDNT_BE_SENT, MAY_NOT_HAVE_ARRIVED, POSTS_TWICE, SENDING, TRY_NOW, waiting_line,
};

const SEND_AGAIN: &str = "Send again";

/// The status line of a message that waits until the list of AI models can
/// be used again.
const WAITING_FOR_MODEL_LIST: &str = "Waiting for the AI model list";

/// The status line of a message that waits until one of the model's
/// accounts can take it.
const WAITING_FOR_ACCOUNT: &str = "Waiting for an account";

/// The module a chat message goes to, as a waiting message's line names it.
const MESSAGES_MODULE: &str = "occipital";

/// The running turn a message sent to go after it waits for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Behind {
    /// The Alfonso whose turn it is.
    pub name: String,
    /// Whether "Send now" may move the message into that turn: the host
    /// still lists it as queued, and the chat lets this app put a message
    /// into a turn that is running.
    pub send_now: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choice {
    SendNow,
    /// Sends a message that waits for Occipital now, under its first id.
    TryNow,
    TryAgain,
    CallDoctor,
    Edit,
    Delete,
    Discard,
}

impl Choice {
    pub fn label(self) -> &'static str {
        match self {
            Self::SendNow => "Send now",
            Self::TryNow => TRY_NOW,
            Self::TryAgain => SEND_AGAIN,
            Self::CallDoctor => crate::doctor::CALL_DOCTOR,
            Self::Edit => "Edit",
            Self::Delete => "Delete",
            Self::Discard => "Discard",
        }
    }
}

impl Standing {
    /// Choices in the order the chat draws them and the keyboard reaches them.
    pub fn choices(&self) -> impl Iterator<Item = Choice> {
        [
            self.send_now.then_some(Choice::SendNow),
            self.try_now.then_some(Choice::TryNow),
            self.try_again.then_some(Choice::TryAgain),
            self.call_doctor.then_some(Choice::CallDoctor),
            self.edit.then_some(Choice::Edit),
            self.delete.then_some(Choice::Delete),
            self.discard.then_some(Choice::Discard),
        ]
        .into_iter()
        .flatten()
    }
}

/// How a message sent from this app stands, as the person is told it: the
/// status line under its bubble, and what they can do about it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Standing {
    /// The status line, which is also what a screen reader hears.
    pub line: String,
    pub tone: Tone,
    /// Why it couldn't be sent, on a line of its own, where there is a reason.
    pub reason: Option<String>,
    /// Try now, for a message that waits for Occipital.
    pub try_now: bool,
    /// Send again.
    pub try_again: bool,
    pub send_now: bool,
    pub call_doctor: bool,
    /// Edit, which brings the words and files back to the message box.
    pub edit: bool,
    /// Delete, which puts the message away; the name says it never went.
    pub delete: bool,
    /// Discard, which puts it away too; the name says it may have gone.
    pub discard: bool,
    /// On its way, so its bubble floats until the chat holds it.
    pub floats: bool,
    /// What a press on the status line itself does, where the message
    /// offers Try now or Send again: the same as that choice.
    pub press: Option<Choice>,
    /// What the status line's tooltip says, where it can be pressed.
    pub tip: Option<String>,
}

/// How the status reads: progress, uncertain arrival, temporary refusal, or failure.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Quiet,
    Warn,
    Temporary,
    Danger,
}

/// The computers a message's words can name.
pub struct Computers<'a, F> {
    /// Looks up the computer the Alfonso moved to, when it is known.
    pub moved_to: F,
    /// The name of the computer that serves the chat the message went to,
    /// when it is known.
    pub serving: Option<&'a str>,
}

/// Standing in the chat being shown, using its latest queue for the reason
/// an accepted message has not started yet.
pub fn standing_in_chat<'a>(
    sent: &Sent,
    chat: Option<(&Key, &Transcript)>,
    name: &'a str,
    computers: Computers<'a, impl FnOnce() -> Option<&'a str>>,
    clock: impl Fn(i64) -> String,
    read_at: (i64, impl FnOnce() -> i64),
    zone: Zone,
) -> Standing {
    let behind = chat.and_then(|(_, chat)| behind(sent, chat, name));
    let mut shown = stands(
        sent,
        behind.as_ref(),
        || Some(name),
        computers,
        clock,
        read_at,
        zone,
    );
    // Replace only ordinary accepted wording, never feedback for joining a
    // turn or a Send now press. The queue says nothing about either action.
    if sent.state == SendState::Taken
        && sent.promote == Promote::Not
        && !sent.into_turn
        && chat.is_some_and(|(key, chat)| {
            key.0 == sent.harness
                && key.1 == sent.session
                && chat.queued.iter().any(|entry| {
                    entry.client_message_id == sent.id && entry.waits_for_runner_restart()
                })
        })
    {
        shown.line = "The runner is restarting. Your message will start when it’s ready.".into();
    }
    shown
}

/// The words and choices for `sent`. `name` and `computer` are the Alfonso's
/// name and the computer it moved to, when known. The lookups run only if
/// those names appear in the status or reason line, so other bubbles need
/// not follow changes to the fleet or to where the Alfonso lives. `clock`
/// formats epoch milliseconds for the person reading the chat. `now` is when
/// they read it, in epoch milliseconds: a time on another day is given with
/// its day. `wall` is the exact time, read only for a wait or an offer that
/// ends at a given time.
///
/// Send again on a placement Occipital refused ([`Sent::placement_offer`])
/// is offered here whenever the message allows it; the caller leaves it out
/// when the chat the message went to is no longer where it goes.
pub fn standing<'a>(
    sent: &Sent,
    behind: Option<&Behind>,
    name: impl FnOnce() -> Option<&'a str>,
    computer: impl FnOnce() -> Option<&'a str>,
    clock: impl Fn(i64) -> String,
    read_at: (i64, impl FnOnce() -> i64),
    zone: Zone,
) -> Standing {
    let computers = Computers {
        moved_to: computer,
        serving: None,
    };
    stands(sent, behind, name, computers, clock, read_at, zone)
}

fn stands<'a>(
    sent: &Sent,
    behind: Option<&Behind>,
    name: impl FnOnce() -> Option<&'a str>,
    computers: Computers<'a, impl FnOnce() -> Option<&'a str>>,
    clock: impl Fn(i64) -> String,
    read_at: (i64, impl FnOnce() -> i64),
    zone: Zone,
) -> Standing {
    let Computers { moved_to, serving } = computers;
    let serving = computer_label(serving, sent.computer.is_some());
    let (now, wall) = read_at;
    let wall = std::cell::LazyCell::new(wall);
    // A wait the runner named for the model's accounts isn't over yet.
    let held_back = sent.waiting(|| *wall);
    let name = match sent.state {
        _ if sent.waits_on_move() => name(),
        SendState::Moving
        | SendState::Elsewhere
        | SendState::Archived
        | SendState::RunnerUnavailable => name(),
        _ => None,
    };
    let moving = || {
        let name = name.unwrap_or("This Fonso");
        format!("{name} is moving. Your message goes out once the move is done.")
    };
    // A message that could not be sent to any session has nothing to retry.
    let to_session = !sent.session.is_empty();
    // The app sends it again by itself, under its first id: on every try,
    // its own or the person's Try now, it reads as it did before the try.
    let resends = sent.waiting.is_some() && !sent.sending_after_move();
    let mut shown = Standing {
        line: String::new(),
        tone: Tone::Quiet,
        reason: couldnt_reason(sent, name, moved_to, now, zone),
        try_now: false,
        try_again: false,
        send_now: behind.is_some_and(|behind| offers_send_now(sent, behind)),
        call_doctor: offers_doctor(&sent.state),
        edit: false,
        delete: false,
        discard: false,
        floats: !sent.waits_on_move()
            && matches!(
                sent.state,
                SendState::Sending | SendState::Held | SendState::Taken
            ),
        press: None,
        tip: None,
    };
    let says = |shown: &mut Standing, line: String, tone: Tone| {
        shown.line = line;
        shown.tone = tone;
    };
    // Why a message wasn't taken, as its line gives it.
    let not_sent = |reason: &str| {
        let given_back = sent
            .model_list
            .and_then(|list: ModelList| list.given_back(serving));
        format!("Not sent: {}", given_back.as_deref().unwrap_or(reason))
    };
    let send_again_from = |reason: &str| {
        format!(
            "{}. {SEND_AGAIN} from {}",
            not_sent(reason).trim_end_matches('.'),
            clock(sent.not_before.unwrap_or_default())
        )
    };
    let keeps_trying = |end: i64| {
        format!(
            "The app keeps trying to send this message until {}.",
            clock(end)
        )
    };
    match &sent.state {
        SendState::Sending if sent.sending_after_move() => {
            says(&mut shown, moving(), Tone::Temporary);
        }
        SendState::Sending | SendState::TryLater(_) if resends => match (&sent.state, sent.waits())
        {
            // It reads as on its way until it has waited a moment: a
            // module that restarts is often back sooner.
            (_, None) => {
                says(&mut shown, SENDING.into(), Tone::Quiet);
                shown.floats = true;
            }
            // The list of AI models can't be used. Try now stays away only
            // while a time the runner named holds.
            (_, Some(_))
                if let Some(why) = sent.model_list.and_then(|list| list.waiting(serving))
                    && let Some((_, end)) = sent.keeps_trying() =>
            {
                says(&mut shown, WAITING_FOR_MODEL_LIST.into(), Tone::Temporary);
                shown.reason = Some(format!("{why} {}", keeps_trying(end)));
                shown.delete = true;
                if !held_back {
                    offer_try_now(&mut shown);
                }
            }
            // The runner named a wait for the model's accounts, which the
            // app keeps before it sends the message again.
            (SendState::TryLater(reason), Some(_))
                if held_back && !sent.ends_before_its_next_try() =>
            {
                says(&mut shown, send_again_from(reason), Tone::Temporary);
                shown.delete = true;
            }
            (_, Some(unreachable)) => {
                let line = if sent.waits_for_account() {
                    WAITING_FOR_ACCOUNT.into()
                } else {
                    waiting_line(MESSAGES_MODULE, unreachable)
                };
                says(&mut shown, line, Tone::Temporary);
                // What follows a semicolon says when Send again helps, and a
                // message that goes again by itself offers none.
                shown.reason = sent.keeps_trying().map(|(reason, end)| {
                    let why = reason.split("; ").next().unwrap_or(reason);
                    format!("{} {}", sentence(why), keeps_trying(end))
                });
                shown.delete = true;
                if !held_back {
                    offer_try_now(&mut shown);
                }
            }
        },
        SendState::Sending | SendState::Held => says(&mut shown, SENDING.into(), Tone::Quiet),
        // Taken, it waits for the running turn to end, joins it at its
        // next step, or starts a turn of its own. "Send now" moves a waiting
        // one into the turn.
        SendState::Taken => {
            let (line, tone) = match (&sent.promote, behind) {
                (Promote::Moving(_), _) => ("Moving into this turn\u{2026}".into(), Tone::Quiet),
                (Promote::Done(Promoted::Promoted), _) => {
                    ("Adding to this turn".into(), Tone::Quiet)
                }
                // The turn ended first, so it already started or joined one.
                (Promote::Done(Promoted::Delivered | Promoted::NotQueued), _) => {
                    (format!("Sent \u{b7} {}", clock(sent.at)), Tone::Quiet)
                }
                (Promote::Done(Promoted::NoActiveRun), _) => (
                    "Queued: sends when the next turn starts".into(),
                    Tone::Quiet,
                ),
                (Promote::Failed { reason, .. }, Some(_)) => {
                    (format!("Not moved: {reason}"), Tone::Danger)
                }
                (_, Some(behind)) => (
                    format!("Queued: sends when {} finishes this turn", behind.name),
                    Tone::Quiet,
                ),
                (_, None) if sent.into_turn => ("Adding to this turn".into(), Tone::Quiet),
                (_, None) => (format!("Sent \u{b7} {}", clock(sent.at)), Tone::Quiet),
            };
            says(&mut shown, line, tone);
        }
        // A send over for good under its id, such as one the runner turned
        // away when its turn came: the person sends it again, as a new
        // message, and Send again stays hidden until the time given with a
        // temporary refusal.
        SendState::TryLater(reason) if held_back => {
            says(&mut shown, send_again_from(reason), Tone::Temporary);
            shown.discard = true;
        }
        SendState::TryLater(reason) => {
            says(&mut shown, not_sent(reason), Tone::Temporary);
            shown.try_again = to_session;
            shown.discard = true;
        }
        SendState::NotSent(reason) if sent.renew => {
            says(&mut shown, format!("Not sent: {reason}"), Tone::Danger);
            shown.try_again = to_session;
            shown.discard = true;
        }
        // Refused, or never left, for a reason waiting won't change: the
        // same message would be refused again. A placement refused because
        // the computer couldn't write in the folder can go through once its
        // settings change, with the same upload, while Occipital holds it.
        SendState::NotSent(reason) => {
            says(&mut shown, COULDNT_BE_SENT.into(), Tone::Danger);
            // The app's own words for a placement refusal, which name the
            // computer as it is called, are shown exactly as made.
            shown.reason = Some(match sent.placement_refusal() {
                Some(_) => reason.clone(),
                None => sentence(reason),
            });
            shown.try_again = to_session
                && sent.placement_refusal().is_some()
                && sent.placement_offer(*wall).is_some();
            shown.edit = true;
            shown.delete = true;
        }
        SendState::TooManyFiles(reason) => {
            says(&mut shown, format!("Not sent: {reason}"), Tone::Danger);
        }
        // Its answer was lost, or the app closed while it was on its way.
        // Sending it again is the person's call, under its first id.
        SendState::Unknown(_) => {
            says(&mut shown, MAY_NOT_HAVE_ARRIVED.into(), Tone::Warn);
            shown.reason = Some(POSTS_TWICE.into());
            shown.try_again = to_session;
            shown.delete = true;
            if to_session {
                shown.press = Some(Choice::TryAgain);
                shown.tip = Some(POSTS_TWICE.into());
            }
        }
        // The runner handed it on and can't say it ran. It offers no Send
        // again: the agent may already have it, and a repeat could run it
        // twice. Delete only puts the bubble away.
        SendState::Unconfirmed => {
            says(&mut shown, MAY_NOT_HAVE_ARRIVED.into(), Tone::Warn);
            shown.delete = true;
        }
        SendState::DeferredByMove => {
            says(&mut shown, moving(), Tone::Temporary);
            shown.edit = true;
            shown.delete = true;
        }
        SendState::Moving => {
            says(&mut shown, COULDNT_BE_SENT.into(), Tone::Danger);
            shown.try_again = to_session;
            shown.edit = true;
            shown.delete = true;
        }
        // A chat that is ending takes no new message, so one sent to it
        // can't go again either.
        SendState::HostRefused(_)
        | SendState::Elsewhere
        | SendState::Archived
        | SendState::Released(_) => {
            says(&mut shown, COULDNT_BE_SENT.into(), Tone::Danger);
            shown.edit = true;
            shown.delete = true;
        }
        SendState::RunnerUnavailable => {
            let line = format!("Didn\u{2019}t reach {}", name.unwrap_or("this Fonso"));
            says(&mut shown, line, Tone::Danger);
            shown.try_again = to_session;
            shown.edit = true;
            shown.delete = true;
        }
        // A page that knows how the program stands says more, and offers to
        // install it.
        SendState::NeedsProgram(_) => {
            says(&mut shown, COULDNT_BE_SENT.into(), Tone::Danger);
            shown.try_again = to_session;
            shown.edit = true;
            shown.delete = true;
        }
    }
    shown
}

/// Offers Try now beside the status line and on the line itself.
fn offer_try_now(shown: &mut Standing) {
    shown.try_now = true;
    shown.press = Some(Choice::TryNow);
    shown.tip = Some(TRY_NOW.into());
}

/// A reason given as a fragment, such as "this Alfonso is paused", as a
/// sentence of its own: with a capital and a full stop.
fn sentence(reason: &str) -> String {
    let reason = reason.trim();
    let mut chars = reason.chars();
    let Some(first) = chars.next() else {
        return String::new();
    };
    let mut words: String = first.to_uppercase().chain(chars).collect();
    if !words.ends_with(['.', '!', '?', '\u{2026}']) {
        words.push('.');
    }
    words
}

/// A final refusal can be investigated even when the reply lacks the details
/// to pass to the doctor. A message that never reached a runner is not a refusal.
pub fn offers_doctor(state: &SendState) -> bool {
    match state {
        SendState::HostRefused(_) => true,
        SendState::Sending
        | SendState::Held
        | SendState::Taken
        | SendState::NotSent(_)
        | SendState::TryLater(_)
        | SendState::TooManyFiles(_)
        | SendState::Unknown(_)
        | SendState::Moving
        | SendState::DeferredByMove
        | SendState::Elsewhere
        | SendState::Archived
        | SendState::Released(_)
        | SendState::Unconfirmed => false,
        SendState::RunnerUnavailable | SendState::NeedsProgram(_) => false,
    }
}

/// Whether "Send now" is offered on `sent`, waiting behind `behind`: the
/// chat allows it and no earlier press settled it.
pub fn offers_send_now(sent: &Sent, behind: &Behind) -> bool {
    behind.send_now
        && sent.state != SendState::Held
        && match &sent.promote {
            Promote::Not => true,
            Promote::Failed { again, .. } => *again,
            Promote::Moving(_) | Promote::Done(_) => false,
        }
}

/// A message the host took to go after the running turn waits for it. Only
/// messages the chat still lists as movable can be sent into that turn.
pub fn behind(sent: &Sent, chat: &Transcript, name: &str) -> Option<Behind> {
    (!sent.steer && sent.state == SendState::Taken && chat.in_turn()).then(|| Behind {
        name: name.to_owned(),
        send_now: chat.promotable_ids().any(|id| id == sent.id),
    })
}

fn couldnt_reason<'a>(
    sent: &Sent,
    name: Option<&str>,
    computer: impl FnOnce() -> Option<&'a str>,
    now: i64,
    zone: Zone,
) -> Option<String> {
    let name = name.unwrap_or("This Fonso");
    match &sent.state {
        SendState::HostRefused(reason) => reason.clone(),
        SendState::NeedsProgram(needs) => Some(needs.reason.clone().unwrap_or_else(|| {
            if needs.broken {
                "The program this chat runs in doesn’t work with CortexKit.".into()
            } else {
                "The program this chat runs in isn’t installed.".into()
            }
        })),
        SendState::Archived => Some(crate::wire::transcript::archived_words(name)),
        SendState::Moving => Some(format!(
            "{name} is moving to another computer. {SEND_AGAIN} once the move finishes."
        )),
        SendState::RunnerUnavailable => Some(format!(
            "{name} was restarting and didn\u{2019}t come back in time."
        )),
        // The link is not ready, or the host turned the message away
        // because it no longer holds the chat.
        SendState::Elsewhere => {
            let computer = computer().unwrap_or("another computer");
            Some(format!(
                "{name} moved to {computer}. This app can\u{2019}t send there yet."
            ))
        }
        SendState::Released(delete_after) => Some(released_words(*delete_after, now, zone)),
        _ => None,
    }
}

#[cfg(test)]
mod restart_wait_tests;

#[cfg(test)]
mod tests {
    use super::*;

    fn shown(line: &str, tone: Tone) -> Standing {
        Standing {
            line: line.into(),
            tone,
            reason: None,
            try_now: false,
            try_again: false,
            send_now: false,
            call_doctor: false,
            edit: false,
            delete: false,
            discard: false,
            floats: false,
            press: None,
            tip: None,
        }
    }

    /// What each state reads as and offers. A message refused for a reason
    /// waiting won't change couldn't be sent, and is edited or deleted; one
    /// whose answer was lost may not have arrived, and is sent again only
    /// by the person, from its line or its button.
    #[test]
    fn standing_for_each_send_state() {
        use Tone::{Danger, Quiet, Warn};

        let cases = [
            (
                SendState::Sending,
                Standing {
                    floats: true,
                    ..shown("Sending\u{2026}", Quiet)
                },
            ),
            (
                SendState::Taken,
                Standing {
                    floats: true,
                    ..shown("Sent \u{b7} 9:41", Quiet)
                },
            ),
            (
                SendState::NotSent("this Fonso is paused".into()),
                Standing {
                    reason: Some("This Fonso is paused.".into()),
                    edit: true,
                    delete: true,
                    ..shown("Couldn\u{2019}t be sent", Danger)
                },
            ),
            (
                SendState::TooManyFiles("too many files".into()),
                shown("Not sent: too many files", Danger),
            ),
            (
                SendState::Unknown("no answer came back".into()),
                Standing {
                    reason: Some(POSTS_TWICE.into()),
                    try_again: true,
                    delete: true,
                    press: Some(Choice::TryAgain),
                    tip: Some(POSTS_TWICE.into()),
                    ..shown("May not have arrived", Warn)
                },
            ),
            (
                SendState::Unconfirmed,
                Standing {
                    delete: true,
                    ..shown("May not have arrived", Warn)
                },
            ),
            (
                SendState::HostRefused(Some("The session is closed.".into())),
                Standing {
                    reason: Some("The session is closed.".into()),
                    call_doctor: true,
                    edit: true,
                    delete: true,
                    ..shown("Couldn\u{2019}t be sent", Danger)
                },
            ),
            (
                SendState::HostRefused(None),
                Standing {
                    call_doctor: true,
                    edit: true,
                    delete: true,
                    ..shown("Couldn\u{2019}t be sent", Danger)
                },
            ),
            (
                SendState::DeferredByMove,
                Standing {
                    edit: true,
                    delete: true,
                    ..shown(
                        "Abel is moving. Your message goes out once the move is done.",
                        Tone::Temporary,
                    )
                },
            ),
            (
                SendState::Elsewhere,
                Standing {
                    reason: Some(
                        "Abel moved to Studio. This app can\u{2019}t send there yet.".into(),
                    ),
                    edit: true,
                    delete: true,
                    ..shown("Couldn\u{2019}t be sent", Danger)
                },
            ),
        ];
        for (state, expected) in cases {
            let mut sent = Sent::for_test("Look at the doc", state);
            sent.at = 42;
            let result = standing(
                &sent,
                None,
                || Some("Abel"),
                || Some("Studio"),
                |at| {
                    assert_eq!(at, 42);
                    "9:41".into()
                },
                (0, || 0),
                crate::clock::Zone::Local,
            );
            assert_eq!(result, expected, "{:?}", sent.state);
        }
    }

    /// The choices each state offers, in order. A send over for good under
    /// its id, such as one the runner turned away at its turn, still offers
    /// Send again as a new message, and Discard.
    #[test]
    fn standing_choices_for_every_send_state() {
        use Choice::{CallDoctor, Delete, Discard, Edit, TryAgain};

        fn expected(state: &SendState) -> &'static [Choice] {
            match state {
                SendState::Sending
                | SendState::Held
                | SendState::Taken
                | SendState::TooManyFiles(_) => &[],
                SendState::NotSent(_) => &[Edit, Delete],
                SendState::TryLater(_) => &[TryAgain, Discard],
                SendState::Unknown(_) => &[TryAgain, Delete],
                SendState::Unconfirmed => &[Delete],
                SendState::HostRefused(_) => &[CallDoctor, Edit, Delete],
                SendState::Moving | SendState::RunnerUnavailable | SendState::NeedsProgram(_) => {
                    &[TryAgain, Edit, Delete]
                }
                SendState::DeferredByMove
                | SendState::Elsewhere
                | SendState::Archived
                | SendState::Released(_) => &[Edit, Delete],
            }
        }

        for state in [
            SendState::Sending,
            SendState::Held,
            SendState::Taken,
            SendState::NotSent("no link".into()),
            SendState::TryLater("busy".into()),
            SendState::TooManyFiles("too many files".into()),
            SendState::Unknown("lost reply".into()),
            SendState::Unconfirmed,
            SendState::HostRefused(None),
            SendState::Moving,
            SendState::DeferredByMove,
            SendState::RunnerUnavailable,
            SendState::NeedsProgram(crate::wire::outbox::NeedsProgram {
                broken: false,
                reason: None,
            }),
            SendState::Elsewhere,
            SendState::Released(None),
        ] {
            let want = expected(&state);
            let sent = Sent::for_test("Look at the doc", state);
            let got = standing(
                &sent,
                None,
                || None,
                || None,
                |_| "9:41".into(),
                (0, || 0),
                Zone::Local,
            )
            .choices()
            .collect::<Vec<_>>();
            assert_eq!(got, want, "{:?}", sent.state);
        }
    }

    /// A chat that is ending took no message: the words and files come back
    /// to edit or delete, nothing sends again, and the reason names when the
    /// chat is deleted, with its day when that isn't the day of reading.
    #[test]
    fn standing_of_a_message_sent_to_an_ending_chat() {
        const DAY: i64 = 24 * 60 * 60 * 1000;
        let at = 1_799_000_000_000;
        let mut sent = Sent::for_test("Look at the doc", SendState::Released(Some(at)));
        let no_name = || -> Option<&str> { panic!("no name in these lines") };
        let no_clock = |_| -> String { panic!("no time in the status line") };
        let shown_at = |sent: &Sent, now| {
            standing(
                sent,
                None,
                no_name,
                no_name,
                no_clock,
                (now, || now),
                crate::clock::Zone::Local,
            )
        };

        let today = shown_at(&sent, at - 60_000);
        assert_eq!(
            today,
            Standing {
                reason: Some(released_words(
                    Some(at),
                    at - 60_000,
                    crate::clock::Zone::Local
                )),
                edit: true,
                delete: true,
                ..shown("Couldn\u{2019}t be sent", Tone::Danger)
            }
        );
        let later = shown_at(&sent, at - 3 * DAY).reason.unwrap();
        assert_ne!(today.reason.as_deref(), Some(later.as_str()));
        assert!(
            later.starts_with("This chat is ending. It takes no new messages and is deleted at ")
        );

        sent.state = SendState::Released(None);
        assert_eq!(
            shown_at(&sent, at).reason.as_deref(),
            Some("This chat is ending. It takes no new messages.")
        );
    }

    #[test]
    fn standing_accounts_wait_and_empty_session() {
        let mut sent = Sent::for_test(
            "Look at the doc",
            SendState::TryLater("accounts busy".into()),
        );
        sent.not_before = Some(i64::MAX);
        let result = standing(
            &sent,
            None,
            || None,
            || None,
            |at| {
                assert_eq!(at, i64::MAX);
                "10:16".into()
            },
            (0, || 0),
            crate::clock::Zone::Local,
        );
        assert_eq!(
            result,
            Standing {
                discard: true,
                ..shown(
                    "Not sent: accounts busy. Send again from 10:16",
                    Tone::Temporary
                )
            }
        );

        sent.not_before = Some(0);
        let result = standing(
            &sent,
            None,
            || None,
            || None,
            |_| panic!("the wait is over"),
            (0, || 0),
            crate::clock::Zone::Local,
        );
        let expired = Standing {
            try_again: true,
            discard: true,
            ..shown("Not sent: accounts busy", Tone::Temporary)
        };
        assert_eq!(result, expired);

        sent.session.clear();
        let result = standing(
            &sent,
            None,
            || None,
            || None,
            |_| panic!("the wait is over"),
            (0, || 0),
            crate::clock::Zone::Local,
        );
        assert_eq!(
            result,
            Standing {
                try_again: false,
                ..expired
            }
        );
    }

    #[test]
    fn standing_names_missing_from_the_fleet_or_placement() {
        let mut sent = Sent::for_test("Look at the doc", SendState::DeferredByMove);
        let no_clock = |_| -> String { panic!("no time in the line") };
        let result = standing(
            &sent,
            None,
            || None,
            || panic!("still on this computer"),
            no_clock,
            (0, || 0),
            crate::clock::Zone::Local,
        );
        assert_eq!(
            result.line,
            "This Fonso is moving. Your message goes out once the move is done."
        );

        sent.state = SendState::Elsewhere;
        let result = standing(
            &sent,
            None,
            || None,
            || Some("Studio"),
            no_clock,
            (0, || 0),
            crate::clock::Zone::Local,
        );
        assert_eq!(
            result.reason.as_deref(),
            Some("This Fonso moved to Studio. This app can\u{2019}t send there yet.")
        );
        let result = standing(
            &sent,
            None,
            || Some("Abel"),
            || None,
            no_clock,
            (0, || 0),
            crate::clock::Zone::Local,
        );
        assert_eq!(
            result.reason.as_deref(),
            Some("Abel moved to another computer. This app can\u{2019}t send there yet.")
        );
    }

    #[test]
    fn standing_for_each_promote_case_with_and_without_a_running_turn() {
        use Tone::{Danger, Quiet};

        let queued = "Queued: sends when Abel finishes this turn";
        let adding = "Adding to this turn";
        let sent_at = "Sent \u{b7} 9:41";
        let moving = "Moving into this turn\u{2026}";
        let next = "Queued: sends when the next turn starts";
        let failed = |again| Promote::Failed {
            reason: "no answer came back".into(),
            request: None,
            again,
        };
        let not_moved = "Not moved: no answer came back";
        let cases = [
            (Promote::Not, (queued, Quiet, true), [sent_at, adding]),
            (
                Promote::Moving("press-1".into()),
                (moving, Quiet, false),
                [moving, moving],
            ),
            (
                Promote::Done(Promoted::Promoted),
                (adding, Quiet, false),
                [adding, adding],
            ),
            (
                Promote::Done(Promoted::Delivered),
                (sent_at, Quiet, false),
                [sent_at, sent_at],
            ),
            (
                Promote::Done(Promoted::NoActiveRun),
                (next, Quiet, false),
                [next, next],
            ),
            (
                Promote::Done(Promoted::NotQueued),
                (sent_at, Quiet, false),
                [sent_at, sent_at],
            ),
            (failed(true), (not_moved, Danger, true), [sent_at, adding]),
            (failed(false), (not_moved, Danger, false), [sent_at, adding]),
        ];
        let clock = |at| {
            assert_eq!(at, 42);
            "9:41".into()
        };
        let no_name = || -> Option<&'static str> { panic!("no reason line") };
        for (promote, (line, tone, offered), without_turn) in cases {
            let mut sent = Sent::for_test("Look at the doc", SendState::Taken);
            sent.at = 42;
            sent.promote = promote;
            for allowed in [true, false] {
                let behind = Behind {
                    name: "Abel".into(),
                    send_now: allowed,
                };
                assert_eq!(
                    standing(
                        &sent,
                        Some(&behind),
                        no_name,
                        no_name,
                        clock,
                        (0, || 0),
                        crate::clock::Zone::Local
                    ),
                    Standing {
                        send_now: allowed && offered,
                        floats: true,
                        ..shown(line, tone)
                    },
                    "{:?}, waiting behind a turn with Send now allowed: {allowed}",
                    sent.promote
                );
            }
            for (into_turn, line) in [false, true].into_iter().zip(without_turn) {
                sent.into_turn = into_turn;
                assert_eq!(
                    standing(
                        &sent,
                        None,
                        no_name,
                        no_name,
                        clock,
                        (0, || 0),
                        crate::clock::Zone::Local
                    ),
                    Standing {
                        floats: true,
                        ..shown(line, Quiet)
                    },
                    "{:?}, nothing to wait behind with into_turn: {into_turn}",
                    sent.promote
                );
            }
        }
    }

    #[test]
    fn standing_waits_only_when_taken_to_go_after_a_running_turn() {
        use crate::wire::residence::Activity;
        use crate::wire::transcript::{Key, QueuedSend, Readable, Sender, Transcripts, Update};

        let mut transcripts = Transcripts::default();
        let key: Key = ("opencode".into(), "ses_a".into());
        transcripts.apply_test(&key, Update::Readable(Readable::Ready));
        transcripts.apply_test(
            &key,
            Update::Sender(Sender {
                modes: vec!["steer".into()],
                promote: true,
                ..Sender::default()
            }),
        );
        for (activity, listed, queued_choice) in [
            (Activity::Idle, false, None),
            (Activity::Idle, true, None),
            (Activity::Busy, false, Some(false)),
            (Activity::Busy, true, Some(true)),
        ] {
            transcripts.apply_test(&key, Update::Activity(activity.clone()));
            transcripts.apply_test(
                &key,
                Update::Queued(vec![QueuedSend {
                    client_message_id: if listed { "client-1" } else { "another-send" }.into(),
                    state: "queued".into(),
                    held: None,
                    awaits: None,
                    reason: None,
                    ended_at_ms: None,
                    runner_code: None,
                    retry_after_ms: None,
                    cause: None,
                }]),
            );
            let chat = transcripts.of(&key).unwrap();
            for (steer, state, expected) in [
                (false, SendState::Taken, queued_choice),
                (true, SendState::Taken, None),
                (false, SendState::Sending, None),
                (true, SendState::Sending, None),
            ] {
                let mut sent = Sent::for_test("Look at the doc", state);
                sent.steer = steer;
                assert_eq!(
                    behind(&sent, chat, "Abel"),
                    expected.map(|send_now| Behind {
                        name: "Abel".into(),
                        send_now,
                    }),
                    "{:?}, steer: {steer}, {activity:?}, listed: {listed}",
                    sent.state
                );
            }
        }
    }
}
