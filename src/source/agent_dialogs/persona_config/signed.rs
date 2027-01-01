//! A Save that switches plugins on for a Fonso this computer holds, while it
//! waits: first for what Service Connections says would be signed, then, where
//! that is something, for the person to confirm it and for Approvals to take
//! it. The Save itself goes from hand to hand with each step, so that it goes
//! once or not at all.

use std::sync::Arc;

use alfonso_core::panes::persona_config::Batch;
use alfonso_core::panes::persona_config::abilities::BatchBefore;
use alfonso_core::panes::persona_config::plugins::Switch;
use alfonso_core::permission_sign::plugins::{Fonso, Sorted};
use alfonso_core::wire::agent_details::Request;
use alfonso_core::wire::conn::CancelWrite;

use super::{
    AbilityChanges, AccessAt, Answer, Call, PluginSwitches, ReadStamp, plugins_at, reply,
    spawn_calls,
};
use crate::source::Data;
use crate::state::App;

/// Everything one press on Save let through, not sent yet.
pub(crate) struct HeldSave {
    /// The opening of the page it was pressed on.
    pub(crate) opening: String,
    pub(crate) fonso: Fonso,
    /// The read the press was made over; none for plugins whose permission has
    /// to be confirmed once more, which goes by none.
    pub(crate) stamp: Option<ReadStamp>,
    pub(crate) configure: Option<(Batch, Request)>,
    pub(crate) plugins: PluginSwitches,
    pub(crate) abilities: AbilityChanges,
    /// The abilities before a grant of several, to tell a lost answer by.
    pub(crate) grant: Option<BatchBefore>,
    /// The switches that this app holds back, unsent.
    pub(crate) withheld: Vec<Switch>,
    /// What was signed for these plugins didn't count any more, so they are
    /// prepared again and nothing else is in it.
    pub(crate) again: bool,
}

/// A Save the person confirmed, with each plugin's own signed permission.
pub(crate) struct SignedSave {
    pub(crate) save: Box<HeldSave>,
    pub(crate) signed: Vec<(String, String)>,
}

impl HeldSave {
    /// The packages of the plugins it switches on.
    pub(crate) fn switched_on(&self) -> Vec<String> {
        let switches = self.plugins.switches.iter();
        let on = switches.filter(|switch| switch.on);
        on.map(|switch| switch.package.clone()).collect()
    }
}

/// Asks what the person would sign for the plugins `save` switches on, and
/// gives the page that opened as `save.opening` the answer. An answer that is
/// there at once comes back from here instead.
pub(crate) fn prepare(s: &mut App, save: Box<HeldSave>) -> Option<(Box<HeldSave>, Sorted)> {
    let opening = save.opening.clone();
    let (fonso, packages) = (save.fonso.clone(), save.switched_on());
    s.prepare_switches(fonso, packages, move |data, sorted| {
        let opening = save.opening.clone();
        let answer = Answer::Prepared(save, sorted);
        data.agent_dialogs.replies.push(reply(&opening, answer));
    });
    at_once(&mut s.data, &opening)
}

fn at_once(data: &mut Data, opening: &str) -> Option<(Box<HeldSave>, Sorted)> {
    use crate::source::agent_dialogs::Reply;
    let replies = &mut data.agent_dialogs.replies;
    let ours = matches!(replies.last(), Some(Reply::PersonaConfig(reply))
        if reply.opening == opening && matches!(reply.answer, Answer::Prepared(..)));
    match ours.then(|| replies.pop())?? {
        Reply::PersonaConfig(reply) => match reply.answer {
            Answer::Prepared(save, sorted) => Some((save, sorted)),
            _ => None,
        },
        _ => None,
    }
}

/// Hands Service Connections on this computer the permissions the person
/// signed for `agent`, one `plugin_access.grant` for each of `switches` with
/// its own, once each, for the page that opened as `opening`.
pub(crate) fn grant_signed(s: &mut App, agent: &str, switches: Vec<Switch>, opening: &str) {
    let calls: Vec<Call> = switches
        .into_iter()
        .map(|switch| Call::Switch(AccessAt::Here, switch))
        .collect();
    let here = plugins_at(&s.data, agent) == Some(AccessAt::Here);
    #[cfg(test)]
    if here && let Some(record) = &mut s.data.agent_dialogs.calls {
        let mut answers = Vec::new();
        for call in calls {
            let request = call.request(agent);
            let op = request.op();
            let sent = record(op, request.params().clone());
            answers.push((op, reply(opening, call.answer(sent, op))));
        }
        for (op, answer) in answers {
            super::configuration_answer_for_test(&mut s.data, op, |data| {
                data.agent_dialogs.replies.push(answer);
            });
        }
        return;
    }
    let consumer = s
        .live
        .as_ref()
        .filter(|_| here)
        .and_then(|live| live.consumer.get().map(Arc::clone));
    let Some(consumer) = consumer else {
        for call in calls {
            let op = call.request(agent).op();
            let answer = call.answer(Err(alfonso_core::wire::no_link()), op);
            s.data.agent_dialogs.replies.push(reply(opening, answer));
        }
        return;
    };
    let cancel = Arc::<CancelWrite>::default();
    s.data.cancel_on_rebind(agent, &cancel);
    spawn_calls(s, consumer, cancel, agent, calls, opening.to_owned());
}
