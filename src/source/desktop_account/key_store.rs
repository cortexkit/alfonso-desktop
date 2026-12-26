//! The computer's key store around the account: whether it keeps something,
//! asked before the person signs in, and the saved account read again once a
//! locked store may have been unlocked.
//!
//! A scene and a run that only looks have no connection to the account
//! library ([`Driver::start`]), and without one nothing here asks the key
//! store.

use std::future::Future;
use std::time::{Duration, Instant};

use alfonso_core::panes::computers::deletion::Step;
use alfonso_core::panes::computers::desktop::{
    self as rules, Action, Asks, Joining, KeyStore, Way,
};
use alfonso_fed::login::{SecondAccount, SignIn};
use alfonso_fed::{JoinPlatform, KeyStoreFailure, RuntimeState};

use super::deletion::Purpose;
use super::{Driver, Event, words};

/// How long after the last try to read the saved account coming back to the
/// app may start another by itself. A try ends when the person answers the
/// system's window, and closing that window brings them back to the app: it
/// must not ask them again at once.
const AGAIN_AFTER: Duration = Duration::from_secs(10);

/// What goes on by itself once the key store keeps something.
enum Next {
    /// The ways to sign in.
    Choose,
    /// The sign-in, by the way the person picked, and whether it asks for a
    /// second account.
    SignIn(Way, SecondAccount),
    /// The request to join. The press is the one that finished the sign-in.
    Join(SignIn, Action),
}

impl Next {
    /// The press this goes on with, which a Try again repeats.
    fn press(&self) -> Action {
        match self {
            Self::Choose => Action::Choose,
            Self::SignIn(_, SecondAccount::Yes) => Action::SecondAccount,
            Self::SignIn(way, SecondAccount::No) => Action::Way(*way),
            Self::Join(_, press) => *press,
        }
    }
}

#[derive(Default)]
pub(super) struct KeyStoreWork {
    /// What waits for the check: for one under way, or after one that failed
    /// for the person's Try again.
    next: Option<Next>,
    checking: bool,
    /// The account library is reading the saved account again.
    reading: bool,
    /// The number of the pressed Try again that waits for that reading, and
    /// of the last one there was.
    pressed: Option<u64>,
    presses: u64,
    /// The pressed one has waited so long that the card says for what.
    asking: bool,
    /// When a reading last ended.
    ended: Option<Instant>,
    /// Some window showed that the saved account can't be read.
    seen: bool,
    #[cfg(test)]
    pub(super) stand_in: StandIn,
}

/// The key store and the account library's reading, in a test: it counts what
/// was asked of them.
#[cfg(test)]
#[derive(Default)]
pub(super) struct StandIn {
    /// The answer comes when the test gives it. Without this the store works
    /// and answers at once.
    pub waits: bool,
    pub platform: Option<JoinPlatform>,
    pub checks: usize,
    pub readings: usize,
    pub joins: usize,
}

/// The way out of `failure` on `platform`.
pub(super) fn way_out(platform: JoinPlatform, failure: KeyStoreFailure) -> KeyStore {
    match (platform, failure) {
        (JoinPlatform::MacOs, _) => KeyStore::MacOs,
        (JoinPlatform::Windows, _) => KeyStore::Windows,
        (JoinPlatform::Linux, KeyStoreFailure::NoService) => KeyStore::LinuxMissing,
        (JoinPlatform::Linux, KeyStoreFailure::NoDefaultStore) => KeyStore::LinuxNoDefault,
        (JoinPlatform::Linux, _) => KeyStore::LinuxLocked,
    }
}

/// Waits for `work`, and calls `slow` once if it takes longer than a person
/// notices.
async fn or_slow<T>(work: impl Future<Output = T>, slow: impl FnOnce()) -> T {
    let mut work = std::pin::pin!(work);
    tokio::select! {
        biased;
        done = &mut work => return done,
        () = tokio::time::sleep(rules::KEY_STORE_ASKS_AFTER) => slow(),
    }
    work.await
}

impl Driver {
    /// Offers the ways to sign in, once the key store keeps something. A
    /// sign-in to delete the account keeps nothing there.
    pub(crate) fn choose(&mut self) {
        if self.purpose == Purpose::Join {
            self.check_key_store(Next::Choose, None);
        } else {
            self.new_sign_in(Some(Joining::Choosing));
        }
    }

    /// Starts the sign-in `way`, once the key store keeps something.
    pub(super) fn check_before_sign_in(&mut self, way: Way, second: SecondAccount) {
        self.check_key_store(Next::SignIn(way, second), None);
    }

    /// Asks to join with `sign_in`, once the key store still keeps something:
    /// minutes can lie between picking a way and finishing the sign-in.
    pub(super) fn check_before_join(&mut self, sign_in: SignIn, computer: Option<&str>) {
        // The page of a sign-in in the browser stays shown until its answer
        // comes. A code the person typed has taken its own field away.
        let press = match &self.sign_in {
            Some(Joining::Browser { way, .. }) => Action::Way(*way),
            _ => Action::Submit(Asks::Code),
        };
        self.check_key_store(Next::Join(sign_in, press), computer);
    }

    /// A check is under way, so what the card offers has been pressed.
    pub(crate) fn checking_key_store(&self) -> bool {
        self.key_store.checking
    }

    /// The press that a Try again on the card about the key store repeats,
    /// while that card is shown.
    pub(crate) fn key_store_press(&self) -> Option<Action> {
        let next = self.key_store.next.as_ref()?;
        (!self.key_store.checking).then(|| next.press())
    }

    /// The way to sign in that the key store stopped.
    pub(crate) fn key_store_way(&self) -> Option<Way> {
        match self.key_store.next.as_ref()? {
            Next::SignIn(way, _) => Some(*way),
            Next::Choose | Next::Join(..) => None,
        }
    }

    pub(crate) fn try_key_store(&mut self) {
        if !self.key_store.checking
            && let Some(next) = self.key_store.next.take()
        {
            self.check_key_store(next, None);
        }
    }

    /// Drops what waits for the key store. A check under way goes on until it
    /// has deleted its item, and its answer changes nothing any more.
    pub(super) fn drop_key_store_check(&mut self) {
        self.key_store.checking = false;
        self.key_store.next = None;
    }

    /// The card stays as it is until the store answers, or for the first
    /// second.
    fn check_key_store(&mut self, next: Next, computer: Option<&str>) {
        if self.key_store.checking {
            return;
        }
        if let Some(task) = self.sign_in_task.take() {
            task.abort();
        }
        self.attempt += 1;
        let attempt = self.attempt;
        self.key_store.next = Some(next);
        self.key_store.checking = true;
        #[cfg(test)]
        {
            self.key_store.stand_in.checks += 1;
            if self.key_store.stand_in.waits {
                return;
            }
        }
        let Some(connection) = &self.connection else {
            self.key_store_answered(attempt, Ok(()), computer);
            return;
        };
        let out = connection.out.clone();
        self.sign_in_task = Some(connection.runtime.spawn(async move {
            let slow = || out.send(Event::KeyStoreAsks(attempt));
            let answer = or_slow(alfonso_fed::check_key_store(), slow).await;
            out.send(Event::KeyStore(attempt, answer));
        }));
    }

    pub(super) fn key_store_asks(&mut self, attempt: u64) {
        if self.attempt == attempt && self.key_store.checking {
            self.show_check(Joining::AskingKeyStore);
        }
    }

    pub(super) fn key_store_answered(
        &mut self,
        attempt: u64,
        answer: Result<(), KeyStoreFailure>,
        computer: Option<&str>,
    ) {
        if self.attempt != attempt || !self.key_store.checking {
            return;
        }
        self.key_store.checking = false;
        if let Err(failure) = answer {
            alfonso_core::log_line!("account: can't keep a sign-in on this computer: {failure}");
            let platform = words::platform();
            #[cfg(test)]
            let platform = self.key_store.stand_in.platform.unwrap_or(platform);
            self.show_check(Joining::NoKeyStore(way_out(platform, failure)));
            return;
        }
        match self.key_store.next.take() {
            Some(Next::Choose) => {
                self.leave_deleted();
                self.new_sign_in(Some(Joining::Choosing));
            }
            // The account can have changed while the person unlocked the
            // store. Nothing is sent for one that needs no sign-in.
            _ if !matches!(self.state, Some(RuntimeState::NotJoined { .. })) => {}
            Some(Next::SignIn(way, second)) => self.start_sign_in(way, None, second),
            Some(Next::Join(sign_in, _)) => self.join(sign_in, computer),
            None => {}
        }
    }

    /// Shows how the check stands in place of the step it came from.
    fn show_check(&mut self, state: Joining) {
        self.leave_deleted();
        self.handle = None;
        self.page = None;
        self.refusal = None;
        self.sign_in = Some(state);
    }

    /// The card saying that the account was deleted stands until there is a
    /// step of the new sign-in to show instead.
    fn leave_deleted(&mut self) {
        if self.purpose == Purpose::Join && self.deletion.step == Step::Deleted {
            self.deletion.step = Step::Unknown;
        }
    }

    /// Whether the card about the saved account that can't be read says what
    /// it waits for.
    pub(super) fn reopen_asks(&self) -> bool {
        self.key_store.asking
    }

    /// A pressed Try again on the saved account that can't be read, or whose
    /// file can't be opened.
    pub(crate) fn reopen(&mut self) {
        if self.opening.failed.is_some() {
            #[cfg(test)]
            self.requests.push(Action::Reopen);
            self.opening.now.notify_one();
            return;
        }
        if self.busy
            || self.key_store.pressed.is_some()
            || !matches!(self.state, Some(RuntimeState::Unavailable))
        {
            return;
        }
        self.refusal = None;
        self.key_store.presses += 1;
        let press = self.key_store.presses;
        self.key_store.pressed = Some(press);
        if let Some(connection) = &self.connection {
            let out = connection.out.clone();
            connection.runtime.spawn(async move {
                tokio::time::sleep(rules::KEY_STORE_ASKS_AFTER).await;
                out.send(Event::ReopenAsks(press));
                tokio::time::sleep(rules::REOPEN_LIMIT - rules::KEY_STORE_ASKS_AFTER).await;
                out.send(Event::ReopenWaited(press));
            });
        }
        self.read_saved();
    }

    /// Has the saved account read again. A reading that still waits for the
    /// person is joined, so that they are asked once. It isn't given up when
    /// the card stops waiting for it: whenever the store is unlocked, the
    /// account is back.
    fn read_saved(&mut self) {
        if self.key_store.reading {
            return;
        }
        self.key_store.reading = true;
        #[cfg(test)]
        {
            self.key_store.stand_in.readings += 1;
        }
        let (Some(connection), Some(runtime)) = (&self.connection, self.runtime.clone()) else {
            return;
        };
        let out = connection.out.clone();
        connection.runtime.spawn(async move {
            runtime.reopen().await;
            let still = matches!(*runtime.watch().borrow(), RuntimeState::Unavailable);
            alfonso_core::log_line!(
                "account: read the saved account again: {}",
                if still {
                    "still unreadable"
                } else {
                    "it can be read"
                }
            );
            out.send(Event::Reopened);
        });
    }

    pub(super) fn reopen_still_asks(&mut self, press: u64) {
        if self.key_store.pressed == Some(press) {
            self.key_store.asking = true;
        }
    }

    pub(super) fn reopen_waited(&mut self, press: u64) {
        if self.key_store.pressed == Some(press) {
            self.stop_waiting();
        }
    }

    /// The reading ended at `now`. The account's state comes on its own.
    pub(super) fn reopened(&mut self, now: Instant) {
        self.key_store.reading = false;
        self.key_store.ended = Some(now);
        self.stop_waiting();
    }

    pub(super) fn stop_waiting(&mut self) {
        self.key_store.pressed = None;
        self.key_store.asking = false;
    }

    /// The account's state is now `state`, which replaces the one held.
    pub(super) fn state_after_key_store(&mut self, state: &RuntimeState) {
        if matches!(state, RuntimeState::Unavailable) {
            return;
        }
        self.key_store.seen = false;
        self.stop_waiting();
        // A join that couldn't use the key store says so on its own step. The
        // store has been read since, so the card offers to join.
        if matches!(self.state, Some(RuntimeState::Unavailable))
            && matches!(self.sign_in, Some(Joining::Failed(_)))
        {
            self.sign_in = None;
        }
    }

    /// Whether a window that shows the account's card shows for the first
    /// time that the saved account can't be read.
    pub(crate) fn unreadable_unseen(&self) -> bool {
        !self.key_store.seen && matches!(self.state, Some(RuntimeState::Unavailable))
    }

    pub(crate) fn unreadable_seen(&mut self) {
        self.key_store.seen = true;
    }

    /// The person came back to one of the app's windows at `at`, perhaps from
    /// unlocking the key store. Nothing shows this try.
    pub(super) fn came_back(&mut self, at: Instant) {
        let work = &self.key_store;
        let soon = |ended| at.saturating_duration_since(ended) < AGAIN_AFTER;
        if work.seen
            && !self.busy
            && matches!(self.state, Some(RuntimeState::Unavailable))
            && !work.ended.is_some_and(soon)
        {
            self.read_saved();
        }
    }
}

#[cfg(test)]
impl KeyStoreWork {
    /// A request to join went out.
    pub(super) fn joined(&mut self) {
        self.stand_in.joins += 1;
    }
}

#[cfg(test)]
impl Driver {
    /// The key store answers only when the test says so, on `platform`.
    pub(crate) fn key_store_waits(&mut self, platform: JoinPlatform) {
        self.key_store.stand_in.waits = true;
        self.key_store.stand_in.platform = Some(platform);
    }

    /// How often the key store was asked to keep something, how often the
    /// saved account was read again, and how many requests to join went out.
    pub(crate) fn key_store_asked(&self) -> [usize; 3] {
        let stand_in = &self.key_store.stand_in;
        [stand_in.checks, stand_in.readings, stand_in.joins]
    }

    /// The number of the check begun last.
    pub(crate) fn key_store_check(&self) -> u64 {
        self.attempt
    }

    /// The answer to the numbered check, or `None` for no answer within the
    /// first second.
    pub(crate) fn record_key_store(
        &mut self,
        check: u64,
        answer: Option<Result<(), KeyStoreFailure>>,
    ) {
        let event = match answer {
            Some(answer) => Event::KeyStore(check, answer),
            None => Event::KeyStoreAsks(check),
        };
        self.queued.get_mut().push_back(event);
    }

    /// The pressed Try again has waited a second, or (`limit`) its whole time.
    pub(crate) fn record_reopen_waits(&mut self, limit: bool) {
        let press = self.key_store.presses;
        self.queued.get_mut().push_back(if limit {
            Event::ReopenWaited(press)
        } else {
            Event::ReopenAsks(press)
        });
    }

    /// The reading ended, and the account's state after it when that changed.
    pub(crate) fn record_reopened(&mut self, state: Option<RuntimeState>) {
        self.queued.get_mut().push_back(Event::Reopened);
        self.queue_states_for_test(state.into_iter().map(|state| (state, Vec::new())).collect());
    }

    /// The file of the saved account couldn't be opened.
    pub(crate) fn record_not_opened(&mut self, why: rules::NotOpened) {
        self.queued.get_mut().push_back(Event::NotOpened(why));
    }

    /// A finished sign-in, as the browser or a typed code gives it.
    pub(crate) fn record_signed_in(&mut self, sign_in: SignIn) {
        let event = Event::SignedIn(self.attempt, Ok(sign_in));
        self.queued.get_mut().push_back(event);
    }
}
