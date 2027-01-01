//! Runs the Alfonso dialogs' calls off the window thread. Replies wake
//! the window through the same queue as the fleet's other reads.

use alfonso_core::wire::head_model::{self, Changed, Choices, KnownChoices, Refused, Selection};
use alfonso_core::wire::model_change::{Moment, Target};
use alfonso_core::wire::stop_all::{self, StopAllFailed, StoppedAll};
use alfonso_core::wire::transcript::Key;
use alfonso_core::wire::{Op, call_options, conn::Conn};

use super::{Data, Live};
use crate::state::App;

pub(crate) mod details;
pub(crate) mod hire;
pub(crate) mod persona_config;
pub(crate) mod plan_change;
pub(crate) mod switch;

/// An answer that a test holds back until it runs this.
#[cfg(test)]
pub(crate) type HeldAnswer = Box<dyn FnOnce(&mut Data)>;

#[derive(Default)]
pub(crate) struct Inbox {
    pub known: KnownChoices,
    pub replies: Vec<Reply>,
    /// Hire uses this recorder only for local calls. Paired hires use the
    /// binding's link, which a test can supply separately for each computer.
    #[cfg(test)]
    pub calls: Option<Calls>,
    #[cfg(test)]
    pub held_model_replies: Option<Vec<Reply>>,
    #[cfg(test)]
    pub held_model_costs: Option<Vec<Reply>>,
    /// While set, what an ability can reach is answered only when a test
    /// runs these, so that a frame drawn during the read can be looked at.
    #[cfg(test)]
    pub held_choices: Option<Vec<HeldAnswer>>,
    /// Lets a test draw the window after dispatch and before one method answers.
    #[cfg(test)]
    pub held_configuration_replies: Option<(Op, Vec<HeldAnswer>)>,
    #[cfg(test)]
    pub held_details_replies: Option<Vec<Reply>>,
    /// A test's stand-in for this computer's registry, which a paired
    /// Details change that goes here reaches after its last checks.
    #[cfg(test)]
    pub here_writes: Option<details::change::HereWrites>,
    /// What a test has happen after Made of let a press on Save through and
    /// before the press is checked again on its way out, as a hint published
    /// from another thread can.
    #[cfg(test)]
    pub before_save: Option<Happens>,
}

pub(crate) enum Reply {
    Choices(ChoiceRead, Result<Choices, String>),
    Changed(Box<ModelChange>, Result<Changed, Refused>),
    ModelCosts(u64, model_change::AskId, CostsRead),
    Stopped(String, Result<StoppedAll, StopAllFailed>),
    Details(Box<details::Reply>),
    Hire(Box<hire::Reply>),
    PlanChange(Box<plan_change::Reply>),
    PersonaConfig(Box<persona_config::Reply>),
    /// An answer to one of the persona editor's instruction previews.
    PersonaPreview(Box<crate::dialog::persona_preview::source::Reply>),
    /// An answer to a save or deletion of a private persona, or to a read
    /// the editor or the deletion's confirmation asked for.
    PersonaSave(Box<crate::dialog::persona_save::source::Reply>),
    PersonaForFonso(Box<crate::dialog::persona_for_fonso::Reply>),
    /// An answer to the persona editor's read of what its Tools, Skills
    /// and Flows tabs name and offer.
    PersonaLists(Box<crate::dialog::persona_lists::source::Reply>),
    /// An answer to the read of the verified publishers, or to the
    /// preparation of a release, for the dialog that prepares one.
    PersonaPublish(Box<crate::dialog::persona_publish::source::Reply>),
}

/// Keeps instructions work on the source thread, even when its editor closes.
pub(crate) fn instructions(
    s: &App,
    work: impl Future<Output = crate::dialog::persona_for_fonso::Reply> + Send + 'static,
) {
    let Some(live) = s.live.as_ref() else { return };
    let out = live.out.clone();
    live.runtime.spawn(async move {
        let reply = work.await;
        out.change(move |data| {
            data.agent_dialogs
                .replies
                .push(Reply::PersonaForFonso(Box::new(reply)))
        });
    });
}

#[derive(Clone)]
pub(crate) struct ChoiceRead {
    pub opening: String,
    pub agent: String,
    pub runner: String,
    pub harness: Option<String>,
}

pub(crate) struct ModelChange {
    pub opening: String,
    pub agent: String,
    pub runner: String,
    pub to: Selection,
    pub moment: Moment,
    pub destination: super::reach::ChatDestination,
    pub quota: Option<Box<alfonso_core::wire::outbox::QuotaRetry>>,
}

pub(crate) enum CostsRead {
    Answer(Vec<u8>),
    Lost,
    NotOffered,
}

/// A result belongs to one opening and one ask within that opening. The
/// binding is checked again by the opening before it accepts that result.
pub(crate) fn model_costs(
    s: &mut App,
    target: Target<'_>,
    quick: Option<Conn>,
    model: &Selection,
    opening: u64,
    ask: model_change::AskId,
) {
    let (op, params) = target.costs(model);
    let answer = move |result| Reply::ModelCosts(opening, ask, cost_answer(result));
    #[cfg(test)]
    if let Some(calls) = &mut s.data.agent_dialogs.calls {
        let reply = answer(calls(op, params));
        let inbox = &mut *s.data.agent_dialogs;
        inbox
            .held_model_costs
            .as_mut()
            .unwrap_or(&mut inbox.replies)
            .push(reply);
        return;
    }
    let live = s.live.as_ref();
    let conn = match (live, target) {
        (Some(live), Target::Fonso(id)) => live.reach(&mut s.data, id).map(|from| from.conn),
        (_, Target::QuickSession(_)) => quick,
        _ => None,
    };
    let Some((live, conn)) = live.zip(conn) else {
        s.data
            .agent_dialogs
            .replies
            .push(Reply::ModelCosts(opening, ask, CostsRead::Lost));
        return;
    };
    let out = live.out.clone();
    live.runtime.spawn(async move {
        let response = conn.call(op, &params, call_options()).await;
        out.change(move |data| data.agent_dialogs.replies.push(answer(response)));
    });
}

fn cost_answer(reply: Result<Vec<u8>, subc_client_rs::CallError>) -> CostsRead {
    match reply {
        Ok(body) => CostsRead::Answer(body),
        Err(error) if alfonso_core::wire::model_change::costs_not_offered(&error) => {
            CostsRead::NotOffered
        }
        Err(_) => CostsRead::Lost,
    }
}

pub(crate) fn read_back_model(s: &mut App, request: &ModelChange) {
    if request.destination == super::reach::ChatDestination::of(&s.data, &request.agent)
        && let Some(live) = s.live.as_ref()
    {
        live.read_details_again(&mut s.data, &request.agent);
    }
}

/// Sends one read over this computer's own connection, off the window
/// thread, and queues `reply` made from its answer. False when there is no
/// connection, when nothing can leave the app.
pub(crate) fn read_here(
    s: &App,
    op: Op,
    params: serde_json::Value,
    reply: impl FnOnce(Result<Vec<u8>, subc_client_rs::CallError>) -> Reply + Send + 'static,
) -> bool {
    let Some(live) = s.live.as_ref() else {
        return false;
    };
    let Some(conn) = live.here_conn() else {
        return false;
    };
    let out = live.out.clone();
    live.runtime.spawn(async move {
        let answer = conn.call(op, &params, call_options()).await;
        out.change(move |data| data.agent_dialogs.replies.push(reply(answer)));
    });
    true
}

/// Whether this computer's own connection is up, so a write sent now can
/// leave the app.
pub(crate) fn here_connected(s: &App) -> bool {
    s.live
        .as_ref()
        .is_some_and(|live| live.here_conn().is_some())
}

/// Sends one write over this computer's own connection, off the window
/// thread, and queues `reply` made from its answer. The connection sends it
/// once; what became of it, when the answer is lost, is the caller's to
/// settle. False when there is no connection, when nothing left the app.
pub(crate) fn write_here(
    s: &App,
    op: Op,
    params: serde_json::Value,
    reply: impl FnOnce(Result<Vec<u8>, subc_client_rs::CallError>) -> Reply + Send + 'static,
) -> bool {
    read_here(s, op, params, reply)
}

/// Reads routing's choices once on opening, even in a window that only looks.
pub(crate) fn choices(s: &mut App, request: ChoiceRead) {
    #[cfg(test)]
    if let Some(calls) = &mut s.data.agent_dialogs.calls {
        let read = ready(head_model::read_choices_using(
            &request.runner,
            request.harness.as_deref(),
            |params| std::future::ready(calls(alfonso_core::wire::Op::RoutingHeadChoices, params)),
        ));
        s.data
            .agent_dialogs
            .replies
            .push(Reply::Choices(request, read));
        return;
    }
    if !s
        .live
        .as_ref()
        .is_some_and(|live| live.model_choices(&mut s.data, &request))
    {
        use alfonso_core::panes::model_dialog::DISCONNECTED;
        s.data
            .agent_dialogs
            .replies
            .push(Reply::Choices(request, Err(DISCONNECTED.into())));
    }
}

/// Sends the model change the input gate has authorized. False if there is
/// no connection, when nothing can leave the app.
pub(crate) fn change(s: &mut App, request: ModelChange) -> bool {
    #[cfg(test)]
    if let Some(calls) = &mut s.data.agent_dialogs.calls {
        let result = ready(head_model::set_at_using(
            &request.agent,
            &request.to,
            &request.moment,
            |op, params| std::future::ready(calls(op, params)),
        ));
        let place = s.data.write_place(&request.agent);
        let result = model_move_words(&mut s.data, &request.agent, place.computer(), result);
        let inbox = &mut *s.data.agent_dialogs;
        inbox
            .held_model_replies
            .as_mut()
            .unwrap_or(&mut inbox.replies)
            .push(Reply::Changed(Box::new(request), result));
        return true;
    }
    s.live
        .as_ref()
        .is_some_and(|live| live.change_model(&mut s.data, request))
}

/// Sends the stop the finished hold has authorized and queues its reply.
pub(crate) fn stop(s: &mut App, agent: &str, key: &Key, run: Option<String>, id: String) {
    #[cfg(test)]
    if let Some(calls) = &mut s.data.agent_dialogs.calls {
        let result = ready(stop_all::send_using(
            key,
            run.as_deref(),
            &id,
            |op, params| std::future::ready(calls(op, params)),
        ));
        s.data
            .agent_dialogs
            .replies
            .push(Reply::Stopped(id, result));
        return;
    }
    if !s
        .live
        .as_ref()
        .is_some_and(|live| live.stop_everything(&mut s.data, agent, key, run, &id))
    {
        s.data.agent_dialogs.replies.push(Reply::Stopped(
            id,
            Err(alfonso_core::panes::stop_all::disconnected()),
        ));
    }
}

impl Live {
    fn model_choices(&self, data: &mut Data, request: &ChoiceRead) -> bool {
        let Some(reached) = self.reach(data, &request.agent) else {
            return false;
        };
        let (out, task) = (self.out.clone(), self.runtime.handle().clone());
        let request = request.clone();
        let conn = reached.conn;
        self.runtime.spawn(async move {
            let (runner, harness) = (request.runner.clone(), request.harness.clone());
            let result = task
                .spawn(async move {
                    match conn {
                        Conn::Here(consumer) => {
                            head_model::read_choices(&consumer, &runner, harness.as_deref()).await
                        }
                        conn => {
                            head_model::read_choices_using(&runner, harness.as_deref(), |params| {
                                let conn = conn.clone();
                                async move {
                                    conn.call(Op::RoutingHeadChoices, &params, call_options())
                                        .await
                                }
                            })
                            .await
                        }
                    }
                })
                .await
                .unwrap_or_else(|error| Err(format!("The read stopped: {error}")));
            out.change(move |data| {
                data.agent_dialogs
                    .replies
                    .push(Reply::Choices(request, result))
            });
        });
        true
    }

    fn change_model(&self, data: &mut Data, request: ModelChange) -> bool {
        let Some(write) = self.write_to(data, &request.agent) else {
            return false;
        };
        let from = write.conn().paired_fingerprint().map(str::to_owned);
        let (out, task) = (self.out.clone(), self.runtime.handle().clone());
        self.runtime.spawn(async move {
            let (agent, to, moment) = (
                request.agent.clone(),
                request.to.clone(),
                request.moment.clone(),
            );
            let result = task
                .spawn(async move {
                    head_model::set_at_using(&agent, &to, &moment, |op, params| async move {
                        write.call(op, &params, call_options()).await
                    })
                    .await
                })
                .await
                .unwrap_or_else(|error| {
                    Err(Refused::Unknown(format!("The call stopped: {error}")))
                });
            out.change(move |data| {
                let result = model_move_words(data, &request.agent, from.as_deref(), result);
                data.agent_dialogs
                    .replies
                    .push(Reply::Changed(Box::new(request), result))
            });
        });
        true
    }

    fn stop_everything(
        &self,
        data: &mut Data,
        agent: &str,
        key: &Key,
        run: Option<String>,
        id: &str,
    ) -> bool {
        let Some(write) = self.write_to(data, agent) else {
            return false;
        };
        let (out, task, key, id) = (
            self.out.clone(),
            self.runtime.handle().clone(),
            key.clone(),
            id.to_owned(),
        );
        self.runtime.spawn(async move {
            let request_id = id.clone();
            let result = task
                .spawn(async move {
                    stop_all::send_using(
                        &key,
                        run.as_deref(),
                        &request_id,
                        |op, params| async move {
                            let options = subc_client_rs::CallOptions {
                                // The runner gives its providers 15 s to stop.
                                timeout: std::time::Duration::from_secs(45),
                                ..Default::default()
                            };
                            write.call(op, &params, options).await
                        },
                    )
                    .await
                })
                .await
                .unwrap_or_else(|error| Err(alfonso_core::panes::stop_all::task_stopped(error)));
            out.change(move |data| data.agent_dialogs.replies.push(Reply::Stopped(id, result)));
        });
        true
    }
}

fn model_move_words(
    data: &mut Data,
    agent: &str,
    from: Option<&str>,
    result: Result<head_model::Changed, Refused>,
) -> Result<head_model::Changed, Refused> {
    match result {
        Err(Refused::Move(refusal)) => {
            if matches!(
                refusal,
                alfonso_core::wire::change_move::Refusal::Moved { .. }
            ) {
                data.refresh_holder(agent);
            }
            Err(Refused::Declined(
                data.change_move_words(agent, &refusal, from),
            ))
        }
        other => other,
    }
}

#[cfg(test)]
pub(crate) type Calls = Box<
    dyn FnMut(
        alfonso_core::wire::Op,
        serde_json::Value,
    ) -> Result<Vec<u8>, subc_client_rs::CallError>,
>;

/// Something a test has happen at one point of the app's own work.
#[cfg(test)]
pub(crate) type Happens = Box<dyn FnOnce(&mut App)>;

/// The test sender has already made its reply available, with no runtime.
#[cfg(test)]
pub(super) fn ready<F: std::future::Future>(future: F) -> F::Output {
    use std::task::{Context, Poll, Waker};
    match std::pin::pin!(future).poll(&mut Context::from_waker(Waker::noop())) {
        Poll::Ready(answer) => answer,
        Poll::Pending => panic!("the recorded sender must reply in place"),
    }
}
