use std::{future::Future, sync::Arc, time::Duration};

use alfonso_core::{
    panes::settings::{
        levels::{Half, ShowTarget},
        shared::{
            CompanionCall, Opening, PairReply, PairTicket, PlanRequest, PublishHandoff, RetryReply,
            SigningJob, StatusPhase, StatusTicket,
        },
    },
    wire::{
        self,
        setting_status::fleet_computers,
        settings::{self, Schema, Show, ShowPair},
    },
};
use subc_client_rs::{CallError, ConfigThrough, SubcConsumer};

use super::{Active, Owner};
use crate::{
    shown::Shown,
    source::approval_key::{ApprovalKeys, store},
    state::App,
};

const READ_TIMEOUT: Duration = Duration::from_secs(8);

pub(super) enum Call {
    Pair(PairTicket),
    Status(StatusTicket),
    Plan(PlanRequest),
    Publish(PublishHandoff),
    Compare(u64),
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum ReplyTurn {
    Read,
    Proof,
    Handoff,
}

pub(in crate::source::settings_reads) struct Answer {
    pub(super) owner: Owner,
    pub(super) epoch: Option<u64>,
    pub(super) turn: ReplyTurn,
    pub(super) apply: Box<dyn FnOnce(&mut App) + Send>,
}

fn answer(
    owner: Owner,
    epoch: Option<u64>,
    turn: ReplyTurn,
    apply: impl FnOnce(&mut App) + Send + 'static,
) -> Answer {
    Answer {
        owner,
        epoch,
        turn,
        apply: Box::new(apply),
    }
}

fn parts(
    keys: &mut ApprovalKeys,
    owner: Owner,
) -> Option<(
    &mut Active,
    &alfonso_core::approval_registration::Rules,
    Option<&str>,
)> {
    let registrations = &mut keys.shared_reviews;
    let active = registrations.active.get_mut(&owner.opening)?;
    (active.owner == owner).then_some((
        active,
        &keys.registration,
        registrations.machine.as_ref().map(|(_, id)| id.as_str()),
    ))
}

fn accept(
    s: &mut App,
    owner: Owner,
    apply: impl FnOnce(
        &mut Active,
        &alfonso_core::approval_registration::Rules,
        Option<&str>,
    ) -> Option<Call>,
) {
    let Some((active, rules, machine)) = parts(&mut s.data.approval_keys, owner) else {
        return;
    };
    if let Some(next) = apply(active, rules, machine) {
        send(s, owner, next);
    }
}

pub(super) fn sign(s: &mut App, owner: Owner, job: SigningJob) {
    let keys = &s.data.approval_keys;
    let Some(active) = keys.shared_reviews.active.get(&owner.opening) else {
        return;
    };
    let epoch = keys
        .shared_reviews
        .machine
        .as_ref()
        .map(|(epoch, _)| *epoch);
    let signer = store::Signer::new(
        keys.store.clone(),
        keys.opener.clone(),
        keys.system,
        keys.daemon.clone(),
        active.draft.approval(),
        None,
    );
    let Some(live) = s.live.as_ref() else { return };
    let route = live
        .shared_consumer(&s.data)
        .filter(|(at, _)| Some(*at) == epoch);
    let out = live.out.clone();
    let checks = job.should_check_readers(Shown::peek(&s.data.module_names));
    live.runtime.spawn(async move {
        // Asked after the press, because another computer could have joined
        // while the review was open. Nobody is asked to confirm before it is
        // answered.
        let lists = match &route {
            Some((at, consumer)) if checks => fleet_computers::read(consumer, *at).await,
            _ => false,
        };
        let run = move || match (signer, route) {
            (Some(signer), Some((at, consumer))) if consumer.current_epoch() == at => {
                job.run_for(&signer, lists)
            }
            _ => job.cancel(),
        };
        let Ok(result) = tokio::task::spawn_blocking(run).await else {
            return;
        };
        let answer = answer(owner, epoch, ReplyTurn::Handoff, move |s| {
            accept(s, owner, |active, rules, machine| {
                let Some(Opening::Reviewed(review)) = &mut active.opening else {
                    return None;
                };
                review
                    .signing_finished(result, rules, machine)
                    .map(Call::Publish)
            });
        });
        out.change(move |data| {
            Shown::quiet(&mut data.settings_reads)
                .shared_answers
                .push(answer)
        });
    });
}

pub(super) fn send(s: &mut App, owner: Owner, call: Call) {
    let call = match call {
        Call::Publish(handoff) => return publish(s, owner, handoff),
        call => call,
    };
    let Some(live) = s.live.as_ref() else { return };
    let route = live.shared_consumer(&s.data);
    let epoch = match &call {
        Call::Pair(ticket) => Some(ticket.id().epoch),
        Call::Status(ticket) => Some(ticket.id().epoch),
        Call::Plan(plan) => Some(plan.ticket.id().epoch),
        Call::Compare(_) => route.as_ref().map(|(epoch, _)| *epoch),
        Call::Publish(_) => unreachable!("publication already handed off"),
    };
    let route = route.filter(|(here, _)| Some(*here) == epoch);
    let out = live.out.clone();
    let module = s.data.approval_keys.shared_reviews.active[&owner.opening]
        .draft
        .review_draft()
        .edit
        .module_id
        .clone();
    live.runtime.spawn(async move {
        let answer = read(owner, epoch, route, call, module).await;
        out.change(move |data| {
            Shown::quiet(&mut data.settings_reads)
                .shared_answers
                .push(answer)
        });
    });
}

fn publish(s: &mut App, owner: Owner, mut handoff: PublishHandoff) {
    let Some(live) = s.live.as_ref() else { return };
    let companion = handoff.take_companion();
    let (ticket, request) = handoff.into_parts();
    let epoch = ticket.id().epoch;
    let route = live
        .shared_consumer(&s.data)
        .filter(|(here, _)| *here == epoch);
    let out = live.out.clone();
    live.runtime.spawn(async move {
        let reply = publish_once(route.as_ref(), request).await;
        // The person confirmed both settings with one press, so the second
        // one goes out from here, also when the dialog has closed by now.
        let second = companion.map(|call| {
            let first = reply.as_ref().map(Vec::as_slice);
            (call.after(first), call)
        });
        let reply_epoch = (!matches!(&reply, Err(CallError::NotSent(_)))).then_some(epoch);
        let answer = answer(owner, reply_epoch, ReplyTurn::Proof, move |s| {
            accept(s, owner, |active, _, _| {
                let Some(Opening::Reviewed(review)) = &mut active.opening else {
                    return None;
                };
                let reply = match reply {
                    Ok(ref bytes) => Ok(bytes.as_slice()),
                    Err(error) => Err(error),
                };
                review.publish_finished(&ticket, reply).map(Call::Status)
            });
        });
        out.change(move |data| {
            Shown::quiet(&mut data.settings_reads)
                .shared_answers
                .push(answer)
        });
        if let Some((request, call)) = second {
            let reply = match request {
                Some(request) => Some(publish_once(route.as_ref(), request).await),
                None => None,
            };
            let answer = companion_answer(owner, call, reply);
            out.change(move |data| {
                Shown::quiet(&mut data.settings_reads)
                    .shared_answers
                    .push(answer)
            });
        }
    });
}

/// Hands the review what became of the setting that went out behind its
/// first one; `reply` is none for one that stayed here.
fn companion_answer(
    owner: Owner,
    call: CompanionCall,
    reply: Option<Result<Vec<u8>, CallError>>,
) -> Answer {
    answer(owner, None, ReplyTurn::Proof, move |s| {
        accept(s, owner, |active, _, _| {
            if let Some(Opening::Reviewed(review)) = &mut active.opening {
                let reply = reply.as_ref();
                let reply = reply.map(|reply| reply.as_ref().map(Vec::as_slice));
                review.companion_finished(&call, reply);
            }
            None
        });
        *s.data.approval_keys.shared_reviews.shown += 1;
    })
}

/// Sends one shared setting once, over the very connection in `route`. Every
/// signed setting leaves the app here.
pub(in crate::source) async fn publish_once(
    route: Option<&(u64, Arc<SubcConsumer>)>,
    request: wire::Request,
) -> Result<Vec<u8>, CallError> {
    use wire::setting_status::publication_not_sent;
    let (epoch, consumer) = route
        .filter(|(epoch, consumer)| consumer.current_epoch() == *epoch)
        .ok_or_else(publication_not_sent)?;
    let (target, identity, body) = request;
    let options = wire::call_options();
    let handle = consumer
        .open_route(target, identity, options.clone())
        .await?;
    if consumer.current_epoch() != *epoch {
        return Err(publication_not_sent());
    }
    // A route handle belongs to one connection. Unlike a managed call, a
    // request on this handle cannot reopen a route and send on a new link.
    match consumer.request(&handle, body, options).await {
        Err(CallError::StaleRouteHandle(_)) => Err(publication_not_sent()),
        reply => reply,
    }
}

async fn checked<T>(
    route: Option<&(u64, Arc<SubcConsumer>)>,
    read: impl Future<Output = Result<T, CallError>>,
) -> Result<T, CallError> {
    if !route.is_some_and(|(epoch, consumer)| consumer.current_epoch() == *epoch) {
        return Err(ApprovalKeys::shared_not_sent());
    }
    tokio::time::timeout(READ_TIMEOUT, read)
        .await
        .unwrap_or_else(|error| Err(CallError::OutcomeUnknown(error.into())))
}

async fn show(route: &(u64, Arc<SubcConsumer>), module: &str, target: &ShowTarget) -> Option<Show> {
    let through = match target.through {
        None => None,
        Some("fleet") => Some(ConfigThrough::Fleet),
        _ => return None,
    };
    let reply = checked(
        Some(route),
        route
            .1
            .config_show(module.to_owned(), target.project_id.clone(), through),
    )
    .await
    .ok()?;
    settings::show_of(reply).ok()
}

async fn pair(
    route: Option<&(u64, Arc<SubcConsumer>)>,
    module: &str,
    shown: &ShowTarget,
    above: &ShowTarget,
) -> Option<(Schema, ShowPair)> {
    let route = route?;
    let (schema, shown, above) = tokio::join!(
        checked(Some(route), route.1.config_schema(module.to_owned())),
        show(route, module, shown),
        show(route, module, above),
    );
    Some((
        settings::schema_of(schema.ok()?).ok()?,
        ShowPair {
            shown: shown?,
            above: above?,
        },
    ))
}

async fn read(
    owner: Owner,
    epoch: Option<u64>,
    route: Option<(u64, Arc<SubcConsumer>)>,
    call: Call,
    module: String,
) -> Answer {
    match call {
        Call::Pair(ticket) => {
            let shown = ticket.target(Half::Shown).clone();
            let above = ticket.target(Half::Above).clone();
            let reply = pair(route.as_ref(), ticket.module(), &shown, &above).await;
            answer(owner, epoch, ReplyTurn::Read, move |s| {
                accept(s, owner, |active, rules, machine| {
                    if active.pair_busy.as_ref() != Some(&ticket) {
                        return None;
                    }
                    active.pair_busy = None;
                    let reply = active
                        .draft
                        .checked_reply(reply.as_ref().map(|(schema, pair)| PairReply {
                            shown_target: &shown,
                            above_target: &above,
                            schema,
                            pair,
                        }));
                    match &mut active.opening {
                        Some(Opening::Preparing(pending)) => {
                            let next = pending.pair_finished(&ticket, reply, rules, machine);
                            active.prepared(next)
                        }
                        Some(Opening::Reviewed(review)) => {
                            let was_ready = matches!(
                                review.state(),
                                alfonso_core::panes::settings::shared::ReviewState::Approvable
                            );
                            review.pair_finished(&ticket, reply, rules, machine);
                            active.verified_stale = was_ready && reply.is_some() && matches!(review.state(),
                                alfonso_core::panes::settings::shared::ReviewState::NotApprovable { cause: super::Cause::Invalidated });
                            None
                        }
                        None => None,
                    }
                });
            })
        }
        Call::Status(ticket) => {
            let filter = None;
            let rows = match &route {
                Some(route) => checked(Some(route), route.1.config_fleet_status(filter.clone()))
                    .await
                    .ok(),
                None => None,
            };
            let turn = match ticket.phase() {
                StatusPhase::Observe => ReplyTurn::Proof,
                StatusPhase::PostLoss => ReplyTurn::Handoff,
                _ => ReplyTurn::Read,
            };
            answer(owner, epoch, turn, move |s| {
                if ticket.phase() == StatusPhase::PostLoss {
                    let now = crate::gate::now(s);
                    let gate = &mut s.windows.get_mut(owner.window).gate;
                    let Some((active, rules, machine)) = parts(&mut s.data.approval_keys, owner)
                    else {
                        return;
                    };
                    let Some(Opening::Reviewed(review)) = &mut active.opening else {
                        return;
                    };
                    let reply = RetryReply {
                        ticket: &ticket,
                        owner,
                        actual_filter: filter.as_deref(),
                        rows: rows.as_deref(),
                        now,
                    };
                    if let Some(handoff) = review.retry_finished(reply, gate, rules, machine) {
                        send(s, owner, Call::Publish(handoff));
                    }
                    return;
                }
                accept(s, owner, |active, rules, machine| {
                    match &mut active.opening {
                        Some(Opening::Preparing(pending)) => {
                            let next = pending.status_finished(
                                &ticket,
                                filter.as_deref(),
                                rows.as_deref(),
                                rules,
                                machine,
                            );
                            active.prepared(next)
                        }
                        Some(Opening::Reviewed(review))
                            if ticket.phase() == StatusPhase::Observe =>
                        {
                            review.observe_finished(
                                &ticket,
                                filter.as_deref(),
                                rows.as_deref(),
                                rules,
                                machine,
                            );
                            None
                        }
                        _ => None,
                    }
                });
            })
        }
        Call::Plan(plan) => {
            let reply = match &route {
                Some(route) => {
                    checked(
                        Some(route),
                        route.1.config_plan_fleet(plan.base_generations, plan.edit),
                    )
                    .await
                }
                None => Err(ApprovalKeys::shared_not_sent()),
            };
            answer(owner, epoch, ReplyTurn::Read, move |s| {
                accept(s, owner, |active, rules, machine| {
                    let Some(Opening::Preparing(pending)) = &mut active.opening else {
                        return None;
                    };
                    let next = pending.plan_finished(plan.ticket, reply, rules, machine);
                    active.prepared(next)
                });
            })
        }
        Call::Compare(serial) => {
            let shown = ShowTarget {
                through: None,
                project_id: None,
            };
            let above = ShowTarget {
                through: Some("fleet"),
                project_id: None,
            };
            let reply = pair(route.as_ref(), &module, &shown, &above).await;
            answer(owner, epoch, ReplyTurn::Read, move |s| {
                let mut rebased = None;
                let zone = super::counted_zone(s);
                accept(s, owner, |active, rules, machine| {
                    if active.comparing != Some((serial, epoch)) {
                        return None;
                    }
                    active.comparing = None;
                    match reply.as_ref().and_then(|(schema, pair)| {
                        active.draft.recompare(schema, pair, zone.as_deref()).ok()
                    }) {
                        Some(Some(draft)) => {
                            rebased = Some(draft.clone());
                            active.draft = draft;
                            active.begin(rules, machine)
                        }
                        Some(None) => {
                            active.comparison = Some(true);
                            None
                        }
                        None => {
                            active.comparison = Some(false);
                            None
                        }
                    }
                });
                if let Some(draft) = rebased {
                    *s.data.approval_keys.shared_reviews.shown += 1;
                    if let Some(limit) = draft.limit() {
                        crate::panes::analytics::budget_shared::rebased(s, owner, limit);
                    }
                }
            })
        }
        Call::Publish(_) => unreachable!("publication is sent only at handoff"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn publish_without_a_checked_route_is_not_sent() {
        let request = wire::request(wire::Op::FleetSettingPublish, &serde_json::json!({}));
        let error = publish_once(None, request).await.unwrap_err();
        assert!(matches!(error, CallError::NotSent(_)));
        use wire::setting_status::{PublishCause, PublishDisposition, decode_publish_reply};
        assert!(
            matches!(
                decode_publish_reply("unrouted", Err(&error)).disposition(),
                PublishDisposition::NotApprovable {
                    cause: PublishCause::NotSent(_)
                }
            ),
            "a request that never opened a route must not be reported as a lost reply"
        );
    }
}

#[cfg(test)]
pub(super) mod window_tests;
