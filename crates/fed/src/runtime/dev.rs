use std::{
    sync::{Arc, Mutex, MutexGuard, OnceLock},
    time::Duration,
};

use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use cortexkit_fed_client::AppVersion;
use cortexkit_fed_client::{
    OlderSide,
    enrollment::{EnrollmentStore, PendingEnrollment, StartEnrollment},
};
use fed_core::identity::DeviceKeypair;
use fed_core::rdv::approval_wire::EnrollmentView;
use tokio::sync::{Notify, oneshot, watch};
use unicode_normalization::UnicodeNormalization;
use zeroize::{Zeroize, Zeroizing};

use crate::{
    FedStore, Secrets, device_key,
    key_store::{KeyItem, aside},
    signing_keys::SigningKeys,
    store::RecoveryItem,
};

use super::{
    AccountProxyFault, CancelEnrollment, CompanionKeys, EnrollmentEnd, JoinInput, JoinPlatform,
    JoinProof, LeaveEnd, Link, ListedComputer, PairedComputer, PairingTarget, PendingApproval,
    RuntimeError, RuntimeState, StoppedJoin,
};

mod activation;
mod batch;
mod enrollment;
mod leave;
pub(super) mod link;
pub(super) mod pairing;

pub(super) use leave::DeviceList;

const SIGN_IN_LIFETIME: Duration = Duration::from_secs(5 * 60);

pub(super) struct Runtime {
    control_url: String,
    store: Arc<FedStore>,
    custody: OnceLock<Custody>,
    marker: leave::Marker,
    /// Every enrollment, including a resumed one, needs the same proof.
    keys: Arc<SigningKeys>,
    shared: Arc<Shared>,
    /// Held while a stopped join comes to its end. A new join waits for it,
    /// so that the two never have a request with the service at once.
    stopping_join: tokio::sync::Mutex<()>,
    /// Held while the saved account is opened anew, so that the person is
    /// asked to unlock the key store once at a time.
    reopening: tokio::sync::Mutex<()>,
}

#[derive(Clone)]
struct Custody {
    secrets: Arc<Secrets>,
    device_key: Arc<KeyItem>,
}

type CancelReply = oneshot::Sender<Result<CancelEnrollment, RuntimeError>>;

struct Shared {
    app_version: Option<AppVersion>,
    state: watch::Sender<RuntimeState>,
    /// Set when the service says the joined account was deleted.
    deleted: watch::Sender<bool>,
    ended: watch::Sender<Option<super::AccountEnded>>,
    /// Counts the account's deletion notices on the control connection.
    deletion_notices: watch::Sender<u64>,
    /// Set while the service and this app share no version of their protocol.
    too_old: watch::Sender<Option<OlderSide>>,
    /// Set while the proxy set on this computer keeps the account connection down.
    proxy_fault: watch::Sender<Option<AccountProxyFault>>,
    /// Set while an approved request waits because the account's signing key
    /// wasn't proven.
    key_unproven: watch::Sender<bool>,
    admission: Mutex<Admission>,
    cancel_ready: Notify,
    /// Ends the pause before the next try at such a request.
    collect_now: Notify,
}

#[derive(Default)]
struct Admission {
    closed: bool,
    stopping: bool,
    leaving: Option<leave::Task>,
    /// How many leaves have begun. What was read from the key store before a
    /// leave says nothing about the account after it.
    leaves: u64,
    activation: Option<Arc<activation::Activation>>,
    enrollment: Option<Arc<enrollment::Task>>,
    pairing: Option<Arc<pairing::Operation>>,
    last_prompt_id: u64,
    cancel: Option<CancelReply>,
    withdraw_uncertain: bool,
    /// The person stopped the join before the service's first answer.
    stopped_start: bool,
}

impl Admission {
    fn admit(&self) -> Result<(), RuntimeError> {
        if self.closed {
            Err(RuntimeError::Closed)
        } else if self.leaving.is_some() {
            Err(RuntimeError::Busy)
        } else {
            Ok(())
        }
    }
}

impl Shared {
    fn admission(&self) -> MutexGuard<'_, Admission> {
        self.admission.lock().expect("account admission lock")
    }

    fn publish(&self, state: RuntimeState) {
        self.state.send_replace(state);
    }

    /// Say who has to be updated, or that nobody has to any more.
    fn set_too_old(&self, older: Option<OlderSide>) {
        set_too_old(&self.too_old, older);
    }

    fn set_proxy_fault(&self, fault: Option<AccountProxyFault>) {
        self.proxy_fault.send_if_modified(|held| {
            let changed = *held != fault;
            *held = fault;
            changed
        });
    }

    fn set_key_unproven(&self, unproven: bool) {
        self.key_unproven
            .send_if_modified(|held| std::mem::replace(held, unproven) != unproven);
    }

    fn activate(
        &self,
        admission: &mut Admission,
        control_url: &str,
        store: Arc<FedStore>,
        secrets: Arc<Secrets>,
        key: Arc<DeviceKeypair>,
    ) {
        admission.activation.get_or_insert_with(|| {
            // A new activation is a new account connection: an earlier
            // account's deletion says nothing about it.
            self.deleted.send_replace(false);
            self.ended.send_replace(None);
            self.set_too_old(None);
            self.set_proxy_fault(None);
            Arc::new(activation::Activation::spawn(
                control_url,
                store,
                secrets,
                key,
                self.app_version.clone(),
                activation::Reports {
                    state: self.state.clone(),
                    deleted: self.deleted.clone(),
                    ended: self.ended.clone(),
                    notices: self.deletion_notices.clone(),
                    too_old: self.too_old.clone(),
                    proxy_fault: self.proxy_fault.clone(),
                },
            ))
        });
    }

    // Admission is already closed. Drain enrollment and pairing before
    // activation, including any client storage work pairing left behind.
    async fn stop_work(&self) {
        let (enrollment, pairing) = {
            let mut admission = self.admission();
            admission.stopping = true;
            admission.cancel.take();
            (admission.enrollment.clone(), admission.pairing.clone())
        };
        tokio::join!(
            async {
                if let Some(task) = enrollment {
                    task.stop_and_wait().await;
                }
            },
            async {
                if let Some(operation) = pairing {
                    operation.stop_and_wait().await;
                }
            },
        );
        let activation = self.admission().activation.clone();
        if let Some(activation) = activation {
            activation.stop_and_wait().await;
        }
        let mut admission = self.admission();
        admission.enrollment = None;
        admission.activation = None;
    }
}

impl Runtime {
    pub(super) fn new(
        control_url: String,
        store: Arc<FedStore>,
        keys: Arc<SigningKeys>,
        app_version: Option<AppVersion>,
    ) -> Self {
        Self::open(
            control_url,
            store,
            leave::Marker::System,
            None,
            keys,
            app_version,
        )
    }

    #[cfg(test)]
    pub(super) fn with_custody(
        control_url: String,
        store: Arc<FedStore>,
        keys: Arc<SigningKeys>,
        factory: impl FnOnce() -> crate::store::Result<crate::secrets::CustodyItems>,
    ) -> Self {
        let (marker, custody) = match Secrets::with_custody(store.clone(), factory) {
            Ok((secrets, device_key, marker)) => (
                leave::Marker::Mock(Some(marker)),
                Some(Custody {
                    secrets: Arc::new(secrets),
                    device_key,
                }),
            ),
            Err(_) => (leave::Marker::Mock(None), None),
        };
        Self::open(control_url, store, marker, custody, keys, None)
    }

    fn open(
        control_url: String,
        store: Arc<FedStore>,
        marker: leave::Marker,
        mut custody: Option<Custody>,
        keys: Arc<SigningKeys>,
        app_version: Option<AppVersion>,
    ) -> Self {
        let boot = Saved::read(&store, &marker, &mut custody).settle(&store);
        Self::boot(control_url, store, marker, custody, keys, boot, app_version)
    }

    fn boot(
        control_url: String,
        store: Arc<FedStore>,
        marker: leave::Marker,
        custody: Option<Custody>,
        keys: Arc<SigningKeys>,
        boot: Boot,
        app_version: Option<AppVersion>,
    ) -> Self {
        let runtime = Self {
            control_url,
            store,
            custody: custody.map_or_else(OnceLock::new, OnceLock::from),
            marker,
            keys,
            shared: Arc::new(Shared {
                app_version,
                state: watch::Sender::new(boot.state()),
                deleted: watch::Sender::new(false),
                ended: watch::Sender::new(None),
                deletion_notices: watch::Sender::new(0),
                too_old: watch::Sender::new(None),
                proxy_fault: watch::Sender::new(None),
                key_unproven: watch::Sender::new(false),
                admission: Mutex::default(),
                cancel_ready: Notify::new(),
                collect_now: Notify::new(),
            }),
            stopping_join: tokio::sync::Mutex::default(),
            reopening: tokio::sync::Mutex::default(),
        };
        runtime.go_on(&mut runtime.shared.admission(), boot);
        runtime
    }

    /// Start the work that the saved account calls for.
    fn go_on(&self, admission: &mut Admission, boot: Boot) {
        match boot {
            Boot::Resume { key, pending } => {
                admission.enrollment = Some(self.spawn(enrollment::Job::Resume { key, pending }));
            }
            Boot::Joined(key) => {
                let custody = self.custody.get().expect("joined boot requires custody");
                self.shared.activate(
                    admission,
                    &self.control_url,
                    self.store.clone(),
                    custody.secrets.clone(),
                    key,
                );
            }
            _ => {}
        }
    }

    /// Nothing runs while the state is `Unavailable`: a start of the app that
    /// can't read what is saved starts nothing, and a join or a poll that
    /// can't has ended when it says so. So opening the account anew takes the
    /// same steps as a start, from the same place.
    pub(super) async fn reopen(&self) {
        let _turn = self.reopening.lock().await;
        let (leaves, held) = {
            let admission = self.shared.admission();
            if !self.unavailable(&admission) {
                return;
            }
            (admission.leaves, self.custody.get().cloned())
        };
        let (store, marker) = (self.store.clone(), self.marker.clone());
        // No lock is held over this: the system may wait for the person.
        let read = aside(move || {
            let mut custody = held;
            let saved = Saved::read(&store, &marker, &mut custody);
            (saved, custody)
        });
        let Ok((saved, custody)) = read.await else {
            return;
        };
        let mut admission = self.shared.admission();
        // A leave that began meanwhile has the last word, also once it ended.
        if !self.unavailable(&admission) || admission.leaves != leaves {
            return;
        }
        let boot = saved.settle(&self.store);
        if matches!(boot, Boot::Unavailable) {
            return;
        }
        if let Some(custody) = custody {
            let _ = self.custody.set(custody);
        }
        admission.withdraw_uncertain = false;
        admission.stopped_start = false;
        // Published first, as by a join: the account's connection counts its
        // list of devices up in the state it finds.
        self.shared.publish(boot.state());
        self.go_on(&mut admission, boot);
    }

    fn unavailable(&self, admission: &Admission) -> bool {
        admission.admit().is_ok()
            && matches!(*self.shared.state.borrow(), RuntimeState::Unavailable)
    }

    pub(super) fn watch(&self) -> watch::Receiver<RuntimeState> {
        self.shared.state.subscribe()
    }

    pub(super) fn account_deleted(&self) -> watch::Receiver<bool> {
        self.shared.deleted.subscribe()
    }

    pub(super) fn account_ended(&self) -> watch::Receiver<Option<super::AccountEnded>> {
        self.shared.ended.subscribe()
    }

    pub(super) fn deletion_notices(&self) -> watch::Receiver<u64> {
        self.shared.deletion_notices.subscribe()
    }

    pub(super) fn too_old(&self) -> watch::Receiver<Option<OlderSide>> {
        self.shared.too_old.subscribe()
    }

    pub(super) fn proxy_fault(&self) -> watch::Receiver<Option<AccountProxyFault>> {
        self.shared.proxy_fault.subscribe()
    }

    pub(super) fn key_unproven(&self) -> watch::Receiver<bool> {
        self.shared.key_unproven.subscribe()
    }

    pub(super) fn collect(&self) {
        if *self.shared.key_unproven.borrow() {
            self.shared.collect_now.notify_one();
        }
    }

    /// Read, or with `cancel` cancel, the account's waiting deletion with
    /// this desktop's device credential.
    pub(super) async fn device_deletion(
        &self,
        cancel: bool,
    ) -> Result<Option<crate::deletion::DeletionView>, crate::deletion::DeviceCallError> {
        use crate::deletion::DeviceCallError::NoCredential;
        let active = self.activation().map_err(|_| NoCredential)?;
        let token = active.device_token(None).await.ok_or(NoCredential)?;
        crate::deletion::device_call(&token, cancel).await
    }

    pub(super) async fn name_host(
        &self,
        account: &str,
        host: &str,
    ) -> Result<crate::device_host::Outcome, crate::device_host::Failure> {
        use crate::device_host::Failure;
        let active = self.activation().map_err(|_| Failure::NoCredential)?;
        crate::device_host::check_host(host, &active.public_key_hex())?;
        active
            .until_stopped(tokio::time::timeout(crate::device_host::TIMEOUT, async {
                let token = active
                    .device_token(Some(account.to_owned()))
                    .await
                    .ok_or(Failure::NoCredential)?;
                // Reading saved credentials waits off-thread. The account may
                // have begun leaving while its key store was answering.
                let current = self.activation().map_err(|_| Failure::NoCredential)?;
                if !Arc::ptr_eq(&active, &current) {
                    return Err(Failure::NoCredential);
                }
                crate::device_host::send(&token, host).await
            }))
            .await
            .ok_or(Failure::NoCredential)?
            .map_err(|_| Failure::Transport)?
    }

    /// Save an identity before returning the two public keys. A lost reply
    /// cannot cause the next attempt to present a different app to the service.
    pub(super) async fn companion_keys(&self) -> Result<CompanionKeys, RuntimeError> {
        let _turn = self.stopping_join.lock().await;
        let admission = self.shared.admission();
        admission.admit()?;
        if !matches!(&*self.shared.state.borrow(), RuntimeState::NotJoined { .. }) {
            return Err(RuntimeError::Busy);
        }
        let custody = self.open_custody()?;
        let key = enrollment::prepare_start(
            &self.store,
            &custody.secrets,
            &custody.device_key,
            std::time::Instant::now(),
            None,
        )
        .map_err(|failure| failure.1)?;
        CompanionKeys::of(&key).ok_or(RuntimeError::Unavailable)
    }

    fn open_custody(&self) -> Result<&Custody, RuntimeError> {
        if self.custody.get().is_none() && matches!(self.marker, leave::Marker::System) {
            let custody =
                Custody::open(self.store.clone()).map_err(|_| RuntimeError::Unavailable)?;
            let _ = self.custody.set(custody);
        }
        self.custody.get().ok_or(RuntimeError::Unavailable)
    }

    pub(super) async fn start(&self, input: JoinInput) -> Result<(), RuntimeError> {
        let turn = self.stopping_join.lock().await;
        let result = {
            let mut admission = self.shared.admission();
            admission.admit()?;
            match &*self.shared.state.borrow() {
                RuntimeState::NotJoined { .. } => {}
                RuntimeState::Starting | RuntimeState::Pending(_) | RuntimeState::Installing => {
                    return Err(RuntimeError::Busy);
                }
                RuntimeState::Joined { .. } => return Err(RuntimeError::AlreadyJoined),
                RuntimeState::CleanupRequired => return Err(RuntimeError::CleanupRequired),
                RuntimeState::Unavailable => return Err(RuntimeError::Unavailable),
            }
            let signed_in_at = input.signed_in_at;
            let (request, identity) = validate(input, self.control_url.clone())?;
            self.open_custody()?;
            let (reply, result) = oneshot::channel();
            self.shared.publish(RuntimeState::Starting);
            self.shared.set_key_unproven(false);
            admission.withdraw_uncertain = false;
            admission.stopped_start = false;
            admission.enrollment = Some(self.spawn(enrollment::Job::Start {
                request,
                identity,
                signed_in_at,
                reply,
            }));
            result
        };
        // Held until this join is under way, so that a stop of it finds it.
        drop(turn);
        result.await.unwrap_or(Err(RuntimeError::Closed))
    }

    pub(super) async fn cancel_enrollment(&self) -> Result<CancelEnrollment, RuntimeError> {
        let result = {
            let mut admission = self.shared.admission();
            admission.admit()?;
            match &*self.shared.state.borrow() {
                RuntimeState::Joined { .. } => return Ok(CancelEnrollment::Joined),
                RuntimeState::NotJoined {
                    reason: Some(reason),
                } => return Ok(CancelEnrollment::Ended(*reason)),
                RuntimeState::Starting => admission.stopped_start = true,
                RuntimeState::Pending(_) | RuntimeState::Installing => {}
                RuntimeState::NotJoined { reason: None } => return Err(RuntimeError::NotPending),
                RuntimeState::CleanupRequired => return Err(RuntimeError::CleanupRequired),
                RuntimeState::Unavailable => return Err(RuntimeError::Unavailable),
            }
            if admission.cancel.is_some() {
                return Err(RuntimeError::Busy);
            }
            if admission.withdraw_uncertain {
                return Err(RuntimeError::UnknownOutcome);
            }
            let (reply, result) = oneshot::channel();
            admission.cancel = Some(reply);
            self.shared.cancel_ready.notify_one();
            result
        };
        result.await.unwrap_or(Err(RuntimeError::Closed))
    }

    /// Stop a join, whatever has become of its request. The runner goes on
    /// until the service's first answer or the end of the time for it, and
    /// then withdraws a request that did arrive.
    pub(super) async fn stop_join(&self) -> StoppedJoin {
        let _turn = self.stopping_join.lock().await;
        let listed = |end| match end {
            LeaveEnd::Unsure => StoppedJoin::MayBeListed,
            LeaveEnd::Gone | LeaveEnd::NotAsked => StoppedJoin::Gone,
        };
        match self.cancel_enrollment().await {
            // Nobody has to approve an account's first device, so its request
            // can't be withdrawn: the app is in the account and leaves it.
            Ok(CancelEnrollment::Joined) => {
                let left = self.leave(DeviceList::Ask).await;
                left.result
                    .map_or_else(StoppedJoin::Failed, |()| listed(left.end))
            }
            Ok(CancelEnrollment::Ended(EnrollmentEnd::Denied | EnrollmentEnd::Withdrawn))
            | Err(RuntimeError::NotPending) => StoppedJoin::Gone,
            Ok(CancelEnrollment::Ended(EnrollmentEnd::Unconfirmed | EnrollmentEnd::KeyLost))
            | Err(RuntimeError::UnknownOutcome) => StoppedJoin::MayBeListed,
            Err(error) => StoppedJoin::Failed(error),
        }
    }

    fn spawn(&self, job: enrollment::Job) -> Arc<enrollment::Task> {
        let custody = self.custody.get().expect("enrollment requires custody");
        Arc::new(enrollment::Task::spawn(
            self.control_url.clone(),
            self.store.clone(),
            custody.secrets.clone(),
            custody.device_key.clone(),
            self.keys.clone(),
            self.shared.clone(),
            job,
        ))
    }

    pub(super) fn device_fingerprint(&self) -> Result<String, RuntimeError> {
        Ok(self.activation()?.fingerprint())
    }

    pub(super) fn device_key(&self) -> Result<String, RuntimeError> {
        Ok(self.activation()?.public_key_hex())
    }

    pub(super) fn account_id(&self) -> Result<String, RuntimeError> {
        self.activation()?.account_id()
    }

    pub(super) fn check_connections(&self) {
        // Without an account there is no connection to check.
        if let Ok(active) = self.activation() {
            active.check_connections();
        }
    }

    pub(super) fn paired(&self) -> Result<Vec<String>, RuntimeError> {
        self.activation()?;
        self.store
            .pinned()
            .map(|keys| keys.iter().map(|key| key.fingerprint()).collect())
            .map_err(|_| RuntimeError::Unavailable)
    }

    pub(super) fn paired_computers(&self) -> Result<Vec<PairedComputer>, RuntimeError> {
        self.activation()?;
        Ok(self
            .store
            .pinned_with_machine_ids()
            .map_err(|_| RuntimeError::Unavailable)?
            .into_iter()
            .map(|(key, machine_id)| PairedComputer {
                fingerprint: key.fingerprint(),
                box_id: machine_id.map(|id| format!("{:032x}", u128::from_be_bytes(id))),
            })
            .collect())
    }

    pub(super) async fn link(&self, fingerprint: &str) -> Result<Link, RuntimeError> {
        let active = self.activation()?;
        let key = self
            .store
            .pinned()
            .map_err(|_| RuntimeError::Unavailable)?
            .into_iter()
            .find(|key| key.fingerprint() == fingerprint)
            .ok_or(RuntimeError::NotPaired)?;
        let inner = active.link(key).await?;
        // Don't hand out a link of an account connection that stopped meanwhile.
        if !Arc::ptr_eq(&active, &self.activation()?) {
            return Err(RuntimeError::NotJoined);
        }
        Ok(Link { inner })
    }

    pub(super) async fn computers(&self) -> Result<Vec<ListedComputer>, RuntimeError> {
        let active = self.activation()?;
        let computers = active.computers().await?;
        // Don't publish a list read for an activation that stopped during the read.
        if !Arc::ptr_eq(&active, &self.activation()?) {
            return Err(RuntimeError::NotJoined);
        }
        Ok(computers)
    }

    pub(super) fn activation(&self) -> Result<Arc<activation::Activation>, RuntimeError> {
        let admission = self.shared.admission();
        self.joined_activation(&admission)
    }

    fn joined_activation(
        &self,
        admission: &Admission,
    ) -> Result<Arc<activation::Activation>, RuntimeError> {
        admission.admit()?;
        match &*self.shared.state.borrow() {
            RuntimeState::Joined { .. } => admission
                .activation
                .clone()
                .ok_or(RuntimeError::Unavailable),
            RuntimeState::CleanupRequired => Err(RuntimeError::CleanupRequired),
            RuntimeState::Unavailable => Err(RuntimeError::Unavailable),
            _ => Err(RuntimeError::NotJoined),
        }
    }

    pub(super) async fn shutdown(&self) {
        let leaving = {
            let mut admission = self.shared.admission();
            admission.closed = true;
            admission.leaving.as_ref().map(leave::Task::subscribe)
        };
        if let Some(result) = leaving {
            let _ = leave::wait(result).await;
        }
        self.shared.stop_work().await;
    }
}

impl Drop for Runtime {
    fn drop(&mut self) {
        let mut admission = self.shared.admission();
        admission.closed = true;
        admission.stopping = true;
        if let Some(task) = &admission.leaving {
            task.abort();
        }
        if let Some(task) = &admission.enrollment {
            task.abort();
        }
        if let Some(operation) = &admission.pairing {
            operation.stop();
        }
        if let Some(active) = &admission.activation {
            active.abort();
        }
    }
}

impl Custody {
    fn open(store: Arc<FedStore>) -> crate::store::Result<Self> {
        Ok(Self {
            secrets: Arc::new(Secrets::new(store)?),
            device_key: Arc::new(KeyItem::new(device_key::ACCOUNT).map_err(crate::store::backend)?),
        })
    }
}

enum Boot {
    Unavailable,
    CleanupRequired,
    Resume {
        key: Arc<DeviceKeypair>,
        pending: Option<enrollment::Pending>,
    },
    Joined(Arc<DeviceKeypair>),
    NotJoined,
}

/// What a look at the saved account found. Looking changes nothing.
struct Saved {
    boot: Boot,
    /// Which records the key store was seen to hold and which not.
    seen: Vec<(RecoveryItem, bool)>,
}

impl Saved {
    fn read(store: &Arc<FedStore>, marker: &leave::Marker, custody: &mut Option<Custody>) -> Self {
        let bare = |boot| Self {
            boot,
            seen: Vec::new(),
        };
        match store.needs_account_recovery() {
            Ok(false) => return bare(Boot::NotJoined),
            Ok(true) => {}
            Err(_) => return bare(Boot::Unavailable),
        }
        match marker.open().and_then(|item| item.read()) {
            Err(_) => bare(Boot::Unavailable),
            // A leave marker takes precedence over any other account record.
            Ok(Some(_)) => Self {
                boot: Boot::CleanupRequired,
                seen: vec![(RecoveryItem::Leave, true)],
            },
            Ok(None) => {
                if custody.is_none() && matches!(marker, leave::Marker::System) {
                    *custody = Custody::open(store.clone()).ok();
                }
                custody
                    .as_ref()
                    .map_or_else(|| bare(Boot::Unavailable), Self::records)
            }
        }
    }

    fn records(custody: &Custody) -> Self {
        // Failure of any read takes precedence over even a valid pending record.
        let (Ok(pending), Ok(transition), Ok(binding), Ok(key)) = (
            saved_pending(&custody.secrets),
            custody.secrets.read_transition(),
            custody.secrets.credential_binding(),
            device_key::load(&custody.device_key),
        ) else {
            return Self {
                boot: Boot::Unavailable,
                seen: Vec::new(),
            };
        };
        let seen = vec![
            (RecoveryItem::Leave, false),
            (RecoveryItem::Pending, pending.is_some()),
            (RecoveryItem::Transition, transition.is_some()),
            (RecoveryItem::Token, binding.is_some()),
        ];
        let boot = if pending.is_some() || transition.is_some() {
            match key {
                Some(key) => Boot::Resume {
                    key,
                    pending: pending.map(enrollment::Pending::immediate),
                },
                None => Boot::CleanupRequired,
            }
        } else {
            match (binding, key) {
                (Some(true), Some(key)) => Boot::Joined(key),
                (Some(_), _) => Boot::CleanupRequired,
                (None, _) => Boot::NotJoined,
            }
        };
        Self { boot, seen }
    }

    /// Note down which records are there, and what to do about them.
    fn settle(self, store: &FedStore) -> Boot {
        // A successful scan settles older databases and a write that was
        // interrupted after recording evidence but before saving its secret.
        if !self.seen.is_empty() && store.reconcile_account_recovery(&self.seen).is_err() {
            return Boot::Unavailable;
        }
        self.boot
    }
}

impl Boot {
    fn state(&self) -> RuntimeState {
        match self {
            Self::Unavailable => RuntimeState::Unavailable,
            Self::CleanupRequired => RuntimeState::CleanupRequired,
            Self::Resume {
                pending: Some(pending),
                ..
            } => RuntimeState::Pending(pending.approval.clone()),
            Self::Resume { pending: None, .. } => RuntimeState::Installing,
            Self::Joined(_) => RuntimeState::joined(),
            Self::NotJoined => RuntimeState::NotJoined { reason: None },
        }
    }
}

/// Sends only a change, so that nobody is woken for the same answer again.
fn set_too_old(sender: &watch::Sender<Option<OlderSide>>, older: Option<OlderSide>) {
    sender.send_if_modified(|held| std::mem::replace(held, older) != older);
}

fn saved_pending(secrets: &Secrets) -> Result<Option<EnrollmentView>, RuntimeError> {
    secrets
        .read_pending()
        .map_err(|_| RuntimeError::Unavailable)?
        .map(|bytes| {
            let mut pending = PendingEnrollment::decode(&Zeroizing::new(bytes), false)
                .map_err(|_| RuntimeError::Unavailable)?;
            pending.enrollment_token.zeroize();
            Ok(pending.enrollment)
        })
        .transpose()
}

fn validate(
    input: JoinInput,
    control_url: String,
) -> Result<(StartEnrollment, Option<CompanionKeys>), RuntimeError> {
    if input.signed_in_at.elapsed() >= SIGN_IN_LIFETIME {
        return Err(RuntimeError::SignInExpired);
    }
    let device_name: String = input.device_name.nfc().collect();
    if device_name.is_empty() || device_name.len() > 256 {
        return Err(RuntimeError::InvalidDeviceName);
    }
    let platform = match input.platform {
        JoinPlatform::MacOs => "macos",
        JoinPlatform::Windows => "windows",
        JoinPlatform::Linux => "linux",
    };
    let (account_id, account_token, signin_context, identity) = match input.proof {
        JoinProof::SignIn {
            account_jwt,
            signin_context,
        } => (
            account_id(&account_jwt).ok_or(RuntimeError::InvalidAccount)?,
            account_jwt.to_string(),
            Some(signin_context.to_string()),
            None,
        ),
        JoinProof::Companion {
            account,
            authorization,
            identity,
        } => {
            if account.is_empty() {
                return Err(RuntimeError::InvalidAccount);
            }
            (account, authorization.to_string(), None, Some(identity))
        }
    };
    Ok((
        StartEnrollment {
            control_url,
            account_id,
            account_token,
            device_name,
            platform: platform.into(),
            capabilities: vec![],
            signin_context,
            dev_operator_secret: None,
        },
        identity,
    ))
}

/// The id of the account an account token is for, as the token says it.
pub(super) fn account_id(jwt: &str) -> Option<String> {
    let mut parts = jwt.split('.');
    parts.next()?;
    let payload = Zeroizing::new(URL_SAFE_NO_PAD.decode(parts.next()?).ok()?);
    parts.next()?;
    if parts.next().is_some() {
        return None;
    }
    // Rendezvous authenticates the bearer; this only selects the account to
    // bind into the enrollment proof.
    let claims = fed_core::strict_json::parse(&payload).ok()?;
    let account = claims
        .get("account_id")
        .or_else(|| claims.get("sub"))?
        .as_str()?;
    (!account.is_empty()).then(|| account.to_owned())
}
