//! The automatic updates switch is shared by every Settings window, and its
//! state by the whole app: one change in flight at a time, based on the value
//! shown, and only an inventory read sent after a change's answer permits the
//! next. Closing the page does not cancel a sent change. A change that may
//! not have been saved is never sent again on its own: the person presses
//! again once that read has come back, and the press sends a new request
//! under a new key.

use super::{App, Event, Held, Shown, can_write, local, write};
use alfonso_core::panes::catalog::update::auto_updates::{AttemptId, Command, ReadDemand, Token};
use alfonso_core::panes::catalog::update::automatic::feedback;
use alfonso_core::wire::outbox;
use alfonso_core::wire::projects::automatic::Answer;

/// The value that may be shown and changed now, against this computer's
/// connection as it stands. None while the setting is unavailable.
pub(crate) fn token(s: &App) -> Option<Token> {
    let held = &*s.data.cloud_catalog;
    held.auto_updates.token(&held.local.route_facts()?)
}

/// Whether the switch is drawn on, and the serial that names it, whether or
/// not it can be changed now. While the link is new or a read failed it is
/// drawn as it last was, and a press on it does nothing.
pub(crate) fn drawn(s: &App) -> Option<(bool, u64)> {
    let switch = &s.data.cloud_catalog.auto_updates;
    Some((switch.drawn()?.on(), switch.serial()))
}

/// A picture has no connection to read from. Set the value and optional answer
/// to paint, without installing a route that could be used to change it.
pub(in crate::source::catalog_reads) fn stand_in_value(
    held: &mut Held,
    setting: &alfonso_core::wire::projects::automatic::Setting,
    answer: Option<Answer>,
) {
    use alfonso_core::panes::catalog::update::auto_updates::{NoticeSerial, RouteFacts};
    let route = RouteFacts {
        connection: 1,
        epoch: 1,
        service: None,
        notice_pending: false,
        notices: NoticeSerial { visit: 1, seen: 0 },
    };
    let issue = held.auto_updates.issue();
    held.auto_updates.accepted(issue, &route, Some(setting));
    held.switch_note = answer.and_then(|answer| {
        feedback(&answer, None).map(|text| Feedback {
            generation: held.discovery.generation(),
            text,
            cannot_ask: false,
        })
    });
}

/// What stands in the switch's place while a change is out, or while the
/// read sent after its answer has not come back.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Waiting {
    /// The change is out, or it was recorded and the read will show its
    /// value.
    Saving,
    /// The answer left the value unknown: nothing to show or press until
    /// the read.
    Nothing,
}

/// What stands in the switch's place now, or None when the switch, or that
/// it is unavailable, is shown. A declined change changed nothing, so the
/// switch stays shown at its value while its read is out.
pub(crate) fn waiting(s: &App) -> Option<Waiting> {
    let held = &*s.data.cloud_catalog;
    if held.auto_updates.busy() {
        return Some(Waiting::Saving);
    }
    if !held.auto_updates.awaiting_read() {
        return None;
    }
    held.switch_answered
}

/// Whether a change has been sent and not yet answered, for a test that
/// must tell that apart from waiting for the read after the answer.
#[cfg(test)]
pub(crate) fn change_out(s: &App) -> bool {
    s.data.cloud_catalog.auto_updates.busy()
}

/// What the answer to the last change said, while the Catalog's discovery
/// of updates is still in the round it was answered in.
pub(crate) fn message(s: &App) -> Option<&str> {
    Some(current_feedback(s)?.text.as_ref())
}

pub(super) struct Feedback {
    generation: u64,
    text: std::borrow::Cow<'static, str>,
    cannot_ask: bool,
}

fn current_feedback(s: &App) -> Option<&Feedback> {
    let held = &*s.data.cloud_catalog;
    held.switch_note
        .as_ref()
        .filter(|note| note.generation == held.discovery.generation())
}

pub(crate) fn cannot_ask(s: &App) -> bool {
    current_feedback(s).is_some_and(|note| note.cannot_ask)
}

pub(crate) fn clear_cannot_ask(s: &mut App) -> bool {
    let before = crate::shown::write_stamp();
    Shown::apply(&mut s.data.cloud_catalog, |held| {
        if !held
            .switch_note
            .as_ref()
            .is_some_and(|note| note.cannot_ask)
        {
            return false;
        }
        held.switch_note = None;
        true
    });
    crate::shown::write_stamp() != before
}

/// A press on the switch drawn for `token`. The gate authorises exactly the
/// request the change would send; the change is checked again against the
/// connection as it stands when it is sent.
pub(crate) fn toggle(s: &mut App, control: &str, token: &Token, tx: &mut rune::Tx) {
    if !can_write(s) {
        return;
    }
    let held = &*s.data.cloud_catalog;
    let Some(route) = held.local.route_facts() else {
        return;
    };
    let prepared = match held
        .auto_updates
        .prepare(token, &route, &mut outbox::new_id)
    {
        Ok(prepared) => prepared,
        Err(refusal) => {
            alfonso_core::log_line!(
                "automatic updates: the press on {control} did nothing: {refusal:?}"
            );
            return;
        }
    };
    if !s.allows(control, &prepared.operation(), tx) {
        return;
    }
    let mut command = None;
    Shown::apply(&mut s.data.cloud_catalog, |held| {
        let Some(route) = held.local.route_facts() else {
            return false;
        };
        match held.auto_updates.consume(prepared, &route) {
            Ok(consumed) => {
                command = Some(consumed);
                held.switch_note = None;
                true
            }
            Err(refusal) => {
                alfonso_core::log_line!("automatic updates: the change was not sent: {refusal:?}");
                false
            }
        }
    });
    if let Some(command) = command {
        send(s, command);
    }
}

/// Sends the one request of `command`. Every command is answered exactly
/// once: a request that can't be handed on at all is answered at once as
/// never sent, which frees the slot and asks for a read like any answer.
fn send(s: &mut App, command: Command) {
    let Command {
        request,
        attempt,
        based_on,
    } = command;
    let unsent = attempt.clone();
    let handed_on = write(s, request, move |result| {
        Event::Automatic(attempt, based_on.answer(result))
    });
    if !handed_on {
        Shown::apply(&mut s.data.cloud_catalog, |held| {
            answered(held, unsent, Answer::NotSent, None)
        });
    }
}

/// The answer to the change sent as `attempt`, judged with this computer's
/// connection as it stands now. True when the state changed.
pub(super) fn answered(
    held: &mut Held,
    attempt: AttemptId,
    answer: Answer,
    prompt: Option<&alfonso_core::wire::settings::lifecycle::OperatorPrompt>,
) -> bool {
    let route = held.local.route_facts();
    let Some(ReadDemand) = held.auto_updates.outcome(&attempt, &answer, route.as_ref()) else {
        return false;
    };
    held.switch_note = feedback(&answer, prompt).map(|text| Feedback {
        generation: held.discovery.generation(),
        text,
        cannot_ask: answer == Answer::Unavailable,
    });
    held.switch_answered = match answer {
        Answer::Recorded(_) => Some(Waiting::Saving),
        Answer::Declined => None,
        _ => Some(Waiting::Nothing),
    };
    // Only a read can say what the change did, and only one sent from now
    // on lets the next change start.
    local::recheck_after_approval(held);
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::instance::Run;

    /// A command that finds no connection to hand its request to is
    /// answered at once as never sent: the slot is free again, and the next
    /// change waits for a read like after any answer.
    #[test]
    fn a_request_with_no_connection_to_go_to_is_answered_as_never_sent() {
        let run = Run::classify(false, false, false, false, false);
        let mut s = App::with_clock(Default::default(), None, run, run.clock_with(true, || 0));
        let setting = serde_json::from_value(serde_json::json!({"on": false, "log_position": 0}))
            .expect("a valid switch");
        super::super::stand_in_switch(&mut s, Some(setting));
        let token = token(&s).expect("the switch is shown");
        let route = s.data.cloud_catalog.local.route_facts().unwrap();
        let mut command = None;
        Shown::apply(&mut s.data.cloud_catalog, |held| {
            let prepared = held
                .auto_updates
                .prepare(&token, &route, &mut || "key".into())
                .unwrap();
            command = Some(held.auto_updates.consume(prepared, &route).unwrap());
            true
        });
        assert_eq!(waiting(&s), Some(Waiting::Saving));
        assert!(!can_write(&s), "neither a connection nor a stand-in");

        send(&mut s, command.unwrap());
        assert!(!s.data.cloud_catalog.auto_updates.busy());
        // Nothing is known of the switch until the read sent after the answer.
        assert_eq!(waiting(&s), Some(Waiting::Nothing));
        assert_eq!(
            message(&s),
            Some("The setting didn’t change. Refresh Updates to try again.")
        );
        let held = &*s.data.cloud_catalog;
        assert_eq!(
            held.auto_updates
                .prepare(&token, &route, &mut || "next".into())
                .unwrap_err(),
            alfonso_core::panes::catalog::update::auto_updates::Refusal::Verifying
        );
    }
}
