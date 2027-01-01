//! The desktop account library's tasks and the state they report to the window.

use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

use alfonso_core::panes::computers::desktop::{
    self as rules, BrowserNotice, Joining, PairKeys, PairState, Unpaired, WaitReason, Way,
};
#[cfg(test)]
use alfonso_core::panes::computers::desktop::{Action, Asks};
use alfonso_core::panes::device_approvals::OwnRequest;
use alfonso_fed::deletion::{DeletionSignIn, Deletions};
use alfonso_fed::desktop as words;
use alfonso_fed::login::{
    DeviceProvider, EmailStatus, LoginClient, LoginError, LoginMethod, LoginOutcome, LoginStatus,
    SecondAccount, SignIn,
};
use alfonso_fed::{
    AccountEnded, AccountProxyFault, FedRuntime, JoinInput, LeaveEnd, NotGrantedReason, OlderSide,
    PairingFailure, PairingOutcome, PairingPrompt, PairingState, PairingStatus, PairingTarget,
    RuntimeError, RuntimeState, StoppedJoin,
};
use rune::{Tx, Waker};
use tokio::runtime::Handle;
use tokio::sync::oneshot;
use tokio::task::JoinHandle;

use super::Live;
use crate::instance::Run;
use crate::state::App;

mod batch;
pub(super) mod companion;
pub(crate) mod deletion;
mod host;
mod key_store;
mod opening;
mod signing_keys;
#[cfg(test)]
tests_in! { source: mod tests; }
mod wake;

use deletion::Purpose;

/// How long every window has to be in the background before coming back to one
/// has the connections checked.
const AWAY: Duration = Duration::from_secs(10);
const NAME_WAIT: Duration = Duration::from_secs(3);

fn refusal_words(error: &RuntimeError) -> String {
    match error {
        RuntimeError::EnrollmentRefused => "Your account refused this app’s request.".into(),
        RuntimeError::AppTooOld => rules::APP_TOO_OLD.into(),
        _ => words::refusal_words(error),
    }
}

/// Why the account can't be reached while it and this app share no version of
/// their protocol.
fn too_old_words(older: OlderSide) -> &'static str {
    match older {
        OlderSide::Us => rules::APP_TOO_OLD,
        OlderSide::Them => rules::SERVICE_TOO_OLD,
    }
}

/// How the account library's reason for an attempt ending unpaired reads.
/// Only the reasons that mean the target, or the computer confirming for
/// it, turned the app away read as a refusal.
pub(crate) fn unpaired(reason: NotGrantedReason) -> Unpaired {
    use PairingFailure as F;
    match reason {
        NotGrantedReason::Ended(failure) => match failure {
            F::ClassNotAllowed | F::Declined | F::PeerRefused | F::NotAdmitted => Unpaired::Refused,
            F::Expired => Unpaired::Expired,
            F::Transport => Unpaired::Unreachable,
            F::WrongTarget => Unpaired::WrongComputer,
            F::Store | F::Provider(_) | F::Protocol | F::Entropy => Unpaired::Failed,
        },
        // A start that failed never reached the target.
        NotGrantedReason::NotStarted(_) => Unpaired::Failed,
    }
}

/// The app's side of a pairing, as the log names it: never the code it
/// shows, nor a key.
fn logged(state: Option<&PairingState>) -> String {
    match state {
        None => "idle".into(),
        Some(PairingState::Connecting) => "connecting".into(),
        Some(PairingState::AwaitingConfirmation { .. }) => "showing a code to compare".into(),
        Some(PairingState::AwaitingGrant) => "matched, waiting to be let in".into(),
        Some(PairingState::Finished(outcome)) => format!("finished: {outcome:?}"),
        Some(PairingState::Checking) => "checking".into(),
        Some(PairingState::Checked(checked)) => format!("checked: {checked:?}"),
    }
}

pub(crate) struct Pairing {
    pub target: String,
    pub name: String,
    pub here: bool,
    prompt: Option<PairingPrompt>,
    refusal: Option<String>,
    mismatched: bool,
    /// The computer doesn't let this one add apps, which a command there
    /// changes.
    pub not_allowed: bool,
    /// How an earlier attempt ended, which the account library goes on
    /// reporting until this one has begun there: it is not this one's end.
    stale: Option<PairingState>,
    id: u64,
    task: Option<JoinHandle<()>>,
    #[cfg(test)]
    example_code: Option<String>,
}

impl Pairing {
    fn code(&self) -> Option<&str> {
        #[cfg(test)]
        if let Some(code) = &self.example_code {
            return Some(code);
        }
        self.prompt
            .as_ref()
            .map(|prompt| prompt.details.code.as_str())
    }
}

impl Drop for Pairing {
    fn drop(&mut self) {
        if let Some(task) = self.task.take() {
            task.abort();
        }
    }
}

/// Whether the account this app left, or whose join was cancelled, may still
/// list it as a device, which its card says until the person joins again or
/// leaves the page.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum MayBeListed {
    #[default]
    No,
    /// It may, and no Computers page has said so yet: a leave can end after
    /// the person went to another page.
    Unseen,
    /// It may, and a Computers page says so.
    Seen,
}

/// No client or runtime exists in a scene or test. Tests can hold the same
/// in-memory state that the live runtime would have reported.
#[derive(Default)]
pub(crate) struct Driver {
    connection: Option<Connection>,
    runtime: Option<Arc<FedRuntime>>,
    login: Option<LoginClient>,
    /// The client for a deletion's sign-ins, which ask for its proof.
    delete_login: Option<LoginClient>,
    deletions: Option<Deletions>,
    /// Whose sign-in `sign_in` is.
    purpose: Purpose,
    /// Deleting the account, when the person has started to.
    pub(crate) deletion: deletion::Deletion,
    companion: companion::Companion,
    state: Option<RuntimeState>,
    host: host::Registration,
    pub(crate) ended: Option<AccountEnded>,
    opening: opening::Opening,
    sign_in: Option<Joining>,
    pub page: Option<String>,
    handle: Option<String>,
    sign_in_task: Option<JoinHandle<()>>,
    name_for_join: Option<oneshot::Sender<String>>,
    /// The checks of the computer's key store, and the saved account read
    /// again.
    key_store: key_store::KeyStoreWork,
    attempt: u64,
    target_revision: Option<u64>,
    targets: Option<Result<Vec<PairingTarget>, String>>,
    /// The fingerprints of the listed computers that the account had removed
    /// before they joined it again.
    joined_again: std::collections::HashSet<String>,
    /// Since when every window has been in the background.
    away_since: Option<Instant>,
    pub own: Option<String>,
    /// The id of the account the app is joined to. It names the account and
    /// is no credential.
    account_id: Option<String>,
    /// The way of the sign-in that joined the app, when that was in this
    /// run of the app. Nothing saves it.
    signed_in_by: Option<Way>,
    /// The press that picked the way was for the computer this app runs on,
    /// too, and the finished sign-in that waits while that one is added.
    computer_too: bool,
    /// This sign-in may open a second account for an address that already has
    /// one. Set only by the press asking for one; gone with the sign-in.
    second_account: SecondAccount,
    held: Option<Held>,
    paired: Vec<String>,
    pub pairing: Option<Pairing>,
    pub busy: bool,
    pub refusal: Option<String>,
    may_be_listed: MayBeListed,
    /// It may be listed because of a cancelled join, not because it left.
    listed_by_request: bool,
    /// Who has to be updated before the account can be reached again.
    too_old: Option<OlderSide>,
    /// How the proxy set on this computer is blocking the account connection,
    /// while `FedRuntime` reports it.
    proxy_fault: Option<AccountProxyFault>,
    /// An approved request waits because the answer to it couldn't be checked
    /// to come from CortexKit.
    key_unproven: bool,
    /// How many joins the person cancelled before the service's first answer
    /// and whose request isn't settled yet. The card already offers to join
    /// again, so what the account library reports meanwhile waits in `behind`.
    settling: usize,
    behind: std::cell::RefCell<std::collections::VecDeque<Event>>,
    /// The paired computers with their box ids, and whether the window's
    /// lookup of links has taken them since they were last read.
    computers: Vec<alfonso_fed::PairedComputer>,
    computers_taken: bool,
    /// The computers whose link has been asked for and not given yet, and
    /// those the account gave none for, which are not asked again until the
    /// account's state changes.
    asking: std::collections::HashSet<String>,
    link_generation: u64,
    refused: std::collections::HashSet<String>,
    /// Links given and not yet taken by the lookup.
    given: Vec<(String, alfonso_fed::Link)>,
    pub(crate) pairings_ended: std::collections::HashSet<String>,
    /// This app's own side of pairing with several computers at once.
    pub(crate) batch: batch::LocalBatch,
    #[cfg(test)]
    pub(crate) requests: Vec<alfonso_core::panes::computers::desktop::Action>,
    /// How often the connections were to be checked at once.
    #[cfg(test)]
    pub(crate) checks: std::cell::Cell<usize>,
    #[cfg(test)]
    recorded_reply: std::cell::RefCell<Option<Event>>,
    /// Answers a test's played-back calls gave, in order.
    #[cfg(test)]
    queued: std::cell::RefCell<std::collections::VecDeque<Event>>,
    /// What a test's account says of this desktop's key, in place of the
    /// account library's answer.
    #[cfg(test)]
    pub(crate) key_for_test: Option<AccountKey>,
}

/// This desktop's account key, as the account says it at one look.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum AccountKey {
    /// The key, in hex, as the account gives it.
    Known(String),
    /// The account says this desktop isn't joined now, so it has no key.
    Gone,
    /// The account couldn't say: it hasn't opened yet, is closing, is busy
    /// leaving (which may still fail), or couldn't read what it saved. The
    /// key it gave last may still be the one.
    Unread,
}

impl AccountKey {
    /// What the account library's answer for the key says.
    pub(crate) fn of(answer: Result<String, RuntimeError>) -> Self {
        match answer {
            Ok(key) => Self::Known(key),
            Err(RuntimeError::NotJoined | RuntimeError::CleanupRequired) => Self::Gone,
            Err(_) => Self::Unread,
        }
    }
}

/// A finished sign-in whose request to join waits while this computer is
/// added with it.
struct Held {
    sign_in: SignIn,
    /// The program that adds this computer has got the sign-in.
    given: bool,
}

struct Connection {
    runtime: Handle,
    consumer: Arc<super::connection::Slot>,
    out: Out,
    incoming: Receiver<Event>,
}

#[derive(Clone)]
struct Out(Sender<Event>, Waker);

impl Out {
    fn send(&self, event: Event) {
        if self.0.send(event).is_ok() {
            (self.1)();
        }
    }
}

enum Event {
    /// The saved account couldn't be opened. It is tried again.
    NotOpened(rules::NotOpened),
    Opened(Arc<FedRuntime>),
    State(
        RuntimeState,
        Option<String>,
        Vec<String>,
        Vec<alfonso_fed::PairedComputer>,
    ),
    /// The id of the joined account, sent before the state it belongs to.
    Account(Option<String>),
    /// The account's link to the paired computer with this fingerprint, or
    /// none when it gave none.
    Link(u64, String, Option<alfonso_fed::Link>),
    NotPaired(u64, String),
    LinkChanged,
    Targets(u64, Result<Vec<alfonso_fed::ListedComputer>, String>),
    Started(u64, Way, Result<Started, String>),
    SignedIn(u64, Result<SignIn, String>),
    /// The finishing call answered 409 `address_has_account` for this attempt.
    HasAccount(u64, Vec<Way>, Way),
    /// A deletion's (or its Apple step's) sign-in finished.
    DeletionSignedIn(u64, Result<DeletionSignIn, String>),
    /// The answer to the deletion call with this number.
    Deletion(u64, deletion::Reply),
    /// The local prompt's answer to the numbered deletion call.
    DeletionConfirmed(
        u64,
        Result<subc_client_rs::AppConfirmOutcome, subc_client_rs::CallError>,
    ),
    /// The service says the account was deleted.
    AccountDeleted,
    AccountEnded(AccountEnded),
    EndedAccountForgotten(Result<(), RuntimeError>, bool),
    /// The control connection brought a notice that the deletion changed.
    DeletionNotice,
    /// Whether the provider of the sign-in with this number has answered
    /// nothing for [`rules::SILENT_AFTER`].
    ProviderSilent(u64, bool),
    Invalid(u64, Way),
    JoinFailed(u64, String),
    JoinWait(u64, Duration, WaitReason),
    /// The check of the key store for the sign-in with this number has had no
    /// answer for [`rules::KEY_STORE_ASKS_AFTER`].
    KeyStoreAsks(u64),
    /// Whether the key store keeps something, for the sign-in with this
    /// number.
    KeyStore(u64, Result<(), alfonso_fed::KeyStoreFailure>),
    /// The pressed Try again with this number has waited as long for the
    /// saved account to be read.
    ReopenAsks(u64),
    /// The pressed Try again with this number has waited its whole time.
    ReopenWaited(u64),
    /// The saved account was read again, whatever came of it.
    Reopened,
    /// The join with this attempt number has waited [`rules::STOPPABLE_AFTER`]
    /// for its first answer.
    StillSending(u64),
    /// What became of a join cancelled before its first answer, and the
    /// account's state after it.
    JoinStopped(StoppedJoin, RuntimeState),
    /// Who has to be updated before the account can be reached, if anybody.
    TooOld(Option<OlderSide>),
    ProxyFault(Option<AccountProxyFault>),
    KeyUnproven(bool),
    ChangedAccount(Option<String>),
    /// A leave ended: why it didn't finish, if it didn't, and whether the
    /// account still lists this app.
    Left(Option<String>, LeaveEnd),
    Prompt(u64, PairingPrompt),
    Paired(u64, Result<PairingOutcome, String>, Vec<String>),
    Checked(u64, Option<String>, Vec<String>),
}

impl Driver {
    pub(crate) fn start(run: Run, live: &Live) -> Option<Self> {
        run.account(|| {
            let (send, incoming) = channel();
            let runtime = live.runtime.handle().clone();
            let out = Out(send, live.poll_waker());
            let report = out.clone();
            let opening = opening::Opening::default();
            let now = opening.now.clone();
            let key_list = signing_keys::call(live.consumer.clone());
            runtime.spawn(async move {
                let Some(config) = alfonso_core::instance::desktop_config_dir() else {
                    return;
                };
                let store = opening::store(config, &now, report.clone()).await;
                let mut pins = store.paired_computers_changed();
                let account =
                    words::runtime(store, key_list, crate::BUILD_VERSION, crate::BUILD_VERSION);
                let mut watch = account.watch();
                report.send(Event::Opened(account.clone()));
                tokio::spawn(wake::watch(Arc::downgrade(&account)));
                let mut deleted = account.account_deleted();
                let told = report.clone();
                tokio::spawn(async move {
                    loop {
                        if *deleted.borrow_and_update() {
                            told.send(Event::AccountDeleted);
                        }
                        if deleted.changed().await.is_err() {
                            break;
                        }
                    }
                });
                let mut ended = account.account_ended();
                let told = report.clone();
                tokio::spawn(async move {
                    loop {
                        if let Some(reason) = *ended.borrow_and_update() {
                            told.send(Event::AccountEnded(reason));
                        }
                        if ended.changed().await.is_err() {
                            break;
                        }
                    }
                });
                let mut too_old = account.too_old();
                let told = report.clone();
                tokio::spawn(async move {
                    loop {
                        let older = *too_old.borrow_and_update();
                        told.send(Event::TooOld(older));
                        if too_old.changed().await.is_err() {
                            break;
                        }
                    }
                });
                let mut proxy_fault = account.proxy_fault();
                let told = report.clone();
                tokio::spawn(async move {
                    loop {
                        let fault = *proxy_fault.borrow_and_update();
                        told.send(Event::ProxyFault(fault));
                        if proxy_fault.changed().await.is_err() {
                            break;
                        }
                    }
                });
                let mut key_unproven = account.key_unproven();
                let told = report.clone();
                tokio::spawn(async move {
                    loop {
                        let unproven = *key_unproven.borrow_and_update();
                        told.send(Event::KeyUnproven(unproven));
                        if key_unproven.changed().await.is_err() {
                            break;
                        }
                    }
                });
                let mut notices = account.deletion_notices();
                let told = report.clone();
                tokio::spawn(async move {
                    while notices.changed().await.is_ok() {
                        told.send(Event::DeletionNotice);
                    }
                });
                let mut saved_computers = Vec::new();
                loop {
                    let state = watch.borrow_and_update().clone();
                    let joined = matches!(state, RuntimeState::Joined { .. });
                    let id = joined.then(|| account.account_id().ok()).flatten();
                    report.send(Event::Account(id));
                    let own = if joined {
                        if let Ok(computers) = account.paired_computers() {
                            saved_computers = computers;
                        }
                        account.device_fingerprint().ok()
                    } else {
                        saved_computers.clear();
                        None
                    };
                    let paired = saved_computers
                        .iter()
                        .map(|peer| peer.fingerprint.clone())
                        .collect();
                    report.send(Event::State(state, own, paired, saved_computers.clone()));
                    let changed = tokio::select! {
                        changed = watch.changed() => changed,
                        changed = pins.changed() => changed,
                    };
                    if changed.is_err() {
                        break;
                    }
                }
            });
            let mut driver = Self::default();
            driver.companion =
                companion::Companion::open(alfonso_core::instance::desktop_config_dir());
            driver.opening = opening;
            driver.connection = Some(Connection {
                runtime,
                consumer: live.consumer.clone(),
                out,
                incoming,
            });
            driver
        })
    }

    /// Local projects do not require an account. When joined, identify the
    /// pending jobs by this desktop's account fingerprint. A missing
    /// fingerprint during a transition is not evidence of sign-out.
    pub(crate) fn folder_principal(&self) -> Option<&str> {
        match self.state.as_ref() {
            Some(RuntimeState::Joined { .. }) => self.own.as_deref().filter(|id| !id.is_empty()),
            Some(RuntimeState::NotJoined { .. }) if self.sign_in.is_none() => Some("local"),
            None if self.connection.is_none() => Some("local"),
            _ => None,
        }
    }

    /// Whether this app is known to be in no account.
    pub(crate) fn is_in_none(&self) -> bool {
        matches!(self.state, Some(RuntimeState::NotJoined { .. }))
    }

    /// Only a window with an account driver will get a local account state.
    pub(crate) fn expects_opening_state(&self) -> bool {
        self.connection.is_some() || self.state.is_some()
    }

    pub(super) fn needs_name(&self) -> bool {
        self.name_for_join
            .as_ref()
            .is_some_and(|send| !send.is_closed())
    }

    /// Whether the account has said which other computers there are, if any:
    /// not while it is opening, and not when it can't be opened. A run with
    /// no account at all has none.
    pub(crate) fn settled(&self) -> bool {
        match &self.state {
            None => self.connection.is_none(),
            Some(RuntimeState::Starting | RuntimeState::Installing | RuntimeState::Unavailable) => {
                false
            }
            // The links to them follow the account in the same poll.
            Some(_) => self.connection.is_none() || self.computers_taken,
        }
    }

    pub(crate) fn joining(&self, here: Option<&str>) -> Option<Joining> {
        if let Some(why) = self.opening.failed {
            return Some(Joining::NotOpened(why));
        }
        Some(match self.state.as_ref()? {
            RuntimeState::NotJoined { reason } => {
                let listed = self.listed_by_request && self.says_listed();
                self.sign_in.clone().unwrap_or_else(|| Joining::NotJoined {
                    ended: if listed {
                        Some(rules::REQUEST_MAY_BE_LISTED)
                    } else {
                        reason.map(words::ended_words)
                    },
                })
            }
            RuntimeState::Starting if self.sign_in == Some(Joining::StillSending) => {
                Joining::StillSending
            }
            RuntimeState::Starting => Joining::Sending,
            RuntimeState::Pending(_) if self.key_unproven => {
                Joining::Unproven(refusal_words(&RuntimeError::AccountKeyUnproven))
            }
            RuntimeState::Pending(pending) => Joining::Approving {
                code: pending.code.clone(),
                activate_after_ms: pending.activate_after_ms,
                own: self.own_request(),
                terminal_here: false,
            },
            RuntimeState::Installing => Joining::Installing,
            RuntimeState::Joined { .. } if let Some(older) = self.too_old => Joining::Joined {
                computers: Some(Err(too_old_words(older).into())),
            },
            RuntimeState::Joined { .. } if let Some(fault) = self.proxy_fault => Joining::Joined {
                computers: Some(Err(words::proxy_fault_words(fault).into())),
            },
            RuntimeState::Joined { .. } => Joining::Joined {
                computers: self.targets.as_ref().map(|result| match result {
                    Ok(targets) => Ok(targets
                        .iter()
                        .filter(|target| here != Some(target.key.fingerprint().as_str()))
                        .map(|target| target.name.clone())
                        .collect()),
                    Err(error) => Err(error.clone()),
                }),
            },
            RuntimeState::CleanupRequired => Joining::CleanupRequired,
            RuntimeState::Unavailable => Joining::Unavailable {
                asking: self.reopen_asks(),
            },
        })
    }

    /// What the refusal line on the account card says when `joining` doesn't
    /// carry the reason itself: a refusal of the person's own action first,
    /// else a proxy blocking a request that waits for approval.
    pub(crate) fn card_refusal(&self) -> Option<&str> {
        self.refusal.as_deref().or_else(|| {
            if matches!(self.state, Some(RuntimeState::Pending(_))) {
                self.proxy_fault.map(words::proxy_fault_words)
            } else {
                None
            }
        })
    }

    pub(crate) fn waits_for_setup_continue(&self) -> bool {
        self.is_in_none() && self.sign_in.is_none() && self.companion.waiting()
    }

    /// Whether the computer itself was added to an account, as Connected
    /// Devices last said. Alfonso then signs in by itself a little later.
    pub(crate) fn computer_has_account(&self) -> bool {
        self.companion.computer_has_account()
    }

    /// The id of the account the app is joined to, once it could be read.
    pub(crate) fn account_id(&self) -> Option<&str> {
        match self.state.as_ref()? {
            RuntimeState::Joined { .. } => self.account_id.as_deref(),
            _ => None,
        }
    }

    /// The account the waiting request names, without treating it as joined.
    pub(crate) fn pending_account_id(&self) -> Option<&str> {
        match self.state.as_ref()? {
            RuntimeState::Pending(pending) if !pending.account_id.is_empty() => {
                Some(&pending.account_id)
            }
            _ => None,
        }
    }

    /// How the person signed in when the app joined, if that was since the
    /// app started.
    pub(crate) fn signed_in_by(&self) -> Option<Way> {
        self.signed_in_by
    }

    pub(crate) fn own_request(&self) -> Option<OwnRequest> {
        let RuntimeState::Pending(pending) = self.state.as_ref()? else {
            return None;
        };
        OwnRequest::new(
            &pending.enrollment_id,
            &pending.fingerprint,
            pending.code.as_deref(),
        )
    }

    pub(crate) fn target(&self, fingerprint: &str) -> bool {
        self.target_key(fingerprint).is_some()
    }

    /// Whether the account had removed this computer before it joined again
    /// with the same key. The person is told before pairing with it, so that
    /// nobody trusts such a computer again without noticing.
    pub(crate) fn joined_again(&self, fingerprint: &str) -> bool {
        self.joined_again.contains(fingerprint)
    }

    /// Has the account's connection and the link to every paired computer
    /// checked now, in place of waiting until each notices by itself that it
    /// is dead or that it may dial again.
    pub(crate) fn check_connections(&self) {
        #[cfg(test)]
        self.checks.set(self.checks.get() + 1);
        if let Some(runtime) = &self.runtime {
            runtime.check_connections();
        }
    }

    /// One of the app's windows is in `front` at `at`, or none is any more.
    /// Coming back after a pause checks the connections: a laptop may be in
    /// another network by then. Going from one of its windows to another is
    /// no pause. Coming back at all may read a saved account again that
    /// couldn't be read.
    pub(crate) fn front(&mut self, front: bool, at: Instant) {
        if !front {
            self.away_since.get_or_insert(at);
        } else if let Some(since) = self.away_since.take() {
            if at.saturating_duration_since(since) >= AWAY {
                self.check_connections();
            }
            self.came_back(at);
        }
    }

    pub(crate) fn paired(&self, fingerprint: &str) -> bool {
        !self.pairings_ended.contains(fingerprint) && self.paired.iter().any(|id| id == fingerprint)
    }

    pub(crate) fn companion_pairing(&self) -> Option<&str> {
        self.companion.pairing.active()
    }

    #[cfg(test)]
    pub(crate) fn show_companion_continue_for_test(&mut self, account: &str) {
        self.companion.show_continue_for_test(account);
    }

    #[cfg(test)]
    pub(crate) fn read_companion_continue_for_test(data: &mut super::Data) {
        data.companion_offer = Some(companion::Offer {
            epoch: 1,
            target: subc_client_rs::RouteTargetPin {
                incarnation: "sample".into(),
                spawn: 1,
            },
            pairs: false,
        });
        data.computers
            .inventory
            .as_mut()
            .expect("computer inventory")
            .companion = alfonso_core::wire::companion::Readiness::Continue;
    }

    /// Whether the app is paired with any other computer, so that it shows
    /// that computer's Fonsos.
    pub(crate) fn any_paired(&self) -> bool {
        self.paired
            .iter()
            .any(|id| !self.pairings_ended.contains(id))
    }

    /// What the account library reports of its attempt, the current one or
    /// the last.
    fn reported(&self) -> Option<&PairingState> {
        match self.state.as_ref()? {
            RuntimeState::Joined { pairing, .. } => pairing.as_ref(),
            _ => None,
        }
    }

    fn pairing_state(&self) -> Option<&PairingState> {
        let stale = self.pairing.as_ref().and_then(|pair| pair.stale.as_ref());
        self.reported().filter(|state| stale != Some(*state))
    }

    pub(crate) fn pair_keys(&self) -> Option<PairKeys> {
        let pair = self.pairing.as_ref()?;
        Some(if pair.code().is_some() {
            PairKeys::Prompt
        } else if pair.refusal.is_some()
            || matches!(
                self.pairing_state(),
                Some(PairingState::Finished(_) | PairingState::Checked(_))
            )
        {
            PairKeys::Ended
        } else {
            PairKeys::Working
        })
    }

    pub(crate) fn pair_panel<'a>(
        &'a self,
        here: Option<&'a str>,
        armed: bool,
    ) -> Option<PairState<'a>> {
        use PairState as S;
        let pair = self.pairing.as_ref()?;
        Some(if let Some(words) = &pair.refusal {
            S::Refused {
                words,
                check: false,
            }
        } else if let Some(code) = pair.code() {
            S::Compare {
                code,
                here: pair.here.then_some(here),
                armed,
            }
        } else {
            match self.pairing_state() {
                Some(PairingState::AwaitingGrant) => S::AwaitingGrant,
                Some(PairingState::Checking) => S::Checking,
                Some(PairingState::Finished(outcome)) => match outcome {
                    PairingOutcome::Granted => S::Granted,
                    PairingOutcome::Declined if pair.mismatched => S::Mismatch,
                    PairingOutcome::Declined => S::Declined,
                    PairingOutcome::Cancelled => S::Cancelled,
                    PairingOutcome::NotGranted(reason) => S::NotGranted(unpaired(*reason)),
                    PairingOutcome::Unknown => S::Unknown,
                },
                Some(PairingState::Checked(checked)) => match checked {
                    Ok(PairingStatus::Granted) => S::Granted,
                    // The target itself answered that it didn't let the app in.
                    Ok(PairingStatus::NotGranted) => S::NotGranted(Unpaired::Refused),
                    Ok(PairingStatus::Superseded { pinned }) => S::Superseded { pinned: *pinned },
                    Ok(PairingStatus::Unknown) => S::StillUnknown,
                    Err(_) => S::Connecting,
                },
                _ => S::Connecting,
            }
        })
    }

    fn new_sign_in(&mut self, state: Option<Joining>) -> u64 {
        if let Some(task) = self.sign_in_task.take() {
            task.abort();
        }
        self.attempt += 1;
        self.drop_key_store_check();
        self.held = None;
        self.sign_in = state;
        self.page = None;
        self.handle = None;
        self.refusal = None;
        self.second_account = SecondAccount::No;
        self.attempt
    }

    pub(crate) fn stop(&mut self) {
        if self.purpose != Purpose::Join {
            self.stop_deletion_sign_in();
        } else if self.sign_in == Some(Joining::StillSending) {
            self.stop_join();
        } else if self.sign_in != Some(Joining::Sending) {
            self.new_sign_in(None);
        }
    }

    /// Cancels a join that has no answer yet. The card offers to join again at
    /// once. Behind it the attempt goes on, because its request may have
    /// arrived, and one the account keeps would let this app in by itself
    /// after a while: such a request is withdrawn as soon as its answer comes.
    fn stop_join(&mut self) {
        self.companion.manual_join = false;
        self.new_sign_in(None);
        self.state = Some(RuntimeState::NotJoined { reason: None });
        self.settling += 1;
        #[cfg(test)]
        self.requests.push(Action::Stop);
        let (Some(connection), Some(runtime)) = (&self.connection, self.runtime.clone()) else {
            return;
        };
        let out = connection.out.clone();
        connection.runtime.spawn(async move {
            let stopped = runtime.stop_join().await;
            let state = runtime.watch().borrow().clone();
            out.send(Event::JoinStopped(stopped, state));
        });
    }

    /// The person picked `way`, or gave their email `address`. Joining keeps
    /// what it gets in the key store, so picking a way asks that first; an
    /// address comes after such a pick. A sign-in to delete the account keeps
    /// nothing.
    pub(crate) fn sign_in(&mut self, way: Way, address: Option<String>) {
        self.companion.stop_for_sign_in();
        let second = if self.purpose == Purpose::Join && way == Way::Email && address.is_some() {
            self.second_account
        } else {
            SecondAccount::No
        };
        self.second_account = second;
        if self.purpose == Purpose::Join && address.is_none() {
            self.check_before_sign_in(way, second);
        } else {
            self.start_sign_in(way, address, second);
        }
    }

    /// "Open a second account anyway": start the way that was tried again for
    /// a sign-in that may open a second account. Never for a deletion.
    pub(crate) fn sign_in_second(&mut self) {
        let Some(Joining::HasAccount { tried, .. }) = &self.sign_in else {
            return;
        };
        let tried = *tried;
        if self.purpose != Purpose::Join {
            return;
        }
        self.check_before_sign_in(tried, SecondAccount::Yes);
    }

    fn start_sign_in(&mut self, way: Way, address: Option<String>, second: SecondAccount) {
        #[cfg(test)]
        self.requests.push(if address.is_some() {
            Action::Submit(Asks::Address)
        } else {
            Action::Way(way)
        });
        if way == Way::Email && address.is_none() {
            self.new_sign_in(Some(Joining::EmailAddress));
            self.second_account = second;
            return;
        }
        let attempt = self.new_sign_in(Some(Joining::Asking));
        self.second_account = second;
        if self.purpose == Purpose::Join {
            self.signed_in_by = Some(way);
        }
        #[cfg(test)]
        if let Some(event) = self.sign_in_answer(deletion::Call::Start(way, address.clone()), way) {
            self.queued.get_mut().push_back(event);
            return;
        }
        let (Some(connection), Some(login)) = (&self.connection, self.login_for()) else {
            self.sign_in = Some(Joining::Failed(
                "This app can’t reach the account service.".into(),
            ));
            return;
        };
        let out = connection.out.clone();
        self.sign_in_task = Some(connection.runtime.spawn(async move {
            let result = start_login(&login, way, address.as_deref()).await;
            out.send(Event::Started(attempt, way, result));
        }));
    }

    pub(crate) fn email_attempt(&self) -> Option<u64> {
        (self.purpose == Purpose::Join
            && self.handle.is_some()
            && matches!(
                self.sign_in,
                Some(Joining::TypeCode {
                    way: Way::Email,
                    ..
                })
            ))
        .then_some(self.attempt)
    }

    pub(crate) fn change_address(&mut self) {
        if self.email_attempt().is_some() {
            self.start_sign_in(Way::Email, None, self.second_account);
        }
    }

    pub(crate) fn send_again(&mut self, address: String) {
        if self.email_attempt().is_none() {
            return;
        }
        // A rate limit does not issue a new code. Keep the old handle only
        // for this request, not across a change of address or cancellation.
        let previous = self.handle.take();
        self.start_sign_in(Way::Email, Some(address), self.second_account);
        if self.sign_in == Some(Joining::Asking) {
            self.handle = previous;
        }
    }

    pub(crate) fn verify(&mut self, code: String) {
        let Some(Joining::TypeCode { way, .. }) = self.sign_in.as_ref() else {
            return;
        };
        let way = *way;
        let second = if self.purpose == Purpose::Join {
            self.second_account
        } else {
            SecondAccount::No
        };
        #[cfg(test)]
        if let Some(event) =
            self.sign_in_answer(deletion::Call::Verify(code.trim().into(), second), way)
        {
            self.sign_in = Some(Joining::Asking);
            self.queued.get_mut().push_back(event);
            return;
        }
        let (Some(handle), Some(login), Some(connection)) =
            (self.handle.clone(), self.login_for(), &self.connection)
        else {
            return;
        };
        let (attempt, out) = (self.attempt, connection.out.clone());
        let delete = self.purpose != Purpose::Join;
        self.sign_in = Some(Joining::Asking);
        self.sign_in_task = Some(connection.runtime.spawn(async move {
            let outcome = if delete {
                login
                    .verify_deletion(&handle, code.trim())
                    .await
                    .map(|outcome| outcome.map(Completed::Delete))
            } else {
                login
                    .verify(&handle, code.trim(), second)
                    .await
                    .map(|outcome| outcome.map(Completed::Join))
            };
            let result = match outcome {
                Ok(outcome) => match outcome.status {
                    LoginStatus::Complete(completed) => Ok(completed),
                    LoginStatus::Invalid => {
                        out.send(Event::Invalid(attempt, way));
                        return;
                    }
                    status => Err(FinishError::Words(words::status_words(&status))),
                },
                Err(error) => Err(FinishError::of(error, way)),
            };
            out.send(signed_in(attempt, delete, result));
        }));
    }

    /// Tries now to finish the request that waits for a proven answer, as the
    /// account library does by itself after a pause.
    pub(crate) fn collect(&mut self) {
        #[cfg(test)]
        self.requests.push(Action::Collect);
        if let Some(runtime) = &self.runtime {
            runtime.collect();
        }
    }

    pub(crate) fn change_account(&mut self, leave: bool) {
        #[cfg(test)]
        self.requests.push(if leave {
            alfonso_core::panes::computers::desktop::Action::Leave
        } else {
            alfonso_core::panes::computers::desktop::Action::CancelJoin
        });
        let (Some(connection), Some(runtime)) = (&self.connection, self.runtime.clone()) else {
            return;
        };
        if self.busy {
            return;
        }
        if leave && self.companion.sign_out().is_err() {
            self.refusal = Some(refusal_words(&RuntimeError::Unavailable));
            return;
        }
        self.busy = true;
        self.refusal = None;
        let out = connection.out.clone();
        if leave {
            self.host.stop();
        }
        connection.runtime.spawn(async move {
            let words = |error: Option<RuntimeError>| error.as_ref().map(refusal_words);
            out.send(if leave {
                let left = runtime.leave().await;
                alfonso_core::log_line!(
                    "account: left the account; this app in its list of devices: {:?}",
                    left.end
                );
                Event::Left(words(left.result.err()), left.end)
            } else {
                Event::ChangedAccount(words(runtime.cancel_enrollment().await.err()))
            });
        });
        self.stop_waiting();
    }

    pub(crate) fn forget_ended_account(&mut self, reason: AccountEnded) {
        if self.ended != Some(reason) || self.busy {
            return;
        }
        if self.connection.is_none() || self.runtime.is_none() {
            return;
        }
        if self.companion.person_forgets_ended_account().is_err() {
            self.refusal = Some(refusal_words(&RuntimeError::Unavailable));
            return;
        }
        self.begin_forget_ended_account(false);
    }

    /// Once the same computer is added anew, only what this app saved from
    /// the ended account is removed. No request goes to the account service.
    fn begin_forget_ended_account(&mut self, added_again: bool) {
        let (Some(connection), Some(runtime)) = (&self.connection, self.runtime.clone()) else {
            return;
        };
        self.busy = true;
        self.refusal = None;
        let out = connection.out.clone();
        connection.runtime.spawn(async move {
            out.send(Event::EndedAccountForgotten(
                runtime.forget_ended_account().await,
                added_again,
            ));
        });
    }

    /// The account's key for the computer with this fingerprint, if the
    /// account lists it as one to pair with.
    fn target_key(&self, fingerprint: &str) -> Option<alfonso_fed::PublicKey> {
        self.targets
            .as_ref()
            .and_then(|targets| targets.as_ref().ok())
            .and_then(|targets| {
                targets
                    .iter()
                    .find(|candidate| candidate.key.fingerprint() == fingerprint)
                    .map(|target| target.key)
            })
    }

    /// Why this app's side of a pairing with `target` can't start now, in
    /// words for the log; `None` when it can. A test runs no account
    /// library, and stands in for the attempt instead.
    pub(crate) fn cant_pair(&self, target: &str) -> Option<&'static str> {
        if self.pairing.is_some() {
            Some("another pairing is still shown")
        } else if self.paired(target) {
            Some("this app is already paired with it")
        } else if self.target_key(target).is_none() {
            Some("the account doesn’t list it as a computer to pair with")
        } else if !cfg!(test) && (self.connection.is_none() || self.runtime.is_none()) {
            Some("the account library isn’t running")
        } else {
            None
        }
    }

    /// Starts this app's side of pairing with `target`, which this computer
    /// confirms: the press already asked it to open the attempt.
    pub(crate) fn pair(&mut self, target: String, name: String) {
        #[cfg(test)]
        self.requests.push(Action::Pair);
        let Some(target_key) = self.target_key(&target) else {
            return;
        };
        self.attempt += 1;
        let id = self.attempt;
        let task = match (&self.connection, self.runtime.clone()) {
            (Some(connection), Some(runtime)) => {
                let out = connection.out.clone();
                Some(connection.runtime.spawn(async move {
                    let mut session = match runtime.pair(target_key).await {
                        Ok(session) => session,
                        Err(error) => {
                            out.send(Event::Paired(
                                id,
                                Err(refusal_words(&error)),
                                runtime.paired().unwrap_or_default(),
                            ));
                            return;
                        }
                    };
                    while let Some(prompt) = session.next_prompt().await {
                        out.send(Event::Prompt(id, prompt));
                    }
                    let outcome = session.result().await;
                    out.send(Event::Paired(
                        id,
                        Ok(outcome),
                        runtime.paired().unwrap_or_default(),
                    ));
                }))
            }
            // Only a test gets here, as `cant_pair` says.
            _ => None,
        };
        alfonso_core::log_line!("pairing: this app's side starts with {name}");
        let stale = self.reported().cloned();
        self.pairing = Some(Pairing {
            target,
            name,
            here: true,
            prompt: None,
            refusal: None,
            mismatched: false,
            not_allowed: false,
            stale,
            id,
            task,
            #[cfg(test)]
            example_code: None,
        });
    }

    /// Shows why pressing Pair started nothing, in place of an attempt.
    /// Nothing was sent, so putting it away has nothing to undo.
    pub(crate) fn refuse_pair(&mut self, target: String, name: String, words: String) {
        self.attempt += 1;
        self.pairing = Some(Pairing {
            target,
            name,
            here: false,
            prompt: None,
            refusal: Some(words),
            mismatched: false,
            not_allowed: false,
            stale: None,
            id: self.attempt,
            task: None,
            #[cfg(test)]
            example_code: None,
        });
    }

    /// Ends an attempt this computer confirms once its side has failed: the
    /// app's side stops waiting, and the attempt shows why. The app's side
    /// would only learn much later that time ran out.
    /// `not_allowed` when the computer doesn't let this one add apps.
    pub(crate) fn confirming_failed(&mut self, words: String, not_allowed: bool) {
        if let Some(pair) = &mut self.pairing {
            pair.not_allowed = not_allowed;
            pair.prompt = None;
            pair.refusal = Some(words);
            if let Some(task) = pair.task.take() {
                task.abort();
            }
        }
    }

    pub(crate) fn answer(&mut self, matches: bool) {
        let Some(pair) = &mut self.pairing else {
            return;
        };
        if let Some(prompt) = pair.prompt.take() {
            pair.mismatched = !matches;
            if matches {
                prompt.responder.r#match();
            } else {
                prompt.responder.mismatch();
            }
        }
    }

    pub(crate) fn cancel_pair(&mut self) {
        if let Some(pair) = &mut self.pairing {
            pair.prompt = None;
            if let Some(task) = pair.task.take() {
                task.abort();
            }
        }
    }

    pub(crate) fn check(&self) {
        let (Some(pair), Some(connection), Some(runtime)) =
            (&self.pairing, &self.connection, self.runtime.clone())
        else {
            return;
        };
        let Some(target) = self.target_key(&pair.target) else {
            return;
        };
        let (id, out) = (pair.id, connection.out.clone());
        connection.runtime.spawn(async move {
            let error = words::check_again(&runtime, target)
                .await
                .err()
                .as_ref()
                .map(refusal_words);
            out.send(Event::Checked(
                id,
                error,
                runtime.paired().unwrap_or_default(),
            ));
        });
    }
}

/// Apply worker replies on the window thread, only when there is new work.
/// Returns whether the account changed and, separately, whether it can now
/// name different machines, even if the connections to those machines stayed put.
pub(crate) fn poll(s: &mut App, tx: &mut Tx) -> (bool, bool) {
    use alfonso_core::panes::computers::deletion::Step;

    let mut changed = false;
    if s.panes.computers.account.needs_name() {
        let computer = computer_name(&s.data.computers);
        crate::shown::Shown::quiet(&mut s.panes.computers)
            .account
            .offer_name(computer);
    }
    if *s.data.app_confirm_advertised == Some(false)
        && matches!(
            s.panes.computers.account.deletion.step,
            Step::Page | Step::SignIn { .. } | Step::Hold { .. } | Step::Confirming
        )
    {
        // A replacement daemon may not support the check. Return to the
        // unavailable offer instead of leaving an active deletion hold.
        s.panes.computers.account.close_deletion();
        changed = true;
    }
    let mut missing_pins = Vec::new();
    while let Some(event) = s.panes.computers.account.next_event() {
        // Each state the account reports replaces the last before the links
        // are synced, so a computer that left and came back within one drain
        // would look untouched: say here which computers each state lost.
        if let Event::State(state, own, _, computers) = &event {
            let lost = s.panes.computers.account.lost_in(state, computers);
            if matches!(state, RuntimeState::Joined { .. }) {
                for peer in lost {
                    s.data
                        .links
                        .account
                        .no_longer_paired(peer.fingerprint, peer.box_id);
                }
                s.data.links.account.restore_listed(computers);
            } else {
                s.data
                    .links
                    .account
                    .lose(lost.into_iter().map(|peer| peer.fingerprint));
            }
            // Only local transitions can retire Remote Builds' proof. The
            // paired inventory does not say whose Remote Builds account it is.
            let joined = match state {
                RuntimeState::Joined { .. } => Some(true),
                RuntimeState::NotJoined { .. } | RuntimeState::CleanupRequired => Some(false),
                _ => None,
            };
            super::settings_reads::eligibility::account_observed(
                &mut s.data,
                joined,
                own.as_deref(),
            );
        }
        let computer = computer_name(&s.data.computers);
        let inventory = matches!(event, Event::State(..));
        let page = match event {
            Event::NotPaired(generation, id) => {
                missing_pins.push((generation, id));
                None
            }
            Event::DeletionConfirmed(number, answer) => {
                let now = crate::gate::now(s);
                let now_ms = s.app_clock_ms();
                s.panes
                    .computers
                    .account
                    .computer_confirmed(number, answer, now, now_ms);
                None
            }
            Event::Reopened => {
                let now = crate::gate::now(s);
                s.panes.computers.account.reopened(now);
                None
            }
            Event::JoinWait(attempt, delay, reason) => {
                let now = s.app_clock_ms();
                s.panes
                    .computers
                    .account
                    .join_wait(attempt, now, delay, reason);
                None
            }
            event => s.panes.computers.account.apply(event, computer),
        };
        if inventory {
            // Each state the account passes through counts, even one a later
            // event in this batch undoes before the links follow it.
            crate::source::quick_sessions::account_changed(
                &mut s.data,
                &s.panes.computers.account.computers,
            );
        }
        observe_shared_permissions(s);
        if let Some(page) = page
            && !s.windows.get(tx.window_key()).gate.looks_only()
        {
            let _ = tx.open_url(&page);
        }
        changed = true;
    }
    if let Some(Joining::Cooldown { until, .. }) = &s.panes.computers.account.sign_in {
        let left = until.saturating_sub(s.app_clock_ms());
        if left <= 0 {
            let zone = s.zone();
            s.panes.computers.account.end_join_wait(zone);
            changed = true;
        } else {
            tx.wake_after(Duration::from_millis(left as u64));
        }
    }
    let batch = batch::poll(s);
    changed |= computer_first(s, tx);
    let (synced, machine_ids_changed) = sync_links(s);
    for (generation, id) in missing_pins {
        if generation == s.panes.computers.account.link_generation {
            s.data.links.account.no_longer_paired(id, None);
        }
    }
    s.data.links.account.observe_ended();
    let ended = s.data.links.account.ended.keys().cloned().collect();
    if s.panes.computers.account.pairings_ended != ended {
        if s.data.links.account.joined == super::links::account::Joined::Yes
            && let Some(id) = s
                .panes
                .computers
                .account
                .pairings_ended
                .difference(&ended)
                .next()
                .cloned()
        {
            s.panes.computers.resume_sight.paired(id);
        }
        s.panes.computers.account.pairings_ended = ended;
        changed = true;
    }
    // Retire links before this frame settles any queued approval replies.
    // The final list alone can hide a disconnect followed by a reconnect.
    let lost = s.data.links.account.take_lost();
    if !lost.is_empty() {
        s.data.approval_keys.links_lost(&lost);
    }
    host::poll(s, tx);
    let companion = companion::poll(s, tx);
    (synced || changed || batch || companion, machine_ids_changed)
}

pub(crate) fn observe_shared_permissions(s: &mut App) {
    #[cfg(test)]
    if s.data.approval_keys.settings.test_account_held() {
        return;
    }
    let account = &s.panes.computers.account;
    let joining = account.joining(None);
    let can = rules::signs_shared_permissions(
        joining.as_ref(),
        s.data.computers.inventory.as_ref(),
        s.data.approval_keys.own_fingerprint(),
        |id| account.paired(id),
        |id| s.data.approval_keys.registration.last_permission(id),
    );
    s.data.approval_keys.settings.observe_shared_choices(can);
}

fn computer_name(computers: &alfonso_core::wire::computers::Computers) -> Option<&str> {
    computers.names().here().map(|name| name.label())
}

async fn join_name(
    name: oneshot::Receiver<String>,
    until: tokio::time::Instant,
    system: impl std::future::Future<Output = Option<String>>,
) -> String {
    let computer = tokio::time::timeout_at(until, name)
        .await
        .ok()
        .and_then(Result::ok);
    let computer = match computer {
        Some(name) => Some(name),
        None => system.await,
    };
    words::device_name(computer.as_deref())
}

pub(super) fn join_held(s: &mut App) {
    let computer = computer_name(&s.data.computers);
    s.panes.computers.account.join_held(computer);
}

/// Gives a finished sign-in that was for this computer, too, to the program
/// that adds it. Where that can't start, the app joins at once.
fn computer_first(s: &mut App, tx: &Tx) -> bool {
    let account = &s.panes.computers.account;
    let Some(held) = account.held.as_ref().filter(|held| !held.given) else {
        return false;
    };
    let sign_in = &held.sign_in;
    let given = account.signed_in_by.zip(sign_in.account_id());
    let given = given.and_then(|(way, id)| {
        let (jwt, context) = (sign_in.account_jwt(), sign_in.signin_context());
        let line = alfonso_core::account_login::signed_in_line(&id, jwt, context);
        Some((way, id, line.ok()?))
    });
    let window = s.windows.id_of(tx.window_key());
    let started = given.is_some_and(|(way, id, line)| {
        super::account_login::begin_with_sign_in(s, window, &id, way, line)
    });
    if !started {
        join_held(s);
    } else if let Some(held) = &mut s.panes.computers.account.held {
        held.given = true;
    }
    true
}

/// Hands the account's state, its paired computers and the links it gave
/// to the window's lookup of links, and asks for the links still wanted.
/// Reports lookup changes and, separately, changes to the machine IDs that
/// pairings name in the model.
fn sync_links(s: &mut App) -> (bool, bool) {
    use crate::source::links::account::Joined;
    // Look first through a shared borrow: borrowing the pane's cell mutably
    // is a write, and would build the Computers pane on every poll.
    let held = &s.panes.computers.account;
    let wanted = s.data.links.account.wanted();
    let quiet = held.computers_taken
        && held.given.is_empty()
        && wanted.iter().all(|fingerprint| {
            held.asking.contains(fingerprint) || held.refused.contains(fingerprint)
        });
    if quiet {
        return (false, false);
    }
    // What changes below is the driver's bookkeeping, which no draw reads.
    let driver = &mut crate::shown::Shown::quiet(&mut s.panes.computers).account;
    let links = &mut s.data.links.account;
    let mut changed = false;
    let mut machine_ids_changed = false;
    if !driver.computers_taken {
        driver.computers_taken = true;
        let joined = match (&driver.connection, &driver.state) {
            (None, _) => Joined::No,
            // Unlike an account still opening, this one may never open.
            (Some(_), None) if driver.opening.failed.is_some() => Joined::No,
            (Some(_), None) => Joined::NotYet,
            (Some(_), Some(state)) => Joined::of(state),
        };
        machine_ids_changed = links.machine_map_changed(&driver.computers);
        links.set_state(joined, driver.computers.clone());
        // A computer may give a different link after the account changed:
        // ask again for each link held, and keep it if it is the same one.
        for fingerprint in links.held() {
            driver.ask_link(fingerprint);
        }
        changed = true;
    }
    let notify = driver
        .connection
        .as_ref()
        .map(|connection| (connection.runtime.clone(), connection.out.clone()));
    for (fingerprint, link) in std::mem::take(&mut driver.given) {
        links.take_link(fingerprint, link, |link| {
            if let Some((runtime, out)) = &notify {
                let mut ended = link.pairing_ended();
                let out = out.clone();
                runtime.spawn(async move {
                    if ended.wait_for(Option::is_some).await.is_ok() {
                        out.send(Event::LinkChanged);
                    }
                });
            }
            std::sync::Arc::new(crate::source::fed_link::FedLink(link.clone()))
        });
        changed = true;
    }
    for fingerprint in links.wanted() {
        driver.ask_link(fingerprint);
    }
    (changed, machine_ids_changed)
}

impl Driver {
    /// Asks the account for its link to a paired computer, once at a time.
    fn ask_link(&mut self, fingerprint: String) {
        let (Some(connection), Some(runtime)) = (&self.connection, self.runtime.clone()) else {
            return;
        };
        if self.refused.contains(&fingerprint) || !self.asking.insert(fingerprint.clone()) {
            return;
        }
        let out = connection.out.clone();
        let generation = self.link_generation;
        connection.runtime.spawn(async move {
            let link = match runtime.link(&fingerprint).await {
                Ok(link) => Some(link),
                Err(RuntimeError::NotPaired) => {
                    // This answer is from the local list of pinned computers.
                    out.send(Event::NotPaired(generation, fingerprint.clone()));
                    None
                }
                Err(error) => {
                    alfonso_core::log_line!("account: no link to {fingerprint}: {error}");
                    None
                }
            };
            out.send(Event::Link(generation, fingerprint, link));
        });
    }
}

impl Driver {
    /// This desktop's account key as the account says it now. Only the
    /// account's word that this desktop isn't joined says the key is gone; a
    /// look that fails says nothing about it.
    pub(crate) fn account_key(&self) -> AccountKey {
        #[cfg(test)]
        if let Some(key) = &self.key_for_test {
            return key.clone();
        }
        #[cfg(test)]
        if let Some(key) = &self.batch.device_key {
            return AccountKey::Known(key.clone());
        }
        let Some(runtime) = &self.runtime else {
            return AccountKey::Unread;
        };
        AccountKey::of(runtime.device_key())
    }

    /// The paired computers the account listed while joined that a new
    /// state leaves out: every one when the new state isn't joined.
    fn lost_in(
        &self,
        state: &RuntimeState,
        computers: &[alfonso_fed::PairedComputer],
    ) -> Vec<alfonso_fed::PairedComputer> {
        if !matches!(self.state, Some(RuntimeState::Joined { .. })) {
            return Vec::new();
        }
        let joined = matches!(state, RuntimeState::Joined { .. });
        self.computers
            .iter()
            .filter(|held| {
                !joined
                    || !computers
                        .iter()
                        .any(|computer| computer.fingerprint == held.fingerprint)
            })
            .cloned()
            .collect()
    }

    /// The next event to apply. While a cancelled join is being settled, the
    /// last account and state reported wait for its end.
    fn next_event(&self) -> Option<Event> {
        if self.settling == 0
            && let Some(event) = self.behind.borrow_mut().pop_front()
        {
            return Some(event);
        }
        loop {
            let event = self.incoming_event()?;
            if self.settling == 0 || !matches!(event, Event::Account(_) | Event::State(..)) {
                return Some(event);
            }
            let same = std::mem::discriminant(&event);
            let mut behind = self.behind.borrow_mut();
            behind.retain(|held| std::mem::discriminant(held) != same);
            behind.push_back(event);
        }
    }

    fn incoming_event(&self) -> Option<Event> {
        #[cfg(test)]
        if let Some(event) = self.recorded_reply.take() {
            return Some(event);
        }
        #[cfg(test)]
        if let Some(event) = self.queued.borrow_mut().pop_front() {
            return Some(event);
        }
        self.connection.as_ref()?.incoming.try_recv().ok()
    }

    /// Whether the account this app left may still list it as a device.
    /// A cancelled join says so in its own words ([`Self::joining`]).
    pub(crate) fn may_be_listed(&self) -> bool {
        self.says_listed() && !self.listed_by_request
    }

    /// Whether the card says in either way that the account may list this app.
    pub(crate) fn says_listed(&self) -> bool {
        self.may_be_listed != MayBeListed::No
    }

    /// What [`Self::may_be_listed`] becomes now that some window shows a
    /// Computers page, or none does; nothing when it stays as it is.
    pub(crate) fn listed_after_page(&self, shown: bool) -> Option<MayBeListed> {
        match (self.may_be_listed, shown) {
            (MayBeListed::Unseen, true) => Some(MayBeListed::Seen),
            (MayBeListed::Seen, false) => Some(MayBeListed::No),
            _ => None,
        }
    }

    pub(crate) fn set_may_be_listed(&mut self, listed: MayBeListed) {
        self.may_be_listed = listed;
    }

    pub(crate) fn browser_attempt(&self) -> Option<u64> {
        matches!(self.sign_in, Some(Joining::Browser { .. })).then_some(self.attempt)
    }

    pub(crate) fn code_copied(&mut self, copied: bool) {
        if let Some(Joining::Browser { notice, .. }) = &mut self.sign_in {
            let next = if copied {
                match *notice {
                    Some(BrowserNotice::OpenFailed { .. }) => {
                        Some(BrowserNotice::OpenFailed { copied: true })
                    }
                    _ => None,
                }
            } else {
                Some(BrowserNotice::CopyFailed)
            };
            if *notice != next {
                *notice = next;
            }
        }
    }

    pub(crate) fn open_with_code(&mut self, copied: bool, tx: &mut Tx) {
        let (Some(attempt), Some(page)) = (self.browser_attempt(), self.page.as_deref()) else {
            return;
        };
        let result = tx.open_url_then(page, move |s: &mut App, result, _| {
            s.panes
                .computers
                .account
                .device_page_result(attempt, copied, result);
        });
        if result.is_err() {
            self.device_page_result(attempt, copied, result);
        }
    }

    fn device_page_result(
        &mut self,
        attempt: u64,
        copied: bool,
        result: Result<(), rune::OpenUrlError>,
    ) {
        if let Err(error) = &result {
            alfonso_core::log_line!("account: couldn’t open the sign-in page: {error}");
        }
        if self.attempt == attempt
            && let Some(Joining::Browser { opened, notice, .. }) = &mut self.sign_in
        {
            if result.is_ok() {
                *opened = true;
                *notice = (!copied).then_some(BrowserNotice::CopyFailedAndOpened);
            } else if !*opened {
                *notice = Some(BrowserNotice::OpenFailed { copied });
            }
        }
    }

    fn apply(&mut self, event: Event, computer: Option<&str>) -> Option<String> {
        match event {
            Event::Account(id) => self.account_id = id,
            Event::NotOpened(why) => {
                self.opening.failed = Some(why);
                self.computers_taken = false;
            }
            Event::Opened(runtime) => {
                self.opening.failed = None;
                self.runtime = Some(runtime);
                self.login = LoginClient::new().ok();
                self.delete_login = LoginClient::for_account_deletion().ok();
                self.deletions = Deletions::new().ok();
            }
            Event::State(state, own, paired, computers) => {
                let pairing = |state: Option<&RuntimeState>| match state {
                    Some(RuntimeState::Joined { pairing, .. }) => pairing.clone(),
                    _ => None,
                };
                let (before, after) = (pairing(self.state.as_ref()), pairing(Some(&state)));
                if before != after {
                    alfonso_core::log_line!(
                        "pairing: this app's side is {}",
                        logged(after.as_ref())
                    );
                }
                self.state_after_key_store(&state);
                self.computers = computers;
                self.computers_taken = false;
                self.asking.clear();
                self.link_generation += 1;
                self.refused.clear();
                self.given.clear();
                // The end of an earlier, cancelled join says nothing about the
                // one being sent now.
                if matches!(self.sign_in, Some(Joining::Sending | Joining::StillSending))
                    && !matches!(
                        state,
                        RuntimeState::NotJoined { .. } | RuntimeState::Starting
                    )
                {
                    self.sign_in = None;
                }
                if let RuntimeState::Joined {
                    device_list_revision,
                    ..
                } = state
                {
                    if self.companion.manual_join {
                        self.companion.signed_in();
                    }
                    self.read_targets(device_list_revision);
                    if !matches!(self.state, Some(RuntimeState::Joined { .. })) {
                        self.may_be_listed = MayBeListed::No;
                    }
                    self.state = Some(state);
                    self.read_deletion();
                } else {
                    if matches!(self.state, Some(RuntimeState::Joined { .. })) {
                        self.signed_in_by = None;
                    }
                    self.targets = None;
                    self.target_revision = None;
                    self.pairing = None;
                    self.not_joined();
                    if matches!(state, RuntimeState::Pending(_)) && self.listed_by_request {
                        // The request is found again, and the card shows it.
                        self.may_be_listed = MayBeListed::No;
                    }
                    self.state = Some(state);
                }
                self.own = own;
                if matches!(self.state, Some(RuntimeState::Joined { .. })) {
                    if let Some(account) = self.account_id.as_deref() {
                        self.host.observe(Some(account));
                    }
                } else {
                    self.host.observe(None);
                }
                self.paired = paired;
                if before != after
                    && let Some(pair) = &mut self.pairing
                {
                    pair.stale = None;
                }
            }
            Event::Targets(revision, answer) if self.target_revision == Some(revision) => {
                let listed = answer.as_deref().unwrap_or_default();
                self.joined_again = listed
                    .iter()
                    .filter(|computer| computer.joined_again)
                    .map(|computer| computer.target.key.fingerprint())
                    .collect();
                self.targets = Some(answer.map(|computers| {
                    let targets = computers.into_iter().map(|computer| computer.target);
                    targets.collect()
                }));
            }
            Event::Started(attempt, way, result) if self.attempt == attempt => match result {
                Ok(Started::RateLimited)
                    if self.handle.is_some()
                        && self.purpose == Purpose::Join
                        && way == Way::Email =>
                {
                    self.sign_in = Some(Joining::TypeCode { way, page: false });
                    self.refusal = Some(
                        "No new code was sent. Use the previous code or try again later.".into(),
                    );
                }
                Ok(Started::RateLimited) => self.fail(
                    "Too many codes were sent to that address. Wait a while, then try again."
                        .into(),
                ),
                Ok(Started::Browser { handle, page }) => {
                    self.handle = Some(handle);
                    self.page = page.clone();
                    self.sign_in = Some(Joining::TypeCode {
                        way,
                        page: page.is_some(),
                    });
                    return page;
                }
                Ok(Started::Device {
                    handle,
                    code,
                    page,
                    interval,
                    ends,
                }) => {
                    self.page = Some(page);
                    self.sign_in = Some(Joining::Browser {
                        way,
                        code,
                        opened: false,
                        notice: None,
                        silent: false,
                    });
                    if let (Some(link), Some(login)) = (&self.connection, self.login_for()) {
                        let out = link.out.clone();
                        let delete = self.purpose != Purpose::Join;
                        let second = if delete {
                            SecondAccount::No
                        } else {
                            self.second_account
                        };
                        self.sign_in_task = Some(link.runtime.spawn(async move {
                            let silent = |silent| out.send(Event::ProviderSilent(attempt, silent));
                            let polls = Polls::every(interval);
                            let result = poll_login(
                                &login, &handle, polls, ends, delete, way, second, silent,
                            )
                            .await;
                            out.send(signed_in(attempt, delete, result));
                        }));
                    }
                    #[cfg(test)]
                    {
                        let second = if self.purpose == Purpose::Join {
                            self.second_account
                        } else {
                            SecondAccount::No
                        };
                        if let Some(event) = self.sign_in_answer(deletion::Call::Poll(second), way)
                        {
                            self.queued.get_mut().push_back(event);
                        }
                    }
                }
                Err(error) => self.fail(error),
            },
            Event::SignedIn(attempt, result) if self.attempt == attempt => match result {
                Ok(sign_in) => self.check_before_join(sign_in, computer),
                Err(error) => self.fail(error),
            },
            Event::HasAccount(attempt, ways, tried) if self.attempt == attempt => {
                self.has_account(ways, tried)
            }
            Event::DeletionSignedIn(attempt, result) if self.attempt == attempt => {
                self.deletion_signed_in(result)
            }
            Event::Deletion(number, reply) => self.deletion_replied(number, reply),
            Event::AccountDeleted => self.account_deleted(),
            Event::AccountEnded(reason) => {
                if reason == AccountEnded::Removed {
                    let _ = self.companion.removed();
                }
                self.ended = Some(reason);
            }
            Event::EndedAccountForgotten(result, added_again) => {
                self.busy = false;
                if result.is_ok() {
                    self.ended = None;
                }
                let result = if added_again {
                    self.companion.finished_cleanup(result)
                } else {
                    result
                };
                if let Err(error) = result {
                    self.refusal = Some(refusal_words(&error));
                }
            }
            Event::DeletionNotice => self.refresh_deletion(),
            Event::Invalid(attempt, way) if self.attempt == attempt => {
                self.page = None;
                self.sign_in = Some(Joining::TypeCode { way, page: false });
                self.refusal = Some("That code isn’t right. Check it and try again.".into());
            }
            Event::JoinFailed(attempt, error) if self.attempt == attempt => self.fail(error),
            Event::KeyStoreAsks(attempt) => self.key_store_asks(attempt),
            Event::KeyStore(attempt, answer) => self.key_store_answered(attempt, answer, computer),
            Event::ReopenAsks(press) => self.reopen_still_asks(press),
            Event::ReopenWaited(press) => self.reopen_waited(press),
            Event::ProviderSilent(attempt, now) if self.attempt == attempt => {
                if let Some(Joining::Browser { silent, .. }) = &mut self.sign_in {
                    *silent = now;
                }
            }
            Event::StillSending(attempt) if self.attempt == attempt => {
                if self.sign_in == Some(Joining::Sending) {
                    self.sign_in = Some(Joining::StillSending);
                }
            }
            Event::JoinStopped(stopped, state) => self.join_stopped(stopped, state),
            Event::TooOld(older) => {
                // The joined card says it in place of the list of computers.
                // One that waits for approval has only the line for a refusal.
                let said = self.too_old.map(too_old_words);
                if self.refusal.as_deref() == said {
                    self.refusal = None;
                }
                self.too_old = older;
                if let (Some(older), Some(RuntimeState::Pending(_))) = (older, &self.state) {
                    self.refusal = Some(too_old_words(older).into());
                }
            }
            Event::ProxyFault(fault) => self.proxy_fault = fault,
            Event::KeyUnproven(unproven) => self.key_unproven = unproven,
            Event::ChangedAccount(refusal) => {
                self.refusal = refusal;
                self.busy = false;
            }
            Event::Left(refusal, end) => {
                self.refusal = refusal;
                self.busy = false;
                self.listed_by_request = false;
                match end {
                    LeaveEnd::Gone => self.may_be_listed = MayBeListed::No,
                    LeaveEnd::Unsure => self.may_be_listed = MayBeListed::Unseen,
                    // Leaving again to finish a leave that stopped halfway
                    // has nothing left to ask with. What the first one
                    // learned still holds.
                    LeaveEnd::NotAsked => {}
                }
            }
            Event::Prompt(id, prompt) => {
                if let Some(pair) = self
                    .pairing
                    .as_mut()
                    .filter(|pair| pair.id == id && pair.task.is_some())
                {
                    alfonso_core::log_line!(
                        "pairing: this app's side with {} shows a code to compare",
                        pair.name
                    );
                    pair.prompt = Some(prompt);
                }
            }
            Event::Paired(id, result, paired) => {
                if let Some(pair) = self.pairing.as_mut().filter(|pair| pair.id == id) {
                    match &result {
                        Ok(outcome) => alfonso_core::log_line!(
                            "pairing: this app's side with {} ended: {outcome:?}",
                            pair.name
                        ),
                        Err(words) => alfonso_core::log_line!(
                            "pairing: this app's side with {} couldn't start: {words}",
                            pair.name
                        ),
                    }
                    pair.prompt = None;
                    pair.stale = None;
                    let granted = matches!(result, Ok(PairingOutcome::Granted));
                    pair.refusal = result.err();
                    self.paired = paired;
                    if granted {
                        self.computers_taken = false;
                        // A computer paired again may have a link that waits
                        // a while before it dials.
                        self.check_connections();
                    }
                }
            }
            Event::Checked(id, refusal, paired) => {
                if let Some(pair) = self.pairing.as_mut().filter(|pair| pair.id == id) {
                    if let Some(words) = &refusal {
                        alfonso_core::log_line!(
                            "pairing: checking the attempt with {} failed: {words}",
                            pair.name
                        );
                    }
                    pair.refusal = refusal;
                    self.paired = paired;
                }
            }
            // Only an answer still asked for: a change of the account's state
            // since asks again.
            Event::Link(generation, fingerprint, link)
                if generation == self.link_generation && self.asking.remove(&fingerprint) =>
            {
                match link {
                    Some(link) => self.given.push((fingerprint, link)),
                    None => {
                        self.refused.insert(fingerprint);
                    }
                }
            }
            _ => {}
        }
        None
    }

    /// A cancelled join has come to its end. The state after it is given with
    /// the answer, because the one that waits may be older.
    fn join_stopped(&mut self, stopped: StoppedJoin, state: RuntimeState) {
        self.settling = self.settling.saturating_sub(1);
        alfonso_core::log_line!("account: the cancelled join ended: {stopped:?}");
        if stopped == StoppedJoin::MayBeListed {
            self.may_be_listed = MayBeListed::Unseen;
            self.listed_by_request = true;
        }
        if self.settling > 0 {
            return;
        }
        if matches!(state, RuntimeState::NotJoined { .. }) {
            self.behind.get_mut().clear();
            self.state = Some(state);
        } else if let StoppedJoin::Failed(error) = &stopped {
            self.refusal = Some(refusal_words(error));
        }
    }

    fn read_targets(&mut self, revision: u64) {
        let (Some(link), Some(runtime)) = (&self.connection, self.runtime.clone()) else {
            return;
        };
        if self.target_revision == Some(revision) {
            return;
        }
        self.target_revision = Some(revision);
        let out = link.out.clone();
        link.runtime.spawn(async move {
            let result = runtime
                .computers()
                .await
                .map_err(|error| refusal_words(&error));
            out.send(Event::Targets(revision, result));
        });
    }

    fn fail(&mut self, error: String) {
        self.handle = None;
        self.page = None;
        self.second_account = SecondAccount::No;
        self.sign_in = Some(Joining::Failed(error));
    }

    fn join_wait(&mut self, attempt: u64, now: i64, delay: Duration, reason: WaitReason) {
        if self.attempt == attempt {
            self.handle = None;
            self.page = None;
            self.second_account = SecondAccount::No;
            let until = now.saturating_add(i64::try_from(delay.as_millis()).unwrap_or(i64::MAX));
            self.sign_in = Some(Joining::Cooldown {
                received: now,
                until,
                reason,
            });
        }
    }

    fn end_join_wait(&mut self, zone: alfonso_core::clock::Zone) {
        if let Some(Joining::Cooldown { reason, until, .. }) = &self.sign_in {
            self.sign_in = Some(Joining::Failed(reason.words(*until, zone)));
        }
    }

    /// The service won't open a second account for this address: end this
    /// sign-in's polling and show the ways that already reach the account.
    fn has_account(&mut self, ways: Vec<Way>, tried: Way) {
        self.new_sign_in(Some(Joining::HasAccount { ways, tried }));
    }

    /// Notes for the press that now picks a way whether it is for this
    /// computer, too.
    pub(crate) fn sign_in_for(&mut self, computer_too: bool) {
        self.computer_too = computer_too;
    }

    /// Whether the press that picked the way was for this computer, too, so
    /// that a Try again names the same to the input gate.
    pub(crate) fn for_computer_too(&self) -> bool {
        self.computer_too
    }

    /// Asks to join, or first lets this computer be added where the sign-in
    /// was for it, too.
    fn join(&mut self, sign_in: SignIn, computer: Option<&str>) {
        if !std::mem::take(&mut self.computer_too) {
            self.join_account(sign_in, computer);
            return;
        }
        self.handle = None;
        self.page = None;
        self.refusal = None;
        self.sign_in = Some(Joining::AddingComputer);
        self.held = Some(Held {
            sign_in,
            given: false,
        });
    }

    /// This computer has had its turn: asks to join with the sign-in that
    /// waited for it, if one still does.
    fn join_held(&mut self, computer: Option<&str>) {
        let Some(held) = self.held.take() else {
            return;
        };
        if matches!(self.state, Some(RuntimeState::NotJoined { .. })) {
            self.join_account(held.sign_in, computer);
        } else {
            // The account changed meanwhile and needs no sign-in.
            self.sign_in = None;
        }
    }

    fn wait_for_name(&mut self, computer: Option<&str>) -> oneshot::Receiver<String> {
        let (send, receive) = oneshot::channel();
        self.name_for_join = Some(send);
        self.offer_name(computer);
        receive
    }

    fn offer_name(&mut self, computer: Option<&str>) {
        if let Some(name) =
            computer.filter(|name| name.chars().any(|c| !c.is_control() && !c.is_whitespace()))
            && let Some(send) = self.name_for_join.take()
        {
            let _ = send.send(name.into());
        }
    }

    fn join_account(&mut self, sign_in: SignIn, computer: Option<&str>) {
        #[cfg(test)]
        self.key_store.joined();
        let (Some(link), Some(runtime)) = (&self.connection, self.runtime.clone()) else {
            self.fail("This app has no account store.".into());
            return;
        };
        self.handle = None;
        self.companion.manual_join = true;
        self.page = None;
        self.refusal = None;
        self.sign_in = Some(Joining::Sending);
        let (attempt, out) = (self.attempt, link.out.clone());
        let worker = link.runtime.clone();
        let name = self.wait_for_name(computer);
        let until = tokio::time::Instant::now() + NAME_WAIT;
        worker.spawn(async move {
            let name = join_name(name, until, async {
                tokio::task::spawn_blocking(words::system_computer_name)
                    .await
                    .ok()
                    .flatten()
            })
            .await;
            let input = JoinInput::from_sign_in(sign_in, words::platform(), name);
            // Only a sent request can be stopped while it waits for an answer.
            let still = out.clone();
            tokio::spawn(async move {
                tokio::time::sleep(rules::STOPPABLE_AFTER).await;
                still.send(Event::StillSending(attempt));
            });
            if let Err(error) = runtime.start(input).await {
                let reason = refusal_words(&error);
                out.send(match error {
                    RuntimeError::EnrollmentCooldown(after) => {
                        Event::JoinWait(attempt, after, WaitReason::EnrollmentCooldown)
                    }
                    RuntimeError::EnrollmentRefusedRetry(after)
                    | RuntimeError::ServiceUnreachableRetry(after) => {
                        Event::JoinWait(attempt, after, WaitReason::Other(reason))
                    }
                    _ => Event::JoinFailed(attempt, reason),
                });
            }
        });
    }

    /// The project folder scenes show a paired computer. Their sample
    /// account has no store or connection to a real computer.
    pub(crate) fn scene_joined(s: &mut App, own: &str) {
        if s.run().uses_sample_data() && s.sample() && s.live.is_none() {
            let mut account = Self::offline(RuntimeState::Joined {
                device_list_revision: 0,
                pairing: None,
            });
            account.own = Some(own.to_owned());
            s.panes.computers.account = account;
        }
    }

    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn for_test(state: RuntimeState) -> Self {
        Self::offline(state)
    }

    fn offline(state: RuntimeState) -> Self {
        let mut driver = Self::default();
        if matches!(state, RuntimeState::Joined { .. }) {
            driver.targets = Some(Ok(Vec::new()));
        }
        driver.state = Some(state);
        driver
    }

    /// For a picture: the person signed in by `way` just now.
    pub(crate) fn picture_signed_in_by(&mut self, way: Way) {
        self.signed_in_by = Some(way);
    }

    /// Joined to the account `id`, by `way` when that was just now.
    #[cfg(test)]
    pub(crate) fn joined_for_test(id: &str, way: Option<Way>) -> Self {
        let mut driver = Self::offline(RuntimeState::Joined {
            device_list_revision: 1,
            pairing: None,
        });
        driver.account_id = Some(id.into());
        driver.signed_in_by = way;
        driver
    }

    /// Stands in for the account's list of computers to pair with, in a picture
    /// or a test.
    pub(crate) fn joined_again_scene(&mut self, fingerprint: String) {
        self.joined_again.insert(fingerprint);
    }

    /// Stands in for the account's list of the computers this app is paired
    /// with.
    #[cfg(test)]
    pub(crate) fn paired_for_test(&mut self, fingerprints: Vec<String>) {
        self.paired = fingerprints;
    }

    #[cfg(test)]
    pub(crate) fn targets_for_test(&mut self, targets: Vec<PairingTarget>) {
        self.targets = Some(Ok(targets));
    }

    /// Delivers a change of the account's state through the same inbox
    /// handling, keeping what the account said of this app and its computers.
    #[cfg(test)]
    pub(crate) fn record_state(&mut self, state: RuntimeState) {
        *self.recorded_reply.get_mut() = Some(Event::State(
            state,
            self.own.clone(),
            self.paired.clone(),
            self.computers.clone(),
        ));
    }

    /// Delivers these states of the account, each with the paired computers
    /// it lists, one after another in the same drain of the inbox.
    #[cfg(test)]
    pub(crate) fn queue_states_for_test(
        &mut self,
        states: Vec<(RuntimeState, Vec<alfonso_fed::PairedComputer>)>,
    ) {
        for (state, computers) in states {
            self.queued.get_mut().push_back(Event::State(
                state,
                self.own.clone(),
                self.paired.clone(),
                computers,
            ));
        }
    }

    /// Delivers whether an approved request waits for a proven answer.
    #[cfg(test)]
    pub(crate) fn record_key_unproven(&mut self, unproven: bool) {
        *self.recorded_reply.get_mut() = Some(Event::KeyUnproven(unproven));
    }

    #[cfg(test)]
    pub(crate) fn record_join_wait(&mut self, delay: Duration) {
        let reason = refusal_words(&RuntimeError::EnrollmentRefusedRetry(delay));
        *self.recorded_reply.get_mut() = Some(Event::JoinWait(
            self.attempt,
            delay,
            WaitReason::Other(reason),
        ));
    }

    /// Queues a change of the account's paired inventory to `computers`,
    /// delivered through the same inbox handling as the account's own.
    #[cfg(test)]
    pub(crate) fn queue_inventory_for_test(&mut self, computers: Vec<alfonso_fed::PairedComputer>) {
        let state = self.state.clone().expect("an account state");
        self.queued.get_mut().push_back(Event::State(
            state,
            self.own.clone(),
            self.paired.clone(),
            computers,
        ));
    }

    #[cfg(test)]
    pub(crate) fn report_missing_pairing_for_test(&mut self, fingerprint: String) {
        self.queued
            .get_mut()
            .push_back(Event::NotPaired(self.link_generation, fingerprint));
    }

    /// Delivers the challenge through the same inbox handling, without a login client.
    #[cfg(test)]
    pub(crate) fn record_device_reply(&mut self, way: Way, code: &str, page: &str) {
        assert_eq!(self.requests.last(), Some(&Action::Way(way)));
        *self.recorded_reply.get_mut() = Some(Event::Started(
            self.attempt,
            way,
            Ok(Started::Device {
                handle: "example".into(),
                code: code.into(),
                page: page.into(),
                interval: Duration::from_secs(5),
                ends: Instant::now() + Duration::from_secs(60),
            }),
        ));
    }

    /// Delivers how a leave ended through the same inbox handling, after the
    /// state the account library reports first.
    #[cfg(test)]
    pub(crate) fn record_left(&mut self, end: LeaveEnd) {
        self.queue_states_for_test(vec![(RuntimeState::NotJoined { reason: None }, Vec::new())]);
        self.queued.get_mut().push_back(Event::Left(None, end));
    }

    /// Stands in for an incoming prompt without a client or a responder.
    #[cfg(test)]
    pub(crate) fn show_code_for_test(&mut self, target: String, name: String, code: &str) {
        self.pairing = Some(Pairing {
            target,
            name,
            here: false,
            prompt: None,
            refusal: None,
            mismatched: false,
            not_allowed: false,
            stale: None,
            id: 0,
            task: None,
            example_code: Some(code.into()),
        });
    }
}

impl Drop for Driver {
    fn drop(&mut self) {
        if let Some(task) = self.sign_in_task.take() {
            task.abort();
        }
    }
}

pub(crate) enum Started {
    RateLimited,
    Device {
        handle: String,
        code: String,
        page: String,
        interval: Duration,
        ends: Instant,
    },
    Browser {
        handle: String,
        page: Option<String>,
    },
}

async fn start_login(
    login: &LoginClient,
    way: Way,
    address: Option<&str>,
) -> Result<Started, String> {
    match way {
        Way::GitHub | Way::Google => {
            let provider = if way == Way::GitHub {
                DeviceProvider::GitHub
            } else {
                DeviceProvider::Google
            };
            login
                .start_device(provider)
                .await
                .map(|start| Started::Device {
                    handle: start.login_handle,
                    code: start.user_code,
                    page: start.verification_uri,
                    interval: start.interval,
                    ends: Instant::now() + start.expires_in,
                })
        }
        Way::Apple => login.start_apple().await.map(|start| Started::Browser {
            handle: start.login_handle,
            page: Some(start.authorize_url),
        }),
        Way::Passkey => login
            .start_passkey_authentication()
            .await
            .map(|start| Started::Browser {
                handle: start.login_handle,
                page: Some(start.browser_url),
            }),
        Way::Email => match login.start_typed_email(address.unwrap_or_default()).await {
            Ok(start) if start.status == EmailStatus::Sent => Ok(Started::Browser {
                handle: start.login_handle,
                page: None,
            }),
            Ok(_) => Ok(Started::RateLimited),
            Err(error) => Err(error),
        },
    }
    .map_err(|error| words::login_words(&error))
}

/// A completed sign-in: joining's credentials, or a deletion's proof.
enum Completed {
    Join(SignIn),
    Delete(DeletionSignIn),
}

/// A sign-in's finishing call did not finish it.
enum FinishError {
    Words(String),
    HasAccount { ways: Vec<Way>, tried: Way },
}

impl FinishError {
    fn of(error: LoginError, tried: Way) -> Self {
        match error {
            LoginError::AddressHasAccount { methods } => Self::HasAccount {
                ways: methods.into_iter().map(way_of).collect(),
                tried,
            },
            error => Self::Words(words::login_words(&error)),
        }
    }
}

fn way_of(method: LoginMethod) -> Way {
    match method {
        LoginMethod::GitHub => Way::GitHub,
        LoginMethod::Google => Way::Google,
        LoginMethod::Apple => Way::Apple,
        LoginMethod::Passkey => Way::Passkey,
        LoginMethod::Email => Way::Email,
    }
}

/// The event a finished sign-in reports: a deletion's (`delete`) or
/// joining's.
fn signed_in(attempt: u64, delete: bool, result: Result<Completed, FinishError>) -> Event {
    match result {
        Ok(Completed::Delete(sign_in)) => Event::DeletionSignedIn(attempt, Ok(sign_in)),
        Ok(Completed::Join(sign_in)) => Event::SignedIn(attempt, Ok(sign_in)),
        Err(FinishError::HasAccount { ways, tried }) => Event::HasAccount(attempt, ways, tried),
        Err(FinishError::Words(error)) if delete => Event::DeletionSignedIn(attempt, Err(error)),
        Err(FinishError::Words(error)) => Event::SignedIn(attempt, Err(error)),
    }
}

/// The questions of one sign-in, while the person is at the provider's page.
struct Polls {
    interval: Duration,
    /// How long until the next one.
    wait: Duration,
    /// Since when every answer was that the provider had a problem.
    failing: Option<Instant>,
}

/// What one answer means for the questions after it.
enum Polled<C> {
    Again,
    Done(C),
    /// The sign-in is over without a result, and why.
    Ended(String),
}

impl Polls {
    const SLOW_DOWN: Duration = Duration::from_secs(5);

    fn every(interval: Duration) -> Self {
        Self {
            interval,
            wait: interval,
            failing: None,
        }
    }

    fn take<C>(&mut self, outcome: LoginOutcome<C>) -> Polled<C> {
        self.wait = outcome.retry_after.unwrap_or(self.wait).max(self.interval);
        // A single failed question between the account service and the
        // provider leaves the sign-in open, so the next one can bring it.
        self.failing = matches!(outcome.status, LoginStatus::ProviderError)
            .then(|| self.failing.unwrap_or_else(Instant::now));
        match outcome.status {
            LoginStatus::Pending | LoginStatus::ProviderError => Polled::Again,
            LoginStatus::SlowDown => {
                self.wait += Self::SLOW_DOWN;
                Polled::Again
            }
            LoginStatus::Complete(completed) => Polled::Done(completed),
            status => Polled::Ended(words::status_words(&status)),
        }
    }

    /// Whether the provider has answered nothing for so long that the person
    /// should know.
    fn silent(&self, now: Instant) -> bool {
        self.failing
            .is_some_and(|since| now.duration_since(since) >= rules::SILENT_AFTER)
    }

    /// What to say when the time for the sign-in is up.
    fn out_of_time(&self) -> String {
        if self.failing.is_some() {
            words::status_words(&LoginStatus::<()>::ProviderError)
        } else {
            words::expired_words()
        }
    }
}

#[allow(clippy::too_many_arguments)]
async fn poll_login(
    login: &LoginClient,
    handle: &str,
    mut polls: Polls,
    ends: Instant,
    delete: bool,
    way: Way,
    second: SecondAccount,
    says_silent: impl Fn(bool),
) -> Result<Completed, FinishError> {
    let mut silent = false;
    loop {
        tokio::time::sleep(polls.wait).await;
        if Instant::now() >= ends {
            return Err(FinishError::Words(polls.out_of_time()));
        }
        let outcome = if delete {
            login
                .poll_deletion(handle)
                .await
                .map(|outcome| outcome.map(Completed::Delete))
        } else {
            login
                .poll(handle, second)
                .await
                .map(|outcome| outcome.map(Completed::Join))
        };
        match outcome {
            Ok(outcome) => match polls.take(outcome) {
                Polled::Again => {
                    let now = polls.silent(Instant::now());
                    if now != silent {
                        silent = now;
                        says_silent(now);
                    }
                }
                Polled::Done(completed) => return Ok(completed),
                Polled::Ended(words) => return Err(FinishError::Words(words)),
            },
            // The handle is used up by this answer: never poll again.
            Err(LoginError::AddressHasAccount { methods }) => {
                return Err(FinishError::HasAccount {
                    ways: methods.into_iter().map(way_of).collect(),
                    tried: way,
                });
            }
            Err(LoginError::RateLimited { retry_after, .. }) => {
                polls.wait = retry_after.unwrap_or(polls.wait + Polls::SLOW_DOWN)
            }
            Err(LoginError::Transport | LoginError::InvalidReply) => {}
            Err(error) => return Err(FinishError::Words(words::login_words(&error))),
        }
    }
}
