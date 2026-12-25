//! The first Allow on a computer whose approvals aren't set up yet: one press
//! that sets them up and then answers the request it was made on.
//!
//! The press authorizes one operation that names both parts, the set-up
//! exactly as [`PreparedLocal::operation`] names it and the answer as the
//! request's own rules name it ([`Reviewed`]). The window's gate is used once,
//! at the press ([`Rules::start_first_allow`]). The set-up asks the person a
//! question that can stand open longer than a gate's authorization lasts, so
//! what the press allowed for the answer goes on in a [`Carried`], which
//! can't be copied. Each kind of request has one entry point that takes it,
//! and that entry point compares what a fresh read shows with what was
//! pressed ([`Carried::redeem`]) before anything is signed.
//!
//! The set-up and the answer end separately. Losing the answer never undoes
//! the set-up, and nothing of the set-up is ever sent twice.

use std::sync::atomic::{AtomicU64, Ordering};

use super::{
    local::{Run, RunStands},
    *,
};

/// Whether Allow on a request of this computer's own also sets approvals up
/// where they aren't yet: the one place that turns it on or off. Off, the
/// request offers "Set up approvals" first and takes its Allow as a separate
/// press. Read it only through [`enabled`].
const FIRST_ALLOW_SETS_UP: bool = true;

/// How long after the press its answer may still be signed. The person
/// answers two questions in that time: whether Alfonso may approve here, and
/// the one for the request itself.
pub const CHAIN: Duration = Duration::from_secs(300);

pub fn enabled() -> bool {
    #[cfg(any(test, feature = "test-support"))]
    if let Some(on) = SWITCHED.get() {
        return on;
    }
    FIRST_ALLOW_SETS_UP
}

#[cfg(any(test, feature = "test-support"))]
thread_local! {
    /// What a test or a scene set on this thread in place of
    /// [`FIRST_ALLOW_SETS_UP`].
    static SWITCHED: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) };
}

/// Turns [`enabled`] on or off on this thread until [`Switched`] is dropped.
#[cfg(any(test, feature = "test-support"))]
pub fn switch(on: bool) -> Switched {
    Switched(SWITCHED.replace(Some(on)))
}

/// Puts the switch back, even when a failed check unwinds past it.
#[cfg(any(test, feature = "test-support"))]
pub struct Switched(Option<bool>);

#[cfg(any(test, feature = "test-support"))]
impl Drop for Switched {
    fn drop(&mut self) {
        SWITCHED.set(self.0);
    }
}

/// What a request showed the person when they pressed its Allow: enough to
/// tell whether a later read shows the very same request with the same
/// answer still offered.
pub trait Reviewed: PartialEq {
    /// The answer the press allows, by the request, its round, the answer
    /// and the digest of what was reviewed.
    fn operation(&self) -> Operation;
}

/// An Allow as it was drawn, before this computer's approvals are set up. It
/// authorizes nothing and reserves nothing.
#[derive(Clone, PartialEq, Eq)]
pub struct FirstAllow<A> {
    setup: PreparedLocal,
    answer: A,
}

impl<A: Reviewed> FirstAllow<A> {
    /// None for anything but the set-up's own first press: a typed
    /// confirmation's Confirm and Turn off answer nothing.
    pub fn new(setup: PreparedLocal, answer: A) -> Option<Self> {
        setup.sets_up().then_some(Self { setup, answer })
    }

    /// Whether the Credential Vault makes the key, which asks the person
    /// nothing: the request itself is then the only question.
    pub fn kept_by_vault(&self) -> bool {
        self.setup.kept_by_vault()
    }

    /// The one operation its press authorizes: the set-up on this connection
    /// and the answer, both named in full.
    pub fn operation(&self) -> Operation {
        let setup = self.setup.operation();
        let answer = self.answer.operation();
        Operation {
            kind: "approval_key.first_allow",
            target: setup.target.clone(),
            choice: components([
                setup.kind,
                &setup.target,
                &setup.choice,
                answer.kind,
                &answer.target,
                &answer.choice,
            ]),
        }
    }
}

/// The set-up one first Allow started. Only its own press can start it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SetupRun {
    id: u64,
}

/// How a set-up that a first Allow started stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SetupProgress {
    /// The key is being made or registered, or what is registered is read.
    UnderWay,
    /// Connected Devices asked for a typed confirmation, which waits.
    Typed,
    /// A read made after the registration names the key this set-up
    /// registered, over the connection it was pressed on.
    Registered,
    /// The person said no to registering the key, so it isn't.
    Declined,
    /// Nothing more comes of it and the key isn't registered. The note says
    /// why where the set-up itself failed ([`Rules::local_note`]).
    Ended,
}

/// What a first Allow's press still allows once its set-up is done: one
/// answer to exactly the request that was pressed. It can't be cloned, and it
/// is used up by the entry point that takes it, whatever comes of that.
#[derive(Debug)]
pub struct Carried<A> {
    answer: A,
    run: SetupRun,
    pressed: Instant,
}

impl<A> Carried<A> {
    pub fn run(&self) -> &SetupRun {
        &self.run
    }

    /// The press is too long ago for its answer to be signed.
    pub fn overdue(&self, now: Instant) -> bool {
        now.saturating_duration_since(self.pressed) > CHAIN
    }
}

impl<A: Reviewed> Carried<A> {
    /// The key to sign with, only while a fresh read showed `fresh`, which
    /// must be exactly what was pressed, this set-up's own key is the one
    /// registered now, and the press isn't too long ago. It is used up either
    /// way. The key alone signs nothing: it is for the entry points of the
    /// requests' own rules, which check that they would sign with it.
    pub fn redeem<'a>(self, rules: &'a Rules, fresh: &A, now: Instant) -> Option<&'a ApprovalKey> {
        if self.overdue(now) || self.answer != *fresh {
            return None;
        }
        rules.first_allow_key(&self.run)
    }
}

fn next_run() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

impl Rules {
    /// Uses the authorization of the press for exactly `press`, once, and
    /// starts its set-up, whose first step the caller runs. The answer part
    /// comes back as a [`Carried`]. A stale press starts neither.
    pub fn start_first_allow<A: Reviewed>(
        &mut self,
        press: FirstAllow<A>,
        gate: &mut Gate,
        now: Instant,
    ) -> Result<(LocalAction, Carried<A>), SetupError> {
        self.expire_tokens(now);
        gate.consume(&press.operation(), now)
            .map_err(SetupError::Gate)?;
        let key = press.setup.key().cloned();
        let action = self.start_local_spent(press.setup)?;
        let run = SetupRun { id: next_run() };
        self.local_run_begins(run.id, &action, key);
        Ok((
            action,
            Carried {
                answer: press.answer,
                run,
                pressed: now,
            },
        ))
    }

    fn run_of(&self, run: &SetupRun) -> Option<&Run> {
        self.local_run().filter(|held| held.id == run.id)
    }

    /// How the set-up `run` stands now. A replaced connection, another press
    /// on this computer's registration or a changed key all end it.
    pub fn first_allow_progress(&self, run: &SetupRun) -> SetupProgress {
        let Some(held) = self.run_of(run) else {
            return SetupProgress::Ended;
        };
        match self.local_run_stands(held) {
            RunStands::Out => SetupProgress::UnderWay,
            RunStands::Typed => SetupProgress::Typed,
            RunStands::Over if self.first_allow_key(run).is_some() => SetupProgress::Registered,
            RunStands::Over if held.declined => SetupProgress::Declined,
            RunStands::Over => SetupProgress::Ended,
        }
    }

    /// The key the set-up `run` registered, once a read after it named that
    /// very key and while nothing here is being changed.
    fn first_allow_key(&self, run: &SetupRun) -> Option<&ApprovalKey> {
        let held = self.run_of(run).filter(|held| held.read)?;
        let key = if held.kept {
            self.kept_key()?
        } else {
            self.keys.approval.found()?
        };
        (self.local_state() == Some(LocalState::On) && held.key.as_ref() == Some(key))
            .then_some(key)
    }
}
