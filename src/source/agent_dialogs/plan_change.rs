//! The plan-change dialog's calls, off the window thread: what waits in an
//! Alfonso's newer plan, read when the dialog opens, and Apply now or the
//! request to apply at the next context reduction, which one press sends
//! once. Each goes to the computer the Alfonso is read from:
//! this one, or the paired computer that holds it, over that computer's
//! link and through the binding the dialog was opened on.

use std::sync::Arc;

use alfonso_core::panes::plan_change::{self as rules, Apply, Submission};
use alfonso_core::wire::agent_details::Request;
use alfonso_core::wire::plan_change::{self as wire, Flushed, NotApplied, Pending, When};
use subc_client_rs::CallError;

use crate::shown::{Change, ShownBy};
use crate::source::Data;
use crate::source::reach::WritePlace;
use crate::state::{App, Which};

/// A press's receipt, kept for the computer and binding it was sent to: a
/// receipt for another holder, or an earlier link, hides no plan.
pub(crate) struct Held {
    place: WritePlace,
    sent: Submission,
}

impl Data {
    pub(crate) fn plan_submission(&self, agent: &str) -> Option<&Submission> {
        let held = ShownBy::of(&self.plan_submissions, agent).get(agent)?;
        (held.place == self.write_place(agent)).then_some(&held.sent)
    }

    pub(crate) fn plan_offered<'a>(
        &'a self,
        agent: &'a alfonso_core::model::Agent,
    ) -> Option<&'a wire::Waiting> {
        self.waiting_plan(agent)
            .filter(|plan| rules::offered(plan, self.plan_submission(&agent.id)))
    }

    pub(crate) fn keep_plan_submission(
        &mut self,
        agent: &str,
        place: &WritePlace,
        submission: Submission,
    ) {
        ShownBy::apply_key(&mut self.plan_submissions, agent, |held| {
            held.insert(
                agent.to_owned(),
                Held {
                    place: place.clone(),
                    sent: submission,
                },
            );
            true
        });
    }

    /// Takes Apply now's answer from `place`, into the receipt kept for that
    /// same place alone.
    pub(crate) fn finish_plan_submission(
        &mut self,
        agent: &str,
        place: &WritePlace,
        state: &Apply,
        generation: Option<u64>,
    ) {
        ShownBy::apply_key(&mut self.plan_submissions, agent, |held| {
            let Some(kept) = held.get_mut(agent).filter(|kept| kept.place == *place) else {
                return false;
            };
            if matches!(state, Apply::Queued { .. } | Apply::NothingWaited) {
                kept.sent.state = state.clone();
                kept.sent.through = generation;
            } else {
                held.remove(agent);
            }
            true
        });
    }

    /// Lets go of each receipt the fleet has moved past, or whose Alfonso is
    /// read from another computer or binding now. One still being sent stays
    /// until its answer comes.
    pub(crate) fn reconcile_plan_submissions(&mut self) {
        let cleared: Vec<String> = ShownBy::peek(&self.plan_submissions)
            .iter()
            .filter(|(agent, held)| {
                !held.sent.state.sending()
                    && !(held.place == self.write_place(agent)
                        && self
                            .row_plan(agent)
                            .is_some_and(|plan| held.sent.holds(plan)))
            })
            .map(|(agent, _)| agent.clone())
            .collect();
        if cleared.is_empty() {
            return;
        }
        ShownBy::apply(&mut self.plan_submissions, |held| {
            for agent in &cleared {
                held.remove(agent);
            }
            Change::Keys(cleared)
        });
    }
}

pub(crate) enum Call {
    /// What waits for the Alfonso.
    Read(Request),
    /// Apply now, or the request to apply at the next context reduction,
    /// which one press authorised.
    Flush(Request, When),
}

pub(crate) enum Answer {
    Read(Result<Box<Pending>, String>),
    /// The answer to the flush sent for the press on the button for `When`.
    Flushed(When, Result<Flushed, NotApplied>),
}

/// An answer, for the dialog that opened as `opening` for the Alfonso read
/// through `at`.
pub(crate) struct Reply {
    pub opening: String,
    pub agent: String,
    pub at: WritePlace,
    pub answer: Answer,
}

impl Call {
    fn request(&self) -> &Request {
        match self {
            Self::Read(request) | Self::Flush(request, _) => request,
        }
    }

    fn answer(&self, reply: Result<Vec<u8>, CallError>) -> Answer {
        match self {
            Self::Read(_) => Answer::Read(wire::pending_reply(reply).map(Box::new)),
            Self::Flush(_, when) => Answer::Flushed(*when, wire::flush_reply(reply)),
        }
    }

    /// What the call comes to when there is no link to send it on: a flush
    /// that provably never left, or a read that couldn't be made.
    fn unsent(&self) -> Answer {
        use alfonso_core::panes::model_dialog::DISCONNECTED;
        match self {
            Self::Read(_) => Answer::Read(Err(DISCONNECTED.into())),
            Self::Flush(_, when) => {
                Answer::Flushed(*when, Err(NotApplied::Unreached(DISCONNECTED.into())))
            }
        }
    }
}

/// Sends `call` for the dialog in the window `which` that opened as
/// `opening` for the Alfonso read through `at`; its answer comes back
/// through the Alfonso dialogs' inbox. Each call is sent once: a lost answer
/// is reported, never sent again. A call for an Alfonso a paired computer
/// holds goes over that computer's link alone, and only while the Alfonso
/// is still read through `at`; it never falls back to this computer.
pub(crate) fn send(s: &mut App, which: impl Which, call: Call, opening: String, at: WritePlace) {
    // A window driven by a script, or drawn for a picture, never applies a
    // plan. It reads only when it has a link, so a scene keeps the state it
    // was given.
    let writes = matches!(call, Call::Flush(..));
    if s.windows.get(which).gate.looks_only() && (writes || !super::details::connected(s)) {
        return;
    }
    let reply = {
        let (agent, at) = (call.request().agent().to_owned(), at.clone());
        move |answer| {
            super::Reply::PlanChange(Box::new(Reply {
                opening,
                agent,
                at,
                answer,
            }))
        }
    };
    if at != WritePlace::Here {
        match s.live.as_ref() {
            Some(live) => live.send_plan_call(&mut s.data, &at, call, reply),
            None => s.data.agent_dialogs.replies.push(reply(call.unsent())),
        }
        return;
    }
    #[cfg(test)]
    if let Some(calls) = &mut s.data.agent_dialogs.calls {
        let request = call.request();
        let result = calls(request.op(), request.params().clone());
        let answer = call.answer(result);
        s.data.agent_dialogs.replies.push(reply(answer));
        return;
    }
    let Some(consumer) = s
        .live
        .as_ref()
        .and_then(|live| live.consumer.get().map(Arc::clone))
    else {
        s.data.agent_dialogs.replies.push(reply(call.unsent()));
        return;
    };
    let live = s.live.as_ref().expect("a link is held");
    let out = live.out.clone();
    live.runtime.spawn(async move {
        let result = call.request().call(&consumer).await;
        let reply = reply(call.answer(result));
        out.change(move |data| data.agent_dialogs.replies.push(reply));
    });
}

impl crate::source::Live {
    /// Sends `call` for an Alfonso a paired computer holds, through the
    /// binding `at` its dialog was opened on: the read over that binding's
    /// connection, closed with the binding's other reads and dropped if it
    /// lands after the binding was replaced; Apply now as one write over it,
    /// stopped before it leaves if the binding is replaced first. Once the
    /// Alfonso is read through another binding nothing is sent, and the
    /// dialog hears that nothing was.
    fn send_plan_call(
        &self,
        data: &mut Data,
        at: &WritePlace,
        call: Call,
        reply: impl FnOnce(Answer) -> super::Reply + Send + 'static,
    ) {
        let agent = call.request().agent().to_owned();
        if data.write_place(&agent) != *at {
            data.agent_dialogs.replies.push(reply(call.unsent()));
            return;
        }
        let out = self.out.clone();
        match call {
            Call::Read(request) => {
                let Some(reached) = self.reach(data, &agent) else {
                    data.agent_dialogs
                        .replies
                        .push(reply(Call::Read(request).unsent()));
                    return;
                };
                let held = reached.clone();
                let task = async move {
                    let result = reached
                        .conn
                        .call(request.op(), request.params(), request.options())
                        .await;
                    let answer = Answer::Read(wire::pending_reply(result).map(Box::new));
                    out.change(move |data| {
                        if reached.current(data) {
                            data.agent_dialogs.replies.push(reply(answer));
                        }
                    });
                };
                self.spawn_reached(data, &held, task);
            }
            Call::Flush(request, when) => {
                let Some(write) = self.write_to(data, &agent) else {
                    data.agent_dialogs
                        .replies
                        .push(reply(Call::Flush(request, when).unsent()));
                    return;
                };
                let task = self.runtime.handle().clone();
                self.runtime.spawn(async move {
                    let options = request.options();
                    // Run as a task of its own, so that one that stops
                    // short is an answer too: the flush may have arrived.
                    let result = task
                        .spawn(async move {
                            wire::flush_using(&request, |op, params| async move {
                                write.call(op, &params, options).await
                            })
                            .await
                        })
                        .await
                        .unwrap_or_else(|error| {
                            Err(NotApplied::Unknown(format!("The call stopped: {error}")))
                        });
                    out.change(move |data| {
                        data.agent_dialogs
                            .replies
                            .push(reply(Answer::Flushed(when, result)))
                    });
                });
            }
        }
    }
}
