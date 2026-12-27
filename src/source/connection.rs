//! Runs one try at a time on the daemon runtime. A replaced timer can
//! expire without sending anything to the window or starting a call.
//!
//! Each new connection is first asked whether Subconscious recognises this
//! copy of Alfonso ([`Opened::check`]). Until that is settled the try reads
//! nothing else, sends nothing and starts no reader.
//!
//! The connection a try made is kept for as long as the app runs, and the
//! client makes it anew by itself after a drop. The service may have restarted
//! meanwhile, and on Windows and Linux it then no longer knows a copy it
//! recognised before, so such a copy asks again ([`asked_again`]).

use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use alfonso_core::wire::recognition::trust::Outcome;
use alfonso_core::wire::recognition::{
    Description, LaunchCheck, Platform, Recovery, Report, Verdict,
};
use alfonso_core::wire::{Link, copy_refused, reconnect::Reconnect};
use subc_client_rs::{
    AppTrustConnection, CallError, ConnectionFacts, ConnectionState, NotSentCause, ReconnectError,
    RouteEndReason, SubcConsumer,
};
use tokio::runtime::Handle;
use tokio::sync::mpsc;

use super::{Data, ModuleNames, Out};
use crate::shown::Shown;

mod trust;

type Task<T> = Pin<Box<dyn Future<Output = T> + Send>>;
type RetryTask = Box<dyn FnOnce() + Send>;

pub(super) fn watch(consumer: &SubcConsumer) -> mpsc::UnboundedReceiver<ConnectionState> {
    let (send, receive) = mpsc::unbounded_channel();
    consumer.on_connection_state(move |state| {
        let _ = send.send(state);
    });
    receive
}

/// Tells the window when Subconscious refuses this copy of Alfonso on every
/// route, and when that is over ([`copy_refused`]). A connection that comes back
/// is asked about at once, since the readers that were refused can wait for
/// minutes.
pub(super) fn watch_refusals(consumer: &Arc<SubcConsumer>, out: &Out) {
    let to = out.clone();
    copy_refused::watch(consumer, move |refusal| {
        to.change(move |data| {
            Shown::apply(&mut data.copy_refused, |held| {
                let changed = *held != refusal;
                *held = refusal;
                changed
            });
        });
    });
    let mut states = watch(consumer);
    let consumer = consumer.clone();
    tokio::spawn(async move {
        while let Some(state) = states.recv().await {
            if matches!(state, ConnectionState::Restored { .. }) {
                copy_refused::ask_again(&consumer).await;
            }
        }
    });
}

/// How long a press that connects anew may keep its button from taking
/// another. The client goes on trying by itself after that.
const ANEW_WAIT: Duration = Duration::from_secs(20);

/// Closes the connection for a new one, and waits until that one was asked
/// whether it accepts this copy.
pub(super) async fn anew(consumer: &SubcConsumer) {
    let asked = async {
        consumer.reconnect().await?;
        copy_refused::ask_again(consumer).await;
        Ok::<_, ReconnectError>(())
    };
    match tokio::time::timeout(ANEW_WAIT, asked).await {
        Ok(Ok(())) => {}
        Ok(Err(error)) => alfonso_core::log_line!("connecting anew failed: {error}"),
        Err(_) => alfonso_core::log_line!("connecting anew takes long"),
    }
}

/// Why a try fails whose connection dropped before the last of its reads,
/// even if it came back: what the first connection said needn't hold on the
/// second.
const ENDED: &str = "The connection to CortexKit ended during the check.";

/// How long after an answer that failed the question is asked again, and how
/// often at most, while the connection stays up.
const ASK_AGAIN: Duration = Duration::from_secs(if cfg!(test) { 0 } else { 3 });
const ASKED_AT_MOST: usize = 4;

/// The same for an answer that says Subconscious is still looking at this
/// copy. It says so after a fifth of a second, however long the look takes,
/// and gives one look five seconds. Right after a start, or on a slow computer,
/// that can be too short for the first, so this waits at least 20 seconds. The
/// window shows nothing new meanwhile, so each pause is short.
const LOOK_AGAIN: Duration = Duration::from_millis(if cfg!(test) { 0 } else { 500 });
const LOOKED_AT_MOST: usize = 41;

/// The app's one connection, once a try has made it. Reads and writes borrow
/// it from here, so none leaves once Subconscious no longer recognises this
/// copy: every module would refuse it.
#[derive(Default)]
pub(crate) struct Slot {
    made: OnceLock<Arc<SubcConsumer>>,
    refused: AtomicBool,
    /// The connection dropped, and whether this copy is still recognised over
    /// the one that follows isn't known yet.
    asking: AtomicBool,
    /// The connection a macOS development build can ask for trust over, which
    /// is never this app's connection.
    trust: trust::Line,
}

impl Slot {
    pub(crate) fn get(&self) -> Option<&Arc<SubcConsumer>> {
        self.made
            .get()
            .filter(|_| !self.refused.load(Ordering::Acquire))
    }

    pub(crate) fn set(&self, consumer: Arc<SubcConsumer>) -> Result<(), Arc<SubcConsumer>> {
        self.made.set(consumer)
    }

    /// Whether a try has made the connection, also when nothing may use it any
    /// more.
    pub(crate) fn made(&self) -> bool {
        self.made.get().is_some()
    }

    /// A new check starts, so the page of the last one speaks of the past.
    pub(super) async fn check_starts(&self) {
        self.trust.let_go().await;
    }

    /// Whether a message has to wait for a moment: one that went now could be
    /// refused for good by a service that no longer knows this copy, instead
    /// of going out once Alfonso has opened again.
    pub(crate) fn asking(&self) -> bool {
        self.asking.load(Ordering::Acquire)
    }
}

/// A connection one try has just made, until the try fails or hands it to
/// the readers that keep the window up to date.
pub(super) struct Opened {
    pub(super) consumer: SubcConsumer,
    /// Its drops and returns since it was made, for the reader that follows
    /// them once the try succeeds.
    pub(super) states: mpsc::UnboundedReceiver<ConnectionState>,
    /// The client counts its connections from 1; this one's number.
    pub(super) epoch: u64,
}

/// What a connection said about this copy of Alfonso, when the workspace may
/// open on it.
pub(super) struct Checked {
    /// Subconscious knows this very process as Alfonso.
    pub(super) recognised: bool,
    /// For the log: what was reported, unless the copy was recognised.
    pub(super) unrecognised: Option<&'static str>,
    /// False for an older Subconscious, which has no such check. Nothing was
    /// learned from it that a later connection could change.
    pub(super) answered: bool,
    /// False if an answer failed or couldn't be read, so that asking once more
    /// may say more.
    settled: bool,
    /// False if Subconscious was still looking at this copy.
    finished: bool,
}

/// What Subconscious's answers come to.
struct Asked {
    verdict: Verdict,
    checked: Checked,
    /// The connection as the client asks over it for trust in this build, if
    /// the page can offer that.
    trust: Option<AppTrustConnection>,
}

impl Opened {
    /// Starts listening for the connection dropping or coming back, before
    /// the first read, so that no drop during the reads is missed.
    pub(super) fn new(consumer: SubcConsumer) -> Self {
        let states = watch(&consumer);
        let epoch = consumer.current_epoch();
        Self {
            consumer,
            states,
            epoch,
        }
    }

    /// Asks Subconscious whether it recognises this copy of Alfonso. The error
    /// is the link this try ends with: a failure, or the page to show in place
    /// of the workspace. The connection is then closed, unless the page can
    /// ask over it to have this build trusted: `slot` keeps it for that. It
    /// only reads.
    pub(super) async fn check(
        self,
        platform: Platform,
        slot: &Slot,
    ) -> Result<(Self, Checked), Link> {
        let same = |cut_off: bool| self.same(cut_off);
        let asked = ask(&self.consumer, platform, same).await?;
        let state = match asked.verdict {
            Verdict::Open => return Ok((self, asked.checked)),
            Verdict::Recovery(state) => state,
        };
        match asked.trust {
            Some(described) => slot.trust.keep(trust::Kept {
                consumer: self.consumer,
                described,
            }),
            None => self.consumer.close().await,
        }
        Err(Link::Recovery(state))
    }

    /// Fails the try if the connection it made has dropped or been replaced
    /// by the time of `read`, the result of its latest read. The client
    /// connects again by itself, so a read can be answered over a different
    /// connection from the one this try made.
    pub(super) fn still_the_same<T>(&self, read: &Result<T, CallError>) -> Result<(), Link> {
        if !self.same(cut_off(read)) {
            return Err(Link::Unavailable(ENDED.into()));
        }
        Ok(())
    }

    fn same(&self, cut_off: bool) -> bool {
        !cut_off && self.states.is_empty() && self.consumer.current_epoch() == self.epoch
    }
}

/// Whether a drop cut `read` off. The client fails such calls just before it
/// reports the drop, so this can be all there is to see yet.
fn cut_off<T>(read: &Result<T, CallError>) -> bool {
    matches!(
        read,
        Err(error) if error.close_reason() == Some(&RouteEndReason::ConnectionLost)
    )
}

/// Asks Subconscious over `consumer` whether it recognises this copy of
/// Alfonso, again for as long as it hasn't finished looking, though not for
/// ever: the last answer then counts as it is. `same` says after each answer,
/// told whether a drop cut it off, whether the connection is still the one
/// asked; what another one says decides nothing. The error is the link a try
/// would end with.
async fn ask(
    consumer: &SubcConsumer,
    platform: Platform,
    same: impl Fn(bool) -> bool,
) -> Result<Asked, Link> {
    let mut looked = 1;
    loop {
        let asked = ask_once(consumer, platform, &same).await?;
        if asked.checked.finished || looked == LOOKED_AT_MOST {
            return Ok(asked);
        }
        looked += 1;
        tokio::time::sleep(LOOK_AGAIN).await;
    }
}

/// One round of [`ask`]: whether this copy is recognised and, where that can
/// help, whether the installed one can open or whether this build can be
/// trusted from here. All of them only read.
async fn ask_once(
    consumer: &SubcConsumer,
    platform: Platform,
    same: &impl Fn(bool) -> bool,
) -> Result<Asked, Link> {
    let still = |cut_off| {
        if same(cut_off) {
            Ok(())
        } else {
            Err(Link::Unavailable(ENDED.into()))
        }
    };
    let described = consumer.describe_connection().await;
    let answered = !matches!(described, Ok(None));
    if answered {
        still(cut_off(&described))?;
    }
    let description = match &described {
        Ok(None) => Description::NoSuchCheck,
        Ok(Some(facts)) if facts.check_incomplete() && facts.operator_app().is_none() => {
            Description::Unfinished
        }
        Ok(Some(facts)) => Description::Described {
            operator_app: facts.operator_app(),
            dev_build: facts.dev_build(),
        },
        Err(CallError::Module(_)) => Description::Refused,
        Err(error) if error.not_sent_cause() == Some(NotSentCause::InvalidResponse) => {
            Description::Unreadable
        }
        Err(error) => return Err(not_accepted(error)),
    };
    let launch = if description.leads_to_launch_check(platform) {
        let launch = consumer.app_launch_check().await;
        still(cut_off(&launch))?;
        Some(launch)
    } else {
        None
    };
    let trust = match &described {
        Ok(Some(facts)) if description.leads_to_trust_check(platform) => {
            let offer = consumer.app_trust_connection().await;
            still(cut_off(&offer))?;
            offer.ok().flatten().filter(|offer| offers(offer, facts))
        }
        _ => None,
    };
    let report = Report {
        description,
        can_ask: trust.is_some(),
        launch_check: match &launch {
            None => LaunchCheck::NotAsked,
            Some(Ok(None)) => LaunchCheck::Absent,
            Some(Ok(Some(check))) => LaunchCheck::Reason(&check.reason),
            Some(Err(CallError::Module(_))) => LaunchCheck::Refused,
            Some(Err(_)) => LaunchCheck::Failed,
        },
        pid: std::process::id(),
        platform,
    };
    let unrecognised = report.opened_unrecognised();
    let verdict = report.verdict();
    let checked = Checked {
        recognised: verdict == Verdict::Open && unrecognised.is_none(),
        unrecognised,
        answered,
        settled: !matches!(description, Description::Unreadable)
            && !matches!(report.launch_check, LaunchCheck::Failed),
        finished: !matches!(description, Description::Unfinished),
    };
    Ok(Asked {
        verdict,
        checked,
        trust,
    })
}

/// Whether trust in the build that `facts` report can be asked for over
/// `connection`. The client describes the connection once more for this, and
/// sends the hash it was told then, so both answers have to be the same.
fn offers(connection: &AppTrustConnection, facts: &ConnectionFacts) -> bool {
    connection.offers_app_trust() && connection.facts() == facts
}

/// A new connection can have a different answer. A drop cancels this check,
/// even if the client notices it before the caller does.
async fn asked_again(consumer: &SubcConsumer, platform: Platform, epoch: u64) -> Option<Asked> {
    for asked in 1..=ASKED_AT_MOST {
        let same = |cut_off: bool| !cut_off && consumer.current_epoch() == epoch;
        match ask(consumer, platform, same).await {
            Ok(answer) if !answer.checked.finished || answer.checked.settled => {
                return Some(answer);
            }
            _ if !same(false) => return None,
            _ => {}
        }
        if asked < ASKED_AT_MOST {
            tokio::time::sleep(ASK_AGAIN).await;
        }
    }
    alfonso_core::log_line!(
        "Subconscious came back, and whether it still recognises this copy couldn't be learned"
    );
    None
}

/// On Windows and Linux an unfinished check can still identify this process
/// after the workspace opens. Don't mistake the end of the startup wait for
/// a decision to skip recognition on all later connections.
pub(super) struct Again {
    platform: Platform,
    slot: Arc<Slot>,
    unfinished: bool,
}

impl Again {
    pub(super) fn of(first: &Checked, platform: Platform, slot: &Arc<Slot>) -> Option<Self> {
        (platform == Platform::WindowsOrLinux && (first.recognised || !first.finished)).then(|| {
            Self {
                platform,
                slot: slot.clone(),
                unfinished: !first.finished,
            }
        })
    }

    /// The connection dropped or came back. From the drop on, messages wait
    /// until [`Self::may_follow`] has answered: the client can be connected again
    /// before anything here hears of it.
    pub(super) fn changed(&self) {
        self.slot.asking.store(true, Ordering::Release);
    }

    /// Only a definite refusal stops the catalog. A short drop or an
    /// inconclusive check must not strand the app without a catalog.
    pub(super) async fn may_follow(
        &mut self,
        consumer: &SubcConsumer,
        out: &Out,
        epoch: u64,
    ) -> bool {
        if self.slot.refused.load(Ordering::Acquire) {
            return false;
        }
        let answer = asked_again(consumer, self.platform, epoch).await;
        self.unfinished = answer.as_ref().is_some_and(|a| !a.checked.finished);
        self.report(out, answer.as_ref(), true)
    }

    /// Finish an outstanding check alongside the catalog watch. A drop cancels
    /// both. Once there is a definite answer only another connection can change it.
    pub(super) async fn finish(&self, consumer: &SubcConsumer, out: &Out, epoch: u64) -> bool {
        if !self.unfinished {
            return true;
        }
        let same = |cut_off: bool| !cut_off && consumer.current_epoch() == epoch;
        let mut pause = Duration::from_secs(3);
        loop {
            tokio::time::sleep(pause).await;
            if !same(false) {
                return false;
            }
            match ask_once(consumer, self.platform, &same).await {
                Ok(answer) if answer.checked.finished && answer.checked.settled => {
                    return self.report(out, Some(&answer), false);
                }
                _ => pause = (pause * 2).min(Duration::from_secs(60)),
            }
        }
    }

    fn report(&self, out: &Out, answer: Option<&Asked>, resumed: bool) -> bool {
        let refused = answer.is_some_and(|a| a.verdict == Verdict::Recovery(Recovery::Installed));
        let recognised = answer.is_some_and(|a| a.checked.recognised);
        if refused {
            alfonso_core::log_line!(
                "CortexKit restarted and no longer recognises this copy of Alfonso"
            );
            self.slot.refused.store(true, Ordering::Release);
        }
        self.slot.asking.store(false, Ordering::Release);
        out.change(move |data| {
            if refused {
                data.apply_link_answer(Link::Recovery(Recovery::Installed));
            } else {
                data.recognised |= recognised;
                if resumed {
                    messages_go(data);
                }
            }
        });
        !refused
    }
}

/// Room posts and chat messages waiting for the link go now, not at their
/// next try.
fn messages_go(data: &mut Data) {
    crate::panes::room_posts::waiting::try_waiting_now(data);
    crate::state::chat_unsent::try_waiting_now(data);
}

/// The failed try of a connection that couldn't be made or described.
pub(super) fn not_accepted(error: &dyn std::fmt::Display) -> Link {
    Link::Unavailable(format!("CortexKit did not accept the connection: {error}."))
}

/// Reads that failed over the last connection go over this one at once
/// rather than after their pause.
fn reads_go_again(data: &mut Data) {
    Shown::quiet(&mut data.genomes).link_changed();
    super::backup::link_changed(data);
    super::archive_fleet::link_changed(data);
    super::magic_context::link_changed(data);
    super::projects::link_changed(data);
}

/// The connection dropped or came back, and messages that waited for it go.
pub(crate) fn connection_changed(data: &mut Data, state: ConnectionState) {
    changed(data, state, false);
}

/// The connection dropped or came back. With `asks`, a return is asked first
/// whether this copy is still recognised, and waiting messages go only then.
pub(super) fn changed(data: &mut Data, state: ConnectionState, asks: bool) {
    // Each read of an open call belongs to the link it went
    // over; this computer's address stays the same across a reconnect.
    data.call_link.relink();
    data.stop_media_approvals(None);
    super::approval_key::operator_local::clear(data);
    super::settings_reads::eligibility::catalog_suspended(data);
    Shown::apply(&mut data.module_names, ModuleNames::forget_providers);
    super::module_catalog::approval_connection_changed(
        data,
        match state {
            ConnectionState::Dropped => None,
            ConnectionState::Restored { epoch } => Some(epoch),
        },
    );
    let epoch = match state {
        ConnectionState::Dropped => 0,
        ConnectionState::Restored { epoch } => epoch,
    };
    let lost = match state {
        // A drop reports a lost connection even if its first epoch wasn't reported.
        ConnectionState::Dropped => data.sign_ins_transport_epoch != Some(0),
        ConnectionState::Restored { .. } => data
            .sign_ins_transport_epoch
            .is_some_and(|previous| previous != 0 && previous != epoch),
    };
    if lost {
        data.approval_keys.abort_local_grant_list();
        Shown::quiet(&mut data.approvals).retire_grant_route(None);
    }
    // Private persona reviews and confirmations rest on reads made over one
    // connection: a loss or a replacement retires them, even when the
    // link's label never changed.
    super::persona_list::connection_changed(
        data,
        lost,
        matches!(state, ConnectionState::Restored { .. }),
    );
    data.sign_ins_transport_epoch = Some(epoch);
    super::settings_reads::connection_changed(data, &state);
    super::permission_reads::connection_changed(data, &state);
    // The GitHub choice reads this computer's vault over this connection.
    super::project_folders::connection_changed(data);
    super::harness_programs::connection_changed(data);
    super::import049::connection_changed(data, matches!(state, ConnectionState::Restored { .. }));
    // Neither the last registration status nor a confirmation that was
    // requested over the old connection applies to its replacement.
    data.approval_keys.connection_changed();
    // A temporary preview an approval card opened over the old connection
    // is let go; the card opens it afresh over the new one.
    Shown::apply(&mut data.preview_link, |count| {
        *count += 1;
        true
    });
    super::spending_reads::media_check::connection_changed(data);
    let restored = matches!(state, ConnectionState::Restored { .. });
    Shown::apply(&mut data.stored_steps, |history| {
        history.connection_changed(restored)
    });
    if restored {
        reads_go_again(data);
        data.reset_chat_refusals();
        if !asks {
            messages_go(data);
        }
    }
    Shown::apply(&mut data.health, |held| {
        let changed = held.apply_connection_state(state);
        held.settle(crate::state::now_ms()) || changed
    });
}

impl Data {
    pub(crate) fn set_trying_link(&mut self, trying: bool) {
        Shown::apply(&mut self.trying_link, |held| {
            if *held == trying {
                return false;
            }
            *held = trying;
            true
        });
    }

    pub(crate) fn apply_link_answer(&mut self, answer: Link) {
        Shown::apply(&mut self.link, |held| {
            if *held == answer {
                return false;
            }
            *held = answer;
            true
        });
        self.set_trying_link(false);
    }

    /// Shows how the try numbered `attempt` ended. The number changes with
    /// every answer, also when the answer is equal to the one before it.
    fn apply_try_answer(&mut self, attempt: u64, answer: Link) {
        Shown::apply(&mut self.link_try, |held| {
            held.replace(attempt) != Some(attempt)
        });
        Shown::apply(&mut self.trust, |held| held.checked(&answer));
        self.apply_link_answer(answer);
    }

    /// The request to trust this build ended.
    fn trust_ended(&mut self, outcome: Outcome) {
        Shown::apply(&mut self.trust, |held| held.ended(outcome));
    }
}

/// The try and the wait between tries; tests can supply both without a daemon
/// or a wall clock.
pub(super) struct Calls {
    attempt: Box<dyn Fn() -> Task<Link> + Send + Sync>,
    pause: Box<dyn Fn(Duration, RetryTask) + Send + Sync>,
}

impl Calls {
    pub(super) fn new<A>(
        attempt: impl Fn() -> A + Send + Sync + 'static,
        pause: impl Fn(Duration, RetryTask) + Send + Sync + 'static,
    ) -> Self
    where
        A: Future<Output = Link> + Send + 'static,
    {
        Self {
            attempt: Box::new(move || Box::pin(attempt())),
            pause: Box::new(pause),
        }
    }
}

struct Status {
    retry: Reconnect,
    link: Link,
    /// Set while a [`Hold`] keeps every try from starting.
    held: Option<Held>,
}

#[derive(Default)]
struct Held {
    /// The failed try whose timer came due meanwhile. A timer fires only
    /// once, so its try would otherwise never start.
    due: Option<u64>,
}

struct Shared {
    status: Mutex<Status>,
    runtime: Handle,
    out: Out,
    calls: Calls,
}

#[derive(Clone)]
pub(super) struct Driver(Arc<Shared>);

/// Keeps every try from starting, by a timer or by a press, until it is
/// dropped. If the timer for the next try came due meanwhile, that try starts
/// then. A timer still waiting keeps its time, and the pauses between tries
/// stay as they were.
///
/// It is for a press that closes Alfonso to open another copy, which no new
/// answer may overtake, and for one that asks to have this build trusted, whose
/// connection a new try would close. Whatever ends such a press drops the hold,
/// and one that does close Alfonso keeps it until the process ends.
pub(crate) struct Hold(Option<Driver>);

impl Hold {
    /// Ends the hold and tells the window of `change`, in one step: a press
    /// made on what the change shows finds this hold gone already.
    fn end_with(mut self, change: impl FnOnce(&mut Data) + Send + 'static) {
        self.end(|out| {
            out.change(change);
        });
    }

    fn end(&mut self, tell: impl FnOnce(&Out)) {
        let Some(driver) = self.0.take() else { return };
        let due = {
            let mut status = driver.0.status.lock().unwrap();
            tell(&driver.0.out);
            status.held.take().and_then(|held| held.due)
        };
        if let Some(timer) = due {
            driver.start(Some(timer));
        }
    }
}

impl Drop for Hold {
    fn drop(&mut self) {
        self.end(|_| {});
    }
}

impl Driver {
    pub(super) fn new(runtime: Handle, out: Out, calls: Calls) -> Self {
        Self(Arc::new(Shared {
            status: Mutex::new(Status {
                retry: Reconnect::default(),
                link: Link::Connecting,
                held: None,
            }),
            runtime,
            out,
            calls,
        }))
    }

    /// A timer may start a try only if it still belongs to the last one.
    /// Checking and starting under the same lock also orders keyboard or
    /// pointer presses that arrive at the same time as a timer.
    pub(super) fn start(&self, timer: Option<u64>) -> bool {
        let shared = &self.0;
        let attempt = {
            let mut status = shared.status.lock().unwrap();
            let Status { retry, link, held } = &mut *status;
            if timer.is_some_and(|timer| !retry.timer_is_current(timer)) {
                return false;
            }
            if let Some(held) = held {
                if timer.is_some() {
                    held.due = timer;
                }
                return false;
            }
            let Some(attempt) = retry.start(link) else {
                return false;
            };
            if matches!(link, Link::Unavailable(_) | Link::Recovery(_)) {
                shared.out.change(|data| data.set_trying_link(true));
            }
            attempt
        };
        let driver = self.clone();
        let call = (shared.calls.attempt)();
        shared.runtime.spawn(async move {
            if let Some(wait) = driver.complete(attempt, call.await) {
                let retry = driver.clone();
                (driver.0.calls.pause)(
                    wait,
                    Box::new(move || {
                        retry.start(Some(attempt));
                    }),
                );
            }
        });
        true
    }

    /// Holds off every try, provided the one numbered `shown` is still the
    /// newest and has ended. The window can be behind: a timer may have
    /// started another try, which may even have ended with an equal answer,
    /// before the window heard of it, and then this gives none. It also gives
    /// none while another hold lasts. A try starts and ends under the same
    /// lock, so none can do either between the comparison and the hold.
    pub(super) fn hold(&self, shown: u64) -> Option<Hold> {
        let mut status = self.0.status.lock().unwrap();
        let Status { retry, held, .. } = &mut *status;
        if held.is_some() || retry.trying() || !retry.is_current(shown) {
            return None;
        }
        *held = Some(Held::default());
        Some(Hold(Some(self.clone())))
    }

    fn complete(&self, attempt: u64, answer: Link) -> Option<Duration> {
        let shared = &self.0;
        let mut status = shared.status.lock().unwrap();
        let wait = status.retry.finished(!answer.is_connected());
        status.link = answer.clone();
        // Keep publication and the retry state ordered: the window must not
        // receive an old failure after it has started the next try.
        shared
            .out
            .change(move |data| data.apply_try_answer(attempt, answer))
            .then_some(wait)
            .flatten()
    }
}

#[cfg(tests_in = "source")]
#[cfg(test)]
mod tests {
    use super::testing::LinkControl;
    use super::*;
    use crate::chat::files::Files;
    use crate::source::Live;
    use alfonso_core::wire::recognition::Recovery;

    /// What every try here is answered with: Subconscious runs, but the
    /// workspace can't open.
    const PAGE: Link = Link::Recovery(Recovery::Installed);

    /// A window and its tries, which the test answers and whose timers it
    /// ends. The window learns of nothing until [`Window::take`].
    struct Window {
        live: Live,
        control: LinkControl,
        data: Data,
        files: Shown<Files>,
    }

    impl Window {
        fn new() -> Self {
            let (live, control) = LinkControl::start();
            Self {
                live,
                control,
                data: Data::new(Link::Connecting),
                files: Shown::default(),
            }
        }

        fn take(&mut self) {
            self.live.take(&mut self.data, &mut self.files);
        }

        /// Answers the one try that is out, and gives what ends the pause of
        /// `seconds` that follows it.
        fn answer(&self, seconds: u64) -> impl FnOnce() + use<> {
            let attempt = self.control.attempt();
            self.control.assert_no_attempt();
            attempt.send(PAGE).unwrap();
            let timer = self.control.timer(seconds);
            self.control.assert_no_timer();
            timer
        }

        /// The number of the try shown, and whether a newer one is under way.
        fn shows(&mut self) -> (Option<u64>, bool) {
            self.take();
            (*self.data.link_try, *self.data.trying_link)
        }
    }

    #[test]
    fn each_try_over_a_page_is_marked_and_equal_answers_show_their_own_numbers() {
        let mut window = Window::new();
        assert_eq!(window.shows(), (None, false), "nothing has answered");
        let timer = window.answer(1);
        assert_eq!(window.shows(), (Some(1), false));
        assert_eq!(*window.data.link, PAGE);
        let page = Shown::version(&window.data.link);

        timer();
        assert_eq!(window.shows(), (Some(1), true), "a try by the timer");
        let _ = window.answer(2);
        assert_eq!(window.shows(), (Some(2), false));

        assert!(window.live.connect_now());
        assert_eq!(window.shows(), (Some(2), true), "a try by a press");
        let _ = window.answer(3);
        assert_eq!(window.shows(), (Some(3), false));
        assert_eq!(*window.data.link, PAGE);
        assert_eq!(Shown::version(&window.data.link), page, "equal answers");
    }

    #[test]
    fn only_the_newest_try_can_be_held_and_only_once_it_has_ended() {
        let mut window = Window::new();
        assert!(window.live.hold_tries(1).is_none(), "the first try is out");
        let timer = window.answer(1);
        assert_eq!(window.shows(), (Some(1), false));

        // The window hears of neither the next try nor its equal answer.
        timer();
        assert!(window.live.hold_tries(1).is_none(), "the next try is out");
        let timer = window.answer(2);
        assert!(window.live.hold_tries(1).is_none(), "the next try ended");
        assert_eq!(window.shows(), (Some(2), false));

        let hold = window.live.hold_tries(2);
        assert!(hold.is_some());
        assert!(window.live.hold_tries(2).is_none(), "held already");
        assert!(
            !window.live.connect_now(),
            "the refused hold ended the other"
        );
        window.control.assert_no_attempt();
        assert_eq!(window.shows(), (Some(2), false));

        drop(hold);
        assert!(window.live.connect_now());
        let _ = window.answer(3);
        timer();
        window.control.assert_no_attempt();
        assert!(window.live.hold_tries(3).is_some());
    }

    #[test]
    fn a_timer_due_during_a_hold_starts_its_try_once_when_the_hold_ends() {
        let mut window = Window::new();
        let timer = window.answer(1);
        let hold = window.live.hold_tries(1).unwrap();
        timer();
        assert!(!window.live.connect_now());
        window.control.assert_no_attempt();
        assert_eq!(window.shows(), (Some(1), false), "no try is under way");

        drop(hold);
        assert_eq!(window.shows(), (Some(1), true));
        // It is the only try, and the pauses after it go on from the first.
        window.answer(2)();
        window.answer(3)();
        let _ = window.answer(5);
    }

    #[test]
    fn a_timer_not_due_when_a_hold_ends_keeps_its_time() {
        let mut window = Window::new();
        let replaced = window.answer(1);
        assert!(window.live.connect_now());
        let timer = window.answer(2);
        assert_eq!(window.shows(), (Some(2), false));

        let hold = window.live.hold_tries(2).unwrap();
        // A newer try took this one's place, so the hold keeps no try for it.
        replaced();
        drop(hold);
        window.control.assert_no_attempt();
        window.control.assert_no_timer();
        assert_eq!(window.shows(), (Some(2), false));

        timer();
        let _ = window.answer(3);
        assert_eq!(window.shows(), (Some(3), false));
    }

    #[test]
    fn local_grant_marker_changes_at_each_reported_connection_loss() {
        let mut data = Data::new(Link::Connecting);
        let marker = |data: &Data| data.approvals.grant_visit_marker(None, "waiting");
        let version = Shown::version(&data.approvals);
        let waiting = marker(&data);
        connection_changed(&mut data, ConnectionState::Restored { epoch: 1 });
        assert!(marker(&data) == waiting, "the first epoch is not a loss");

        // All reports arrive before the approval poll can verify any grant.
        for epoch in [2, 3] {
            let before = marker(&data);
            connection_changed(&mut data, ConnectionState::Dropped);
            let dropped = marker(&data);
            assert!(dropped != before, "a drop retires even a waiting opening");
            connection_changed(&mut data, ConnectionState::Dropped);
            assert!(marker(&data) == dropped, "a repeated drop is not a loss");
            connection_changed(&mut data, ConnectionState::Restored { epoch });
            assert!(marker(&data) == dropped, "the return is not another loss");
        }

        let before = marker(&data);
        connection_changed(&mut data, ConnectionState::Restored { epoch: 3 });
        assert!(marker(&data) == before, "the epoch stayed the same");
        connection_changed(&mut data, ConnectionState::Restored { epoch: 4 });
        assert!(
            marker(&data) != before,
            "a replacement retires without a drop"
        );
        assert_eq!(Shown::version(&data.approvals), version);
    }

    #[test]
    fn losing_the_link_keeps_names_but_not_routing_identity() {
        let mut data = Data::new(Link::Connecting);
        let names = |id: &str| {
            let catalog = serde_json::from_value(serde_json::json!({
                "generation": 1,
                "modules": [{
                    "module_id":id, "nonce_verified":true, "ready":true,
                    "display_name":"AI Model Routing", "roles":[], "control_ops":[],
                    "capabilities":{"provides":["routing/v1"],"requires":[],"must_never_reach":[]}
                }]
            }))
            .unwrap();
            ModuleNames::from_catalog(&catalog)
        };
        data.apply_module_names(names("one"));
        assert_eq!(data.module_names.routing(), Some("one"));
        connection_changed(&mut data, ConnectionState::Dropped);
        assert_eq!(data.module_names.name("one"), "AI Model Routing");
        assert_eq!(data.module_names.routing(), None);
        connection_changed(&mut data, ConnectionState::Restored { epoch: 2 });
        let before = Shown::version(&data.module_names);
        data.restored_catalog(1, names("one"), true);
        assert_eq!(Shown::version(&data.module_names), before);
        assert_eq!(data.module_names.routing(), None);
        assert_eq!(*data.app_confirm_advertised, None);
        data.restored_catalog(2, names("two"), false);
        assert_eq!(data.module_names.routing(), Some("two"));
        assert_eq!(*data.app_confirm_advertised, Some(false));
        let after = Shown::version(&data.module_names);
        assert_ne!(before, after);
        data.restored_catalog(2, names("two"), false);
        assert_eq!(Shown::version(&data.module_names), after);
    }

    #[test]
    fn link_arrivals_write_only_the_link_or_trying_flag_that_changed() {
        let mut data = Data::new(Link::Connecting);
        let refused = || Link::Unavailable("CortexKit is not running.".into());
        let version = |data: &Data| {
            (
                Shown::version(&data.link),
                Shown::version(&data.trying_link),
            )
        };
        let before = version(&data);
        data.apply_link_answer(refused());
        let refused_version = version(&data);
        assert_ne!(before.0, refused_version.0);
        assert_eq!(before.1, refused_version.1);
        data.apply_link_answer(refused());
        assert_eq!(version(&data), refused_version);

        data.set_trying_link(true);
        let trying = version(&data);
        assert_eq!(trying.0, refused_version.0);
        assert_ne!(trying.1, refused_version.1);
        data.set_trying_link(true);
        assert_eq!(version(&data), trying);
        data.apply_link_answer(refused());
        assert_eq!(version(&data).0, trying.0, "same refusal");
        assert_ne!(version(&data).1, trying.1, "stop showing the pending retry");

        let ready = Link::Connected {
            modules: 5,
            ready: 4,
        };
        data.apply_link_answer(ready.clone());
        assert_ne!(version(&data).0, trying.0);
        let recovered = version(&data);
        data.apply_link_answer(ready);
        assert_eq!(version(&data), recovered);
    }
}

#[cfg(test)]
pub(crate) mod testing {
    use super::*;
    use crate::source::Live;
    use std::sync::mpsc::{Receiver, channel};
    use tokio::sync::oneshot;

    const TIMEOUT: Duration = Duration::from_secs(5);

    pub(crate) struct LinkControl {
        attempts: Receiver<oneshot::Sender<Link>>,
        timers: Receiver<(Duration, RetryTask)>,
        wakes: Receiver<()>,
    }

    impl LinkControl {
        pub(crate) fn start() -> (Live, Self) {
            let (dialed, attempts) = channel();
            let (schedule, timers) = channel();
            let (wake, wakes) = channel();
            let waker = Arc::new(move || {
                let _ = wake.send(());
            });
            let live = Live::start_with(
                waker,
                crate::source::approval_key::operator_local::Readiness::for_run(true),
                |_, _| {
                    Calls::new(
                        move || {
                            let (send, answer) = oneshot::channel();
                            dialed.send(send).unwrap();
                            async move { answer.await.unwrap_or(Link::Connecting) }
                        },
                        move |after, fire| {
                            let _ = schedule.send((after, fire));
                        },
                    )
                },
            );
            (
                live,
                Self {
                    attempts,
                    timers,
                    wakes,
                },
            )
        }

        pub(crate) fn attempt(&self) -> oneshot::Sender<Link> {
            self.attempts
                .recv_timeout(TIMEOUT)
                .expect("a try should have started")
        }

        pub(crate) fn assert_no_attempt(&self) {
            assert!(self.attempts.try_recv().is_err(), "an extra try started");
        }

        pub(crate) fn timer(&self, seconds: u64) -> impl FnOnce() + use<> {
            let (after, fire) = self
                .timers
                .recv_timeout(TIMEOUT)
                .expect("a retry should have been scheduled");
            assert_eq!(after, Duration::from_secs(seconds));
            fire
        }

        pub(crate) fn assert_no_timer(&self) {
            assert!(self.timers.try_recv().is_err(), "an extra pause began");
        }

        pub(crate) fn drain_wakes(&self) -> usize {
            self.wakes.try_iter().count()
        }

        pub(crate) fn wait_for_wake(&self) {
            self.wakes
                .recv_timeout(TIMEOUT)
                .expect("the window should wake on a link change");
        }
    }
}

/// The check of a new connection, and what a drop does to it, with the app's
/// real client on a private socket that a stand-in for Subconscious serves.
#[cfg(tests_in = "source")]
#[cfg(test)]
mod check_tests {
    use super::*;
    use crate::chat::files::Files;
    use crate::source::{Live, connect};
    use alfonso_core::log;
    use alfonso_core::wire::{outbox, recognition::Recovery, rooms, unsent};
    use serde_json::{Value, json};
    use std::collections::VecDeque;
    use std::path::{Path, PathBuf};
    use std::sync::MutexGuard;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::mpsc::{Receiver, channel};
    use std::time::Instant;
    use subc_client_rs::{ConsumerError, ConsumerOptions, DEFAULT_CALL_TIMEOUT};
    use subc_protocol::{ErrorBody, Flags, Frame, FrameType, Priority};
    use subc_transport::{
        authenticate_server,
        connection_file::{ConnectionInfo, Endpoint, LocalEndpoint, SCHEMA_VERSION},
        read_frame, write_atomic_with_local_endpoint, write_frame,
    };
    use tokio::io::{AsyncRead, AsyncWrite, AsyncWriteExt};
    use tokio::runtime::{Builder, Runtime};
    use tokio::sync::watch;

    mod refused;
    mod reopen;
    mod trust;

    /// How long a test waits for something that should happen at once.
    const LIMIT: Duration = Duration::from_secs(20);
    /// What a check asks about a build nobody trusted yet: the client describes
    /// the connection once more to say whether trust can be asked for over it.
    const TRUST_CHECK: [&str; 3] = [DESCRIBE, DESCRIBE, SERVICE];
    /// How long a call may take in a test whose daemon never answers one.
    const SHORT: Duration = Duration::from_secs(1);
    const KEY: [u8; 32] = [31; 32];
    const DAEMON: [u8; 16] = [37; 16];
    const VERSION: &str = "0.52.0";

    const DESCRIBE: &str = "connection.describe";
    const LAUNCH: &str = "app.trusted";
    const CATALOG: &str = "catalog.list";
    const CHAT_SEND: &str = "session.enqueue_user_message";
    const ROOM_POST: &str = "rooms.post";
    const OPEN: &str = "app.open";
    const SERVICE: &str = "server.describe";
    const TRUST: &str = "app.trust";
    const ROOM: &str = "rm_waiting";

    /// Hash and words that must never reach the log.
    const HASH: &str = "0123456789abcdef0123456789abcdef01234567";
    const RAW: &str = "the daemon's own words";

    #[derive(Clone, Debug)]
    enum Reply {
        Body(Value),
        Refuse(&'static str),
        /// A refusal with everything in it.
        Error(Value),
        Never,
    }

    /// Where the daemon ends its connection, once.
    #[derive(Clone, Copy, Debug)]
    enum Cut {
        /// On this request, unanswered.
        At(&'static str),
        /// Right after its answer to this request.
        After(&'static str),
    }

    struct Script {
        /// Its first descriptions of a connection, each given once, before it
        /// gives `describe` every time.
        at_first: VecDeque<Reply>,
        describe: Reply,
        launch: Reply,
        catalog: Reply,
        open: Reply,
        /// What it says of itself.
        service: Reply,
        /// The refusal of a route to the module it is given, if it refuses it.
        refuse_route: fn(&str) -> Option<Value>,
        /// Runs as a request to open the installed copy comes in.
        on_open: Option<Arc<dyn Fn() + Send + Sync>>,
        cut: Option<Cut>,
        /// Whether it takes connections again once it has cut one.
        returns: bool,
    }

    impl Script {
        fn new(describe: Reply, launch: Reply) -> Self {
            Self {
                at_first: VecDeque::new(),
                describe,
                launch,
                catalog: Reply::Body(json!({
                    "op": CATALOG, "generation": 1, "subc_ops": [], "modules": [{
                        "module_id": "northstar", "ready": true, "roles": [], "control_ops": []
                    }]
                })),
                open: Reply::Body(json!({"op": OPEN, "status": "launched", "pid": 4242})),
                service: Reply::Refuse("not_served"),
                refuse_route: |_| None,
                on_open: None,
                cut: None,
                returns: true,
            }
        }
    }

    type Writer = Arc<tokio::sync::Mutex<Box<dyn AsyncWrite + Send + Unpin>>>;

    #[derive(Default)]
    struct Connection {
        asked: Vec<Value>,
        over: bool,
        /// A request for trust, which waits until the test answers it.
        trust: Option<(Writer, Frame)>,
    }

    struct Held {
        script: Script,
        /// Every connection a client completed, oldest first.
        connections: Vec<Connection>,
    }

    impl Held {
        /// What each connection was asked, by operation.
        fn asked(&self) -> Vec<Vec<&str>> {
            self.connections
                .iter()
                .map(|connection| connection.asked.iter().map(operation).collect())
                .collect()
        }

        fn requests(&self, op: &str) -> Vec<&Value> {
            self.connections
                .iter()
                .flat_map(|connection| &connection.asked)
                .filter(|body| operation(body) == op)
                .collect()
        }
    }

    fn operation(body: &Value) -> &str {
        body["op"]
            .as_str()
            .or_else(|| body["method"].as_str())
            .unwrap_or_default()
    }

    struct Daemon {
        runtime: Runtime,
        held: Arc<Mutex<Held>>,
        ends: watch::Sender<()>,
        folder: PathBuf,
    }

    impl Drop for Daemon {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.folder);
        }
    }

    /// A folder only this user can open, which the client asks of the one
    /// that holds a connection file. The path is short and relative because
    /// a Unix socket's path has a small limit.
    fn private_folder() -> PathBuf {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let parent = Path::new("target/scratch");
        std::fs::create_dir_all(parent).unwrap();
        loop {
            let id = NEXT.fetch_add(1, Ordering::Relaxed);
            let folder = parent.join(format!("check-{}-{id}", std::process::id()));
            match subc_os::create_private_directory_exclusive(&folder) {
                Ok(()) => return folder,
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(error) => panic!("create a private folder: {error}"),
            }
        }
    }

    #[cfg(unix)]
    mod local {
        use super::{LocalEndpoint, Path};
        use tokio::net::{UnixListener, UnixStream};

        pub(super) struct Listener(UnixListener);

        impl Listener {
            pub(super) fn bind(folder: &Path) -> (Self, LocalEndpoint) {
                let path = folder.join("s");
                let listener = UnixListener::bind(&path).unwrap();
                (Self(listener), LocalEndpoint::Unix { path })
            }

            pub(super) async fn accept(&mut self) -> UnixStream {
                self.0.accept().await.unwrap().0
            }
        }
    }

    #[cfg(windows)]
    mod local {
        use super::{LocalEndpoint, Path};
        use tokio::net::windows::named_pipe::{NamedPipeServer, ServerOptions};

        pub(super) struct Listener {
            name: String,
            next: NamedPipeServer,
        }

        impl Listener {
            pub(super) fn bind(_: &Path) -> (Self, LocalEndpoint) {
                let (_, id) = alfonso_core::wire::attempt();
                let name = format!(r"\\.\pipe\alfonso-test-check-{id}");
                let next = ServerOptions::new()
                    .first_pipe_instance(true)
                    .create(&name)
                    .unwrap();
                let endpoint = LocalEndpoint::Pipe { name: name.clone() };
                (Self { name, next }, endpoint)
            }

            pub(super) async fn accept(&mut self) -> NamedPipeServer {
                loop {
                    let taken = self.next.connect().await;
                    let next = ServerOptions::new().create(&self.name).unwrap();
                    let stream = std::mem::replace(&mut self.next, next);
                    // An error means the client disconnected before the server
                    // accepted it, so this waits for the next one.
                    if taken.is_ok() {
                        return stream;
                    }
                }
            }
        }
    }

    impl Daemon {
        fn start(script: Script) -> Self {
            let runtime = Builder::new_multi_thread()
                .worker_threads(1)
                .enable_all()
                .build()
                .unwrap();
            let folder = private_folder();
            let (listener, endpoint) = {
                let _entered = runtime.enter();
                local::Listener::bind(&folder)
            };
            write_atomic_with_local_endpoint(
                folder.join("connection.json"),
                &ConnectionInfo {
                    schema: SCHEMA_VERSION,
                    wire_version: None,
                    endpoints: vec![Endpoint {
                        host: "127.0.0.1".into(),
                        port: 1,
                    }],
                    key: KEY.to_vec(),
                    daemon_id: DAEMON,
                    pid: std::process::id(),
                    daemon_ver: VERSION.into(),
                },
                Some(&endpoint),
            )
            .unwrap();
            let held = Arc::new(Mutex::new(Held {
                script,
                connections: Vec::new(),
            }));
            let (ends, _) = watch::channel(());
            runtime.spawn(listen(listener, held.clone(), ends.clone()));
            Self {
                runtime,
                held,
                ends,
                folder,
            }
        }

        fn file(&self) -> PathBuf {
            self.folder.join("connection.json")
        }

        fn held(&self) -> MutexGuard<'_, Held> {
            self.held.lock().unwrap()
        }

        /// Ends every connection open now.
        fn end_connections(&self) {
            self.ends.send_replace(());
        }

        fn wait_for(&self, what: &str, ready: impl Fn(&Held) -> bool) {
            let until = Instant::now() + LIMIT;
            while !ready(&self.held()) {
                assert!(Instant::now() < until, "{what}: {:?}", self.held().asked());
                std::thread::sleep(Duration::from_millis(1));
            }
        }

        /// Waits until the client has let go of every connection it made.
        fn wait_for_closed(&self) {
            self.wait_for("a connection stayed open", |held| {
                held.connections.iter().all(|connection| connection.over)
            });
        }
    }

    async fn listen(
        mut listener: local::Listener,
        held: Arc<Mutex<Held>>,
        ends: watch::Sender<()>,
    ) {
        let (stop, mut stopped) = watch::channel(());
        loop {
            // Once it stops taking connections, a client's new one waits for
            // its handshake for as long as the listener is held here.
            let stream = tokio::select! {
                biased;
                _ = stopped.changed() => std::future::pending().await,
                stream = listener.accept() => stream,
            };
            tokio::spawn(serve(stream, held.clone(), stop.clone(), ends.subscribe()));
        }
    }

    async fn serve(
        mut stream: impl AsyncRead + AsyncWrite + Send + Unpin + 'static,
        held: Arc<Mutex<Held>>,
        stop: watch::Sender<()>,
        mut ends: watch::Receiver<()>,
    ) {
        if authenticate_server(&mut stream, &KEY, &DAEMON, VERSION, LIMIT)
            .await
            .is_err()
        {
            // The client gave this connection up before it was taken.
            return;
        }
        let this = {
            let mut held = held.lock().unwrap();
            held.connections.push(Connection::default());
            held.connections.len() - 1
        };
        let (mut reader, writer) = tokio::io::split(stream);
        let writer: Writer = Arc::new(tokio::sync::Mutex::new(Box::new(writer)));
        let mut channels: u16 = 6;
        loop {
            let read = tokio::select! {
                read = read_frame(&mut reader) => read,
                _ = ends.changed() => break,
            };
            let Ok(Some(frame)) = read else { break };
            if frame.header.ty != FrameType::Request {
                continue;
            }
            let body: Value = serde_json::from_slice(&frame.body).unwrap_or_default();
            let op = operation(&body).to_owned();
            let module = body["target"]["module_id"].as_str().unwrap_or_default();
            let refused = (held.lock().unwrap().script.refuse_route)(module);
            let (reply, cut, returns, on_open) = {
                let mut held = held.lock().unwrap();
                held.connections[this].asked.push(body);
                if op == TRUST {
                    held.connections[this].trust = Some((writer.clone(), frame.clone()));
                }
                let script = &mut held.script;
                let reply = match op.as_str() {
                    DESCRIBE => {
                        (script.at_first.pop_front()).unwrap_or_else(|| script.describe.clone())
                    }
                    LAUNCH => script.launch.clone(),
                    CATALOG => script.catalog.clone(),
                    OPEN => script.open.clone(),
                    SERVICE => script.service.clone(),
                    "route.open" if let Some(refusal) = refused => Reply::Error(refusal),
                    "route.open" => {
                        channels += 1;
                        Reply::Body(json!({"op": op, "route_channel": channels, "route_epoch": 1}))
                    }
                    CHAT_SEND => Reply::Body(json!({"result": {"ok": true}})),
                    ROOM_POST => Reply::Body(json!({"result": {
                        "roomId": ROOM, "eventId": "event-1", "state": "committed"
                    }})),
                    TRUST => Reply::Never,
                    // A watch stays open and is told nothing.
                    _ if frame.header.flags.is_subscription() => Reply::Never,
                    _ => Reply::Refuse("not_served"),
                };
                let cut = script
                    .cut
                    .take_if(|cut| matches!(cut, Cut::At(at) | Cut::After(at) if *at == op));
                let on_open = script.on_open.clone().filter(|_| op == OPEN);
                (reply, cut, script.returns, on_open)
            };
            if let Some(on_open) = on_open {
                on_open();
            }
            if !matches!(cut, Some(Cut::At(_))) {
                answer(&mut *writer.lock().await, &frame, reply).await;
            }
            if cut.is_some() {
                if !returns {
                    stop.send_replace(());
                }
                break;
            }
        }
        let this = &mut held.lock().unwrap().connections[this];
        this.trust = None;
        this.over = true;
    }

    async fn answer(stream: &mut (impl AsyncWrite + Unpin), request: &Frame, reply: Reply) {
        let (kind, body) = match reply {
            Reply::Body(body) => (FrameType::Response, body),
            Reply::Refuse(code) => (
                FrameType::Error,
                serde_json::to_value(refusal(code)).unwrap(),
            ),
            Reply::Error(body) => (FrameType::Error, body),
            Reply::Never => return,
        };
        let frame = Frame::build_with_version(
            request.header.ver,
            kind,
            Flags::new(false, Priority::Interactive, false),
            request.header.channel,
            request.header.epoch,
            request.header.corr,
            serde_json::to_vec(&body).unwrap(),
        )
        .unwrap();
        // The client may have left since it asked.
        if write_frame(stream, &frame).await.is_ok() {
            let _ = stream.flush().await;
        }
    }

    fn refusal(code: &str) -> ErrorBody {
        ErrorBody::new(code, RAW)
    }

    fn described(member: Value) -> Reply {
        let mut body = json!({"op": DESCRIBE, "local": true});
        body.as_object_mut()
            .unwrap()
            .extend(member.as_object().unwrap().clone());
        Reply::Body(body)
    }

    fn recognised() -> Reply {
        described(json!({"operator_app": {"app": "alfonso-desktop", "pid": std::process::id()}}))
    }

    fn untrusted() -> Reply {
        described(json!({"dev_build": {"status": "untrusted", "cdhash": HASH}}))
    }

    /// A development build with its hash missing, which spoils the answer.
    fn unreadable() -> Reply {
        described(json!({"dev_build": {"status": "untrusted"}}))
    }

    fn neither() -> Reply {
        described(json!({}))
    }

    /// The service is still looking at the program behind the connection.
    fn unfinished() -> Reply {
        Reply::Body(sample("connection-describe-check-incomplete.json"))
    }

    /// One of the service's own samples of these answers.
    fn sample(name: &str) -> Value {
        let file = Path::new("fixtures/app-trust-v1").join(name);
        serde_json::from_slice(&std::fs::read(file).unwrap()).unwrap()
    }

    fn refused() -> Reply {
        Reply::Refuse("not_allowed")
    }

    /// An older Subconscious, which knows no such operation.
    fn unsupported() -> Reply {
        Reply::Refuse("unknown_control_op")
    }

    fn launch(reason: &str) -> Reply {
        Reply::Body(json!({"op": LAUNCH, "entries": [], "launch_check": {
            "reason": reason, "message": RAW
        }}))
    }

    const MAC: Platform = Platform::MacOs;
    const ELSEWHERE: Platform = Platform::WindowsOrLinux;

    /// Each answer to the description that opens the workspace, but for the
    /// one of an older Subconscious, on a system where it does.
    fn opening() -> [(&'static str, Platform, Reply); 7] {
        [
            ("recognised", MAC, recognised()),
            ("neither on macOS", MAC, neither()),
            ("neither elsewhere", ELSEWHERE, neither()),
            ("untrusted elsewhere", ELSEWHERE, untrusted()),
            ("unreadable elsewhere", ELSEWHERE, unreadable()),
            ("refused", MAC, refused()),
            ("never finished", MAC, unfinished()),
        ]
    }

    async fn dial(file: PathBuf, call_timeout: Duration) -> Result<SubcConsumer, ConsumerError> {
        let options = ConsumerOptions {
            handshake_timeout: LIMIT,
            call_timeout,
            restored_debounce: Duration::from_millis(1),
            ..ConsumerOptions::default()
        };
        SubcConsumer::connect_local(&file, options).await
    }

    fn ended() -> Link {
        Link::Unavailable("The connection to CortexKit ended during the check.".into())
    }

    const CONNECTED: Link = Link::Connected {
        modules: 1,
        ready: 1,
    };

    fn waiting_message() -> outbox::SavedMessage {
        serde_json::from_value(json!({
            "id": "message-1", "chat": ["broca", "ses_waiting"], "text": "Still here", "at": 0,
            "state": {"try_later": "there is no link to CortexKit"}, "waits": true
        }))
        .unwrap()
    }

    /// The app's own connection with its real tries, whose pauses the test
    /// ends itself.
    struct Tries {
        live: Live,
        data: Data,
        files: Shown<Files>,
        timers: Receiver<(Duration, RetryTask)>,
        dials: Arc<AtomicUsize>,
    }

    fn live(
        file: PathBuf,
        platform: Platform,
        call_timeout: Duration,
    ) -> (Live, Receiver<(Duration, RetryTask)>, Arc<AtomicUsize>) {
        let (schedule, timers) = channel();
        let dials = Arc::new(AtomicUsize::new(0));
        let dialed = dials.clone();
        let readiness = crate::source::approval_key::operator_local::Readiness::for_run(true);
        let live = Live::start_with(Arc::new(|| {}), readiness, move |out, slot| {
            Calls::new(
                move || {
                    dialed.fetch_add(1, Ordering::SeqCst);
                    let dial = dial(file.clone(), call_timeout);
                    connect(out.clone(), slot.clone(), dial, platform, readiness)
                },
                move |after, fire| {
                    let _ = schedule.send((after, fire));
                },
            )
        });
        (live, timers, dials)
    }

    impl Tries {
        fn start(file: PathBuf, platform: Platform, call_timeout: Duration) -> Self {
            let (live, timers, dials) = live(file, platform, call_timeout);
            let mut data = Data::new(Link::Connecting);
            // Its wait of five seconds starts at the test's zero.
            Shown::quiet(&mut data.outbox).restore_kept(
                "agent-1",
                &[waiting_message()],
                unsent::CLOSED_WHILE_SENDING,
            );
            data.outbox.due_retries_at(0., 0);
            Self {
                live,
                data,
                files: Shown::default(),
                timers,
                dials,
            }
        }

        fn take(&mut self) {
            self.live.take(&mut self.data, &mut self.files);
        }

        fn wait_for(&mut self, what: &str, ready: impl Fn(&Data) -> bool) {
            let until = Instant::now() + LIMIT;
            loop {
                self.take();
                if ready(&self.data) {
                    return;
                }
                assert!(Instant::now() < until, "{what}: {:?}", *self.data.link);
                std::thread::sleep(Duration::from_millis(1));
            }
        }

        /// Waits for the try that is out to fail, and gives the pause before
        /// the next with what ends it. Nothing of the failed try is left.
        #[track_caller]
        fn failed(&mut self) -> (Duration, RetryTask) {
            let until = Instant::now() + LIMIT;
            let timer = loop {
                if let Ok(timer) = self.timers.recv_timeout(Duration::from_millis(5)) {
                    break timer;
                }
                self.take();
                assert!(!self.data.link.is_connected(), "the try gave a link");
                assert!(Instant::now() < until, "the try never ended");
            };
            self.take();
            assert!(self.live.document_consumer().is_none(), "the slot is full");
            // Each change of a followed connection sets this, and so does the
            // follower's first catalog.
            assert_eq!(self.data.sign_ins_transport_epoch, None, "a follower ran");
            let retries = self.data.outbox.due_retries_at(1., 0);
            assert!(retries.due.is_empty(), "a waiting message was woken");
            assert_eq!(retries.next, Some(5.));
            timer
        }

        fn connected(&mut self) {
            self.wait_for("the try should give a link", |data| {
                data.link.is_connected()
            });
            assert_eq!(*self.data.link, CONNECTED);
            assert!(self.live.document_consumer().is_some());
        }

        fn dials(&self) -> usize {
            self.dials.load(Ordering::SeqCst)
        }
    }

    /// Nothing but the check goes out on a connection whose answer is a page:
    /// no catalog read, no route and no call. Each is closed before the next
    /// try starts, and the pauses between tries are those of a daemon that
    /// isn't running.
    #[test]
    fn a_page_closes_its_connection_and_is_tried_again_like_a_daemon_that_is_not_running() {
        let not_running =
            Link::Unavailable("CortexKit isn\u{2019}t running on this computer.".into());
        let folder = private_folder();
        let mut tries = Tries::start(folder.join("connection.json"), MAC, LIMIT);
        let mut pauses = Vec::new();
        for _ in 0..5 {
            let (pause, next) = tries.failed();
            assert_eq!(*tries.data.link, not_running);
            pauses.push(pause);
            next();
        }
        drop(tries);
        let _ = std::fs::remove_dir_all(folder);

        let hash = alfonso_core::wire::recognition::Cdhash::read(HASH).unwrap();
        for (platform, describe, page, asked) in [
            (
                MAC,
                untrusted(),
                Recovery::Untrusted {
                    cdhash: hash,
                    can_ask: false,
                },
                &TRUST_CHECK[..],
            ),
            (
                MAC,
                unreadable(),
                Recovery::Unchecked { cdhash: None },
                &[DESCRIBE][..],
            ),
            (
                ELSEWHERE,
                neither(),
                Recovery::Installed,
                &[DESCRIBE, LAUNCH][..],
            ),
        ] {
            let daemon = Daemon::start(Script::new(describe, launch("ready_release")));
            let mut tries = Tries::start(daemon.file(), platform, DEFAULT_CALL_TIMEOUT);
            for (done, expected) in pauses.iter().enumerate() {
                let (pause, next) = tries.failed();
                assert_eq!(*tries.data.link, Link::Recovery(page.clone()));
                assert_eq!(pause, *expected, "the pause after try {}", done + 1);
                daemon.wait_for_closed();
                assert_eq!(daemon.held().asked(), vec![asked; done + 1]);
                assert_eq!(tries.dials(), done + 1, "a try started by itself");
                next();
            }
        }
    }

    /// The client can drop and reconnect by itself before the check's first
    /// answer. Then no answer counts, whichever it is, except an older
    /// Subconscious's word that it has no such check.
    #[test]
    fn an_answer_from_another_connection_decides_nothing() {
        let client = Runtime::new().unwrap();
        let pages = [
            ("untrusted on macOS", MAC, untrusted()),
            ("unreadable on macOS", MAC, unreadable()),
        ];
        for (name, platform, describe) in opening().into_iter().chain(pages) {
            let daemon = Daemon::start(Script::new(describe, launch("ready_release")));
            let opened = moved_on(&daemon, &client);
            let checked = client.block_on(opened.check(platform, &Slot::default()));
            assert_eq!(checked.err(), Some(ended()), "{name}");
            assert_eq!(daemon.held().asked()[1], [DESCRIBE], "{name}");
        }

        let daemon = Daemon::start(Script::new(unsupported(), Reply::Never));
        let opened = moved_on(&daemon, &client);
        let checked = client.block_on(opened.check(ELSEWHERE, &Slot::default()));
        let (_, checked) = checked.ok().unwrap();
        assert!(!checked.answered);
        assert_eq!(checked.unrecognised, Some("no such check"));
    }

    /// A connection as a try takes it, which has dropped and come back since.
    fn moved_on(daemon: &Daemon, client: &Runtime) -> Opened {
        let consumer = client.block_on(dial(daemon.file(), DEFAULT_CALL_TIMEOUT));
        let opened = Opened::new(consumer.unwrap());
        assert_eq!(opened.epoch, 1);
        daemon.wait_for("the first connection", |held| held.connections.len() == 1);
        daemon.end_connections();
        daemon.wait_for("the client should come back", |held| {
            held.connections.len() == 2 && opened.consumer.current_epoch() == 2
        });
        opened
    }

    /// The client reports a drop only after it has failed the calls the drop
    /// cut off, and a replacement can be in use by then, so each sign of a
    /// changed connection counts without the others.
    #[test]
    fn each_sign_of_a_changed_connection_counts_alone() {
        let client = Runtime::new().unwrap();
        let answered: Result<(), CallError> = Ok(());
        // Stays open, so an empty queue is one nothing was reported to.
        let (_silent, silence) = mpsc::unbounded_channel();

        let daemon = Daemon::start(Script::new(recognised(), Reply::Never));
        let mut replaced = moved_on(&daemon, &client);
        replaced.states = silence;
        assert_eq!(
            replaced.still_the_same(&answered),
            Err(ended()),
            "a new connection whose drop wasn't reported yet"
        );

        // Never taken again, so its number stays the same.
        let mut script = Script::new(Reply::Never, Reply::Never);
        script.cut = Some(Cut::At(DESCRIBE));
        script.returns = false;
        let daemon = Daemon::start(script);
        let consumer = client.block_on(dial(daemon.file(), DEFAULT_CALL_TIMEOUT));
        let mut dropped = Opened::new(consumer.unwrap());
        let cut_off = client.block_on(dropped.consumer.describe_connection());
        assert!(cut_off.is_err());
        let until = Instant::now() + LIMIT;
        while dropped.states.is_empty() {
            assert!(Instant::now() < until, "the drop was never reported");
            std::thread::sleep(Duration::from_millis(1));
        }
        assert_eq!(dropped.consumer.current_epoch(), 1);
        assert_eq!(
            dropped.still_the_same(&answered),
            Err(ended()),
            "a reported drop"
        );
        let (_silent, silence) = mpsc::unbounded_channel();
        dropped.states = silence;
        assert_eq!(dropped.still_the_same(&answered), Ok(()));
        assert_eq!(
            dropped.still_the_same(&cut_off),
            Err(ended()),
            "a read the drop cut off"
        );
    }

    /// A drop and return between any two reads, or during one, ends the try
    /// with its own reason and leaves nothing of it behind. The next try
    /// starts from nothing and connects.
    #[test]
    fn a_drop_between_the_reads_fails_the_try_and_a_later_one_connects() {
        let mut cases = Vec::new();
        for (name, platform, describe) in opening() {
            let mut cuts = vec![Cut::After(DESCRIBE), Cut::At(CATALOG)];
            if name == "neither elsewhere" {
                cuts.extend([Cut::At(LAUNCH), Cut::After(LAUNCH)]);
                // This answer alone would give a page.
                for cut in [Cut::After(DESCRIBE), Cut::At(LAUNCH)] {
                    cases.push(("ready", platform, neither(), launch("ready_release"), cut));
                }
            }
            for cut in cuts {
                let launch = launch("already_running");
                cases.push((name, platform, describe.clone(), launch, cut));
            }
        }
        for (name, platform, describe, launch_check, cut) in cases {
            let mut script = Script::new(describe, launch_check);
            script.cut = Some(cut);
            let daemon = Daemon::start(script);
            let mut tries = Tries::start(daemon.file(), platform, DEFAULT_CALL_TIMEOUT);
            let (pause, next) = tries.failed();
            assert_eq!(*tries.data.link, ended(), "{name}, {cut:?}");
            assert_eq!(pause, Duration::from_secs(1));
            daemon.wait_for_closed();
            for op in daemon.held().asked().concat() {
                assert!([DESCRIBE, LAUNCH, CATALOG].contains(&op), "{name}: {op}");
            }

            let before = daemon.held().connections.len();
            daemon.held().script.launch = launch("already_running");
            next();
            tries.connected();
            assert_eq!(tries.dials(), 2);
            // The client of the try before can come back once more by itself.
            // Nobody asks anything over that connection.
            let held = daemon.held();
            let asked = held.asked();
            let first = asked[before..].iter().find(|asked| !asked.is_empty());
            assert_eq!(first.unwrap()[0], DESCRIBE, "{name}");
        }
    }

    /// The drop is the reason even when the read it broke has words of its
    /// own, whether or not the connection comes back.
    #[test]
    fn a_drop_wins_over_the_failure_of_the_read_it_broke() {
        let mut cases = vec![("description", MAC, recognised(), Cut::At(DESCRIBE))];
        cases.push(("launch check", ELSEWHERE, neither(), Cut::At(LAUNCH)));
        for (name, platform, describe) in opening() {
            cases.push((name, platform, describe, Cut::At(CATALOG)));
        }
        for (name, platform, describe, cut) in cases {
            for returns in [true, false] {
                let mut script = Script::new(describe.clone(), launch("not_trusted"));
                script.catalog = refused();
                script.cut = Some(cut);
                script.returns = returns;
                let daemon = Daemon::start(script);
                let mut tries = Tries::start(daemon.file(), platform, SHORT);
                let (pause, _) = tries.failed();
                assert_eq!(*tries.data.link, ended(), "{name}, returns: {returns}");
                assert_eq!(pause, Duration::from_secs(1));
            }
        }
    }

    #[test]
    fn a_read_that_fails_on_the_same_connection_keeps_its_own_words() {
        let not_listed = Link::Unavailable(format!(
            "CortexKit did not list its modules: {}.",
            CallError::Module(refusal("not_allowed"))
        ));
        let older = ("an older Subconscious", MAC, unsupported());
        for (name, platform, describe) in opening().into_iter().chain([older]) {
            let mut script = Script::new(describe, launch("not_trusted"));
            script.catalog = refused();
            let daemon = Daemon::start(script);
            let mut tries = Tries::start(daemon.file(), platform, DEFAULT_CALL_TIMEOUT);
            for seconds in [1, 2] {
                let (pause, next) = tries.failed();
                assert_eq!(*tries.data.link, not_listed, "{name}");
                assert_eq!(pause, Duration::from_secs(seconds));
                next();
            }
        }

        let daemon = Daemon::start(Script::new(Reply::Never, Reply::Never));
        let mut tries = Tries::start(daemon.file(), MAC, SHORT);
        for seconds in [1, 2] {
            let (pause, next) = tries.failed();
            let Link::Unavailable(reason) = &*tries.data.link else {
                panic!("{:?}", *tries.data.link);
            };
            let error = reason
                .strip_prefix("CortexKit did not accept the connection: ")
                .and_then(|rest| rest.strip_suffix('.'));
            assert!(error.is_some_and(|error| !error.is_empty()), "{reason}");
            assert_eq!(pause, Duration::from_secs(seconds));
            next();
        }
        assert!(daemon.held().requests(CATALOG).is_empty());
    }

    /// An older Subconscious was asked nothing a later connection could
    /// change, so its try goes on over a drop as it did before the check: a
    /// catalog that was read gives a link whose follower hears of the drop,
    /// and one that wasn't read says so in its own words.
    #[test]
    fn a_drop_after_no_such_check_only_matters_if_the_catalog_is_not_read() {
        let mut script = Script::new(unsupported(), Reply::Never);
        script.cut = Some(Cut::At(CATALOG));
        let daemon = Daemon::start(script);
        let mut tries = Tries::start(daemon.file(), ELSEWHERE, DEFAULT_CALL_TIMEOUT);
        tries.connected();
        tries.wait_for("the follower should hear of the return", |data| {
            data.sign_ins_transport_epoch == Some(2)
        });
        {
            let held = daemon.held();
            let asked = held.asked();
            assert_eq!(asked[0], [DESCRIBE, CATALOG]);
            assert_eq!(asked[1][0], CATALOG);
            assert_eq!(held.requests(DESCRIBE).len(), 1);
        }
        assert_eq!(tries.dials(), 1);

        for returns in [true, false] {
            let mut script = Script::new(unsupported(), Reply::Never);
            script.catalog = refused();
            script.cut = Some(Cut::At(CATALOG));
            script.returns = returns;
            let daemon = Daemon::start(script);
            let mut tries = Tries::start(daemon.file(), ELSEWHERE, SHORT);
            let _ = tries.failed();
            let Link::Unavailable(reason) = &*tries.data.link else {
                panic!("{:?}", *tries.data.link);
            };
            assert!(
                reason.starts_with("CortexKit did not list its modules: "),
                "{reason}"
            );
        }
    }

    /// A copy on macOS is known by its signature, which a restart of the
    /// service doesn't change, and one that was never recognised has nothing to
    /// lose. Neither asks again, whatever Subconscious would say by then. A
    /// recognised copy on Windows and Linux does (`reopen::restarted`).
    #[test]
    fn a_link_that_drops_and_returns_is_not_checked_again_where_nothing_is_forgotten() {
        for (platform, describe) in [
            (MAC, recognised()),
            (ELSEWHERE, neither()),
            (ELSEWHERE, unsupported()),
        ] {
            let daemon = Daemon::start(Script::new(describe, launch("not_trusted")));
            let mut tries = Tries::start(daemon.file(), platform, DEFAULT_CALL_TIMEOUT);
            tries.connected();
            tries.wait_for("the first catalog", |data| {
                data.sign_ins_transport_epoch == Some(1)
            });
            daemon.held().script.describe = if platform == MAC {
                untrusted()
            } else {
                neither()
            };
            daemon.held().script.launch = launch("ready_release");
            daemon.end_connections();
            tries.wait_for("the return", |data| {
                data.sign_ins_transport_epoch == Some(2)
            });
            daemon.wait_for("the follower should read the catalog again", |held| {
                held.asked()[1..].concat().contains(&CATALOG)
            });
            tries.take();
            assert_eq!(*tries.data.link, CONNECTED);
            for op in daemon.held().asked()[1..].concat() {
                assert!(![DESCRIBE, LAUNCH].contains(&op), "checked again: {op}");
            }
            assert_eq!(tries.dials(), 1);
            assert!(tries.timers.try_recv().is_err(), "a retry was scheduled");
        }
    }

    /// Only a description that names nothing leads to the launch check, and
    /// only on Windows and Linux. Whatever comes of it, short of a ready
    /// installed copy, the workspace opens.
    #[test]
    fn the_launch_check_is_asked_only_where_it_can_help() {
        let answered = launch("app_not_installed");
        let left_out = Reply::Body(json!({"op": LAUNCH, "entries": []}));
        let mut cases = vec![
            (ELSEWHERE, neither(), answered.clone(), true),
            (ELSEWHERE, neither(), left_out, true),
            (ELSEWHERE, neither(), unsupported(), true),
            (ELSEWHERE, neither(), refused(), true),
            (ELSEWHERE, neither(), Reply::Never, true),
        ];
        for describe in [recognised(), refused(), unsupported()] {
            for platform in [MAC, ELSEWHERE] {
                cases.push((platform, describe.clone(), answered.clone(), false));
            }
        }
        cases.push((MAC, neither(), answered.clone(), false));
        cases.push((ELSEWHERE, untrusted(), answered.clone(), false));
        cases.push((ELSEWHERE, unreadable(), answered, false));
        for (platform, describe, launch, asks) in cases {
            let name = format!("{platform:?}, {describe:?}, {launch:?}");
            let daemon = Daemon::start(Script::new(describe, launch));
            let mut tries = Tries::start(daemon.file(), platform, SHORT);
            tries.connected();
            let held = daemon.held();
            let expected = if asks {
                &[DESCRIBE, LAUNCH, CATALOG][..]
            } else {
                &[DESCRIBE, CATALOG]
            };
            assert_eq!(held.asked()[0][..expected.len()], *expected, "{name}");
            assert_eq!(held.requests(LAUNCH).len(), usize::from(asks), "{name}");
            assert_eq!(held.requests(DESCRIBE).len(), 1, "{name}");
        }
    }

    /// "I am still looking" is neither yes nor no. The same connection is asked
    /// again until the service has made up its mind, and nothing shows and
    /// nothing else is asked meanwhile. That answer alone counts then.
    #[test]
    fn a_service_that_is_still_looking_is_asked_until_it_has_looked() {
        let untrusted_page = Recovery::Untrusted {
            cdhash: alfonso_core::wire::recognition::Cdhash::read(HASH).unwrap(),
            can_ask: false,
        };
        for (name, platform, describe, then, page) in [
            ("recognised", MAC, recognised(), &[CATALOG][..], None),
            ("recognised", ELSEWHERE, recognised(), &[CATALOG], None),
            ("nothing on macOS", MAC, neither(), &[CATALOG], None),
            (
                "untrusted",
                MAC,
                untrusted(),
                &TRUST_CHECK[1..],
                Some(untrusted_page),
            ),
            (
                "nothing elsewhere",
                ELSEWHERE,
                neither(),
                &[LAUNCH],
                Some(Recovery::Installed),
            ),
        ] {
            let mut script = Script::new(describe, launch("ready_release"));
            script.at_first = vec![unfinished(); 3].into();
            let daemon = Daemon::start(script);
            let mut tries = Tries::start(daemon.file(), platform, DEFAULT_CALL_TIMEOUT);
            let until = Instant::now() + LIMIT;
            while *tries.data.link == Link::Connecting {
                assert!(Instant::now() < until, "{name}: no end");
                std::thread::sleep(Duration::from_millis(1));
                tries.take();
            }
            assert_eq!(
                *tries.data.link,
                page.map_or(CONNECTED, Link::Recovery),
                "{name} on {platform:?}"
            );
            let expected = [&[DESCRIBE; 4], then].concat();
            assert_eq!(
                daemon.held().asked()[0][..expected.len()],
                expected,
                "{name}"
            );
            assert_eq!(tries.dials(), 1, "{name}");
        }
    }

    /// A service that never makes up its mind keeps nobody waiting for ever:
    /// the workspace opens, as it does with an older one. An answer that names
    /// this app is enough, whatever the service still looks at.
    #[test]
    fn a_service_that_never_finishes_looking_opens_the_workspace() {
        let named = described(json!({
            "operator_app": {"app": "alfonso-desktop", "pid": std::process::id()},
            "check_incomplete": true,
        }));
        for platform in [MAC, ELSEWHERE] {
            for (describe, times) in [(unfinished(), LOOKED_AT_MOST), (named.clone(), 1)] {
                let daemon = Daemon::start(Script::new(describe, launch("ready_release")));
                let mut tries = Tries::start(daemon.file(), platform, DEFAULT_CALL_TIMEOUT);
                tries.connected();
                let held = daemon.held();
                assert_eq!(held.requests(DESCRIBE).len(), times, "{platform:?}");
                assert!(held.requests(LAUNCH).is_empty(), "{platform:?}");
                assert_eq!(held.asked()[0][times], CATALOG, "{platform:?}");
            }
        }
    }

    #[test]
    fn opening_for_a_copy_not_recognised_writes_one_line_that_names_the_report() {
        let client = Runtime::new().unwrap();
        for (platform, describe, launch, report) in [
            (MAC, recognised(), Reply::Never, None),
            (ELSEWHERE, recognised(), Reply::Never, None),
            (MAC, unsupported(), Reply::Never, Some("no such check")),
            (MAC, refused(), Reply::Never, Some("the check was refused")),
            (MAC, neither(), Reply::Never, Some("not recognised")),
            (
                MAC,
                unfinished(),
                Reply::Never,
                Some("its check of this copy didn't finish"),
            ),
            (
                ELSEWHERE,
                unfinished(),
                Reply::Never,
                Some("its check of this copy didn't finish"),
            ),
            (
                ELSEWHERE,
                untrusted(),
                Reply::Never,
                Some("an untrusted development build"),
            ),
            (
                ELSEWHERE,
                neither(),
                launch("not_trusted"),
                Some("not recognised, launch check not_trusted"),
            ),
            (
                ELSEWHERE,
                neither(),
                launch(RAW),
                Some("not recognised, launch check with another reason"),
            ),
            (
                ELSEWHERE,
                neither(),
                refused(),
                Some("not recognised, launch check refused"),
            ),
        ] {
            let daemon = Daemon::start(Script::new(describe, launch));
            let (send, _changes) = channel();
            let out = Out {
                send,
                waker: Arc::new(|| {}),
            };
            let slot = Arc::new(Slot::default());
            let mut link = None;
            // The try runs on this thread, where its lines are captured, and
            // the followers it starts run on the runtime's own.
            let lines = log::capture(|| {
                let dial = dial(daemon.file(), DEFAULT_CALL_TIMEOUT);
                link = Some(client.block_on(connect(
                    out,
                    slot.clone(),
                    dial,
                    platform,
                    crate::source::approval_key::operator_local::Readiness::for_run(true),
                )));
            });
            assert_eq!(link, Some(CONNECTED), "{report:?}");
            assert!(slot.get().is_some());
            let expected: Vec<String> = report
                .iter()
                .map(|report| {
                    format!("Subconscious did not confirm this copy of Alfonso: {report}\n")
                })
                .collect();
            assert_eq!(lines.len(), expected.len(), "{lines:?}");
            for (line, expected) in lines.iter().zip(&expected) {
                assert!(line.ends_with(expected), "{line}");
                assert!(!line.contains(HASH) && !line.contains(RAW), "{line}");
            }
        }
    }

    /// A window whose connection is `live`, with a chat message and a room
    /// post that have waited for a link since before it opened.
    fn window(live: Live) -> rune::Runtime<crate::state::App> {
        let mut rt = crate::screen_tests::window_of((1200., 800.));
        rt.update(move |s, _| {
            s.model.source = alfonso_core::model::Source::Live;
            *s.data.link = Link::Connecting;
            let row = json!({
                "agentId": "agent-1", "activity": "idle",
                "residence": {"harness": "broca", "session": "ses_waiting", "state": "active"}
            });
            let row = serde_json::from_value(row).unwrap();
            s.data.residences.rows.insert("agent-1".into(), row);
            s.data.hold_chat_page(
                &("broca".into(), "ses_waiting".into()),
                &json!({"messages": []}),
            );
            Shown::quiet(&mut s.data.outbox).restore_kept(
                "agent-1",
                &[waiting_message()],
                unsent::CLOSED_WHILE_SENDING,
            );
            let post = rooms::SavedPost {
                params: rooms::post_params(ROOM, "Still here", "post-1", 1_000, false),
                state: rooms::SavedState::Waiting,
                reason: None,
                unreachable: true,
                after: None,
            };
            let closed = unsent::CLOSED_WHILE_SENDING;
            Shown::quiet(&mut s.data.room_writes).restore(ROOM, &[post], closed);
            *s.live = Some(live);
        });
        rt.frame(0.);
        rt
    }

    /// Draws frames that take no time on the window's clock until `ready`.
    #[track_caller]
    fn frames_until(
        rt: &mut rune::Runtime<crate::state::App>,
        what: &str,
        ready: impl Fn(&crate::state::App) -> bool,
    ) {
        let until = Instant::now() + LIMIT;
        while !ready(&rt.state) {
            assert!(Instant::now() < until, "{what}: {:?}", *rt.state.data.link);
            std::thread::sleep(Duration::from_millis(1));
            pass(rt, 0.);
        }
    }

    /// Lets the window look at what arrived once `seconds` have passed on its
    /// clock.
    fn pass(rt: &mut rune::Runtime<crate::state::App>, seconds: f64) {
        rt.update(|_, _| {});
        rt.frame(seconds);
    }

    /// The messages that waited stay where they are while the page stands,
    /// and the link that comes later wakes none of them: each goes at its own
    /// next try, once, as the request it first was.
    #[test]
    fn a_later_try_that_opens_starts_the_feeds_once_and_each_waiting_message_goes_once() {
        let daemon = Daemon::start(Script::new(untrusted(), Reply::Never));
        let (live, timers, dials) = live(daemon.file(), MAC, DEFAULT_CALL_TIMEOUT);
        let mut rt = window(live);
        let sends = |held: &Held| {
            let sent = |op| held.requests(op).len();
            (sent(CHAT_SEND), sent(ROOM_POST))
        };
        for tries in 1..=2 {
            let (_, next) = timers.recv_timeout(LIMIT).expect("the try should fail");
            frames_until(&mut rt, "the page", |s| {
                matches!(*s.data.link, Link::Recovery(_))
            });
            // Longer than the five seconds between a message's own tries.
            pass(&mut rt, 6.);
            pass(&mut rt, 0.);
            daemon.wait_for_closed();
            assert_eq!(daemon.held().asked(), vec![TRUST_CHECK; tries]);
            if tries == 2 {
                daemon.held().script.describe = recognised();
            }
            next();
        }
        frames_until(&mut rt, "the link", |s| s.data.link.is_connected());
        pass(&mut rt, 0.);
        assert_eq!(sends(&daemon.held()), (0, 0), "the link woke a message");

        pass(&mut rt, 6.);
        frames_until(&mut rt, "both messages should be taken", |s| {
            let taken = s.data.outbox.get("message-1").map(|sent| sent.state)
                == Some(outbox::SendState::Taken);
            taken && s.data.room_writes.saved_posts().is_empty()
        });
        for _ in 0..8 {
            pass(&mut rt, 6.);
        }
        assert_eq!(sends(&daemon.held()), (1, 1));
        let held = daemon.held();
        let id = |op: &str, name: &str| held.requests(op)[0]["params"][name].clone();
        assert_eq!(id(CHAT_SEND, "clientMessageId"), "message-1");
        assert_eq!(id(ROOM_POST, "sendId"), "post-1");
        assert_eq!(held.connections.len(), 3);
        for feed in ["catalog.watch", "supervisor.spawn_subscribe"] {
            assert_eq!(held.requests(feed).len(), 1, "{feed}");
        }
        assert_eq!(dials.load(Ordering::SeqCst), 3);
    }

    /// A run that only draws pictures of the live app reads as any other,
    /// at the same times, and its presses add no try.
    #[test]
    fn a_window_that_only_looks_checks_at_its_usual_times_and_one_with_no_link_never() {
        let press = |rt: &mut rune::Runtime<crate::state::App>| {
            rt.update(|s, _| crate::module_health::connect_now(s, crate::state::FIRST));
        };
        let daemon = Daemon::start(Script::new(untrusted(), Reply::Never));
        let (live, timers, dials) = live(daemon.file(), MAC, DEFAULT_CALL_TIMEOUT);
        let mut rt = window(live);
        rt.update(|s, _| s.windows.first_mut().gate.look_only());
        for tries in 1..=3 {
            let (_, next) = timers.recv_timeout(LIMIT).expect("the try should fail");
            frames_until(&mut rt, "the page", |s| {
                matches!(*s.data.link, Link::Recovery(_))
            });
            press(&mut rt);
            daemon.wait_for_closed();
            assert_eq!(dials.load(Ordering::SeqCst), tries, "a press made a try");
            assert_eq!(daemon.held().asked(), vec![TRUST_CHECK; tries]);
            next();
        }

        let mut sample = crate::screen_tests::window_of((1200., 800.));
        press(&mut sample);
        sample.frame(6.);
        assert!(sample.state.live.is_none());
        assert!(!*sample.state.data.trying_link);
    }
}
