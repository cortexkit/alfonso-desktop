//! This app's own side of pairing with this computer's computers in one
//! step: the open's request, the account library's batch run over the app's
//! local route, and each computer's state as the run reports it.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};

use alfonso_core::gate::Operation;
use alfonso_core::panes::computers::one_step::{Action, Computer, Standing};
use alfonso_core::wire::remote_pairing_batch::{Opened, Write, WriteStatus};
use alfonso_core::wire::{Op, call_options};
use alfonso_fed::batch::{
    BatchProgress, BatchTarget, BatchTargetState, ConfirmerState, LocalRoute, Method, Notices,
    RouteError, TargetCode,
};
use alfonso_fed::{BatchRun, PairingFailure, PairingStatus};
use subc_client_rs::{CallError, SubcConsumer, SubscribeOptions};

use super::{Driver, Waker};
use crate::panes::computers::one_step::Owner;
use crate::state::App;

/// The run this app follows, from the open's answer until the card is put away.
#[derive(Default)]
pub(crate) struct LocalBatch {
    /// The batch whose run was asked for, so it is asked for once.
    started: Option<String>,
    run: Option<BatchRun>,
    /// Why the run couldn't start, in words for the person.
    pub(crate) failed: Option<String>,
    /// The run's latest state.
    pub(crate) progress: Option<BatchProgress>,
    /// What Check again learned of a computer whose answer was lost, by key.
    checked: HashMap<String, Option<PairingStatus>>,
    events: Option<(Sender<Event>, Receiver<Event>)>,
    /// Stands in for the account's key in a test, which has no account library.
    #[cfg(test)]
    pub(crate) device_key: Option<String>,
}

enum Event {
    Started(String, Result<BatchRun, String>),
    Progress(String, BatchProgress),
    Checked(String, Option<PairingStatus>),
}

impl LocalBatch {
    fn sender(&mut self, waker: &Waker) -> impl Fn(Event) + Send + Sync + 'static {
        let (send, _) = self.events.get_or_insert_with(channel);
        let (send, waker) = (send.clone(), waker.clone());
        move |event| {
            if send.send(event).is_ok() {
                waker();
            }
        }
    }
}

impl Driver {
    /// This desktop's account key, in hex, while it is joined.
    pub(crate) fn device_key(&self) -> Option<String> {
        #[cfg(test)]
        if let Some(key) = &self.batch.device_key {
            return Some(key.clone());
        }
        self.runtime.as_ref()?.device_key().ok()
    }

    /// The open a press on this app's pair button authorizes: it names this
    /// app's account key and a fresh one-use id for this press.
    pub(crate) fn batch_open(&self) -> Option<(Operation, Write)> {
        let device_key = self.device_key()?;
        let request_id = alfonso_fed::batch::request_id();
        Some((
            Operation {
                kind: "callosum.remote_pairing_batch_open",
                target: device_key.clone(),
                choice: alfonso_core::panes::computers::one_step::pair_label(
                    alfonso_core::panes::computers::one_step::Who::ThisApp,
                )
                .into(),
            },
            Write::OpenLocal {
                device_key,
                request_id,
                window_id: None,
            },
        ))
    }

    /// Stops the computers not yet paired. Callosum is asked to cancel too,
    /// by the press that called this.
    pub(crate) fn cancel_batch(&mut self) {
        if let Some(run) = &self.batch.run {
            run.cancel();
        }
    }

    /// Forgets the run once the card is put away.
    pub(crate) fn put_away_batch(&mut self) {
        let events = self.batch.events.take();
        #[cfg(test)]
        let device_key = self.batch.device_key.take();
        self.batch = LocalBatch {
            events,
            #[cfg(test)]
            device_key,
            ..LocalBatch::default()
        };
    }

    /// Asks the account library how pairing with the computer with this key
    /// ended, without pairing again.
    pub(crate) fn check_batch_target(&mut self, key: &str) {
        #[cfg(test)]
        self.requests
            .push(alfonso_core::panes::computers::desktop::Action::Check);
        let (Some(connection), Some(runtime)) = (&self.connection, self.runtime.clone()) else {
            return;
        };
        let Some(target) = self
            .targets
            .as_ref()
            .and_then(|targets| targets.as_ref().ok())
            .and_then(|targets| targets.iter().find(|t| t.key.to_hex() == key))
            .map(|t| t.key)
        else {
            return;
        };
        let send = self.batch.sender(&connection.out.1);
        let key = key.to_owned();
        connection.runtime.spawn(async move {
            let status = alfonso_fed::desktop::check_again(&runtime, target)
                .await
                .ok()
                .flatten();
            send(Event::Checked(key, status));
        });
    }

    /// The name and short fingerprint this app's own copy of the account
    /// list gives the computer with this key, if it lists it.
    fn listed(&self, key: &str) -> Option<(String, String)> {
        let targets = self.targets.as_ref()?.as_ref().ok()?;
        let target = targets.iter().find(|t| t.key.to_hex() == key)?;
        Some((
            target.name.clone(),
            target.key.fingerprint()[..8].to_owned(),
        ))
    }

    /// The computers this computer offered, as this app's list names them,
    /// before the run reports on them.
    pub(crate) fn offered(&self, opened: &Opened) -> Vec<Computer> {
        opened
            .targets()
            .iter()
            .map(|target| {
                let (name, short_fp) = match self.listed(&target.target_key) {
                    Some((name, short_fp)) => (Some(name), short_fp),
                    // Not in this app's list: no name, and the key's own
                    // fingerprint, never the one this computer sent.
                    None => (None, short_fingerprint(&target.target_key)),
                };
                Computer {
                    name,
                    short_fp,
                    standing: Standing::Waiting,
                }
            })
            .collect()
    }

    /// The computers as the run reports them, with what Check again learned.
    pub(crate) fn computers(&self) -> Option<Vec<Computer>> {
        let progress = self.batch.progress.as_ref()?;
        if progress.targets.is_empty() {
            return None;
        }
        Some(
            progress
                .targets
                .iter()
                .map(|target| {
                    let key = target_key(target);
                    let checked = self.batch.checked.get(&key);
                    Computer {
                        name: target.computer.name.clone(),
                        short_fp: target.computer.short_fingerprint.clone(),
                        standing: standing(target, checked, key),
                    }
                })
                .collect(),
        )
    }

    /// How this app's own side stands with the computer `fingerprint`, once
    /// the run reports on it.
    pub(crate) fn batch_standing(&self, fingerprint: &str) -> Option<Standing> {
        let targets = &self.batch.progress.as_ref()?.targets;
        targets.iter().find_map(|target| {
            let key = target_key(target);
            let computer = alfonso_fed::PublicKey::from_hex(&key).ok()?;
            (computer.fingerprint() == fingerprint)
                .then(|| standing(target, self.batch.checked.get(&key), key.clone()))
        })
    }

    /// Asks the account how pairing with the computer `fingerprint` ended, and
    /// has its connections checked. Both are reads.
    pub(crate) fn read_pairing(&mut self, fingerprint: &str) {
        self.check_connections();
        let lost = matches!(
            self.batch_standing(fingerprint),
            Some(Standing::NoAnswer { .. })
        );
        if lost && let Some(key) = self.target_key(fingerprint) {
            self.check_batch_target(&key.to_hex());
        }
    }

    /// Whether the run has ended, or never got going.
    pub(crate) fn batch_ended(&self) -> bool {
        self.batch.failed.is_some()
            || self
                .batch
                .progress
                .as_ref()
                .is_some_and(|progress| progress.end.is_some())
    }
}

fn target_key(target: &BatchTarget) -> String {
    serde_json::to_value(target.computer.target_key)
        .ok()
        .and_then(|value| value.as_str().map(str::to_owned))
        .unwrap_or_default()
}

/// The first 8 hex characters of the fingerprint of a key, as the account
/// library computes it: the key's SHA-256.
fn short_fingerprint(key: &str) -> String {
    alfonso_fed::PublicKey::from_hex(key)
        .map(|key| key.fingerprint()[..8].to_owned())
        .unwrap_or_else(|_| key.chars().take(8).collect())
}

/// A computer's standing from the run's report.
pub(crate) fn standing(
    target: &BatchTarget,
    checked: Option<&Option<PairingStatus>>,
    key: String,
) -> Standing {
    use BatchTargetState as S;
    let refused = |code: Option<TargetCode>| match code {
        Some(TargetCode::NotAllowed | TargetCode::ClassNotAllowed) => Standing::NotAllowed,
        Some(
            TargetCode::TargetUnavailable | TargetCode::NotPaired | TargetCode::NotAccountDevice,
        ) => Standing::Unreachable,
        Some(TargetCode::Busy) => Standing::Busy,
        Some(TargetCode::Expired) => Standing::Expired,
        Some(TargetCode::Declined) => Standing::Cancelled,
        Some(TargetCode::Failed) | None => Standing::Failed,
    };
    match target.state {
        S::Waiting => Standing::Waiting,
        S::Pairing if target.confirmer_state == ConfirmerState::Waiting => Standing::Waiting,
        S::Pairing | S::AwaitingGrant => Standing::Pairing,
        S::Granted => Standing::Paired,
        S::KeyDisagrees => Standing::LeftOut {
            offered: target.computer.offered_name.clone(),
        },
        S::AlreadyPaired => Standing::AlreadyPaired,
        S::Declined => Standing::NotChosen,
        S::Skipped(code) => refused(Some(code)),
        S::Expired => Standing::Expired,
        S::Mismatch => Standing::Intercepted,
        S::NotGranted(PairingFailure::ClassNotAllowed) => Standing::NotAllowed,
        S::NotGranted(_) => refused(target.confirmer_code),
        S::ResultNotReceived => match checked {
            Some(Some(PairingStatus::Granted | PairingStatus::Superseded { pinned: true })) => {
                Standing::Paired
            }
            Some(Some(PairingStatus::NotGranted)) => Standing::Failed,
            _ => Standing::NoAnswer {
                check: Some(Action::Check(key)),
            },
        },
        S::Cancelled => Standing::Cancelled,
    }
}

/// The app's local route to this computer's Callosum, over the connection
/// to its daemon.
struct Route(Arc<SubcConsumer>, Option<super::companion::Offer>);

pub(super) fn companion_route(
    consumer: Arc<SubcConsumer>,
    offer: super::companion::Offer,
) -> Arc<dyn LocalRoute> {
    Arc::new(Route(consumer, Some(offer)))
}

fn route_error(error: &CallError) -> RouteError {
    match error {
        CallError::Module(_) => RouteError::Refused,
        _ => RouteError::Closed,
    }
}

type Reply<T> = std::pin::Pin<Box<dyn std::future::Future<Output = T> + Send + 'static>>;

impl LocalRoute for Route {
    fn call(
        &self,
        method: Method,
        params: serde_json::Value,
    ) -> Reply<Result<Vec<u8>, RouteError>> {
        let consumer = self.0.clone();
        let offer = self.1.clone();
        let op = match method {
            Method::Accept => Op::CallosumRemotePairingOfferAccept,
            Method::Report => Op::CallosumRemotePairingOfferReport,
        };
        Box::pin(async move {
            if let Some(offer) = offer {
                return offer
                    .send(&consumer, op, &params)
                    .await
                    .map_err(|error| route_error(&error));
            }
            let (target, identity, body) = alfonso_core::wire::request(op, &params);
            alfonso_core::wire::call(&consumer, target, identity, body, call_options())
                .await
                .map_err(|error| route_error(&error))
        })
    }

    fn watch(&self, params: serde_json::Value) -> Reply<Result<Notices, RouteError>> {
        let consumer = self.0.clone();
        let offer = self.1.clone();
        Box::pin(async move {
            let (target, identity, body) =
                alfonso_core::wire::request(Op::CallosumRemotePairingOfferWatch, &params);
            let options = SubscribeOptions::default();
            let mut watch = if let Some(offer) = offer {
                let route = offer
                    .open(&consumer, target, identity, call_options())
                    .await
                    .map_err(|error| route_error(&error))?;
                consumer.subscribe_route(&route, body, options).await
            } else {
                consumer.subscribe(target, identity, body, options).await
            }
            .map_err(|error| route_error(&error))?;
            let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
            tokio::spawn(async move {
                // The runner never opens this watch again: when it ends, it
                // ends this app's side.
                loop {
                    tokio::select! {
                        () = tx.closed() => return,
                        bytes = watch.events().recv() => match bytes {
                            Some(bytes) => {
                                if tx.send(Ok(bytes)).is_err() {
                                    return;
                                }
                            }
                            None => break,
                        },
                    }
                }
                if let Err(error) = alfonso_core::wire::ended(&mut watch).await {
                    let _ = tx.send(Err(route_error(&error)));
                }
            });
            Ok(rx)
        })
    }
}

/// Starts this app's run once Callosum answered its open, and takes what the
/// run reports. True when something the card shows changed.
pub(crate) fn poll(s: &mut App) -> bool {
    let changed = take(s);
    let Some((batch_id, reply, request_id, echoed_ours)) = due(s) else {
        return changed;
    };
    let consumer = s
        .live
        .as_ref()
        .and_then(|live| live.consumer.get().cloned());
    let driver = &mut s.panes.computers.account;
    driver.batch.started = Some(batch_id.clone());
    if !echoed_ours {
        driver.batch.failed = Some(
            concat!(
                alfonso_core::module_name!(CALLOSUM),
                " answered another request."
            )
            .into(),
        );
        return true;
    }
    let (Some(connection), Some(runtime), Some(consumer)) =
        (&driver.connection, driver.runtime.clone(), consumer)
    else {
        alfonso_core::log_line!("pairing: no account library or connection for this app's side");
        return true;
    };
    let send = driver.batch.sender(&connection.out.1);
    connection.runtime.spawn(async move {
        let route: Arc<dyn LocalRoute> = Arc::new(Route(consumer, None));
        let started = runtime
            .pair_with_all(reply, &request_id, route)
            .await
            .map_err(|error| super::refusal_words(&error));
        let states = started.as_ref().ok().map(BatchRun::states);
        send(Event::Started(batch_id.clone(), started));
        let Some(mut states) = states else {
            return;
        };
        loop {
            let progress = states.borrow_and_update().clone();
            let ended = progress.end.is_some();
            send(Event::Progress(batch_id.clone(), progress));
            if ended || states.changed().await.is_err() {
                return;
            }
        }
    });
    true
}

/// The open answer whose run is due: this app's own batch, answered, and not
/// started yet. With it, whether the answer echoes the id the press sent:
/// only an answer to this app's own press may start its side.
fn due(s: &App) -> Option<(String, serde_json::Value, String, bool)> {
    // Both are this app's own: from its card, or taken along with a pairing.
    if !matches!(
        s.panes.computers.one_step.owner,
        Some(Owner::ThisApp | Owner::Together)
    ) {
        return None;
    }
    let Some((Write::OpenLocal { request_id, .. }, WriteStatus::Answered(Ok(_)))) =
        s.data.one_step.open()
    else {
        return None;
    };
    let Some(Opened::Local {
        batch_id,
        reply,
        request_id: echoed,
        ..
    }) = s.data.one_step.opened()
    else {
        return None;
    };
    if s.panes.computers.account.batch.started.as_deref() == Some(batch_id.as_str()) {
        return None;
    }
    Some((
        batch_id.clone(),
        reply.clone(),
        request_id.clone(),
        echoed == request_id,
    ))
}

/// Takes the run's reports for the batch still shown.
fn take(s: &mut App) -> bool {
    let held = &s.panes.computers.account.batch;
    let Some((_, incoming)) = &held.events else {
        return false;
    };
    let events: Vec<Event> = incoming.try_iter().collect();
    if events.is_empty() {
        return false;
    }
    let batch = &mut s.panes.computers.account.batch;
    for event in events {
        match event {
            Event::Started(id, result) if batch.started.as_ref() == Some(&id) => match result {
                Ok(run) => batch.run = Some(run),
                Err(words) => batch.failed = Some(words),
            },
            Event::Progress(id, progress) if batch.started.as_ref() == Some(&id) => {
                batch.progress = Some(progress);
            }
            Event::Checked(key, status) => {
                batch.checked.insert(key, status);
            }
            _ => {}
        }
    }
    true
}

#[cfg(test)]
impl LocalBatch {
    /// Stands in for a run's report in a test.
    pub(crate) fn report_for_test(&mut self, batch_id: &str, progress: BatchProgress) {
        self.started = Some(batch_id.into());
        self.progress = Some(progress);
    }

    /// Whether the run was asked for, for the batch with this id.
    pub(crate) fn started_for_test(&self) -> Option<&str> {
        self.started.as_deref()
    }
}
