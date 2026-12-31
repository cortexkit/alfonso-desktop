//! Deleting the account: the calls, in the order the deletion rules allow,
//! and what their answers make of the step shown.
//!
//! Every call here is sent once, by the press that names it, and is never
//! sent again on this app's own: a reply that doesn't come back is shown,
//! and trying again takes a new press.

use std::sync::Arc;
use std::time::Instant;

use alfonso_core::panes::computers::deletion::{
    AssistiveHold, Known, Notice, Pending, Requested, Retry, Step,
};
use alfonso_core::panes::computers::desktop::{Joining, Way};
use alfonso_fed::deletion::{
    AppleRevocation, DeletionError, DeletionRequestReply, DeletionRequestStatus, DeletionSignIn,
    DeletionState, DeletionView, DeviceCallError, TerminalReason,
};
use alfonso_fed::login::LoginClient;
#[cfg(test)]
use alfonso_fed::login::SecondAccount;
use subc_client_rs::{AppConfirmAction, AppConfirmOutcome, CallError, CatalogList};
use tokio::task::JoinHandle;

#[cfg(test)]
use super::Started;
use super::{Driver, Event, words};

/// Whose sign-in the account card's sign-in steps are running.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Purpose {
    /// Joining this app to the account.
    #[default]
    Join,
    /// The fresh sign-in the deletion request needs.
    Delete,
    /// Signing in with Apple, so the service can also remove CortexKit from
    /// the person's Apple ID.
    Apple,
}

/// The calls deleting the account makes, as a test plays them back.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Call {
    /// Start the deletion sign-in (or the Apple one) the given way.
    #[cfg(test)]
    Start(Way, Option<String>),
    /// Wait for the sign-in finished in the browser, and with what second-account flag.
    #[cfg(test)]
    Poll(SecondAccount),
    /// Verify the typed code, and with what second-account flag.
    #[cfg(test)]
    Verify(String, SecondAccount),
    ConfirmComputer,
    Request,
    AttachApple,
    Read,
    Cancel,
    /// Erase this app's saved account after the service deleted it. Nothing
    /// is sent.
    Forget,
}

/// A deletion call's answer, as it reaches the window.
pub(crate) enum Reply {
    Requested(Result<DeletionRequestReply, DeletionError>),
    Attached(Result<DeletionRequestReply, DeletionError>),
    Read(Result<Option<DeletionView>, DeviceCallError>),
    Cancelled(Result<DeletionView, DeviceCallError>),
}

/// What a test answers a call with.
#[cfg(test)]
pub(crate) enum Answer {
    Started(Result<Started, String>),
    SignedIn(Result<DeletionSignIn, String>),
    /// The finishing call refused because the address already has an account.
    HasAccount(Vec<Way>),
    Confirmed(Result<AppConfirmOutcome, CallError>),
    Reply(Reply),
    /// The call is answered later, or not at all.
    Nothing,
}

#[cfg(test)]
pub(crate) type Calls = Box<dyn FnMut(&Call) -> Answer>;

#[derive(Default)]
pub(crate) struct Deletion {
    pub(crate) step: Step,
    /// The sign-in the request is made with. The request may be sent again
    /// with it after an answer that didn't settle anything; the Apple step
    /// needs its account token. It is wiped once the last holder drops it.
    sign_in: Option<Arc<DeletionSignIn>>,
    // The displayed dates are not a deletion's identity. Only the original
    // offer can tie the Apple step to the request that was confirmed.
    apple_offer: Option<DeletionView>,
    /// A read of the deletion is on its way.
    reading: bool,
    /// The number of the last deletion call sent: an answer to an older one
    /// is out of date.
    call: u64,
    /// Dropped if the account leaves this flow before the prompt answers.
    confirm_task: Option<JoinHandle<()>>,
    pub(crate) assistive: AssistiveHold,
    #[cfg(test)]
    pub(crate) calls: Option<Calls>,
    /// Every deletion call this app made, in order.
    #[cfg(test)]
    pub(crate) sent: Vec<Call>,
}

impl Drop for Deletion {
    fn drop(&mut self) {
        self.withdraw_confirmation();
    }
}

impl Deletion {
    fn withdraw_confirmation(&mut self) {
        if let Some(task) = self.confirm_task.take() {
            task.abort();
        }
    }
}

/// Old daemons omit `app.confirm` from their advertised operations, so the
/// account card can tell whether a prompt is available without opening one.
pub(in crate::source) fn confirmation_advertised(catalog: &CatalogList) -> bool {
    catalog.subc_ops.iter().any(|op| op == "app.confirm")
}

/// What a deletion view says of the account's deletion.
fn known(view: Option<&DeletionView>) -> Known {
    let Some(view) = view else {
        return Known::None;
    };
    match view.state {
        DeletionState::Pending => pending(view).map_or(Known::None, Known::Pending),
        DeletionState::Cancelled => Known::Cancelled {
            org_admin: view.cancel_reason.as_deref() == Some("org_admin_required"),
        },
        _ => Known::Started,
    }
}

fn pending(view: &DeletionView) -> Option<Pending> {
    Some(Pending {
        starts_ms: view.execute_after_ms.parse().ok()?,
        asked_ms: view.created_at_ms.parse().ok()?,
        held: view.automatic_hold.is_some(),
        method: view.requested_method.clone(),
    })
}

fn deleted(error: &DeletionError) -> bool {
    *error == DeletionError::Terminal(TerminalReason::AccountDeleted)
}

/// The request's answer, as the deletion rules read it.
fn requested(result: &Result<DeletionRequestReply, DeletionError>) -> Requested {
    match result {
        Ok(reply) if reply.status == DeletionRequestStatus::Erasing => Requested::Started,
        Ok(reply) => match pending(&reply.deletion) {
            Some(pending) => Requested::Pending {
                pending,
                apple_offered: reply.apple_revocation == AppleRevocation::Offered,
            },
            None => Requested::NoAnswer,
        },
        Err(error) if deleted(error) => Requested::Deleted,
        Err(DeletionError::OrgAdminRequired { .. }) => Requested::OrgAdmin,
        Err(DeletionError::Unavailable) => Requested::NotAvailable,
        Err(DeletionError::RateLimited { .. }) => Requested::TooMany,
        Err(DeletionError::ApprovalUnavailable { .. }) => Requested::Undecided,
        Err(DeletionError::StepUpRequired) => Requested::SignInRefused,
        Err(DeletionError::AppTooOld) => Requested::AppTooOld,
        // The request may have arrived: asking again with the same sign-in
        // finds it without starting a second wait.
        Err(_) => Requested::NoAnswer,
    }
}

impl Driver {
    /// The deletion sign-in's own state while it runs: what the card's
    /// sign-in steps show and what their presses act on.
    pub(crate) fn deletion_sign_in(&self) -> Option<Joining> {
        let running = match self.deletion.step {
            Step::SignIn { .. } => self.purpose == Purpose::Delete,
            Step::Apple {
                signing_in: true, ..
            } => self.purpose == Purpose::Apple,
            _ => false,
        };
        running.then(|| self.sign_in.clone().unwrap_or(Joining::Choosing))
    }

    /// Whether the sign-in proof is still good when the hold finishes.
    pub(crate) fn can_send(&self, now: Instant) -> bool {
        self.deletion.step.may_send(
            self.deletion
                .sign_in
                .as_deref()
                .map(DeletionSignIn::deadline),
            now,
        )
    }

    /// "Delete account…": the page that says what deleting means.
    pub(crate) fn open_deletion(&mut self) {
        if matches!(self.deletion.step, Step::Offered { .. }) {
            self.deletion.step = Step::Page;
        }
    }

    /// "Continue", or "Sign in again": the deletion sign-in.
    pub(crate) fn confirm_deletion(&mut self) {
        if matches!(
            self.deletion.step,
            Step::Page | Step::SignIn { expired: true }
        ) {
            self.deletion.sign_in = None;
            self.deletion.step = Step::SignIn { expired: false };
            self.purpose = Purpose::Delete;
            self.new_sign_in(Some(Joining::Choosing));
        }
    }

    /// "Cancel" before the request, or "OK": back to the row, sending
    /// nothing.
    pub(crate) fn close_deletion(&mut self) {
        if matches!(
            self.deletion.step,
            Step::Page
                | Step::SignIn { .. }
                | Step::Hold { .. }
                | Step::Confirming
                | Step::Ended(_)
        ) {
            self.deletion.withdraw_confirmation();
            self.deletion.sign_in = None;
            self.deletion.assistive.clear();
            self.deletion.step = Step::Offered { cancelled: false };
            self.end_sign_in();
        }
    }

    /// Stop the sign-in the deletion is running, if any.
    fn end_sign_in(&mut self) {
        if self.purpose != Purpose::Join {
            self.purpose = Purpose::Join;
            self.new_sign_in(None);
        }
    }

    /// Cancel within the sign-in's own steps (its Cancel button, or
    /// Escape): the deletion sign-in closes the deletion; the Apple one goes
    /// back to its offer.
    pub(crate) fn stop_deletion_sign_in(&mut self) {
        match &mut self.deletion.step {
            Step::Apple { signing_in, .. } => {
                *signing_in = false;
                self.end_sign_in();
            }
            _ => self.close_deletion(),
        }
    }

    /// The hold finished and the gate took its operation: this computer's
    /// check, then the one request.
    pub(crate) fn held(&mut self, now: Instant) {
        self.deletion.assistive.clear();
        if !matches!(self.deletion.step, Step::Hold { .. }) {
            return;
        }
        if !self.can_send(now) {
            // The sign-in's five minutes ran out during the wait.
            self.deletion.sign_in = None;
            self.deletion.step = Step::SignIn { expired: true };
            return;
        }
        self.deletion.step = Step::Confirming;
        self.deletion_call(Call::ConfirmComputer);
    }

    pub(super) fn computer_confirmed(
        &mut self,
        call: u64,
        answer: Result<AppConfirmOutcome, CallError>,
        now: Instant,
        now_ms: i64,
    ) {
        if self.deletion.call != call || self.deletion.step != Step::Confirming {
            return;
        }
        self.deletion.confirm_task = None;
        let next = Step::computer_checked(&answer, now_ms);
        if next == Step::Sending {
            if self
                .deletion
                .sign_in
                .as_deref()
                .is_none_or(|sign_in| now >= sign_in.deadline())
            {
                self.deletion.sign_in = None;
                self.deletion.step = Step::SignIn { expired: true };
                return;
            }
            // The hold already spent the gate's one authorization for this
            // deletion. The prompt's answer only completes that operation.
            self.deletion.step = next;
            self.deletion_call(Call::Request);
            return;
        }
        if matches!(
            next,
            Step::Hold {
                retry: Some(Retry::ComputerUnavailable)
            }
        ) {
            alfonso_core::log_line!("account: computer confirmation unavailable: {answer:?}");
        } else if matches!(next, Step::Ended(_)) {
            self.deletion.sign_in = None;
        }
        self.deletion.step = next;
    }

    /// "Sign in with Apple": the Apple sign-in, made for the deletion.
    pub(crate) fn apple_sign_in(&mut self) {
        if let Step::Apple { signing_in, .. } = &mut self.deletion.step
            && !*signing_in
        {
            *signing_in = true;
            self.purpose = Purpose::Apple;
            self.sign_in(Way::Apple, None);
        }
    }

    /// "Skip": the deletion waits without the Apple step.
    pub(crate) fn skip_apple(&mut self) {
        if let Step::Apple { pending, .. } = &self.deletion.step {
            self.deletion.apple_offer = None;
            self.deletion.step = Step::Waiting {
                pending: pending.clone(),
                cancelling: false,
                notice: None,
            };
            self.deletion.sign_in = None;
            self.end_sign_in();
        }
    }

    /// "Cancel deletion", with this desktop's own credential.
    pub(crate) fn cancel_deletion(&mut self) {
        if let Step::Waiting {
            cancelling, notice, ..
        } = &mut self.deletion.step
            && !*cancelling
        {
            *cancelling = true;
            *notice = None;
            self.deletion_call(Call::Cancel);
        }
    }

    /// "Join an account", after the account was deleted.
    pub(crate) fn join_after_deletion(&mut self) {
        if self.deletion.step == Step::Deleted {
            self.choose();
        }
    }

    /// Read the deletion once the account is joined, so the row, or the
    /// waiting card, shows what the service holds.
    pub(super) fn read_deletion(&mut self) {
        if self.deletion.step == Step::Unknown && !self.deletion.reading {
            self.deletion.reading = true;
            self.deletion_call(Call::Read);
        }
    }

    /// A notice said the deletion changed: read it again, unless the person
    /// is in one of its steps, which a read would not change.
    pub(super) fn refresh_deletion(&mut self) {
        if matches!(
            self.deletion.step,
            Step::Unknown
                | Step::Offered { .. }
                | Step::Waiting {
                    cancelling: false,
                    ..
                }
        ) && !self.deletion.reading
        {
            self.deletion.reading = true;
            self.deletion_call(Call::Read);
        }
    }

    /// The account isn't joined any more: forget what was known of its
    /// deletion, except that it was deleted.
    pub(super) fn not_joined(&mut self) {
        if self.deletion.step != Step::Deleted {
            self.deletion.apple_offer = None;
            self.deletion.withdraw_confirmation();
            self.deletion.call += 1;
            self.deletion.step = Step::Unknown;
            self.deletion.sign_in = None;
            self.deletion.reading = false;
            self.deletion.assistive.clear();
            self.end_sign_in();
        }
    }

    /// The service deleted the account: stop, show it, and erase this
    /// app's saved account so it reads as signed out. The person's data on
    /// this computer stays.
    pub(super) fn account_deleted(&mut self) {
        if self.deletion.step == Step::Deleted {
            return;
        }
        self.deletion.step = Step::Deleted;
        self.deletion.apple_offer = None;
        self.deletion.withdraw_confirmation();
        self.deletion.sign_in = None;
        self.deletion.assistive.clear();
        self.end_sign_in();
        self.sign_in = None;
        self.deletion_call(Call::Forget);
    }

    /// A completed deletion or Apple sign-in.
    pub(super) fn deletion_signed_in(&mut self, result: Result<DeletionSignIn, String>) {
        let sign_in = match result {
            Ok(sign_in) => sign_in,
            Err(error) => return self.fail(error),
        };
        self.handle = None;
        self.page = None;
        self.refusal = None;
        match (self.purpose, &self.deletion.step) {
            (Purpose::Delete, Step::SignIn { .. }) => {
                self.deletion.sign_in = Some(Arc::new(sign_in));
                self.deletion.step = Step::Hold { retry: None };
                self.end_sign_in();
            }
            (Purpose::Apple, Step::Apple { .. }) => {
                self.end_sign_in();
                let Some(offer) = self.deletion.apple_offer.take() else {
                    self.deletion.sign_in = None;
                    self.deletion.step = Step::Unknown;
                    self.read_deletion();
                    return;
                };
                self.deletion_call_with(Call::AttachApple, Some((offer, sign_in)));
            }
            _ => {}
        }
    }

    /// A deletion call's answer.
    pub(super) fn deletion_replied(&mut self, call: u64, reply: Reply) {
        if matches!(reply, Reply::Read(_)) {
            // Even an out-of-date read has ended, so a later one may start.
            self.deletion.reading = false;
        }
        if call != self.deletion.call {
            return;
        }
        match reply {
            Reply::Requested(result) => {
                if self.deletion.step != Step::Sending {
                    return;
                }
                let next = Step::requested(requested(&result));
                match &next {
                    Step::Deleted => return self.account_deleted(),
                    // The Apple step needs the request's account token, and
                    // trying again needs its sign-in; nothing else does.
                    Step::Apple { .. } => {
                        self.deletion.apple_offer = result.ok().map(|reply| reply.deletion);
                    }
                    Step::Hold { .. } => {}
                    _ => self.deletion.sign_in = None,
                }
                self.deletion.step = next;
            }
            Reply::Attached(result) => {
                let Step::Apple { pending, .. } = &self.deletion.step else {
                    return;
                };
                let pending = pending.clone();
                match result {
                    Err(error) if deleted(&error) => self.account_deleted(),
                    Err(DeletionError::DeletionNotPending) => {
                        self.deletion.sign_in = None;
                        self.deletion.step = Step::Offered { cancelled: true };
                    }
                    result => {
                        self.deletion.sign_in = None;
                        self.deletion.step = Step::Waiting {
                            pending,
                            cancelling: false,
                            notice: result.err().map(|error| match error {
                                DeletionError::AppTooOld => Notice::AppTooOld,
                                _ => Notice::AppleFailed,
                            }),
                        };
                    }
                }
            }
            Reply::Read(result) => {
                // A read only fills in a row or a waiting card; it never
                // interrupts a step the person is in.
                if !matches!(
                    self.deletion.step,
                    Step::Unknown
                        | Step::Offered { .. }
                        | Step::Waiting {
                            cancelling: false,
                            ..
                        }
                ) {
                    return;
                }
                self.deletion.step = match result {
                    Ok(view) => Step::read(known(view.as_ref())),
                    Err(DeviceCallError::Call(error)) if deleted(&error) => {
                        return self.account_deleted();
                    }
                    // Unknown is not "none": the row still offers deletion,
                    // and the request says where it stands.
                    Err(_) => Step::Offered { cancelled: false },
                };
            }
            Reply::Cancelled(result) => {
                let Step::Waiting { pending, .. } = &self.deletion.step else {
                    return;
                };
                let pending = pending.clone();
                match result {
                    Ok(view) => self.deletion.step = Step::read(known(Some(&view))),
                    Err(DeviceCallError::Call(error)) if deleted(&error) => self.account_deleted(),
                    // Nothing waits to be cancelled any more: read what the
                    // service holds instead.
                    Err(DeviceCallError::Call(DeletionError::DeletionNotFound)) => {
                        self.deletion.step = Step::Unknown;
                        self.read_deletion();
                    }
                    Err(error) => {
                        let too_old = error == DeviceCallError::Call(DeletionError::AppTooOld);
                        self.deletion.step = Step::Waiting {
                            pending,
                            cancelling: false,
                            notice: Some(if too_old {
                                Notice::AppTooOld
                            } else {
                                Notice::CancelFailed
                            }),
                        }
                    }
                }
            }
        }
    }

    fn deletion_call(&mut self, call: Call) {
        self.deletion_call_with(call, None);
    }

    /// An Apple sign-in can only finish the deletion that offered the step.
    fn deletion_call_with(&mut self, call: Call, apple: Option<(DeletionView, DeletionSignIn)>) {
        self.deletion.call += 1;
        let number = self.deletion.call;
        #[cfg(test)]
        {
            self.deletion.sent.push(call.clone());
            if let Some(calls) = &mut self.deletion.calls {
                let event = match calls(&call) {
                    Answer::Confirmed(answer) => Some(Event::DeletionConfirmed(number, answer)),
                    Answer::Reply(reply) => Some(Event::Deletion(number, reply)),
                    _ => None,
                };
                if let Some(event) = event {
                    self.queued.get_mut().push_back(event);
                }
                return;
            }
        }
        if call == Call::ConfirmComputer {
            let Some(connection) = &self.connection else {
                return self.confirmation_not_started();
            };
            let Some(consumer) = connection.consumer.get().cloned() else {
                return self.confirmation_not_started();
            };
            let out = connection.out.clone();
            self.deletion.confirm_task = Some(connection.runtime.spawn(async move {
                // Keep the request in the abortable task: closing the review
                // can still stop it while the blocking worker waits.
                let ready = tokio::task::spawn_blocking(|| {
                    crate::source::approval_key::keyboard::SYSTEM.wait();
                })
                .await;
                let answer = match ready {
                    Ok(()) => consumer.app_confirm(AppConfirmAction::DeleteAccount).await,
                    Err(error) => Err(CallError::NotSent(error.into())),
                };
                out.send(Event::DeletionConfirmed(number, answer));
            }));
            return;
        }
        let (Some(connection), Some(runtime)) = (&self.connection, self.runtime.clone()) else {
            return;
        };
        let out = connection.out.clone();
        match call {
            Call::Request | Call::AttachApple => {
                let (Some(deletions), Some(original)) =
                    (self.deletions.clone(), self.deletion.sign_in.clone())
                else {
                    return;
                };
                connection.runtime.spawn(async move {
                    let reply = match (call, &apple) {
                        (Call::AttachApple, Some((offer, apple))) => {
                            Reply::Attached(deletions.attach_apple(&original, offer, apple).await)
                        }
                        (Call::Request, None) => {
                            Reply::Requested(deletions.request(&original).await)
                        }
                        _ => return,
                    };
                    out.send(Event::Deletion(number, reply));
                });
            }
            Call::Read | Call::Cancel => {
                connection.runtime.spawn(async move {
                    let reply = if call == Call::Cancel {
                        Reply::Cancelled(runtime.cancel_deletion().await)
                    } else {
                        Reply::Read(runtime.read_deletion().await)
                    };
                    out.send(Event::Deletion(number, reply));
                });
            }
            Call::Forget => {
                connection.runtime.spawn(async move {
                    let result = runtime.forget_deleted_account().await;
                    out.send(Event::ChangedAccount(
                        result.err().as_ref().map(words::refusal_words),
                    ));
                });
            }
            Call::ConfirmComputer => unreachable!("handled before the account service calls"),
            #[cfg(test)]
            Call::Start(..) | Call::Poll(_) | Call::Verify(..) => {}
        }
    }

    fn confirmation_not_started(&mut self) {
        alfonso_core::log_line!("account: computer confirmation unavailable: no daemon connection");
        self.deletion.step = Step::Hold {
            retry: Some(Retry::ComputerUnavailable),
        };
    }

    /// The sign-in client for the sign-in now running.
    pub(super) fn login_for(&self) -> Option<LoginClient> {
        if self.purpose == Purpose::Join {
            self.login.clone()
        } else {
            self.delete_login.clone()
        }
    }

    /// A test's answer to a sign-in call, in place of the login client.
    #[cfg(test)]
    pub(super) fn sign_in_answer(&mut self, call: Call, way: Way) -> Option<Event> {
        let calls = self.deletion.calls.as_mut()?;
        self.deletion.sent.push(call.clone());
        let attempt = self.attempt;
        Some(match (calls(&call), call) {
            (Answer::Started(result), Call::Start(way, _)) => Event::Started(attempt, way, result),
            (Answer::HasAccount(methods), _) => Event::HasAccount(attempt, methods, way),
            (Answer::SignedIn(result), _) if self.purpose != Purpose::Join => {
                Event::DeletionSignedIn(attempt, result)
            }
            _ => return None,
        })
    }

    /// Stands in for a finished deletion sign-in, for a test.
    #[cfg(test)]
    pub(crate) fn signed_in_for_test(&mut self, sign_in: DeletionSignIn) {
        self.deletion.sign_in = Some(Arc::new(sign_in));
    }

    /// Plays back deletion calls in place of the services, or sign-in calls in
    /// a test that plays those back the same way.
    #[cfg(test)]
    pub(crate) fn deletion_calls(&mut self, calls: impl FnMut(&Call) -> Answer + 'static) {
        self.deletion.calls = Some(Box::new(calls));
    }

    /// Delivers the answer to an outstanding simulated confirmation.
    #[cfg(test)]
    pub(crate) fn record_computer_confirmation(&mut self, answer: AppConfirmOutcome) {
        self.queued
            .get_mut()
            .push_back(Event::DeletionConfirmed(self.deletion.call, Ok(answer)));
    }

    /// Delivers a change of the service's word on the account, as the
    /// runtime would.
    #[cfg(test)]
    pub(crate) fn record_account_deleted(&mut self) {
        self.queued.get_mut().push_back(Event::AccountDeleted);
    }

    /// Delivers a deletion notice from the control connection, as the
    /// runtime would.
    #[cfg(test)]
    pub(crate) fn record_deletion_notice(&mut self) {
        self.queued.get_mut().push_back(Event::DeletionNotice);
    }
}
