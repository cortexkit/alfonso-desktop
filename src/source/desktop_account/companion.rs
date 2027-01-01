//! Runs the enrollment and pairings already authorized by adding a computer.

use std::path::PathBuf;
use std::time::Instant;

use alfonso_core::panes::computers::companion::{
    self, Authorization, Enrollment, Mark, ReturnToAccount,
};
use alfonso_core::wire::{self, Op, companion as protocol, companion::Readiness};
use alfonso_fed::{AccountEnded, CompanionKeys, JoinInput, RuntimeError};
use subc_client_rs::{CallError, RetryBackoff, RouteTargetPin, SubcConsumer};
use tokio::{sync::oneshot, task::AbortHandle};

use super::{Driver, words};
use crate::state::App;

mod pairing;

#[derive(Clone, PartialEq, Eq)]
pub(in crate::source) struct Offer {
    pub(in crate::source) epoch: u64,
    pub(in crate::source) target: RouteTargetPin,
    pub(in crate::source) pairs: bool,
}

#[derive(Default)]
pub(super) struct Companion {
    folder: Option<PathBuf>,
    mark: Option<Mark>,
    enrollment: Enrollment,
    read_at: Option<(Offer, u64)>,
    account: Option<(Offer, String)>,
    fresh: bool,
    work: Option<Work<Arrived>>,
    cleanup_checked: Option<(Offer, u64)>,
    cleanup_failed: bool,
    readiness: Readiness,
    stopped_for_sign_in: bool,
    pub(super) manual_join: bool,
    pub(super) pairing: pairing::Pairing,
}

enum Arrived {
    Account(Offer, protocol::Membership),
    Authorized(
        Offer,
        String,
        CompanionKeys,
        protocol::Answer,
        Option<protocol::Membership>,
    ),
    Checked(Offer, String, protocol::Membership),
    CleanupChecked(Offer, bool),
    Enrolled(String, Result<(), RuntimeError>),
    ReadinessLost(String),
    NoKeys,
}

struct Work<T> {
    reply: oneshot::Receiver<T>,
    task: AbortHandle,
}

impl<T: Send + 'static> Work<T> {
    fn start(
        worker: &tokio::runtime::Handle,
        waker: rune::Waker,
        work: impl std::future::Future<Output = T> + Send + 'static,
    ) -> Self {
        let (send, reply) = oneshot::channel();
        let task = worker
            .spawn(async move {
                let result = work.await;
                if send.send(result).is_ok() {
                    waker();
                }
            })
            .abort_handle();
        Self { reply, task }
    }

    fn take(held: &mut Option<Self>) -> Option<T> {
        let result = match held.as_mut()?.reply.try_recv() {
            Ok(result) => Some(result),
            Err(oneshot::error::TryRecvError::Empty) => return None,
            Err(oneshot::error::TryRecvError::Closed) => None,
        };
        *held = None;
        result
    }
}

impl<T> Drop for Work<T> {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl Companion {
    pub(super) fn open(folder: Option<PathBuf>) -> Self {
        Self {
            mark: folder
                .as_deref()
                .map_or(Some(Mark::SignedOut), companion::saved_mark),
            folder,
            ..Self::default()
        }
    }

    pub(super) fn sign_out(&mut self) -> std::io::Result<()> {
        self.block(Mark::SignedOut)
    }

    pub(super) fn removed(&mut self) -> std::io::Result<()> {
        self.block(self.mark.unwrap_or(Mark::Removed))
    }

    pub(super) fn person_forgets_ended_account(&mut self) -> std::io::Result<()> {
        self.block(self.mark.unwrap_or(Mark::SignedOut))
    }

    fn block(&mut self, mark: Mark) -> std::io::Result<()> {
        let changed = self.mark != Some(mark);
        self.mark = Some(mark);
        if changed || self.work.is_some() {
            self.read_at = None;
        }
        self.manual_join = false;
        self.cancel();
        self.pairing = pairing::Pairing::default();
        self.save(mark)
    }

    fn save(&self, mark: Mark) -> std::io::Result<()> {
        self.folder
            .as_deref()
            .map_or(Ok(()), |folder| companion::save_mark(folder, mark))
    }

    pub(super) fn signed_in(&mut self) {
        self.manual_join = false;
        self.stopped_for_sign_in = false;
        if self.mark.is_some() && self.clear_mark().is_err() {
            self.cleanup_failed = true;
        }
    }

    fn clear_mark(&mut self) -> std::io::Result<()> {
        if let Some(folder) = self.folder.as_deref() {
            if let Err(error) = companion::clear_mark(folder) {
                if let Some(mark) = self.mark {
                    let _ = self.save(mark);
                }
                return Err(error);
            }
            self.mark = None;
            self.read_at = None;
        }
        Ok(())
    }

    pub(super) fn finished_cleanup(
        &mut self,
        result: Result<(), RuntimeError>,
    ) -> Result<(), RuntimeError> {
        let result = result.and_then(|()| self.clear_mark().map_err(|_| RuntimeError::Unavailable));
        self.cleanup_failed = result.is_err();
        result
    }

    pub(super) fn cancel(&mut self) {
        self.work = None;
    }

    pub(super) fn stop_for_sign_in(&mut self) {
        self.stopped_for_sign_in = true;
        self.cancel();
    }

    /// Whether the computer is in an account, as last read.
    pub(super) fn computer_has_account(&self) -> bool {
        self.account.is_some()
    }

    pub(super) fn waiting(&self) -> bool {
        self.mark.is_none()
            && !self.stopped_for_sign_in
            && (self.readiness == Readiness::Continue
                || self.readiness == Readiness::Ready
                    && self
                        .enrollment
                        .waiting(self.account.as_ref().map(|(_, account)| account.as_str())))
    }

    fn observed(&mut self, offer: Offer, membership: protocol::Membership) {
        self.fresh = matches!(membership, protocol::Membership::Account(_));
        if let Some(mark) = self.mark
            && companion::when_computer_account_is_read(mark, &membership, self.readiness)
                == ReturnToAccount::RememberDeparture
            && self.save(Mark::ComputerLeft).is_ok()
        {
            self.mark = Some(Mark::ComputerLeft);
        }
        match membership {
            protocol::Membership::Account(account) => self.account = Some((offer, account)),
            protocol::Membership::None => {
                self.account = None;
                self.enrollment.computer_left();
            }
            protocol::Membership::Unknown => {}
        }
    }

    #[cfg(test)]
    pub(super) fn show_continue_for_test(&mut self, account: &str) {
        self.readiness = Readiness::Ready;
        self.account = Some((
            Offer {
                epoch: 1,
                target: RouteTargetPin {
                    incarnation: "sample".into(),
                    spawn: 1,
                },
                pairs: false,
            },
            account.into(),
        ));
        self.enrollment
            .answered(account, Authorization::WaitForContinue, Instant::now());
    }
}

fn may_run(s: &App) -> bool {
    permitted(s.run(), s.model.source)
        && s.windows
            .ids()
            .into_iter()
            .any(|id| !s.windows.get(id).gate.looks_only())
}

fn permitted(run: crate::instance::Run, source: alfonso_core::model::Source) -> bool {
    source == alfonso_core::model::Source::Live && run.account(|| ()).is_some()
}

fn allowed(driver: &Driver) -> bool {
    driver.companion.mark.is_none() && driver.is_in_none() && driver.ended.is_none() && idle(driver)
}

fn idle(driver: &Driver) -> bool {
    !driver.companion.stopped_for_sign_in
        && !driver.busy
        && driver.sign_in.is_none()
        && driver.held.is_none()
        && driver.settling == 0
}

fn may_clean_up(driver: &Driver) -> bool {
    idle(driver)
        && !driver.companion.cleanup_failed
        && (driver.is_in_none() || driver.ended == Some(AccountEnded::Removed))
        && driver.companion.mark == Some(Mark::ComputerLeft)
}

pub(in crate::source) fn wants_devices(s: &App) -> bool {
    let driver = &s.panes.computers.account;
    may_run(s)
        && s.data.companion_offer.as_ref().is_some_and(|offer| {
            allowed(driver)
                || matches!(
                    driver.companion.mark,
                    Some(Mark::Removed | Mark::ComputerLeft)
                )
                || (offer.pairs && driver.account_id().is_some())
        })
}

pub(super) fn poll(s: &mut App, tx: &mut rune::Tx) -> bool {
    let now = crate::gate::now(s);
    let before = s.panes.computers.account.companion.waiting();
    if may_run(s) {
        let readiness = if s.data.companion_offer.is_some() {
            s.data
                .computers
                .inventory
                .as_ref()
                .map_or(Readiness::Unavailable, |inventory| inventory.companion)
        } else {
            Readiness::Unavailable
        };
        let held = &mut crate::shown::Shown::quiet(&mut s.panes.computers)
            .account
            .companion;
        held.readiness = readiness;
    }
    let changed = pairing::poll(s, tx, now)
        | poll_enrollment(s, tx, now)
        | (before != s.panes.computers.account.companion.waiting());
    if changed {
        crate::shown::Shown::apply(&mut s.panes.computers, |_| true);
    }
    changed
}

fn poll_enrollment(s: &mut App, tx: &mut rune::Tx, now: Instant) -> bool {
    if !may_run(s) {
        return false;
    }
    let Some(offer) = s.data.companion_offer.clone() else {
        return false;
    };
    let epoch = offer.epoch;
    let Some(live) = s.live.as_ref() else {
        return false;
    };
    let Some(consumer) = live
        .consumer
        .get()
        .filter(|consumer| consumer.current_epoch() == epoch)
        .cloned()
    else {
        return false;
    };
    let computer = super::computer_name(&s.data.computers).map(str::to_owned);
    let change = s.data.companion_watch_change;
    let driver = &mut crate::shown::Shown::quiet(&mut s.panes.computers).account;
    let eligible = allowed(driver);
    let cleanup = may_clean_up(driver);
    let read_departure = idle(driver) && driver.companion.mark == Some(Mark::Removed);
    let (Some(connection), Some(runtime)) = (&driver.connection, driver.runtime.clone()) else {
        return false;
    };
    let worker = connection.runtime.clone();
    let waker = connection.out.1.clone();
    let held = &mut driver.companion;
    let before = held.waiting();
    let ready = protocol::should_ask(held.readiness);
    if let Some(arrived) = Work::take(&mut held.work) {
        match arrived {
            Arrived::Account(at, account) if at == offer => {
                held.observed(at, account);
            }
            Arrived::Checked(at, account, current) if eligible => {
                if at != offer || matches!(current, protocol::Membership::Unknown) {
                    held.enrollment
                        .answered(&account, Authorization::AskAgain(None), now);
                } else {
                    held.observed(at, current);
                }
            }
            Arrived::CleanupChecked(at, true) if at == offer && cleanup && ready => {
                if driver.is_in_none() && driver.ended.is_none() {
                    let _ = driver.companion.finished_cleanup(Ok(()));
                } else {
                    driver.begin_forget_ended_account(true);
                }
                return true;
            }
            Arrived::Enrolled(account, result)
                if held.mark.is_none() && !held.stopped_for_sign_in =>
            {
                held.enrollment
                    .answered(&account, enrollment_outcome(result), now);
            }
            Arrived::ReadinessLost(account) if eligible && ready => {
                held.enrollment
                    .answered(&account, Authorization::AskAgain(None), now);
            }
            Arrived::Authorized(at, account, keys, answer, current) if eligible && ready => {
                if at != offer && matches!(answer, protocol::Answer::Authorized(_)) {
                    held.enrollment
                        .answered(&account, Authorization::AskAgain(None), now);
                } else if let Some(current) = current
                    && !matches!(&current, protocol::Membership::Account(id) if *id == account)
                {
                    if matches!(current, protocol::Membership::Unknown) {
                        held.enrollment
                            .answered(&account, Authorization::AskAgain(None), now);
                    } else {
                        held.observed(at, current);
                    }
                } else {
                    let outcome = match answer {
                        protocol::Answer::WaitForContinue => Authorization::WaitForContinue,
                        protocol::Answer::OrdinarySignIn => Authorization::OrdinarySignIn,
                        protocol::Answer::AskAgain(after) => Authorization::AskAgain(after),
                        protocol::Answer::Unknown => Authorization::Unknown,
                        protocol::Answer::Authorized(token) => {
                            let name = words::device_name(computer.as_deref());
                            let input = JoinInput::from_companion(
                                account.clone(),
                                token,
                                keys,
                                now,
                                words::platform(),
                                name,
                            );
                            let joining = runtime.clone();
                            let enrolled = account.clone();
                            held.work = Some(Work::start(&worker, waker.clone(), async move {
                                Arrived::Enrolled(enrolled, joining.start(input).await)
                            }));
                            Authorization::Authorized
                        }
                    };
                    held.enrollment.answered(&account, outcome, now);
                    if held.work.is_some() {
                        return before != held.waiting();
                    }
                }
            }
            _ => {}
        }
    }
    if held.work.is_none() {
        let read = read_departure
            || cleanup && ready
            || eligible
                && (ready || (held.account.is_some() && held.readiness == Readiness::Unavailable));
        if read && !matches!(&held.read_at, Some((at, seen)) if *at == offer && *seen == change) {
            held.read_at = Some((offer.clone(), change));
            held.work = Some(Work::start(&worker, waker, async move {
                let account = offer.read_account(&consumer).await;
                Arrived::Account(offer, account)
            }));
        } else if ready
            && let Some((at, account)) = &held.account
            && held.fresh
            && *at == offer
        {
            if cleanup && held.cleanup_checked.as_ref() != Some(&(offer.clone(), change)) {
                held.cleanup_checked = Some((offer.clone(), change));
                let account = account.clone();
                held.work = Some(Work::start(&worker, waker, async move {
                    let current = offer.read_account(&consumer).await;
                    let can_clean = if matches!(&current, protocol::Membership::Account(id) if *id == account)
                    {
                        offer
                            .read_readiness(&consumer)
                            .await
                            .is_some_and(|readiness| {
                                companion::when_computer_account_is_read(
                                    Mark::ComputerLeft,
                                    &current,
                                    readiness,
                                ) == ReturnToAccount::CleanUp
                            })
                    } else {
                        false
                    };
                    Arrived::CleanupChecked(offer, can_clean)
                }));
            } else if eligible && held.enrollment.claim(account, change, now) {
                let account = account.clone();
                held.work = Some(Work::start(&worker, waker, async move {
                    let current = offer.read_account(&consumer).await;
                    if !matches!(&current, protocol::Membership::Account(id) if *id == account) {
                        return Arrived::Checked(offer, account, current);
                    }
                    let Some(readiness) = offer.read_readiness(&consumer).await else {
                        return Arrived::ReadinessLost(account);
                    };
                    only_when_ready(readiness, async move || {
                        let Ok(keys) = runtime.companion_keys().await else {
                            return Arrived::NoKeys;
                        };
                        let params = protocol::Keys {
                            device_key: &keys.device_key,
                            ed25519_key: &keys.ed25519_key,
                        };
                        let answer = protocol::answer(
                            offer
                                .send(&consumer, Op::CallosumCompanionAuthorize, &params)
                                .await,
                        );
                        let current = if matches!(answer, protocol::Answer::Authorized(_)) {
                            Some(offer.read_account(&consumer).await)
                        } else {
                            None
                        };
                        Arrived::Authorized(offer, account, keys, answer, current)
                    })
                    .await
                    .unwrap_or(Arrived::NoKeys)
                }));
            } else if eligible
                && let Some(after) = held.enrollment.next_retry(account, change)
                && after > now
            {
                tx.wake_after(after.duration_since(now));
            }
        }
    }
    before != held.waiting()
}

/// Even looking for the app's saved keys can open a keyring prompt. Keep
/// access to the keys and the authorization request behind the same check.
async fn only_when_ready<T>(readiness: Readiness, action: impl AsyncFnOnce() -> T) -> Option<T> {
    if protocol::should_ask(readiness) {
        Some(action().await)
    } else {
        None
    }
}

fn enrollment_outcome(result: Result<(), RuntimeError>) -> Authorization {
    match result {
        Ok(()) => Authorization::Authorized,
        Err(
            RuntimeError::ServiceUnreachableRetry(after)
            | RuntimeError::EnrollmentRefusedRetry(after),
        ) => Authorization::AskAgain(Some(after)),
        Err(
            RuntimeError::ServiceUnreachable
            | RuntimeError::UnknownOutcome
            | RuntimeError::Closed
            | RuntimeError::AccountKeyUnproven,
        ) => Authorization::AskAgain(None),
        Err(
            RuntimeError::EnrollmentRefused
            | RuntimeError::EnrollmentCooldown(_)
            | RuntimeError::EnrolledElsewhere
            | RuntimeError::AccountFull
            | RuntimeError::AccountBeingDeleted
            | RuntimeError::AccountDeleted
            | RuntimeError::AppTooOld,
        ) => Authorization::OrdinarySignIn,
        Err(_) => Authorization::Unknown,
    }
}

impl Offer {
    async fn read_readiness(&self, consumer: &SubcConsumer) -> Option<Readiness> {
        let bytes = self
            .send(consumer, Op::CallosumDevicesRead, &serde_json::json!({}))
            .await
            .ok()?;
        if consumer.current_epoch() != self.epoch {
            return None;
        }
        wire::computers::inventory(&bytes)
            .ok()
            .map(|(inventory, _)| inventory.companion)
    }

    async fn read_account(&self, consumer: &SubcConsumer) -> protocol::Membership {
        let reply = self
            .send(consumer, Op::CallosumAccountRead, &serde_json::json!({}))
            .await;
        if consumer.current_epoch() == self.epoch {
            protocol::membership(reply)
        } else {
            protocol::Membership::Unknown
        }
    }

    pub(super) async fn send(
        &self,
        consumer: &SubcConsumer,
        op: Op,
        params: &impl serde::Serialize,
    ) -> Result<Vec<u8>, CallError> {
        let (target, identity, body) = wire::request(op, params);
        let mut options = wire::call_options();
        options.route_retry = RetryBackoff {
            max_attempts: 1,
            ..options.route_retry
        };
        let route = self
            .open(consumer, target, identity, options.clone())
            .await?;
        let (_, reply) = consumer.request_cancellable_with_reply(&route, body, false, options);
        reply.await.map(subc_client_rs::CallReply::into_body)
    }

    pub(super) async fn open(
        &self,
        consumer: &SubcConsumer,
        target: wire::RouteTarget,
        identity: wire::BindIdentity,
        options: subc_client_rs::CallOptions,
    ) -> Result<subc_client_rs::RouteHandle, CallError> {
        if consumer.current_epoch() != self.epoch {
            return Err(wire::no_link());
        }
        // An older process can ignore `added` and ask the person. A route
        // must still name the exact process that advertised the new contract.
        let route = consumer
            .open_route_with_target_pin(target, identity, self.target.clone(), options)
            .await?;
        if consumer.current_epoch() != self.epoch {
            return Err(wire::no_link());
        }
        Ok(route)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::instance::Run;

    #[tokio::test]
    async fn companion_recorded_readiness_blocks_key_custody_and_authorization_together() {
        let cases: serde_json::Value = serde_json::from_str(include_str!(
            "../../../fixtures/own-app-state-v1/cases.json"
        ))
        .unwrap();
        for (case, expected) in [
            ("not_added_by_code_or_no_app_allowed", 0),
            ("added_and_continue_not_pressed", 0),
            ("app_may_ask", 1),
        ] {
            let mut inventory = cases[case].clone();
            inventory["devices"] = serde_json::json!([]);
            let (inventory, _) =
                wire::computers::inventory(&serde_json::to_vec(&inventory).unwrap()).unwrap();
            let mut touched_key_store = 0;
            let mut asked = 0;
            only_when_ready(inventory.companion, async || {
                touched_key_store += 1;
                asked += 1;
            })
            .await;
            assert_eq!(touched_key_store, expected, "key store: {case}");
            assert_eq!(asked, expected, "authorization: {case}");
        }
    }

    #[test]
    fn companion_remembers_departure_and_keeps_that_mark_after_a_manual_cleanup() {
        let folder = std::env::temp_dir().join(format!(
            "alfonso-companion-departure-{}",
            std::process::id()
        ));
        std::fs::create_dir(&folder).unwrap();
        let mut held = Companion::open(Some(folder.clone()));
        let offer = Offer {
            epoch: 1,
            target: RouteTargetPin {
                incarnation: "sample".into(),
                spawn: 1,
            },
            pairs: true,
        };
        held.removed().unwrap();
        held.observed(
            offer.clone(),
            protocol::Membership::Account("account".into()),
        );
        assert_eq!(companion::saved_mark(&folder), Some(Mark::Removed));
        held.person_forgets_ended_account().unwrap();
        assert_eq!(companion::saved_mark(&folder), Some(Mark::Removed));
        held.observed(offer, protocol::Membership::None);
        assert_eq!(companion::saved_mark(&folder), Some(Mark::ComputerLeft));
        held.person_forgets_ended_account().unwrap();
        assert_eq!(companion::saved_mark(&folder), Some(Mark::ComputerLeft));
        assert!(
            held.finished_cleanup(Err(RuntimeError::Unavailable))
                .is_err()
        );
        assert_eq!(companion::saved_mark(&folder), Some(Mark::ComputerLeft));
        held = Companion::open(Some(folder.clone()));
        held.finished_cleanup(Ok(())).unwrap();
        assert_eq!(companion::saved_mark(&folder), None);
        held.sign_out().unwrap();
        held.removed().unwrap();
        assert_eq!(companion::saved_mark(&folder), Some(Mark::SignedOut));
        held.signed_in();
        assert_eq!(companion::saved_mark(&folder), None);
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn companion_enrollment_transport_failure_can_retry_but_a_refusal_cannot() {
        assert!(matches!(
            enrollment_outcome(Err(RuntimeError::ServiceUnreachable)),
            Authorization::AskAgain(None)
        ));
        assert!(matches!(
            enrollment_outcome(Err(RuntimeError::UnknownOutcome)),
            Authorization::AskAgain(None)
        ));
        assert!(matches!(
            enrollment_outcome(Err(RuntimeError::EnrollmentRefused)),
            Authorization::OrdinarySignIn
        ));
    }

    #[test]
    fn companion_only_forgets_a_refusal_on_a_known_departure_from_the_account() {
        let offer = Offer {
            epoch: 1,
            target: RouteTargetPin {
                incarnation: "sample".into(),
                spawn: 1,
            },
            pairs: true,
        };
        let mut held = Companion::default();
        let now = Instant::now();
        held.observed(
            offer.clone(),
            protocol::Membership::Account("account".into()),
        );
        assert!(held.enrollment.claim("account", 0, now));
        held.enrollment
            .answered("account", Authorization::OrdinarySignIn, now);

        held.observed(offer.clone(), protocol::Membership::Unknown);
        assert!(!held.fresh, "an unreadable reply cannot start a call");
        held.observed(
            offer.clone(),
            protocol::Membership::Account("account".into()),
        );
        assert!(
            !held.enrollment.claim("account", 1, now),
            "an unreadable reply is not a departure"
        );

        held.observed(offer.clone(), protocol::Membership::None);
        held.observed(offer, protocol::Membership::Account("account".into()));
        assert!(held.enrollment.claim("account", 2, now));
    }

    use alfonso_core::model::Source;

    #[test]
    fn companion_writes_only_for_the_persons_live_desktop() {
        let real = Run::classify(false, false, false, false, false);
        assert!(permitted(real, Source::Live));
        for run in [
            Run::classify(false, true, false, false, false),
            Run::classify(false, false, true, false, false),
            Run::classify(false, false, false, false, true),
            Run::classify(true, false, false, false, false),
            real.with_setup(true),
        ] {
            assert!(!permitted(run, Source::Live));
        }
    }
}
