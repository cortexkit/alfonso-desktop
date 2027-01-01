//! Runs one try at a time on the daemon runtime. A replaced timer can
//! expire without sending anything to the window or starting a call.
//!
//! Each new connection is first asked whether Subconscious recognises this
//! copy of Alfonso ([`Opened::check`]). If the check is still pending when the
//! startup wait ends, modules can be read without assuming recognition.
//!
//! The connection a try made is kept for as long as the app runs, and the
//! client makes it anew by itself after a drop. The service may have restarted
//! meanwhile. On Windows and Linux that loses the service's record of the
//! launch, so copies that were recognised, still being checked or turned away
//! ask again ([`asked_again`]).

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
use tokio::sync::{mpsc, watch as changes};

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
const ASK_AGAIN: Duration = Duration::from_secs(if cfg!(any(test, feature = "test-support")) {
    0
} else {
    3
});
const ASKED_AT_MOST: usize = 4;

/// The same for an answer that says Subconscious is still looking at this
/// copy. It says so after a fifth of a second, however long the look takes,
/// and gives one look five seconds. Right after a start, or on a slow computer,
/// that can be too short for the first, so this waits at least 20 seconds. The
/// window shows nothing new meanwhile, so each pause is short.
const LOOK_AGAIN: Duration = Duration::from_millis(if cfg!(any(test, feature = "test-support")) {
    0
} else {
    500
});
const LOOKED_AT_MOST: usize = 41;

/// The first pause of the later looks ([`Again::finish`]), which grows.
const LOOK_LATER: Duration = Duration::from_millis(if cfg!(any(test, feature = "test-support")) {
    20
} else {
    3_000
});

/// Give the first module reads time to answer before showing a page, then
/// check just as often so the page goes promptly after the person's answer.
const CHECKING_PAUSE: Duration =
    Duration::from_millis(if cfg!(any(test, feature = "test-support")) {
        100
    } else {
        2_000
    });

/// The app's one connection, once a try has made it. Reads and writes borrow
/// it from here, so none leaves once Subconscious no longer recognises this
/// copy: every module would refuse it.
#[derive(Default)]
pub(crate) struct Slot {
    made: OnceLock<Arc<SubcConsumer>>,
    refused: AtomicBool,
    /// Messages wait until the check or the modules say this copy can send.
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

    /// Whether chat messages and room posts have to wait for recognition
    /// rather than asking modules that may not admit this copy.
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
    /// It doesn't know this copy, and can't open the installed one either.
    turned_away: bool,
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
        turned_away: report.turned_away(),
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

/// On Windows and Linux recognition can change after the workspace opens.
pub(super) struct Again {
    platform: Platform,
    slot: Arc<Slot>,
    /// Another look is due on this connection.
    unfinished: bool,
    /// Subconscious recognised this process once. Otherwise a refusal needs
    /// evidence from both the recognition check and a module.
    known: bool,
    turned_away: bool,
    showing: bool,
    pending: Option<PendingCheck>,
    access: changes::Receiver<(u64, Access)>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum PendingCheck {
    Grace,
    Showing,
}

/// A normal reply rules out the waiting page, but doesn't undo a refusal if
/// recognition later confirms that this copy was turned away.
#[derive(Clone, Copy, Default)]
struct Access {
    answered: bool,
    refused: bool,
}

impl Again {
    pub(super) fn of(
        first: &Checked,
        platform: Platform,
        slot: &Arc<Slot>,
        consumer: &Arc<SubcConsumer>,
    ) -> Option<Self> {
        if platform != Platform::WindowsOrLinux
            || !(first.recognised || !first.finished || first.turned_away)
        {
            return None;
        }
        let (send, access) = changes::channel((0, Access::default()));
        copy_refused::watch_access(consumer, move |epoch, access| {
            send.send_if_modified(|(was, held)| {
                if *was > epoch {
                    return false;
                }
                if *was < epoch {
                    *was = epoch;
                    *held = Access::default();
                }
                let seen = match access {
                    copy_refused::ModuleAccess::Answered => &mut held.answered,
                    copy_refused::ModuleAccess::Refused => &mut held.refused,
                };
                !std::mem::replace(seen, true)
            });
        });
        let pending = (!first.finished).then_some(PendingCheck::Grace);
        if pending.is_some() {
            // Hold waiting messages before the slot is given to readers.
            slot.asking.store(true, Ordering::Release);
        }
        Some(Self {
            platform,
            slot: slot.clone(),
            unfinished: !first.finished,
            known: first.recognised,
            turned_away: first.turned_away,
            showing: false,
            pending,
            access,
        })
    }

    /// The connection dropped or came back. From the drop on, messages wait
    /// until [`Self::may_follow`] has answered: the client can be connected again
    /// before anything here hears of it.
    pub(super) fn changed(&self) {
        self.slot.asking.store(true, Ordering::Release);
    }

    /// Only a definite refusal retires the watches. A short drop or an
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
        self.turned_away = answer.as_ref().is_some_and(|a| a.checked.turned_away);
        self.unfinished = answer
            .as_ref()
            .is_some_and(|a| !a.checked.finished || self.known && a.checked.turned_away);
        if self.pending.is_some() && (self.unfinished || self.turned_away) {
            // Keep the page in place across a drop until the new check or a
            // module on the replacement connection can settle it.
            return true;
        }
        if !self.known && self.turned_away {
            // The look that follows can stand alongside module reads. Don't
            // release queued sends while a refusal page still stands.
            if self.showing || self.access_on(epoch).refused {
                return true;
            }
        } else if self.waiting_for_access(answer.as_ref()) {
            self.unfinished = true;
            return true;
        }
        self.report(out, answer.as_ref(), true)
    }

    fn access_on(&mut self, epoch: u64) -> Access {
        let (link, access) = *self.access.borrow_and_update();
        if link == epoch {
            access
        } else {
            Access::default()
        }
    }

    fn pending_after_grace(&mut self, out: &Out, epoch: u64) {
        // A module may have answered as the grace period ended.
        self.release_pending_on_access(out, epoch);
        if self.pending == Some(PendingCheck::Grace) {
            self.pending = Some(PendingCheck::Showing);
            out.change(|data| *data.copy_still_checking = true);
        }
    }

    /// A replacement link should not expose an empty workspace while it
    /// hasn't said yet whether this copy can use it.
    fn waiting_for_access(&self, answer: Option<&Asked>) -> bool {
        !self.known && self.showing && !answer.is_some_and(accepted)
    }

    fn show_refusal(&mut self, out: &Out) {
        self.slot.asking.store(true, Ordering::Release);
        if self.showing {
            return;
        }
        self.showing = true;
        let was_pending = self.pending.take() == Some(PendingCheck::Showing);
        let refusal = if self.known {
            copy_refused::Refusal::after_restart()
        } else {
            copy_refused::Refusal::unrecognised()
        };
        out.change(move |data| {
            if was_pending {
                *data.copy_still_checking = false;
            }
            Shown::apply(&mut data.copy_refused, |held| {
                let changed = *held != Some(refusal.clone());
                *held = Some(refusal);
                changed
            });
        });
    }

    /// Finish an outstanding check alongside the catalog watch. A turned-away
    /// copy that never had recognition can still be served by its modules. It
    /// asks again only if they refuse it or a refusal page is already showing.
    pub(super) async fn finish(&mut self, consumer: &SubcConsumer, out: &Out, epoch: u64) -> bool {
        let same = |cut_off: bool| !cut_off && consumer.current_epoch() == epoch;
        let start = tokio::time::Instant::now();
        let grace = start + CHECKING_PAUSE;
        let mut pause = match self.pending {
            // Ask during the grace period so recognition can avert the page.
            Some(PendingCheck::Grace) => CHECKING_PAUSE / 2,
            Some(PendingCheck::Showing) => CHECKING_PAUSE,
            None => LOOK_LATER,
        };
        let mut next = start + pause;
        while self.unfinished || (!self.known && self.turned_away) {
            if !same(false) {
                return false;
            }
            let checks_access = !self.known && self.turned_away;
            if checks_access {
                let access = self.access_on(epoch);
                if access.refused {
                    self.show_refusal(out);
                } else if self.pending.is_some() || (self.showing && access.answered) {
                    self.report(out, None, true);
                    self.unfinished = false;
                }
                if !self.showing {
                    if self.access.changed().await.is_err() {
                        return true;
                    }
                    next = tokio::time::Instant::now() + pause;
                    continue;
                }
            } else {
                self.release_pending_on_access(out, epoch);
            }
            tokio::select! {
                biased;
                _ = tokio::time::sleep_until(next) => {}
                _ = tokio::time::sleep_until(grace), if self.pending == Some(PendingCheck::Grace) => {
                    self.pending_after_grace(out, epoch);
                    continue;
                }
                change = self.access.changed(), if checks_access || self.pending.is_some() => {
                    if change.is_err() { return true; }
                    continue;
                }
            }
            let ask = ask_once(consumer, self.platform, &same);
            tokio::pin!(ask);
            let reply = loop {
                tokio::select! {
                    biased;
                    reply = &mut ask => break reply,
                    _ = tokio::time::sleep_until(grace), if self.pending == Some(PendingCheck::Grace) => {
                        self.pending_after_grace(out, epoch);
                    }
                    change = self.access.changed(), if self.pending.is_some() => {
                        if change.is_err() { return true; }
                        self.release_pending_on_access(out, epoch);
                    }
                }
            };
            match reply {
                // The service may only have been starting at the first answer.
                Ok(answer) if answer.checked.turned_away => {
                    self.turned_away = true;
                    self.unfinished = self.known;
                    if self.known {
                        self.show_refusal(out);
                    }
                }
                Ok(answer)
                    if answer.checked.finished
                        && answer.checked.settled
                        && !self.waiting_for_access(Some(&answer)) =>
                {
                    let waited = self.slot.asking();
                    return self.report(out, Some(&answer), waited);
                }
                _ => {}
            }
            pause = if self.pending.is_some() {
                CHECKING_PAUSE
            } else {
                (pause * 2).min(Duration::from_secs(60))
            };
            next = tokio::time::Instant::now() + pause;
        }
        true
    }

    fn release_pending_on_access(&mut self, out: &Out, epoch: u64) {
        if self.pending.is_some() && self.access_on(epoch).answered {
            self.report(out, None, true);
        }
    }

    fn report(&mut self, out: &Out, answer: Option<&Asked>, resumed: bool) -> bool {
        if let Some(answer) = answer.filter(|answer| self.known && answer.checked.turned_away) {
            alfonso_core::log_line!(
                "CortexKit restarted and can't open Alfonso again: {}",
                answer.checked.unrecognised.unwrap_or("no reason")
            );
            return true;
        }
        let refused = answer.is_some_and(|a| a.verdict == Verdict::Recovery(Recovery::Installed));
        let recognised = answer.is_some_and(|a| a.checked.recognised);
        let was_pending = self.pending.take() == Some(PendingCheck::Showing);
        self.known |= recognised;
        if refused {
            alfonso_core::log_line!(
                "CortexKit restarted and no longer recognises this copy of Alfonso"
            );
            self.slot.refused.store(true, Ordering::Release);
        }
        self.slot.asking.store(false, Ordering::Release);
        let cleared = if refused || recognised || (!self.known && answer.is_none()) {
            std::mem::take(&mut self.showing)
        } else {
            false
        };
        out.change(move |data| {
            if was_pending {
                *data.copy_still_checking = false;
            }
            if refused || recognised || cleared {
                Shown::apply(&mut data.copy_refused, |held| held.take().is_some());
            }
            if refused {
                data.stop_local_approval_watch();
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

fn accepted(answer: &Asked) -> bool {
    answer.checked.recognised || answer.verdict == Verdict::Recovery(Recovery::Installed)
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
    data.links_opened += 1;
    Shown::quiet(&mut data.genomes).link_changed();
    super::backup::link_changed(data);
    super::archive_fleet::link_changed(data);
    super::magic_context::link_changed(data);
    super::projects::link_changed(data);
}

/// The connection dropped or came back, and messages that waited for it go.
pub fn connection_changed(data: &mut Data, state: ConnectionState) {
    changed(data, state, false);
}

/// The connection dropped or came back. With `asks`, a return is asked first
/// whether this copy is still recognised, and waiting messages go only then.
pub(super) fn changed(data: &mut Data, state: ConnectionState, asks: bool) {
    data.forget_local_chat_limit();
    // Each read of an open call belongs to the link it went
    // over; this computer's address stays the same across a reconnect.
    data.call_link.relink();
    data.stop_media_approvals(None);
    super::approval_key::operator_local::clear(data);
    super::settings_reads::eligibility::catalog_suspended(data);
    Shown::apply(&mut data.module_names, ModuleNames::forget_providers);
    super::computer_removal::offer(data, None);
    super::approvers::offer(data, None);
    super::computer_removal::vault_offer(data, None);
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
    data.settings_cards_declared();
    super::settings_reads::connection_changed(data, &state);
    super::permission_reads::connection_changed(data, &state);
    // The GitHub choice reads this computer's vault over this connection.
    super::project_folders::connection_changed(data);
    super::harness_programs::connection_changed(data);
    super::speech_models::connection_changed(data);
    super::vault_access::connection_changed(data);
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
        data.read_local_details_over();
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

#[cfg(test)]
tests_in! { source: mod tests; }

#[cfg(any(test, feature = "test-support"))]
pub(crate) mod testing {
    use super::*;
    use crate::source::Live;
    use std::sync::mpsc::{Receiver, channel};
    use tokio::sync::oneshot;

    const TIMEOUT: Duration = Duration::from_secs(5);

    pub struct LinkControl {
        attempts: Receiver<oneshot::Sender<Link>>,
        timers: Receiver<(Duration, RetryTask)>,
        wakes: Receiver<()>,
    }

    impl LinkControl {
        pub fn start() -> (Live, Self) {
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

        pub fn attempt(&self) -> oneshot::Sender<Link> {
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

        pub fn wait_for_wake(&self) {
            self.wakes
                .recv_timeout(TIMEOUT)
                .expect("the window should wake on a link change");
        }
    }
}

// The check of a new connection, and what a drop does to it, with the app's
// real client on a private socket that a stand-in for Subconscious serves.
#[cfg(test)]
tests_in! { source: mod check_tests; }
