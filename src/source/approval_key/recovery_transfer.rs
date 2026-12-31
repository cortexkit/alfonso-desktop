//! The local card that gives this computer’s recovery key to another one.

use std::{
    collections::BTreeMap,
    sync::{Arc, Weak},
    time::{Duration, Instant},
};

use alfonso_core::{
    approval_registration::LiveRoutes,
    gate::Press,
    panes::ask_dialog::approval::recovery_transfer as words,
    recovery_transfer_card::{self as transfer, Filing, Outcome, Time, VaultRefusal},
    wire::{
        self, Op,
        conn::Conn,
        consent::{self, Card, served_time::Reading},
        recovery::transfer as status,
    },
};
use serde_json::Value;
use subc_client_rs::{CallError, CallOptions, RouteHandle, SubcConsumer};

use super::{Data, Live, live_routes::Routes};
use crate::state::{App, WindowId};

#[derive(Clone)]
struct Route {
    owner: Weak<crate::source::connection::Slot>,
    consumer: Arc<SubcConsumer>,
    epoch: u64,
}

impl PartialEq for Route {
    fn eq(&self, other: &Self) -> bool {
        self.epoch == other.epoch
            && self.owner.ptr_eq(&other.owner)
            && Arc::ptr_eq(&self.consumer, &other.consumer)
    }
}

impl Route {
    fn current(&self) -> bool {
        self.epoch != 0
            && self.consumer.current_epoch() == self.epoch
            && self.owner.upgrade().is_some_and(|owner| {
                owner
                    .get()
                    .is_some_and(|consumer| Arc::ptr_eq(consumer, &self.consumer))
            })
    }

    async fn open(&self, op: Op) -> Option<RouteHandle> {
        let (target, identity, _) = wire::request(op, &Value::Null);
        let mut options = wire::call_options();
        options.route_retry.max_attempts = 1;
        if !self.current() {
            return None;
        }
        let handle = self
            .consumer
            .open_route(target, identity, options)
            .await
            .ok()?;
        self.current().then_some(handle)
    }

    // A request sent on an open route handle is never retried automatically.
    async fn once(
        &self,
        handle: &RouteHandle,
        op: Op,
        params: &Value,
        options: CallOptions,
    ) -> Option<Result<Vec<u8>, CallError>> {
        if !self.current() {
            return None;
        }
        let (_, _, body) = wire::request(op, params);
        let (_, reply) = self
            .consumer
            .request_cancellable_with_reply(handle, body, false, options);
        Some(reply.await.map(|reply| reply.into_body()))
    }

    async fn read(&self, handle: &RouteHandle, params: &Value) -> Option<Read> {
        let sent = Instant::now();
        let body = self
            .once(handle, Op::ConsentGet, params, wire::call_options())
            .await?
            .ok()?;
        if !self.current() {
            return None;
        }
        let card = consent::card_from_bytes(&body).ok()?;
        Some(Read {
            clock: Reading::of_card(&body, sent),
            card,
            body,
        })
    }
}

struct Read {
    card: Card,
    clock: Option<Reading>,
    body: Vec<u8>,
}

#[derive(Clone, PartialEq)]
struct Basis {
    route: Route,
    filing: Arc<Filing>,
}

/// Everything that keeps Give recovery key valid in the window that drew it.
#[derive(Clone, PartialEq)]
pub(crate) struct Painted {
    basis: Basis,
}

#[derive(Default)]
pub(crate) struct Transfers {
    cards: BTreeMap<String, Held>,
    speech: Vec<(WindowId, String)>,
}

struct Held {
    basis: Basis,
    opened: Arc<()>,
    read: Option<Read>,
    checking: bool,
    finished: Option<Finished>,
    failure: Option<String>,
    following: Option<Arc<()>>,
    read_after_removal: bool,
    refresh_clock: bool,
}

pub(crate) struct Finished {
    pub(crate) outcome: Outcome,
    pub(crate) choice: Option<String>,
    pub(crate) delivered: bool,
    uncertain: Option<String>,
}

impl Transfers {
    pub(crate) fn finished(&self, card: &Card) -> Option<&Finished> {
        let held = self.cards.get(&card.id)?;
        (card.recovery_transfer.as_ref() == Some(&held.basis.filing))
            .then_some(held.finished.as_ref())?
    }

    pub(crate) fn checking(&self, id: &str) -> bool {
        self.cards.get(id).is_some_and(|held| held.checking)
    }

    pub(crate) fn latest(&self, card: &Card) -> Option<&Card> {
        let held = self.cards.get(&card.id)?;
        (card.recovery_transfer.as_ref() == Some(&held.basis.filing))
            .then_some(&held.read.as_ref()?.card)
    }

    pub(crate) fn failure(&self, id: &str) -> Option<&str> {
        self.cards.get(id)?.failure.as_deref()
    }

    pub(crate) fn remaining(&self, card: &Card) -> Option<i64> {
        let held = self.cards.get(&card.id)?;
        let filing = card.recovery_transfer.as_ref()?;
        (filing == &held.basis.filing).then_some(())?;
        Some(filing.left_ms(held.read.as_ref()?.clock?, Instant::now()))
    }
}

fn known_route(s: &App, card: &Card) -> Option<Basis> {
    if s.data.approvals.computer_of(&card.id).is_some()
        || !alfonso_core::panes::ask_dialog::approval::recovery_transfer::words_match(card)
    {
        return None;
    }
    let filing = card.recovery_transfer.clone()?;
    let live = s.live.as_ref()?;
    let routes = Routes::for_data(&live.consumer, &s.data, None);
    let route = routes.here()?;
    if !filing.pending_here(card, route.computer()) {
        return None;
    }
    let Conn::Here(consumer) = route.conn()? else {
        return None;
    };
    let alfonso_core::approval_registration::RouteGeneration::Here(epoch) = route.generation()
    else {
        return None;
    };
    if !s.data.local_vault.asks_to_give_recovery_key(Some(epoch)) {
        return None;
    }
    Some(Basis {
        route: Route {
            owner: Arc::downgrade(&live.consumer),
            consumer: consumer.clone(),
            epoch,
        },
        filing,
    })
}

pub(crate) enum Readiness {
    Unreadable,
    Time(Time),
    Ready(Painted),
}

pub(crate) fn readiness(s: &App, card: &Card) -> Readiness {
    let Some(basis) = known_route(s, card) else {
        return Readiness::Unreadable;
    };
    let reading = s
        .data
        .approval_keys
        .recovery_transfers
        .cards
        .get(&card.id)
        .filter(|held| held.basis == basis)
        .and_then(|held| held.read.as_ref());
    if reading.is_some_and(|read| !matches_read(&basis.filing, &read.card)) {
        return Readiness::Unreadable;
    }
    let time = basis
        .filing
        .time(reading.and_then(|read| read.clock), Instant::now());
    if matches!(time, Time::Now(_)) {
        Readiness::Ready(Painted { basis })
    } else {
        Readiness::Time(time)
    }
}

pub(crate) fn follows(s: &App) -> bool {
    !s.data.approval_keys.recovery_transfers.speech.is_empty()
        || s.live.is_some()
            && (s.data.approval_declarations().recovery_epoch.is_some()
                || !s.data.approval_keys.recovery_transfers.cards.is_empty())
}

/// The poll step, not the draw, reads the card whose sheet the person opened.
pub(crate) fn follow(s: &mut App, open: &[String]) {
    for (window, words) in std::mem::take(&mut s.data.approval_keys.recovery_transfers.speech) {
        crate::source::screen_reader::feedback::queue(s, window, words);
    }
    let Some(live) = s.live.as_ref() else { return };
    // Drop the read subscription when the sheet closes. An approval already
    // confirmed never goes back to pending just because delivery is unknown.
    let declarations = s.data.approval_declarations();
    for (id, held) in &mut s.data.approval_keys.recovery_transfers.cards {
        if !open.contains(id)
            || !held.basis.route.current()
            || declarations.recovery_epoch != Some(held.basis.route.epoch)
            || live
                .consumer
                .get()
                .is_none_or(|current| !Arc::ptr_eq(current, &held.basis.route.consumer))
        {
            held.following = None;
        } else if held.following.is_none()
            && let Some(finished) = &held.finished
            && !finished.delivered
            && (finished.outcome == Outcome::Ours || finished.uncertain.is_some())
        {
            let claim = Arc::new(());
            live.recovery_transfer_follow(
                held.basis.clone(),
                &claim,
                finished.uncertain.clone(),
                declarations,
            );
            held.following = Some(claim);
        }
    }
    s.data
        .approval_keys
        .recovery_transfers
        .cards
        .retain(|id, held| open.contains(id) || held.checking || held.finished.is_some());
    for id in open {
        let Some(card) = s.data.approvals.cards.get(id) else {
            // A removal carries no reason. The last pending read can’t
            // distinguish expiry, withdrawal, and someone else’s answer.
            let held = &mut s.data.approval_keys.recovery_transfers.cards;
            if let Some(held) = held.get_mut(id)
                && !held.read_after_removal
                && held.finished.is_none()
                && !held.checking
                && held.basis.route.current()
                && declarations.recovery_epoch == Some(held.basis.route.epoch)
                && live
                    .consumer
                    .get()
                    .is_some_and(|consumer| Arc::ptr_eq(consumer, &held.basis.route.consumer))
            {
                held.read_after_removal = true;
                held.opened = Arc::new(());
                live.recovery_transfer_read(
                    held.basis.clone(),
                    held.opened.clone(),
                    held.basis
                        .filing
                        .read_params(declarations, &Conn::Here(held.basis.route.consumer.clone())),
                    false,
                );
            }
            continue;
        };
        let Some(basis) = known_route(s, card) else {
            continue;
        };
        let params = basis
            .filing
            .read_params(declarations, &Conn::Here(basis.route.consumer.clone()));
        let held = &mut s.data.approval_keys.recovery_transfers.cards;
        if let Some(held) = held.get_mut(id)
            && held.basis == basis
            && held.refresh_clock
            && !held.checking
            && held.finished.is_none()
        {
            held.refresh_clock = false;
            held.opened = Arc::new(());
            live.recovery_transfer_read(basis, held.opened.clone(), params, true);
            continue;
        }
        if held
            .get(id)
            .is_some_and(|held| held.basis == basis || held.checking || held.finished.is_some())
        {
            continue;
        }
        let opened = Arc::new(());
        held.insert(
            id.clone(),
            Held {
                basis: basis.clone(),
                opened: opened.clone(),
                read: None,
                checking: false,
                finished: None,
                failure: None,
                following: None,
                read_after_removal: false,
                refresh_clock: false,
            },
        );
        live.recovery_transfer_read(basis, opened, params, true);
    }
}

/// A press allows only the displayed choice on the giving computer’s own connection.
pub(crate) fn allow(
    s: &mut App,
    window: WindowId,
    control: &str,
    card: &Card,
    painted: Painted,
    press: Press,
) {
    if s.data.approval_keys.recovery_transfers.checking(&card.id)
        || s.data
            .approval_keys
            .recovery_transfers
            .finished(card)
            .is_some()
        || s.data.approvals.cards.get(&card.id) != Some(card)
        || !matches!(readiness(s, card), Readiness::Ready(now) if now == painted)
    {
        return;
    }
    let operation = painted.basis.filing.operation(painted.basis.route.epoch);
    let Some(verification) = s.allows_verifying(window, control, &operation, press) else {
        return;
    };
    let declarations = s.data.approval_declarations();
    let keys = &mut s.data.approval_keys;
    let Some(held) = keys.recovery_transfers.cards.get_mut(&card.id) else {
        return;
    };
    held.checking = true;
    held.failure = None;
    let opened = held.opened.clone();
    let params = painted.basis.filing.read_params(
        declarations,
        &Conn::Here(painted.basis.route.consumer.clone()),
    );
    keys.changed();
    if let Some(live) = s.live.as_ref() {
        let out = live.out.clone();
        let label = words::answer(card, transfer::ALLOW).to_owned();
        live.runtime.spawn(async move {
            let attempt = Attempt {
                painted,
                opened,
                get: params,
                out: out.clone(),
            };
            let completion = attempt.run(declarations).await;
            drop(verification);
            out.change(move |data| {
                let receiver = &attempt.painted.basis.filing.transfer().receiver.name;
                let said = completion.spoken(&label, receiver);
                data.approval_keys
                    .recovery_transfers
                    .speech
                    .push((window, said));
                let id = attempt.painted.basis.filing.id();
                if let Some(held) = data.approval_keys.recovery_transfers.cards.get_mut(id)
                    && Arc::ptr_eq(&held.opened, &attempt.opened)
                {
                    held.checking = false;
                    held.read = completion.read;
                    held.refresh_clock = held.read.as_ref().and_then(|read| read.clock).is_none();
                    held.finished = completion.finished;
                    held.failure = completion.failure;
                }
                data.approval_keys.changed();
            });
        });
    }
}

#[derive(Default)]
struct Completion {
    read: Option<Read>,
    finished: Option<Finished>,
    failure: Option<String>,
}

impl Completion {
    fn spoken(&self, label: &str, receiver: &str) -> String {
        use crate::source::screen_reader::feedback;
        match &self.finished {
            Some(finished) if finished.outcome == Outcome::Ours => feedback::answered(label),
            Some(finished) => words::outcome(
                finished.outcome,
                receiver,
                finished.choice.as_deref(),
                finished.delivered,
            ),
            None => self
                .failure
                .clone()
                .unwrap_or_else(|| words::NOTHING_GIVEN.into()),
        }
    }
}

struct Attempt {
    painted: Painted,
    opened: Arc<()>,
    get: Value,
    out: crate::source::Out,
}

impl Attempt {
    async fn still_current(&self) -> bool {
        let (send, receive) = tokio::sync::oneshot::channel();
        let painted = self.painted.clone();
        let opened = self.opened.clone();
        if !self.out.change(move |data| {
            let _ = send.send(is_current(data, &painted, &opened));
        }) {
            return false;
        }
        receive.await == Ok(true) && self.painted.basis.route.current()
    }

    async fn run(&self, declarations: consent::Features) -> Completion {
        let mut done = Completion::default();
        let Basis { route, filing } = &self.painted.basis;
        let Some(handle) = route.open(Op::ConsentGet).await else {
            return done;
        };
        done.read = route.read(&handle, &self.get).await;
        let Some(read) = &done.read else { return done };
        if !matches_read(filing, &read.card) || !self.still_current().await {
            return done;
        }
        if !matches!(filing.time(read.clock, Instant::now()), Time::Now(_)) {
            return done;
        }
        let Some(answer) = self.ask_vault(read.clock).await else {
            return done;
        };
        let answer = match answer {
            Ok(answer) => answer,
            Err(VaultRefusal::TextNotSignable) => {
                // The vault could no longer approve this statement. Let the card’s
                // current state explain why instead of showing the vault’s refusal.
                done.read = route.read(&handle, &self.get).await;
                return done;
            }
            Err(refusal) => {
                done.failure = words::vault_refusal(refusal).map(str::to_owned);
                return done;
            }
        };

        // Verify the same statement and the giver’s fresh clock after the
        // system prompt. The earlier reading cannot tell if either changed.
        let final_read = route.read(&handle, &self.get).await;
        done.read = final_read;
        let Some(read) = &done.read else { return done };
        if !matches_read(filing, &read.card) || !self.still_current().await {
            return done;
        }
        if !filing.can_send(&answer, read.clock, Instant::now()) {
            return done;
        }

        let params = answer.allow_params(filing, declarations, &Conn::Here(route.consumer.clone()));
        let reply = route
            .once(&handle, Op::ConsentAnswer, &params, wire::call_options())
            .await;
        let mut outcome = Outcome::Unknown;
        let mut choice = None;
        match reply {
            Some(Ok(bytes)) => {
                outcome = transfer::outcome(filing, answer.digest(), &bytes);
                choice = transfer::answered_choice(&bytes);
            }
            Some(Err(CallError::Module(refusal))) if refusal.code == "elicitation_expired" => {
                outcome = Outcome::Expired
            }
            Some(Err(error)) if !wire::maybe_sent(&error) => {
                done.failure = Some(consent::describe_answer(&error));
                return done;
            }
            _ => {}
        }
        if outcome == Outcome::Unknown {
            // A lost answer is evidence to read, never to send again. Get
            // may need another route because the answer’s handle was closed.
            if let Some(handle) = route.open(Op::ConsentGet).await
                && let Some(read) = route.read(&handle, &self.get).await
            {
                outcome = transfer::outcome(filing, answer.digest(), &read.body);
                choice = transfer::answered_choice(&read.body);
                done.read = Some(read);
            }
        }
        done.finished = Some(Finished {
            outcome,
            choice,
            delivered: false,
            uncertain: (outcome == Outcome::Unknown).then(|| answer.digest().to_owned()),
        });
        done
    }

    async fn ask_vault(
        &self,
        clock: Option<Reading>,
    ) -> Option<Result<transfer::VaultAnswer, VaultRefusal>> {
        let Basis { route, filing } = &self.painted.basis;
        let op = Op::VaultApproverTransferAllow;
        let Some(handle) = route.open(op).await else {
            return Some(Err(VaultRefusal::NoReply));
        };
        if !self.still_current().await
            || !matches!(filing.time(clock, Instant::now()), Time::Now(_))
        {
            return None;
        }
        let reply = route
            .once(
                &handle,
                op,
                &filing.vault_params(),
                wire::operation_options(op, wire::call_options(), None),
            )
            .await?;
        Some(filing.vault_answer(reply.as_deref()))
    }
}

fn is_current(data: &Data, painted: &Painted, opened: &Arc<()>) -> bool {
    let id = painted.basis.filing.id();
    data.sign_ins_transport_epoch == Some(painted.basis.route.epoch)
        && super::card_demand::local_computer(data)
            .is_some_and(|id| painted.basis.filing.given_here(id))
        && data.approvals.computer_of(id).is_none()
        && data.approvals.cards.get(id).is_some_and(|card| {
            card.state == "pending"
                && card.recovery_transfer.as_ref() == Some(&painted.basis.filing)
        })
        && data
            .local_vault
            .asks_to_give_recovery_key(Some(painted.basis.route.epoch))
        && data
            .approval_keys
            .recovery_transfers
            .cards
            .get(id)
            .is_some_and(|held| held.checking && Arc::ptr_eq(&held.opened, opened))
}

fn matches_read(filing: &Filing, card: &Card) -> bool {
    card.id == filing.id()
        && card.state == "pending"
        && card.recovery_transfer.as_deref() == Some(filing)
}

impl Live {
    fn recovery_transfer_follow(
        &self,
        basis: Basis,
        claim: &Arc<()>,
        mut uncertain: Option<String>,
        declarations: consent::Features,
    ) {
        use serde_json::json;

        let out = self.out.clone();
        let claim = Arc::downgrade(claim);
        self.runtime.spawn(async move {
            let Basis { route, filing } = basis;
            let get = filing.read_params(declarations, &Conn::Here(route.consumer.clone()));
            while claim.strong_count() > 0 && route.current() {
                let result = if let Some(digest) = &uncertain {
                    match route.open(Op::ConsentGet).await {
                        Some(handle) if claim.strong_count() > 0 => route
                            .read(&handle, &get)
                            .await
                            .map(|read| {
                                (
                                    transfer::outcome(&filing, digest, &read.body),
                                    transfer::answered_choice(&read.body),
                                )
                            })
                            .filter(|(outcome, _)| *outcome != Outcome::Unknown)
                            .map(|(outcome, choice)| (outcome, choice, false)),
                        _ => None,
                    }
                } else {
                    match route.open(Op::VaultRecoveryTransferStatus).await {
                        Some(handle) if claim.strong_count() > 0 => {
                            let reply = route
                                .once(
                                    &handle,
                                    Op::VaultRecoveryTransferStatus,
                                    &json!({}),
                                    wire::call_options(),
                                )
                                .await;
                            reply
                                .as_ref()
                                .and_then(|reply| status::decode_status(reply.as_deref()).ok())
                                .filter(|status| filing.delivered(status))
                                .map(|_| (Outcome::Ours, None, true))
                        }
                        _ => None,
                    }
                };
                if let Some((outcome, choice, delivered)) = result {
                    let id = filing.id().to_owned();
                    let current = claim.clone();
                    if !out.change(move |data| {
                        let Some(held) = data.approval_keys.recovery_transfers.cards.get_mut(&id)
                        else {
                            return;
                        };
                        if !held
                            .following
                            .as_ref()
                            .is_some_and(|claim| current.ptr_eq(&Arc::downgrade(claim)))
                        {
                            return;
                        }
                        held.finished = Some(Finished {
                            outcome,
                            choice,
                            delivered,
                            uncertain: None,
                        });
                        data.approval_keys.changed();
                    }) || delivered
                        || outcome != Outcome::Ours
                    {
                        break;
                    }
                    uncertain = None;
                    continue;
                }
                tokio::time::sleep(Duration::from_secs(10)).await;
            }
        });
    }

    fn recovery_transfer_read(
        &self,
        basis: Basis,
        opened: Arc<()>,
        params: Value,
        need_clock: bool,
    ) {
        let out = self.out.clone();
        self.runtime.spawn(async move {
            // Retry while the open sheet needs a current clock. Leaving the
            // sheet ends the retry; reopening it starts a new read.
            while Arc::strong_count(&opened) > 1 && basis.route.current() {
                let read = match basis.route.open(Op::ConsentGet).await {
                    Some(handle) => basis.route.read(&handle, &params).await,
                    None => None,
                };
                let try_again = need_clock
                    && matches!(
                        basis
                            .filing
                            .time(read.as_ref().and_then(|read| read.clock), Instant::now()),
                        Time::ReadAgain | Time::ClockSetBack
                    );
                let id = basis.filing.id().to_owned();
                let claim = Arc::downgrade(&opened);
                if !out.change(move |data| {
                    let Some(held) = data.approval_keys.recovery_transfers.cards.get_mut(&id)
                    else {
                        return;
                    };
                    if !claim.ptr_eq(&Arc::downgrade(&held.opened))
                        || held.checking
                        || held.finished.is_some()
                    {
                        return;
                    }
                    let before = held.basis.filing.time(
                        held.read.as_ref().and_then(|read| read.clock),
                        Instant::now(),
                    );
                    let after = held
                        .basis
                        .filing
                        .time(read.as_ref().and_then(|read| read.clock), Instant::now());
                    let different = held.read.as_ref().map(|read| &read.card)
                        != read.as_ref().map(|read| &read.card);
                    held.read = read;
                    if before != after || different {
                        data.approval_keys.changed();
                    }
                }) || !try_again
                {
                    break;
                }
                tokio::time::sleep(Duration::from_secs(3)).await;
            }
        });
    }
}
