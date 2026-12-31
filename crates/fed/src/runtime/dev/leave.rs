use std::{fmt::Display, sync::Arc, time::Duration};

use cortexkit_fed_client::{
    approvals::{ApprovalClient, ApprovalError, OwnRemoval},
    enrollment::EnrollmentStore,
    renewal::TerminalReason,
};
use fed_core::identity::DeviceKeypair;
use tokio::{
    sync::watch,
    task::{AbortHandle, spawn_blocking},
    time::timeout,
};

use super::{Custody, Runtime, Shared, activation::control_config};
use crate::{
    DeviceKey, FedStore, KeyError, Secrets, device_key,
    key_store::KeyItem,
    runtime::{LeaveEnd, LeaveFailures, Left, RuntimeError, RuntimeState},
    secrets::{PENDING, TOKEN, TRANSITION, delete_account_item, saved_account},
    store::{RecoveryItem, backend},
};

const LEAVE_MARKER: &str = "leave-marker";

/// How long the account service gets, over all its requests, to take this app
/// off its device list. The person waits for it and may be offline.
const REMOVAL_LIMIT: Duration = Duration::from_secs(15);

/// Whether a leave asks the service to take this app off the account's list of
/// devices.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::runtime) enum DeviceList {
    Ask,
    /// The account was deleted, and its list with it.
    Skip,
}

#[derive(Clone)]
pub(super) enum Marker {
    System,
    #[cfg(test)]
    Mock(Option<Arc<KeyItem>>),
}

impl Marker {
    pub(super) fn open(&self) -> Result<Arc<KeyItem>, KeyError> {
        match self {
            Self::System => KeyItem::new(LEAVE_MARKER).map(Arc::new),
            #[cfg(test)]
            Self::Mock(item) => item.clone().ok_or(KeyError::Unavailable),
        }
    }
}

type ResultWatch = watch::Receiver<Option<Left>>;

pub(super) struct Task {
    result: ResultWatch,
    abort: AbortHandle,
}

impl Task {
    fn spawn(
        shared: Arc<Shared>,
        control_url: String,
        store: Arc<FedStore>,
        custody: Option<Custody>,
        marker: Marker,
        list: DeviceList,
    ) -> Self {
        let (reply, result) = watch::channel(None);
        let task = tokio::spawn(async move {
            let left = run(&shared, &control_url, store, custody, marker, list).await;
            let mut admission = shared.admission();
            let state = match left.result {
                Ok(()) => Some(RuntimeState::NotJoined { reason: None }),
                Err(RuntimeError::IncompleteLeave(_)) => Some(RuntimeState::CleanupRequired),
                // Work admitted before the reservation kept running during the marker write.
                Err(_) => None,
            };
            if let Some(state) = state {
                shared.publish(state);
                shared.set_too_old(None);
                shared.set_proxy_fault(None);
                admission.stopping = false;
                admission.withdraw_uncertain = false;
                admission.stopped_start = false;
            }
            reply.send_replace(Some(left));
            admission.leaving = None;
        });
        Self {
            result,
            abort: task.abort_handle(),
        }
    }

    pub(super) fn subscribe(&self) -> ResultWatch {
        self.result.clone()
    }

    pub(super) fn abort(&self) {
        self.abort.abort();
    }
}

pub(super) async fn wait(mut result: ResultWatch) -> Left {
    result
        .wait_for(Option::is_some)
        .await
        .map_or(Left::refused(RuntimeError::Closed), |left| {
            left.expect("published leave result")
        })
}

impl Runtime {
    pub(in crate::runtime) async fn leave(&self, list: DeviceList) -> Left {
        let result = {
            let mut admission = self.shared.admission();
            if admission.closed {
                return Left::refused(RuntimeError::Closed);
            }
            if admission.leaving.is_none() {
                admission.leaves += 1;
            }
            // Reserve before opening the marker; callers only wait on this task.
            admission
                .leaving
                .get_or_insert_with(|| {
                    Task::spawn(
                        self.shared.clone(),
                        self.control_url.clone(),
                        self.store.clone(),
                        self.custody.get().cloned(),
                        self.marker.clone(),
                        list,
                    )
                })
                .subscribe()
        };
        wait(result).await
    }
}

async fn run(
    shared: &Shared,
    control_url: &str,
    store: Arc<FedStore>,
    custody: Option<Custody>,
    marker: Marker,
    list: DeviceList,
) -> Left {
    let marker = spawn_blocking({
        let store = store.clone();
        move || {
            store.set_account_recovery(RecoveryItem::Leave, true)?;
            let item = marker.open().map_err(backend)?;
            item.write(b"leaving").map_err(backend)?;
            Ok::<_, cortexkit_fed_client::StoreError>(item)
        }
    })
    .await
    .ok()
    .and_then(Result::ok);
    let Some(marker) = marker else {
        return Left::refused(RuntimeError::LeaveMarkerWriteFailed);
    };

    shared.stop_work().await;

    // Before anything is deleted: the request needs the saved account and the
    // device key. A leave cut off here finds both again at the next start.
    let end = match list {
        DeviceList::Ask => leave_device_list(control_url, &store, custody.as_ref()).await,
        DeviceList::Skip => LeaveEnd::NotAsked,
    };

    // Keep marker deletion separate so aborting during any other delete
    // leaves a marker for the next runtime, even if a blocking delete finishes.
    let (key, secrets) = custody.map_or((None, None), |custody| {
        (Some(custody.device_key), Some(custody.secrets))
    });
    let mut failures = LeaveFailures {
        device_key: failed(move || {
            key.as_deref()
                .map_or_else(DeviceKey::delete, device_key::delete)
                .is_err()
        })
        .await,
        credential: delete_secret(
            store.clone(),
            secrets.clone(),
            (RecoveryItem::Token, TOKEN),
            Secrets::delete_credential,
        )
        .await,
        transition: delete_secret(
            store.clone(),
            secrets.clone(),
            (RecoveryItem::Transition, TRANSITION),
            Secrets::delete_transition,
        )
        .await,
        pending: delete_secret(
            store.clone(),
            secrets,
            (RecoveryItem::Pending, PENDING),
            Secrets::delete_pending,
        )
        .await,
        store: failed({
            let store = store.clone();
            move || store.reset().is_err()
        })
        .await,
        marker: false,
    };
    if failures == LeaveFailures::default() {
        failures.marker = failed(move || {
            (|| -> crate::store::Result<()> {
                marker.delete().map_err(backend)?;
                store.reconcile_account_recovery(&[(RecoveryItem::Leave, false)])
            })()
            .is_err()
        })
        .await;
    }
    let result = if failures == LeaveFailures::default() {
        Ok(())
    } else {
        Err(RuntimeError::IncompleteLeave(failures))
    };
    Left { result, end }
}

/// Ask the account service once to take this device off the account's list.
/// Whatever goes wrong here only makes the end unsure: leaving goes on.
async fn leave_device_list(
    control_url: &str,
    store: &Arc<FedStore>,
    custody: Option<&Custody>,
) -> LeaveEnd {
    let store = store.clone();
    let item = custody.map(|custody| custody.device_key.clone());
    let asked = async {
        let saved = spawn_blocking(move || saved_identity(&store, item.as_deref()))
            .await
            .unwrap_or(Err("the saved sign-in couldn’t be read"));
        let (account, key) = match saved {
            Ok(Some(saved)) => saved,
            Ok(None) => return LeaveEnd::NotAsked,
            Err(cause) => return unsure(cause),
        };
        // This app registers no approval key with the account service (the
        // approval keys it has are for paired computers), so its device key
        // signs the removal and the person isn't asked.
        let removal = async {
            let config = control_config(control_url).ok_or(ApprovalError::InvalidControlUrl)?;
            ApprovalClient::new(&config, key.public())?
                .remove_this_device(&account, &*key, None)
                .await
        };
        match removal.await {
            Ok(OwnRemoval::Removed) => LeaveEnd::Gone,
            Ok(OwnRemoval::Unconfirmed { cause }) | Err(cause) => match cause {
                ApprovalError::Refused(refusal) if refusal.code == "removal_not_found" => {
                    LeaveEnd::Gone
                }
                // An account that no longer exists has no list of devices.
                ApprovalError::Terminal(TerminalReason::AccountDeleted) => LeaveEnd::Gone,
                cause => unsure(cause),
            },
        }
    };
    timeout(REMOVAL_LIMIT, asked)
        .await
        .unwrap_or_else(|_| unsure("the account service took too long"))
}

/// The causes name no account and no key.
fn unsure(cause: impl Display) -> LeaveEnd {
    tracing::warn!(%cause, "This app may still be in its account's device list");
    LeaveEnd::Unsure
}

/// The saved account's id and this device's key, or none if either is missing.
/// Without open key-store entries (a leave that goes on after a restart has
/// none), the device key's entry is opened here.
fn saved_identity(
    store: &FedStore,
    item: Option<&KeyItem>,
) -> Result<Option<(String, Arc<DeviceKeypair>)>, &'static str> {
    let Some(account) = saved_account(store).map_err(|_| "the saved sign-in couldn’t be read")?
    else {
        return Ok(None);
    };
    let key = item
        .map_or_else(DeviceKey::load, device_key::load)
        .map_err(|_| "the device key couldn’t be read")?;
    Ok(key.map(|key| (account, key)))
}

async fn failed(remove: impl FnOnce() -> bool + Send + 'static) -> bool {
    spawn_blocking(remove).await.unwrap_or(true)
}

async fn delete_secret(
    store: Arc<FedStore>,
    secrets: Option<Arc<Secrets>>,
    (recovery, account): (RecoveryItem, &'static str),
    remove: fn(&Secrets) -> crate::store::Result<()>,
) -> bool {
    failed(move || match secrets {
        Some(secrets) => remove(&secrets).is_err(),
        // Without open key-store entries, open each one separately so one
        // failed open doesn't prevent the other deletions.
        None => KeyItem::new(account)
            .map_err(backend)
            .and_then(|item| delete_account_item(&store, recovery, &item))
            .is_err(),
    })
    .await
}
