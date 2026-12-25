use std::{future::Future, pin::Pin, sync::Arc};

use cortexkit_fed_client::{
    ClientStore,
    remote_pairing::{
        PairingDetails as ClientDetails, PairingFailure, PairingHandle, PairingHooks,
        PairingRecord, PairingStartError, PairingState as ClientState,
        PairingStatus as ClientStatus, RemotePairingStore,
    },
};
use fed_core::{
    identity::PublicKey,
    remote_pair::{Class, Decision},
};
use tokio_util::sync::CancellationToken;

use super::{Mutex, Runtime, Shared, activation::Activation, oneshot, watch};
use crate::runtime::{
    Attempt, NotGrantedReason, PairingDetails, PairingOutcome, PairingPrompt, PairingReceipt,
    PairingResponder, PairingSession, PairingState, PairingStatus, PairingTarget, PromptId,
    RuntimeError, RuntimeState,
};

#[derive(Default)]
pub(super) struct Operation {
    stop: CancellationToken,
    done: CancellationToken,
}

impl Operation {
    pub(super) fn stop(&self) {
        self.stop.cancel();
    }

    pub(super) async fn stop_and_wait(&self) {
        self.stop();
        self.done.cancelled().await;
    }
}

pub(super) struct Guard {
    shared: Arc<Shared>,
    operation: Arc<Operation>,
}

impl Guard {
    /// Resolves once leaving or shutting down asks the operation to stop.
    pub(super) async fn stopped(&self) {
        self.operation.stop.cancelled().await;
    }

    fn finish(self, publish: impl FnOnce(&Shared)) {
        // Close the gap between publishing and releasing the slot: an observer
        // of the result can immediately request another pairing operation.
        let mut admission = self.shared.admission();
        publish(&self.shared);
        admission.pairing = None;
    }
}

impl Drop for Guard {
    fn drop(&mut self) {
        let mut admission = self.shared.admission();
        if admission
            .pairing
            .as_ref()
            .is_some_and(|op| Arc::ptr_eq(op, &self.operation))
        {
            admission.pairing = None;
        }
        self.operation.done.cancel();
    }
}

impl Shared {
    fn pairing_state(&self, value: PairingState) {
        self.state.send_if_modified(|state| {
            if let RuntimeState::Joined { pairing, .. } = state {
                *pairing = Some(value);
                true
            } else {
                false
            }
        });
    }
}

impl Runtime {
    pub(super) fn reserve_pairing(&self) -> Result<(Arc<Activation>, Guard), RuntimeError> {
        let mut admission = self.shared.admission();
        let activation = self.joined_activation(&admission)?;
        if admission.pairing.is_some() {
            return Err(RuntimeError::Busy);
        }
        let operation = Arc::new(Operation::default());
        admission.pairing = Some(operation.clone());
        Ok((
            activation,
            Guard {
                shared: self.shared.clone(),
                operation,
            },
        ))
    }

    pub(in crate::runtime) async fn pair(
        &self,
        key: PublicKey,
    ) -> Result<PairingSession, RuntimeError> {
        let (activation, guard) = self.reserve_pairing()?;
        let (reply, result) = oneshot::channel();
        tokio::spawn(ceremony(activation, guard, key, reply));
        result.await.unwrap_or(Err(RuntimeError::Closed))
    }

    pub(in crate::runtime) async fn receipt(
        &self,
        target: PublicKey,
    ) -> Result<Option<PairingReceipt>, RuntimeError> {
        let activation = self.activation()?;
        let saved = activation
            .pairing(Arc::new(Hooks::NoPrompt))
            .receipt(target)
            .await;
        if !Arc::ptr_eq(&activation, &self.activation()?) {
            return Err(RuntimeError::NotJoined);
        }
        Ok(saved
            .map_err(|_| RuntimeError::Unavailable)?
            .map(|saved| PairingReceipt {
                key: saved.start.target,
                attempt: saved.attempt,
            }))
    }

    pub(in crate::runtime) async fn status(
        &self,
        key: PublicKey,
        attempt: Attempt,
    ) -> Result<PairingStatus, RuntimeError> {
        let (activation, guard) = self.reserve_pairing()?;
        let store = self.store.clone();
        let (reply, result) = oneshot::channel();
        tokio::spawn(async move {
            guard.shared.pairing_state(PairingState::Checking);
            let checked = tokio::select! {
                biased;
                () = guard.operation.stop.cancelled() => Err(RuntimeError::Closed),
                checked = check(&activation, store, key, attempt) => checked,
            };
            guard.finish(|shared| {
                shared.pairing_state(PairingState::Checked(checked));
                let _ = reply.send(checked);
            });
        });
        result.await.unwrap_or(Err(RuntimeError::Closed))
    }
}

async fn resolve(activation: &Activation, key: PublicKey) -> Result<PairingTarget, RuntimeError> {
    activation
        .computers()
        .await?
        .into_iter()
        .map(|computer| computer.target)
        .find(|target| target.key == key)
        .ok_or(RuntimeError::PairingTargetUnavailable)
}

async fn check(
    activation: &Activation,
    store: Arc<crate::FedStore>,
    key: PublicKey,
    attempt: Attempt,
) -> Result<PairingStatus, RuntimeError> {
    let saved = tokio::task::spawn_blocking(move || match store.pairing_record(key)? {
        Some(PairingRecord::Matched(saved))
            if saved.start.target == key && saved.attempt == attempt =>
        {
            Ok(Ok(saved))
        }
        _ => Ok(Err(PairingStatus::Superseded {
            pinned: store.is_pinned(key)?,
        })),
    })
    .await
    .map_err(|_| RuntimeError::Unavailable)?
    .map_err(|_: cortexkit_fed_client::StoreError| RuntimeError::Unavailable)?;
    let saved = match saved {
        Ok(saved) => saved,
        Err(superseded) => return Ok(superseded),
    };
    let target = resolve(activation, key).await?;
    let client = activation.pairing(Arc::new(Hooks::NoPrompt));
    Ok(match client.status(&target, saved.start).await {
        ClientStatus::Granted => PairingStatus::Granted,
        ClientStatus::NotGranted => PairingStatus::NotGranted,
        ClientStatus::Unknown => PairingStatus::Unknown,
    })
}

async fn ceremony(
    activation: Arc<Activation>,
    guard: Guard,
    key: PublicKey,
    reply: oneshot::Sender<Result<PairingSession, RuntimeError>>,
) {
    let control = Arc::new(Confirmation::default());
    let (prompt_tx, prompt) = oneshot::channel();
    let (result_tx, result) = watch::channel(None);
    let hooks = Arc::new(Hooks::Ceremony {
        shared: guard.shared.clone(),
        control: control.clone(),
        prompt: Mutex::new(Some(prompt_tx)),
    });
    let started = async {
        let target = resolve(&activation, key)
            .await
            .map_err(|error| (error, None))?;
        if reply.is_closed() || guard.operation.stop.is_cancelled() {
            return Err((RuntimeError::Closed, None));
        }
        guard.shared.pairing_state(PairingState::Connecting);
        activation
            .pairing(hooks)
            .start(target, Class::App)
            .await
            .map_err(|error| {
                let runtime = match error {
                    PairingStartError::Busy => RuntimeError::Busy,
                    PairingStartError::OwnKey | PairingStartError::NotAdmitted => {
                        RuntimeError::PairingTargetUnavailable
                    }
                    PairingStartError::Stopped => RuntimeError::Closed,
                    PairingStartError::Entropy | PairingStartError::Store => {
                        RuntimeError::Unavailable
                    }
                };
                (runtime, Some(error))
            })
    }
    .await;
    let handle = match started {
        Ok(handle) => handle,
        Err((error, start)) => {
            guard.finish(|shared| {
                // Only a start that got as far as Connecting published a
                // state, so only it is ended with the client's reason.
                if let Some(start) = start {
                    shared.pairing_state(PairingState::Finished(PairingOutcome::NotGranted(
                        NotGrantedReason::NotStarted(start),
                    )));
                }
                let _ = reply.send(Err(error));
            });
            return;
        }
    };
    let session = PairingSession {
        inner: Session {
            control: control.clone(),
            prompt: Some(prompt),
            result,
        },
    };
    // If the caller abandoned pair(), dropping the undelivered session cancels it.
    let _ = reply.send(Ok(session));
    let outcome = control.finish(drive(&guard, &control, &handle).await);
    guard.finish(|shared| {
        shared.pairing_state(PairingState::Finished(outcome));
        result_tx.send_replace(Some(outcome));
    });
}

async fn drive(guard: &Guard, control: &Confirmation, handle: &PairingHandle) -> ClientState {
    let mut states = handle.states();
    loop {
        match states.borrow_and_update().clone() {
            ClientState::Connecting | ClientState::AwaitingConfirmation(_) => {}
            ClientState::AwaitingGrant => guard.shared.pairing_state(PairingState::AwaitingGrant),
            terminal => return terminal,
        }
        tokio::select! {
            biased;
            () = guard.operation.stop.cancelled() => break,
            () = control.cancel_before_prompt.cancelled() => break,
            changed = states.changed() => if changed.is_err() {
                return ClientState::Cancelled;
            },
        }
    }
    handle.cancel();
    states
        .wait_for(|state| {
            matches!(
                state,
                ClientState::Granted
                    | ClientState::NotGranted { .. }
                    | ClientState::ResultNotReceived { .. }
                    | ClientState::Cancelled
            )
        })
        .await
        .map_or(ClientState::Cancelled, |state| state.clone())
}

#[derive(Default)]
pub(in crate::runtime) struct Confirmation {
    phase: Mutex<Phase>,
    cancel_before_prompt: CancellationToken,
}

#[derive(Default)]
enum Phase {
    #[default]
    Connecting,
    Prompted(oneshot::Sender<Decision>),
    Declining,
    Matched,
    Cancelling,
    Ended {
        matched: bool,
    },
}

impl Confirmation {
    pub(in crate::runtime) fn answer(&self, decision: Decision) -> bool {
        Self::answer_prompt(
            &mut self.phase.lock().expect("pairing confirmation lock"),
            decision,
        )
    }

    fn answer_prompt(phase: &mut Phase, decision: Decision) -> bool {
        if !matches!(phase, Phase::Prompted(_)) {
            return false;
        }
        let matched = decision == Decision::Confirm;
        let Phase::Prompted(send) = std::mem::replace(phase, Phase::Ended { matched: false })
        else {
            unreachable!("a prompt is waiting for an answer");
        };
        if send.send(decision).is_err() {
            return false;
        }
        *phase = if matched {
            Phase::Matched
        } else {
            Phase::Declining
        };
        true
    }

    fn cancel(&self) -> Result<(), RuntimeError> {
        let mut phase = self.phase.lock().expect("pairing confirmation lock");
        match *phase {
            Phase::Matched | Phase::Ended { matched: true } => {
                Err(RuntimeError::TooLateToCancelPairing)
            }
            Phase::Connecting => {
                *phase = Phase::Cancelling;
                self.cancel_before_prompt.cancel();
                Ok(())
            }
            _ => {
                Self::answer_prompt(&mut phase, Decision::Decline);
                Ok(())
            }
        }
    }

    fn finish(&self, state: ClientState) -> PairingOutcome {
        let mut phase = self.phase.lock().expect("pairing confirmation lock");
        let matched = matches!(*phase, Phase::Matched);
        let outcome = finished(state, &phase);
        *phase = Phase::Ended { matched };
        outcome
    }
}

/// The outcome of a ceremony that ended in `state` while the person's answer
/// stood at `phase`.
fn finished(state: ClientState, phase: &Phase) -> PairingOutcome {
    let matched = matches!(phase, Phase::Matched);
    match state {
        ClientState::Granted => PairingOutcome::Granted,
        _ if matches!(phase, Phase::Declining) => PairingOutcome::Declined,
        _ if matches!(phase, Phase::Cancelling) => PairingOutcome::Cancelled,
        ClientState::NotGranted {
            reason: PairingFailure::Declined,
            ..
        } => PairingOutcome::Declined,
        ClientState::NotGranted {
            reason: PairingFailure::PeerRefused,
            ..
        } => PairingOutcome::NotGranted(NotGrantedReason::Ended(PairingFailure::PeerRefused)),
        // A match may have reached the peer even if the final reply did not.
        _ if matched => PairingOutcome::Unknown,
        // The match was recorded but its result never arrived, so only a
        // status check can tell whether the target let the app in.
        ClientState::ResultNotReceived { .. } => PairingOutcome::Unknown,
        ClientState::Cancelled => PairingOutcome::Cancelled,
        ClientState::NotGranted { reason, .. } => {
            PairingOutcome::NotGranted(NotGrantedReason::Ended(reason))
        }
        // The ceremony is driven until it ends, so a state still under way
        // never arrives here; if one did, nobody knows how it ended.
        ClientState::Connecting
        | ClientState::AwaitingConfirmation(_)
        | ClientState::AwaitingGrant => PairingOutcome::Unknown,
        // A state a newer client adds is read as unknown: Check status still
        // finds the real result.
        _ => PairingOutcome::Unknown,
    }
}

pub(super) enum Hooks {
    Ceremony {
        shared: Arc<Shared>,
        control: Arc<Confirmation>,
        prompt: Mutex<Option<oneshot::Sender<PairingPrompt>>>,
    },
    NoPrompt,
}

impl PairingHooks for Hooks {
    fn confirm<'a, 'hook>(
        &'a self,
        details: ClientDetails,
    ) -> Pin<Box<dyn Future<Output = Decision> + Send + 'hook>>
    where
        'a: 'hook,
        Self: 'hook,
    {
        Box::pin(async move {
            let Self::Ceremony {
                shared,
                control,
                prompt,
            } = self
            else {
                return Decision::Decline;
            };
            let Some(prompt) = prompt.lock().expect("pairing prompt lock").take() else {
                return Decision::Decline;
            };
            let details = Arc::new(PairingDetails {
                target_name: details.target_name,
                target_fingerprint: details.target_fingerprint,
                confirmer_name: details.confirmer_name,
                class: details.class,
                code: details.code.render(),
            });
            let (answer, answered) = oneshot::channel();
            let id = {
                let mut phase = control.phase.lock().expect("pairing confirmation lock");
                if !matches!(*phase, Phase::Connecting) {
                    return Decision::Decline;
                }
                let mut admission = shared.admission();
                let Some(next) = admission.last_prompt_id.checked_add(1) else {
                    return Decision::Decline;
                };
                admission.last_prompt_id = next;
                let id = PromptId(next);
                *phase = Phase::Prompted(answer);
                shared.pairing_state(PairingState::AwaitingConfirmation {
                    id,
                    details: details.clone(),
                });
                id
            };
            let _ = prompt.send(PairingPrompt {
                id,
                details,
                responder: PairingResponder {
                    control: control.clone(),
                },
            });
            answered.await.unwrap_or(Decision::Decline)
        })
    }
}

pub(in crate::runtime) struct Session {
    control: Arc<Confirmation>,
    prompt: Option<oneshot::Receiver<PairingPrompt>>,
    result: watch::Receiver<Option<PairingOutcome>>,
}

impl Session {
    pub(in crate::runtime) async fn next_prompt(&mut self) -> Option<PairingPrompt> {
        if let Some(prompt) = self.prompt.as_mut() {
            let result = tokio::select! {
                biased;
                _ = wait_result(&mut self.result) => None,
                prompt = prompt => prompt.ok(),
            };
            self.prompt = None;
            if result.is_some() {
                return result;
            }
        }
        self.result().await;
        None
    }

    pub(in crate::runtime) async fn cancel(&self) -> Result<(), RuntimeError> {
        self.control.cancel()?;
        wait_result(&mut self.result.clone()).await;
        Ok(())
    }

    pub(in crate::runtime) async fn result(&mut self) -> PairingOutcome {
        wait_result(&mut self.result).await
    }
}

async fn wait_result(result: &mut watch::Receiver<Option<PairingOutcome>>) -> PairingOutcome {
    result
        .wait_for(Option::is_some)
        .await
        .ok()
        .and_then(|value| *value)
        .unwrap_or(PairingOutcome::Unknown)
}

impl Drop for Session {
    fn drop(&mut self) {
        let _ = self.control.cancel();
    }
}

#[cfg(test)]
mod tests {
    use fed_core::identity::ProviderError;

    use super::*;

    fn not_granted(reason: PairingFailure) -> ClientState {
        ClientState::NotGranted {
            reason,
            retry_after: None,
        }
    }

    /// A ceremony that ends without a pin keeps the client's reason, so the
    /// app can tell a target that ran out of time or couldn't be reached
    /// from one that turned it away. A decline stays a decline.
    #[test]
    fn not_granted_keeps_the_clients_reason() {
        for reason in [
            PairingFailure::ClassNotAllowed,
            PairingFailure::Expired,
            PairingFailure::PeerRefused,
            PairingFailure::NotAdmitted,
            PairingFailure::Store,
            PairingFailure::Transport,
            PairingFailure::Provider(ProviderError::Unavailable),
            PairingFailure::Protocol,
            PairingFailure::WrongTarget,
            PairingFailure::Entropy,
        ] {
            assert_eq!(
                finished(not_granted(reason), &Phase::Connecting),
                PairingOutcome::NotGranted(NotGrantedReason::Ended(reason)),
                "{reason:?}"
            );
        }
        assert_eq!(
            finished(not_granted(PairingFailure::Declined), &Phase::Connecting),
            PairingOutcome::Declined
        );
        // After a match the target may have let the app in, unless it said
        // it refused.
        assert_eq!(
            finished(not_granted(PairingFailure::Transport), &Phase::Matched),
            PairingOutcome::Unknown
        );
        assert_eq!(
            finished(not_granted(PairingFailure::PeerRefused), &Phase::Matched),
            PairingOutcome::NotGranted(NotGrantedReason::Ended(PairingFailure::PeerRefused))
        );
    }

    /// A match whose result never arrived is not a failed pairing: the app
    /// offers Check status for it, whatever stopped the result.
    #[test]
    fn a_result_never_received_reads_as_unknown() {
        for reason in [
            None,
            Some(PairingFailure::Transport),
            Some(PairingFailure::Expired),
        ] {
            for phase in [Phase::Connecting, Phase::Matched] {
                assert_eq!(
                    finished(ClientState::ResultNotReceived { reason }, &phase),
                    PairingOutcome::Unknown,
                    "{reason:?}"
                );
            }
        }
    }
}
