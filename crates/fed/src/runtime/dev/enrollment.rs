use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use cortexkit_fed_client::{
    OlderSide, StoreError,
    enrollment::{
        EnrollmentClient, EnrollmentError, EnrollmentOutcome, EnrollmentStore, StartEnrollment,
        TerminalReason,
    },
};
use fed_core::{identity::DeviceKeypair, rdv::approval_wire::EnrollmentView};
use tokio::{
    sync::{Mutex, oneshot, watch},
    task::{AbortHandle, JoinHandle},
};

use crate::{FedStore, Secrets, device_key, key_store::KeyItem, signing_keys::SigningKeys};

use super::{
    Admission, CancelEnrollment, EnrollmentEnd, PendingApproval, RuntimeError, RuntimeState,
    SIGN_IN_LIFETIME, Shared, saved_pending,
};

const POLL_FALLBACK: Duration = Duration::from_secs(5);
/// The pause after an answer whose account key wasn't proven. The next one is
/// likely the same until the computer is in another network.
const UNPROVEN_PAUSE: Duration = Duration::from_secs(60);

type StartReply = oneshot::Sender<Result<(), RuntimeError>>;

pub(super) enum Job {
    Start {
        request: StartEnrollment,
        identity: Option<crate::CompanionKeys>,
        signed_in_at: Instant,
        reply: StartReply,
    },
    Resume {
        key: Arc<DeviceKeypair>,
        pending: Option<Pending>,
    },
}

pub(super) struct Task {
    stop: watch::Sender<()>,
    abort: AbortHandle,
    join: Mutex<Option<JoinHandle<()>>>,
}

impl Task {
    pub(super) fn spawn(
        control_url: String,
        store: Arc<FedStore>,
        secrets: Arc<Secrets>,
        device_key: Arc<KeyItem>,
        keys: Arc<SigningKeys>,
        shared: Arc<Shared>,
        job: Job,
    ) -> Self {
        let (stop, mut stopping) = watch::channel(());
        let join = tokio::spawn(async move {
            if stopping.has_changed().unwrap_or(true) {
                return;
            }
            let (key, first, mut reply) = match job {
                Job::Start {
                    request,
                    identity,
                    signed_in_at,
                    reply,
                } => {
                    let key = prepare_start(
                        &store,
                        &secrets,
                        &device_key,
                        signed_in_at,
                        identity.as_ref(),
                    );
                    match key {
                        Ok(key) => (key, First::Start(request, identity.is_some()), Some(reply)),
                        Err(failure) => {
                            let (state, error) = *failure;
                            finish(&shared, state, Some(reply), Err(error), |_| {});
                            return;
                        }
                    }
                }
                Job::Resume { key, pending } => (key, First::Resume(pending), None),
            };
            // A missing list may delay a join, but must never choose a
            // client that would accept the account's key without proof.
            let client = EnrollmentClient::new(
                secrets.clone(),
                Arc::new(InstallingStore {
                    secrets: secrets.clone(),
                    shared: shared.clone(),
                }),
                key.clone(),
                key.clone(),
                None,
            )
            .with_insecure_http(cfg!(test))
            .with_signing_keys(keys.clone());
            let runner = Runner {
                control_url: &control_url,
                client: &client,
                keys: &keys,
                secrets: &secrets,
                shared: &shared,
            };
            let completion = tokio::select! {
                biased;
                _ = stopping.changed() => None,
                completion = runner.run(first, &mut reply) => Some(completion),
            };
            // Cancelling a request does not stop writes to saved account secrets
            // already on the blocking pool. Drain them before resetting the store.
            client.shutdown().await;
            if let Some((state, result)) = completion {
                finish(&shared, state, reply, result, |admission| {
                    shared.activate(admission, &control_url, store, secrets, key);
                });
            }
        });
        Self {
            stop,
            abort: join.abort_handle(),
            join: Mutex::new(Some(join)),
        }
    }

    pub(super) async fn stop_and_wait(&self) {
        self.stop.send_replace(());
        let mut join = self.join.lock().await;
        if let Some(task) = join.as_mut() {
            let _ = task.await;
            *join = None;
        }
    }

    pub(super) fn abort(&self) {
        self.abort.abort();
    }
}

pub(super) fn prepare_start(
    store: &FedStore,
    secrets: &Secrets,
    device_key: &KeyItem,
    signed_in_at: Instant,
    identity: Option<&crate::CompanionKeys>,
) -> Result<Arc<DeviceKeypair>, Box<(RuntimeState, RuntimeError)>> {
    let unavailable = || Box::new((RuntimeState::Unavailable, RuntimeError::Unavailable));
    let pending = secrets.read_pending().map_err(|_| unavailable())?;
    let transition = secrets.read_transition().map_err(|_| unavailable())?;
    if pending.is_some() || transition.is_some() {
        return Err(Box::new((
            RuntimeState::CleanupRequired,
            RuntimeError::CleanupRequired,
        )));
    }
    // Computers keep the outcome of what this app sent under its device key.
    // Under a new key they know nothing of it, so an old store's open changes
    // would read as never made. The key store can lose the key while the
    // store stays, as on a computer restored from a backup. The store is
    // emptied before the key is made: stopped in between, the next start
    // finds no key and empties it again.
    let saved = device_key::load(device_key).map_err(|_| unavailable())?;
    if let Some(identity) = identity {
        // The authorization was issued for these exact keys. Never replace
        // the saved key while spending it, even if the key store lost it.
        return saved
            .filter(|key| crate::CompanionKeys::of(key).as_ref() == Some(identity))
            .filter(|_| signed_in_at.elapsed() < SIGN_IN_LIFETIME)
            .ok_or_else(|| Box::new((not_joined(), RuntimeError::Unavailable)));
    }
    if saved.is_none() {
        store.reset().map_err(|_| unavailable())?;
    }
    let key = device_key::load_or_create(device_key).map_err(|_| unavailable())?;
    // A key-store prompt may have outlasted the context we checked at admission.
    if signed_in_at.elapsed() >= SIGN_IN_LIFETIME {
        return Err(Box::new((not_joined(), RuntimeError::SignInExpired)));
    }
    Ok(key)
}

enum First {
    Start(StartEnrollment, bool),
    Resume(Option<Pending>),
}

pub(super) struct Pending {
    id: String,
    pub(super) approval: PendingApproval,
}

impl Pending {
    pub(super) fn immediate(view: EnrollmentView) -> Self {
        let code = view.validate().ok();
        Self::new(view, code, Some(Instant::now()))
    }

    fn new(view: EnrollmentView, code: Option<String>, next_poll_at: Option<Instant>) -> Self {
        Self {
            approval: PendingApproval {
                account_id: view.account,
                enrollment_id: view.enrollment_id.clone(),
                fingerprint: view.fingerprint,
                code,
                activate_after_ms: view.activate_after_ms.parse().ok(),
                // The enrollment view has an activation time, not an expiry.
                expires_at: None,
                next_poll_at,
            },
            id: view.enrollment_id,
        }
    }
}

/// What came of asking for CortexKit's list in one run.
#[derive(Default)]
struct Looked {
    listed: bool,
    said: Option<String>,
}

struct Runner<'a> {
    control_url: &'a str,
    client: &'a EnrollmentClient,
    keys: &'a SigningKeys,
    secrets: &'a Secrets,
    shared: &'a Shared,
}

type Completion = (RuntimeState, Result<(), RuntimeError>);

impl Runner<'_> {
    async fn run(&self, first: First, start_reply: &mut Option<StartReply>) -> Completion {
        let mut looked = Looked::default();
        if matches!(first, First::Start(..))
            && self.cancelled_during_lookup(&mut looked, true).await
        {
            return (self.state_without_enrollment(), Ok(()));
        }
        let (mut pending, mut deadline, mut errors, mut recovering) = match first {
            First::Start(request, companion) => match self.client.start(request).await {
                Ok(EnrollmentOutcome::Active { .. }) => return (RuntimeState::joined(), Ok(())),
                Ok(EnrollmentOutcome::Pending {
                    enrollment,
                    code,
                    retry_after_s,
                    poll_errors,
                }) => {
                    let deadline = after(Duration::from_secs(retry_after_s));
                    let pending = Pending::new(*enrollment, Some(code), deadline);
                    self.publish_pending(&pending);
                    reply_to_start(start_reply, Ok(()));
                    (Some(pending), deadline, poll_errors, false)
                }
                Err(error) => {
                    // This proof was delivered to the app by another service.
                    // Don't echo any text a server reports about it.
                    if companion {
                        tracing::warn!("companion enrollment did not start");
                    } else {
                        warn_start_error(&error);
                    }
                    let result = Err(start_error(&error));
                    match self.saved_work() {
                        Ok((pending, recovering)) if pending.is_some() || recovering => {
                            let deadline = Some(Instant::now());
                            if let Some(pending) = &pending {
                                self.publish_pending(pending);
                            } else {
                                self.shared.publish(RuntimeState::Installing);
                            }
                            reply_to_start(start_reply, result);
                            (pending, deadline, 0, recovering)
                        }
                        Ok(_) => return (self.state_without_enrollment(), result),
                        Err(error) => return (RuntimeState::Unavailable, Err(error)),
                    }
                }
            },
            // Poll before accepting a withdrawal of a reopened record, so an
            // interrupted installation has first chance to complete.
            First::Resume(pending) => (pending, Some(Instant::now()), 0, true),
        };

        let mut gave_up_lost_key = false;
        loop {
            let mut taken_in = false;
            if self.wait(deadline, pending.is_some() && !recovering).await {
                let expected = &pending
                    .as_ref()
                    .expect("cancel requires pending enrollment")
                    .id;
                match saved_pending(self.secrets) {
                    Ok(Some(view)) if &view.enrollment_id == expected => {}
                    Ok(None) => return (self.state_without_enrollment(), Ok(())),
                    Ok(Some(_)) => return (RuntimeState::CleanupRequired, Ok(())),
                    Err(error) => return (RuntimeState::Unavailable, Err(error)),
                }
                match self.client.withdraw().await {
                    Ok(()) => return ended(EnrollmentEnd::Withdrawn),
                    Err(EnrollmentError::Terminal { reason, message }) => {
                        return self.terminal_state(reason, &message);
                    }
                    // The service took nothing, so the request still waits and
                    // can be withdrawn once the app is updated.
                    Err(EnrollmentError::AppTooOld) => {
                        self.shared.set_too_old(Some(OlderSide::Us));
                        let mut admission = self.shared.admission();
                        admission.stopped_start = false;
                        if let Some(reply) = admission.cancel.take() {
                            let _ = reply.send(Err(RuntimeError::AppTooOld));
                        }
                        continue;
                    }
                    // The account has taken this app in already. The poll below
                    // fetches the sign-in, and the cancel hears that it joined.
                    Err(EnrollmentError::AlreadyActive) => taken_in = true,
                    Err(_) if self.shared.admission().stopped_start => {
                        return self.forget_stopped_start();
                    }
                    Err(_) => {
                        self.withdrawal_uncertain();
                        // A lost withdrawal reply can be resolved by a read, not
                        // by repeating the withdrawal. Keep the pending deadline.
                        continue;
                    }
                }
            }

            // A cancel whose withdrawal came too late waits for this poll.
            let may_cancel = pending.is_some() && !recovering && !taken_in;
            if self.cancelled_during_lookup(&mut looked, may_cancel).await {
                continue;
            }
            match self.client.poll(Some(self.control_url), errors).await {
                Ok(Some(EnrollmentOutcome::Active { .. })) => {
                    return (RuntimeState::joined(), Ok(()));
                }
                Ok(Some(EnrollmentOutcome::Pending {
                    enrollment,
                    code,
                    retry_after_s,
                    poll_errors,
                })) => {
                    self.shared.set_too_old(None);
                    // One that is approved and still waits says nothing new
                    // about the key, nor does a poll without an answer.
                    if poll_errors == 0 && enrollment.state != "active" {
                        self.shared.set_key_unproven(false);
                    }
                    deadline = after(Duration::from_secs(retry_after_s));
                    errors = poll_errors;
                    recovering = false;
                    pending = Some(Pending::new(*enrollment, Some(code), deadline));
                }
                Ok(None) => return (self.state_without_enrollment(), Ok(())),
                Err(EnrollmentError::Terminal { reason, message }) => {
                    return self.terminal_state(reason, &message);
                }
                Err(error) => {
                    if matches!(error, EnrollmentError::SealingKeyLost)
                        && !std::mem::replace(&mut gave_up_lost_key, true)
                        && let Ok(()) | Err(EnrollmentError::Terminal { .. }) =
                            self.client.withdraw().await
                    {
                        tracing::warn!("Enrollment ended: part of its key is gone");
                        return self.outside_the_account(EnrollmentEnd::KeyLost);
                    }
                    // What was saved for joining stays, and the updated app
                    // goes on with it.
                    if matches!(error, EnrollmentError::AppTooOld) {
                        self.shared.set_too_old(Some(OlderSide::Us));
                    }
                    let unproven = matches!(error, EnrollmentError::AccountKeyUnproven(_));
                    if unproven {
                        if !*self.shared.key_unproven.borrow() {
                            tracing::warn!("Enrollment waits: {error}");
                        }
                        // The person cancels, and the account has taken this
                        // app in, so the request can only be forgotten here.
                        if taken_in && !recovering {
                            return self.forget_unproven();
                        }
                        self.shared.set_key_unproven(true);
                    }
                    let stopped = self.shared.admission().stopped_start;
                    (pending, recovering) = match self.saved_work() {
                        Ok((None, false)) => return (self.state_without_enrollment(), Ok(())),
                        Ok((Some(_), false))
                            if stopped && !matches!(error, EnrollmentError::AppTooOld) =>
                        {
                            return self.forget_stopped_start();
                        }
                        Ok(work) => work,
                        Err(error) => return (RuntimeState::Unavailable, Err(error)),
                    };
                    // A failed install may have saved the credential but not yet
                    // removed the pending record. Resolve it by polling, not withdrawing.
                    recovering |= matches!(*self.shared.state.borrow(), RuntimeState::Installing);
                    let pause = if unproven {
                        UNPROVEN_PAUSE
                    } else {
                        POLL_FALLBACK
                    };
                    deadline = later(deadline, after(pause));
                    if let Some(pending) = &mut pending {
                        pending.approval.next_poll_at = deadline;
                    }
                }
            }
            if taken_in && !recovering {
                // The poll didn't finish the join. Left waiting, the cancel
                // would ask for the same withdrawal again at once.
                self.withdrawal_uncertain();
            }
            if recovering {
                self.shared.publish(RuntimeState::Installing);
            } else if let Some(pending) = &pending {
                self.publish_pending(pending);
            }
        }
    }

    /// Ask for the latest list before starting or resuming. Without a verified
    /// list we can still poll a waiting request, so try the lookup again at
    /// the next poll. Only a cancellation interrupts the request here.
    async fn cancelled_during_lookup(&self, looked: &mut Looked, may_cancel: bool) -> bool {
        if !looked.listed {
            let cancelled = async {
                while !(may_cancel && self.shared.admission().cancel.is_some()) {
                    self.shared.cancel_ready.notified().await;
                }
            };
            tokio::select! {
                biased;
                () = cancelled => return true,
                listed = self.keys.look(&mut looked.said) => looked.listed = listed,
            }
        }
        false
    }

    /// A queued cancel wins at a request boundary, never during a poll.
    async fn wait(&self, deadline: Option<Instant>, allow_cancel: bool) -> bool {
        let timer = async {
            match deadline {
                Some(deadline) => tokio::time::sleep_until(deadline.into()).await,
                None => std::future::pending().await,
            }
        };
        tokio::pin!(timer);
        loop {
            if allow_cancel && self.shared.admission().cancel.is_some() {
                return true;
            }
            tokio::select! {
                biased;
                _ = self.shared.cancel_ready.notified(), if allow_cancel => {}
                _ = self.shared.collect_now.notified() => {
                    return allow_cancel && self.shared.admission().cancel.is_some();
                }
                _ = &mut timer => return allow_cancel && self.shared.admission().cancel.is_some(),
            }
        }
    }

    fn publish_pending(&self, pending: &Pending) {
        self.shared
            .publish(RuntimeState::Pending(pending.approval.clone()));
    }

    /// Answer a waiting cancel that its outcome isn't known, and take no other
    /// one for this request.
    fn withdrawal_uncertain(&self) {
        let mut admission = self.shared.admission();
        admission.withdraw_uncertain = true;
        if let Some(reply) = admission.cancel.take() {
            let _ = reply.send(Err(RuntimeError::UnknownOutcome));
        }
    }

    /// The person stopped this join before its first answer, and the request
    /// that had arrived after all couldn't be withdrawn. The account takes a
    /// waiting device in by itself after a while, so this app must not keep
    /// what it needs to join then. A later join finds the request again.
    fn forget_stopped_start(&self) -> Completion {
        match self.secrets.delete_pending() {
            Ok(()) => (
                self.state_without_enrollment(),
                Err(RuntimeError::UnknownOutcome),
            ),
            Err(_) => (RuntimeState::Unavailable, Err(RuntimeError::Unavailable)),
        }
    }

    /// The account lists this app, but the app can't tell whose answer it got
    /// and must not join with it.
    fn forget_unproven(&self) -> Completion {
        match self.secrets.delete_pending() {
            Ok(()) => self.outside_the_account(EnrollmentEnd::Unconfirmed),
            Err(_) => (RuntimeState::Unavailable, Err(RuntimeError::Unavailable)),
        }
    }

    fn saved_work(&self) -> Result<(Option<Pending>, bool), RuntimeError> {
        let pending = saved_pending(self.secrets)?.map(Pending::immediate);
        let transition = self
            .secrets
            .read_transition()
            .map_err(|_| RuntimeError::Unavailable)?;
        Ok((pending, transition.is_some()))
    }

    fn state_without_enrollment(&self) -> RuntimeState {
        match self.secrets.credential_binding() {
            Ok(Some(true)) => RuntimeState::joined(),
            Ok(Some(false)) => RuntimeState::CleanupRequired,
            Ok(None) => not_joined(),
            Err(_) => RuntimeState::Unavailable,
        }
    }

    /// A join that ended for `reason`. A desktop that has a credential already
    /// keeps it.
    fn outside_the_account(&self, reason: EnrollmentEnd) -> Completion {
        match self.state_without_enrollment() {
            RuntimeState::NotJoined { .. } => ended(reason),
            state => (state, Ok(())),
        }
    }

    fn terminal_state(&self, reason: TerminalReason, message: &str) -> Completion {
        // Ending a pending request does not unjoin a desktop that already has a credential.
        let state = self.state_without_enrollment();
        if matches!(state, RuntimeState::NotJoined { .. }) {
            match reason {
                TerminalReason::Cancelled | TerminalReason::AlreadyCancelled => {
                    return ended(EnrollmentEnd::Withdrawn);
                }
                TerminalReason::Refused => return ended(EnrollmentEnd::Denied),
                TerminalReason::Unconfirmed => {
                    tracing::warn!(%message, "Enrollment given up");
                    // A join stopped before its first answer is over for the
                    // person, so it ends like any other stopped one.
                    if self.shared.admission().stopped_start {
                        return (state, Err(RuntimeError::UnknownOutcome));
                    }
                    return ended(EnrollmentEnd::Unconfirmed);
                }
                _ => {}
            }
        }
        tracing::warn!(?reason, %message, "Enrollment ended");
        (state, Ok(()))
    }
}

fn start_error(error: &EnrollmentError) -> RuntimeError {
    // The client does not distinguish every lost or unreadable reply
    // from an invalid local input. Only an explicit refusal is final.
    match error {
        EnrollmentError::StartRefusal {
            status: 429,
            code: Some(code),
            retry: Some(after),
            ..
        } if code == "enrollment_cooldown" => RuntimeError::EnrollmentCooldown(*after),
        EnrollmentError::StartRefusal {
            status: 429,
            retry: Some(after),
            ..
        } => RuntimeError::EnrollmentRefusedRetry(*after),
        EnrollmentError::StartRefusal {
            status: 503,
            retry: Some(after),
            ..
        } => RuntimeError::ServiceUnreachableRetry(*after),
        EnrollmentError::StartRefusal {
            status: 400..=499,
            code,
            ..
        } => match code.as_deref() {
            Some("enrolled_elsewhere") => RuntimeError::EnrolledElsewhere,
            Some("enroll_limit") => RuntimeError::AccountFull,
            _ => RuntimeError::EnrollmentRefused,
        },
        // The client reports these answers as the end of the attempt, not as a
        // refused start. They are as definite.
        EnrollmentError::Terminal {
            reason: TerminalReason::AccountDeletionPending,
            ..
        } => RuntimeError::AccountBeingDeleted,
        EnrollmentError::Terminal {
            reason: TerminalReason::AccountDeleted,
            ..
        } => RuntimeError::AccountDeleted,
        EnrollmentError::Terminal {
            reason: TerminalReason::Refused | TerminalReason::AccountNotActive,
            ..
        } => RuntimeError::EnrollmentRefused,
        // The service can't prove its key right now and has done nothing.
        EnrollmentError::StartRefusal {
            status: 503, code, ..
        } if code.as_deref() == Some("account_key_unavailable") => RuntimeError::ServiceUnreachable,
        EnrollmentError::AppTooOld => RuntimeError::AppTooOld,
        // If the request did arrive, the next try finds it again.
        EnrollmentError::Transport(_) => RuntimeError::ServiceUnreachable,
        // Nothing of the reply was saved, and the attempt can be tried again.
        EnrollmentError::AccountKeyUnproven(_) => RuntimeError::AccountKeyUnproven,
        _ => RuntimeError::UnknownOutcome,
    }
}

fn warn_start_error(error: &EnrollmentError) {
    // A refusal names the step, the HTTP status and the service's error code.
    // Other client errors can quote values from malformed credential replies
    // or name the keys involved.
    let detail = match error {
        EnrollmentError::StartRefusal { .. } => {
            tracing::warn!("{error}");
            return;
        }
        EnrollmentError::Provider(_) => "the key provider could not complete an operation",
        EnrollmentError::Store(_) => "the local account store could not complete an operation",
        EnrollmentError::Task(_) => "background work did not finish",
        EnrollmentError::Transport(fault) => {
            tracing::warn!(
                fault = fault.as_str(),
                "enrollment start failed: the request or reply could not be transported"
            );
            return;
        }
        EnrollmentError::AppTooOld => "this version is too old for the account service",
        EnrollmentError::Refusal { .. } => "the account service refused the request",
        EnrollmentError::Terminal { .. } => "the enrollment can no longer continue",
        EnrollmentError::AlreadyActive => "this device is in the account already",
        EnrollmentError::SealingKeyLost => {
            "a key of an earlier, half-saved sign-in is gone from the key store"
        }
        EnrollmentError::Invalid(_) => {
            "the enrollment exchange failed or returned an invalid reply"
        }
        EnrollmentError::ActiveCredentialMismatch => {
            "the active credential did not match the requested account and device"
        }
        EnrollmentError::AccountKeyMismatch { .. } => "the account signing key did not match",
        EnrollmentError::AccountKeyUnproven(reason) => {
            tracing::warn!(%reason, "enrollment start failed: the account signing key was not proven");
            return;
        }
    };
    tracing::warn!("enrollment start failed: {detail}");
}

fn after(delay: Duration) -> Option<Instant> {
    Instant::now().checked_add(delay)
}

fn later(first: Option<Instant>, second: Option<Instant>) -> Option<Instant> {
    // An unrepresentable deadline is later than any representable one.
    first.zip(second).map(|(first, second)| first.max(second))
}

fn not_joined() -> RuntimeState {
    RuntimeState::NotJoined { reason: None }
}

fn ended(reason: EnrollmentEnd) -> Completion {
    (
        RuntimeState::NotJoined {
            reason: Some(reason),
        },
        Ok(()),
    )
}

fn reply_to_start(start_reply: &mut Option<StartReply>, result: Result<(), RuntimeError>) {
    if let Some(reply) = start_reply.take() {
        let _ = reply.send(result);
    }
}

fn finish(
    shared: &Shared,
    state: RuntimeState,
    mut start_reply: Option<StartReply>,
    result: Result<(), RuntimeError>,
    on_join: impl FnOnce(&mut Admission),
) {
    let mut admission = shared.admission();
    if admission.stopping {
        return;
    }
    let joined = matches!(state, RuntimeState::Joined { .. });
    let cancel_result = match &state {
        RuntimeState::Joined { .. } => Ok(CancelEnrollment::Joined),
        RuntimeState::NotJoined {
            reason: Some(reason),
        } => Ok(CancelEnrollment::Ended(*reason)),
        // A stopped join whose request may have arrived.
        RuntimeState::NotJoined { reason: None }
            if matches!(
                result,
                Err(RuntimeError::ServiceUnreachable
                    | RuntimeError::UnknownOutcome
                    | RuntimeError::AccountKeyUnproven)
            ) =>
        {
            Err(RuntimeError::UnknownOutcome)
        }
        RuntimeState::CleanupRequired => Err(RuntimeError::CleanupRequired),
        RuntimeState::Unavailable => Err(RuntimeError::Unavailable),
        _ => Err(RuntimeError::NotPending),
    };
    // A control task can apply a snapshot as soon as it starts. Publish Joined
    // first so that the snapshot advances the new list revision.
    shared.publish(state);
    // Only then, or the card would show a request that waits for approval once
    // more.
    shared.set_key_unproven(false);
    if joined {
        on_join(&mut admission);
    }
    reply_to_start(&mut start_reply, result);
    if let Some(reply) = admission.cancel.take() {
        let _ = reply.send(cancel_result);
    }
}

struct InstallingStore {
    secrets: Arc<Secrets>,
    shared: Arc<Shared>,
}

impl EnrollmentStore for InstallingStore {
    fn read_pending(&self) -> Result<Option<Vec<u8>>, StoreError> {
        self.secrets.read_pending()
    }

    fn write_pending(&self, bytes: &[u8]) -> Result<(), StoreError> {
        self.secrets.write_pending(bytes)
    }

    fn delete_pending(&self) -> Result<(), StoreError> {
        self.secrets.delete_pending()
    }

    fn read_transition(&self) -> Result<Option<Vec<u8>>, StoreError> {
        self.secrets.read_transition()
    }

    fn write_transition(&self, bytes: &[u8]) -> Result<(), StoreError> {
        {
            let admission = self.shared.admission();
            if !admission.stopping {
                self.shared.publish(RuntimeState::Installing);
            }
        }
        self.secrets.write_transition(bytes)
    }

    fn delete_transition(&self) -> Result<(), StoreError> {
        self.secrets.delete_transition()
    }

    fn mark_enrollment_submission(&self, public_hex: &str) -> Result<(), StoreError> {
        self.secrets.mark_enrollment_submission(public_hex)
    }

    fn clear_enrollment_submission(&self, public_hex: &str) -> Result<(), StoreError> {
        self.secrets.clear_enrollment_submission(public_hex)
    }

    fn uncertain_enrollment_keys(&self) -> Result<Vec<String>, StoreError> {
        self.secrets.uncertain_enrollment_keys()
    }
}

#[cfg(test)]
mod account_key_tests {
    use cortexkit_fed_client::{control::Fault, enrollment::UnprovenReason};

    use super::*;

    #[test]
    fn companion_enrollment_spends_the_proof_only_with_the_saved_identity() {
        use crate::secrets::CustodyItems;
        use crate::{CompanionKeys, JoinInput, JoinPlatform};
        use zeroize::Zeroizing;

        let dir = tempfile::tempdir().unwrap();
        let store = Arc::new(FedStore::open(dir.path().join("fed.db")).unwrap());
        let item = |name| Arc::new(KeyItem::mock(name));
        let saved = item("key");
        let (secrets, ..) = Secrets::with_custody(store.clone(), || {
            Ok(CustodyItems {
                device_key: saved.clone(),
                token: item("token"),
                pending: item("pending"),
                transition: item("transition"),
                leave_marker: item("marker"),
            })
        })
        .unwrap();
        let read = |identity| prepare_start(&store, &secrets, &saved, Instant::now(), identity);
        let keys = CompanionKeys::of(&read(None).unwrap()).unwrap();
        assert!(
            CompanionKeys::of(&read(None).unwrap()).as_ref() == Some(&keys),
            "a lost reply keeps both keys"
        );

        let proof = "ck-companion-v1.test-not-a-bearer";
        let input = JoinInput::from_companion(
            "the-computer-account".into(),
            Zeroizing::new(proof.into()),
            keys,
            Instant::now(),
            JoinPlatform::Linux,
            "Test Alfonso".into(),
        );
        let (request, identity) =
            super::super::validate(input, "https://example.test".into()).unwrap();
        assert_eq!(request.account_id, "the-computer-account");
        assert!(request.account_token == proof);
        assert!(request.signin_context.is_none());
        assert!(read(identity.as_ref()).is_ok());
        device_key::delete(&saved).unwrap();
        assert!(read(identity.as_ref()).is_err());
        assert!(
            device_key::load(&saved).unwrap().is_none(),
            "a missing key isn't regenerated while spending a proof"
        );
    }

    #[test]
    fn an_unproven_account_key_says_nothing_was_saved_and_never_unknown_outcome() {
        let expected = "This computer couldn’t check that the answer came from CortexKit, so nothing was saved. Try again from another network.";
        assert_eq!(RuntimeError::AccountKeyUnproven.to_string(), expected);
        assert_eq!(
            crate::desktop::refusal_words(&RuntimeError::AccountKeyUnproven),
            expected
        );
        for reason in [
            UnprovenReason::Missing,
            UnprovenReason::Malformed,
            UnprovenReason::NoActiveKey,
            UnprovenReason::BadSignature,
            UnprovenReason::BadDocument,
            UnprovenReason::Mismatch,
        ] {
            let error = EnrollmentError::AccountKeyUnproven(reason);
            assert_eq!(
                start_error(&error),
                RuntimeError::AccountKeyUnproven,
                "{reason}"
            );
            assert_ne!(
                start_error(&error),
                RuntimeError::UnknownOutcome,
                "an unproven key is not an unknown outcome"
            );
            warn_start_error(&error);
        }
        assert_eq!(
            start_error(&EnrollmentError::AppTooOld),
            RuntimeError::AppTooOld
        );
    }

    #[test]
    fn an_attempt_that_the_service_ended_is_refused_and_not_unknown() {
        let end = |reason| {
            start_error(&EnrollmentError::Terminal {
                reason,
                message: "made up".into(),
            })
        };
        for reason in [TerminalReason::Refused, TerminalReason::AccountNotActive] {
            assert_eq!(end(reason), RuntimeError::EnrollmentRefused);
        }
        assert_eq!(
            end(TerminalReason::Unconfirmed),
            RuntimeError::UnknownOutcome
        );
    }

    #[test]
    fn enrollment_transport_faults_keep_the_retryable_service_error() {
        for fault in [
            Fault::ProxyUnreachable,
            Fault::ProxyRefused,
            Fault::ProxyWantsSignIn,
            Fault::Untrusted,
            Fault::Expired,
            Fault::WrongHost,
            Fault::Other,
        ] {
            assert_eq!(
                start_error(&EnrollmentError::Transport(fault)),
                RuntimeError::ServiceUnreachable,
                "{}",
                fault.as_str()
            );
        }
    }
}

#[cfg(test)]
mod lost_key_tests;
