//! Running this app's side of a batch that pairs it with several computers
//! at once, when the computer it runs on confirms the batch.

use std::{future::Future, pin::Pin, sync::Arc};

use cortexkit_fed_client::remote_pairing::{
    BatchAlert, BatchConsentTarget, BatchDecision, BatchHooks, PairingStartError,
};
use fed_core::remote_pair_batch::LocalAppOpenReply;
use serde_json::Value;

use super::{
    Runtime,
    pairing::{Guard, Hooks},
};
use crate::batch::{LocalChannel, LocalRoute};
use crate::runtime::{BatchRun, RuntimeError};

/// The person's consent to the computers this computer offers. It was given
/// before any offer existed: the press that opened the batch, and the person
/// confirming every computer, by name, in this computer's own prompt. The
/// runner still leaves out a computer whose key this app's copy of the
/// account list doesn't show, and one already paired.
struct Consented;

impl BatchHooks for Consented {
    // fed-client declares this trait with `async_trait`; its method takes
    // this boxed future.
    fn accept<'life0, 'async_trait>(
        &'life0 self,
        _targets: Vec<BatchConsentTarget>,
    ) -> Pin<Box<dyn Future<Output = BatchDecision> + Send + 'async_trait>>
    where
        'life0: 'async_trait,
        Self: 'async_trait,
    {
        Box::pin(async { BatchDecision::AcceptAll })
    }

    // The run's progress marks each target that raised an alert, and the
    // card shows it from there.
    fn alert(&self, _target: &BatchConsentTarget, _kind: BatchAlert) {}
}

fn start_error(error: PairingStartError) -> RuntimeError {
    match error {
        PairingStartError::Busy => RuntimeError::Busy,
        PairingStartError::Stopped => RuntimeError::Closed,
        PairingStartError::Entropy | PairingStartError::Store => RuntimeError::Unavailable,
        PairingStartError::OwnKey | PairingStartError::NotAdmitted => {
            RuntimeError::PairingTargetUnavailable
        }
    }
}

impl Runtime {
    /// Runs the batch that this computer's open `reply` names, over `route`.
    /// The reply must echo `request_id`, the fresh one-use id this app sent
    /// with the press that opened it.
    pub(in crate::runtime) async fn pair_with_all(
        &self,
        reply: Value,
        request_id: &str,
        route: Arc<dyn LocalRoute>,
    ) -> Result<BatchRun, RuntimeError> {
        let reply: LocalAppOpenReply =
            serde_json::from_value(reply).map_err(|_| RuntimeError::Unavailable)?;
        if serde_json::to_value(reply.request_id).ok() != Some(Value::String(request_id.into())) {
            return Err(RuntimeError::PairingTargetUnavailable);
        }
        let (activation, guard) = self.reserve_pairing()?;
        let binding = activation.account_binding().await?;
        let handle = activation
            .pairing(Arc::new(Hooks::NoPrompt))
            .run_local_batch(
                Arc::new(LocalChannel(route)),
                reply,
                binding,
                Arc::new(Consented),
            )
            .map_err(start_error)?;
        let handle = Arc::new(handle);
        tokio::spawn(hold(guard, handle.clone()));
        Ok(BatchRun { handle })
    }
}

/// Keeps the account's one pairing slot for the run until it ends, so no
/// other pairing starts meanwhile. Leaving the account stops the run first.
async fn hold(guard: Guard, handle: Arc<cortexkit_fed_client::remote_pairing::BatchHandle>) {
    let mut states = handle.states();
    let stopped = tokio::select! {
        _ = states.wait_for(|progress| progress.end.is_some()) => false,
        () = guard.stopped() => true,
    };
    if stopped {
        handle.cancel();
        let _ = states.wait_for(|progress| progress.end.is_some()).await;
    }
    drop(guard);
}
