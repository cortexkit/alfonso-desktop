//! One computer's previously approved pairing and key registration at a time.

use std::collections::HashSet;
use std::sync::Arc;
use std::time::Instant;

use alfonso_core::approval_registration::ApprovalKey;
use alfonso_core::panes::computers::{
    companion::{PairingAnswer, Pairings},
    connected,
};
use alfonso_core::wire::{
    Op, companion as protocol,
    paired_approval::registration,
    remote_pairing_batch::{self, Opened},
};
use alfonso_fed::{FedRuntime, PublicKey, batch::BatchTargetState};
use subc_client_rs::{CallError, SubcConsumer};

use super::{Offer, Work, may_run};
use crate::state::App;

#[derive(Default)]
pub(in crate::source::desktop_account) struct Pairing {
    account: Option<String>,
    rules: Pairings,
    work: Option<Work<Finished>>,
    confirms: HashSet<String>,
}

struct Finished {
    answer: PairingAnswer,
    confirm_left: bool,
    registered: bool,
}

impl Pairing {
    pub(in crate::source::desktop_account) fn active(&self) -> Option<&str> {
        self.rules.active()
    }
}

pub(super) fn poll(s: &mut App, tx: &mut rune::Tx, now: Instant) -> bool {
    if !may_run(s) {
        return false;
    }
    let app = &s.panes.computers.account;
    let account = if app.ended.is_some() || app.companion.mark.is_some() {
        None
    } else {
        app.account_id().map(str::to_owned)
    };
    let before = app.companion.pairing.active().map(str::to_owned);
    if account != app.companion.pairing.account {
        let held = &mut crate::shown::Shown::quiet(&mut s.panes.computers)
            .account
            .companion
            .pairing;
        *held = Pairing {
            account: account.clone(),
            ..Pairing::default()
        };
    }
    let Some(account) = account else {
        return before.is_some();
    };
    let Some(inventory) = s.data.computers.inventory.as_ref() else {
        return false;
    };
    let Some(offer) = s.data.companion_offer.clone().filter(|offer| offer.pairs) else {
        return false;
    };
    let Some(live) = s.live.as_ref() else {
        return false;
    };
    let Some(consumer) = live
        .consumer
        .get()
        .filter(|consumer| consumer.current_epoch() == offer.epoch)
        .cloned()
    else {
        return false;
    };
    let app = &s.panes.computers.account;
    let Some(runtime) = app.runtime.clone() else {
        return false;
    };
    let candidates: Vec<_> = inventory
        .devices
        .iter()
        .filter_map(|device| {
            let id = device.fingerprint.as_str();
            (device.class == "computer"
                && device
                    .remote_pairing
                    .as_ref()
                    .is_some_and(|permission| permission.one_app)
                && (!app.paired(id) || app.companion.pairing.confirms.contains(id)))
            .then(|| {
                app.target_key(id)
                    .map(|key| (id, connected(Some(device)), key))
            })
            .flatten()
        })
        .collect();
    let can_start = !app.busy
        && app.pairing.is_none()
        && s.data.one_step.ended()
        && s.panes.computers.together.adds_to().is_none();
    let approval = s.data.approval_keys.prepare_companion_key(live.out.clone());
    let app = &mut crate::shown::Shown::quiet(&mut s.panes.computers).account;
    let held = &mut app.companion.pairing;
    let rows: HashSet<_> = inventory
        .devices
        .iter()
        .map(|row| row.fingerprint.as_str())
        .collect();
    let listed = |id: &str| rows.contains(id);
    held.rules.retain(listed);
    held.confirms.retain(|id| listed(id));
    if held.active().is_none() {
        held.work = None;
    }
    for row in &inventory.devices {
        held.rules.saw(&row.fingerprint, connected(Some(row)));
    }
    if let Some(result) = Work::take(&mut held.work)
        && let Some(id) = held.active().map(str::to_owned)
    {
        if result.confirm_left {
            held.confirms.insert(id.clone());
        } else {
            held.confirms.remove(&id);
        }
        held.rules.answered(
            result.answer,
            inventory
                .devices
                .iter()
                .find(|row| row.fingerprint == id)
                .is_some_and(|row| connected(Some(row))),
            now,
        );
        if result.registered {
            s.data.approval_keys.companion_key_changed(&id);
        }
    }
    if let Some(connection) = &app.connection
        && can_start
        && held.work.is_none()
        && let Ok(device_key) = runtime.device_key()
        && let Some(computer) = held
            .rules
            .claim(now, candidates.iter().map(|(id, online, _)| (*id, *online)))
        && let Some((_, _, target_key)) = candidates.iter().find(|(id, _, _)| *id == computer)
    {
        let confirm_only = held.confirms.contains(&computer);
        let pairing = Attempt {
            account,
            computer,
            target_key: *target_key,
            device_key,
            runtime,
            consumer,
            offer,
        };
        held.work = Some(Work::start(
            &connection.runtime,
            connection.out.1.clone(),
            pairing.run(confirm_only, approval),
        ));
    } else if can_start
        && let Some(after) = held
            .rules
            .next_retry(candidates.iter().map(|(id, online, _)| (*id, *online)))
        && after > now
    {
        tx.wake_after(after.duration_since(now));
    }
    before.as_deref() != held.active()
}

struct Attempt {
    account: String,
    computer: String,
    target_key: PublicKey,
    device_key: String,
    runtime: Arc<FedRuntime>,
    consumer: Arc<SubcConsumer>,
    offer: Offer,
}

impl Attempt {
    async fn run(
        self,
        confirm_only: bool,
        approval: impl FnOnce() -> Option<ApprovalKey> + Send + 'static,
    ) -> Finished {
        let finished = Finished {
            answer: PairingAnswer::Finished,
            confirm_left: false,
            registered: false,
        };
        match self.offer.read_account(&self.consumer).await {
            protocol::Membership::Account(account) if account == self.account => {}
            protocol::Membership::Unknown => {
                return Finished {
                    answer: PairingAnswer::AskAgain,
                    confirm_left: confirm_only,
                    ..finished
                };
            }
            _ => return finished,
        }
        if !confirm_only {
            match self.open_and_pair().await {
                Some(PairingAnswer::AskAgain) => {
                    return Finished {
                        answer: PairingAnswer::AskAgain,
                        ..finished
                    };
                }
                Some(PairingAnswer::Finished) => {}
                None => return finished,
            }
        }
        let Ok(Some(key)) = tokio::task::spawn_blocking(approval).await else {
            return finished;
        };
        if self.runtime.account_id().ok().as_deref() != Some(self.account.as_str()) {
            return finished;
        }
        let params = protocol::confirm(&self.computer, &self.device_key, &key);
        let reply = self
            .offer
            .send(&self.consumer, Op::CallosumApprovalKeyConfirm, &params)
            .await;
        if reply.as_ref().is_err_and(try_again) {
            return Finished {
                answer: PairingAnswer::AskAgain,
                confirm_left: true,
                ..finished
            };
        }
        Finished {
            registered: reply.is_ok_and(|bytes| registration::decode_confirm(&bytes).is_ok()),
            ..finished
        }
    }

    async fn open_and_pair(&self) -> Option<PairingAnswer> {
        let request_id = alfonso_fed::batch::request_id();
        let params = protocol::batch(&self.computer, &self.device_key, &request_id);
        let bytes = match self
            .offer
            .send(&self.consumer, Op::CallosumRemotePairingBatchOpen, &params)
            .await
        {
            Ok(bytes) => bytes,
            Err(error) if try_again(&error) => return Some(PairingAnswer::AskAgain),
            Err(_) => return None,
        };
        let Opened::Local {
            request_id: echoed,
            reply,
            targets,
            ..
        } = remote_pairing_batch::open_reply(&bytes)?
        else {
            return None;
        };
        if echoed != request_id
            || targets.len() != 1
            || targets[0].target_key != self.target_key.to_hex()
            || self.consumer.current_epoch() != self.offer.epoch
        {
            return None;
        }
        let run = self
            .runtime
            .pair_with_all(
                reply,
                &request_id,
                super::super::batch::companion_route(self.consumer.clone(), self.offer.clone()),
            )
            .await
            .ok()?;
        let mut states = run.states();
        let progress = states
            .wait_for(|progress| progress.end.is_some())
            .await
            .ok()?;
        progress
            .targets
            .iter()
            .any(|target| {
                matches!(
                    target.state,
                    BatchTargetState::Granted | BatchTargetState::AlreadyPaired
                )
            })
            .then_some(PairingAnswer::Finished)
    }
}

fn try_again(error: &CallError) -> bool {
    protocol::peer_offline(error) || !matches!(error, CallError::Module(_))
}
