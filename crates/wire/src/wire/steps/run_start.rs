//! Where a hosted run starts in its chat, by the reply ids its calls stored
//! and this computer's step feed: the id of the first message the run's
//! model wrote there.
//!
//! The feed keeps one row per step under the harness name that recorded it
//! ([`super::Steps`] keeps the last row per harness name and step
//! reference). Both of OpenCode's stores bill under one name, so the same
//! step can be held twice, once under each, and the rows of a session come
//! in no order. So every lookup here goes through one index of the session,
//! by exact step reference, with harness names compared as the feed bills
//! them. Nothing is guessed from a time, a newer message, a prefix of an
//! id, or the words of a step reference.

use std::collections::HashMap;

use cortexkit_usage_steps::feed_host_for_harness;

use super::Steps;
use crate::wire::runs::Reference;

#[cfg(test)]
mod tests;

/// The name the step feed bills a harness under: OpenCode's two stores
/// share one, and any other harness is its own.
pub fn billing_host(harness: &str) -> &str {
    feed_host_for_harness(harness).unwrap_or(harness)
}

/// Whether two harness names are one program as the step feed bills it:
/// the same name, or two of the feed's known hosts that bill as one, such
/// as OpenCode's two stores.
pub fn same_host(a: &str, b: &str) -> bool {
    a == b
        || matches!(
            (feed_host_for_harness(a), feed_host_for_harness(b)),
            (Some(a), Some(b)) if a == b
        )
}

/// What every row held for one step reference in the session says.
#[derive(Default)]
struct Rows<'a> {
    /// The message a row names, when one does.
    message: Option<&'a str>,
    /// Rows name two different messages, or a row names another run (an
    /// empty run id included): the reference can't say where the run
    /// starts, not even through a row that names the run itself.
    conflict: bool,
    /// The earliest time a row naming the run itself and a message was
    /// recorded at.
    direct: Option<u64>,
}

/// One session's steps of one billed program, by step reference, as they
/// bear on one run.
struct Index<'a> {
    refs: HashMap<&'a str, Rows<'a>>,
}

impl<'a> Index<'a> {
    fn of(steps: &'a Steps, (harness, session): (&str, &str), run_id: &str) -> Self {
        let host = billing_host(harness);
        let mut refs: HashMap<&'a str, Rows<'a>> = HashMap::new();
        let rows = steps
            .session_rows(session)
            .filter(|step| step.session() == session && billing_host(step.harness()) == host);
        for step in rows {
            let rows = refs.entry(step.step_ref()).or_default();
            let message = step.message_id().filter(|id| !id.is_empty());
            match (rows.message, message) {
                (Some(held), Some(named)) if held != named => rows.conflict = true,
                (None, Some(named)) => rows.message = Some(named),
                _ => {}
            }
            match step.run_id() {
                None => {}
                Some(id) if id == run_id => {
                    if message.is_some() {
                        rows.direct = Some(rows.direct.map_or(step.at_ms, |at| at.min(step.at_ms)));
                    }
                }
                Some(_) => rows.conflict = true,
            }
        }
        Self { refs }
    }

    /// The message step `step_ref` names for the run: one message every
    /// row that names one agrees on, with no row naming another run.
    fn message(&self, step_ref: &str) -> Option<&'a str> {
        let rows = self.refs.get(step_ref)?;
        if rows.conflict { None } else { rows.message }
    }

    /// The message of the run's earliest step that names the run itself,
    /// and of two recorded at once the one with the lower step reference.
    fn direct(&self) -> Option<&'a str> {
        self.refs
            .iter()
            .filter(|(_, rows)| !rows.conflict && rows.message.is_some())
            .filter_map(|(step_ref, rows)| Some(((rows.direct?, *step_ref), rows.message?)))
            .min_by(|a, b| a.0.cmp(&b.0))
            .map(|(_, message)| message)
    }
}

/// One of a run's calls as the service gave it: the step it made, by step
/// reference, and the id of the reply it stored, which older replies leave
/// out.
#[derive(Clone, Copy, Debug)]
pub struct Call<'c> {
    pub step_ref: Option<&'c str>,
    pub reply: Reference<&'c str>,
}

/// The id of the first message run `run_id` wrote in chat `chat` (its
/// harness and session), from the feed `steps` and the run's calls `calls`
/// in the order the service made them, oldest first. `calls` is to be
/// empty unless the caller holds the run's own calls, current as the
/// service last gave them.
///
/// The first call that names a message decides, even when a later call's
/// step names the run itself: a stored step can name its message and no
/// run. A call names the reply it stored when it gives one, and the feed
/// need not hold its step for that. Where the feed does, rows of the
/// step that name another run or another message contradict the call, and
/// then nothing decides: neither a later call nor the run's own steps can
/// say where the run starts when its first reply is in doubt. So does a
/// stored reply id this app can't read. A call that gives no reply id
/// names the message the feed holds for its step; such a step whose rows
/// name another run, or disagree on the message, is passed over. When no
/// call decides, the run's earliest step that names the run itself and a
/// message does, unless that step's rows disagree in the same way.
pub fn first_message<'c>(
    steps: &Steps,
    chat: (&str, &str),
    run_id: &str,
    calls: impl IntoIterator<Item = Call<'c>>,
) -> Option<String> {
    let index = Index::of(steps, chat, run_id);
    for call in calls {
        let step_ref = call.step_ref.filter(|step_ref| !step_ref.is_empty());
        let named = match call.reply {
            Reference::Unreadable(_) => return None,
            Reference::Given(reply) => {
                let rows = step_ref.and_then(|step_ref| index.refs.get(step_ref));
                let contradicted = rows.is_some_and(|rows| {
                    rows.conflict || rows.message.is_some_and(|held| held != reply)
                });
                if contradicted {
                    return None;
                }
                Some(reply)
            }
            Reference::Absent => step_ref.and_then(|step_ref| index.message(step_ref)),
        };
        if let Some(message) = named {
            return Some(message.to_owned());
        }
    }
    index.direct().map(str::to_owned)
}
