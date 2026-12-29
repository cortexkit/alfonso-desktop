//! An "Allow" added on a connection's page, signed once so that it counts on
//! all of the person's computers.
//!
//! While the form is filled in, Service Connections is asked what the person
//! would sign for it. Where there is something, its sentences stand in a block
//! above the buttons, and the press on Add signs exactly those. Where there is
//! nothing, or no answer yet, Add goes as it did without this. The rules here
//! decide when to ask, which answer still counts, what the block says and what
//! follows from each step; the dialog makes the calls.

use std::sync::Arc;
use std::time::{Duration, Instant};

use super::AddLine;
use crate::clock::{self, Zone};
use crate::permission_sign::prepare::Prepared;
use crate::permission_sign::publish::Publication;
use crate::permission_sign::rules::{Answer, Wanted};
use crate::wire::connection_rules::Refusal;

/// Whether an "Allow" added here can count on all of the person's computers.
/// Read it only through [`offered`].
pub const OFFERED: bool = crate::permission_sign::OFFERED;

/// [`OFFERED`], or what a test or a picture set for its own thread.
pub fn offered() -> bool {
    SWITCHED.get().unwrap_or(OFFERED)
}

thread_local! {
    /// What a test or a picture set in place of [`OFFERED`].
    static SWITCHED: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) };
}

/// Has [`offered`] answer yes on this thread from now on, for a picture: it
/// is drawn by a program that ends with it.
pub fn offer_for_picture() {
    SWITCHED.set(Some(true));
}

/// Has [`offered`] answer `on` on this thread until the returned scope is
/// dropped, by the end of a test or by a panic unwinding through it.
#[cfg(any(test, feature = "test-support"))]
pub fn offer_for_tests(on: bool) -> Offered {
    Offered {
        before: SWITCHED.replace(Some(on)),
        _thread: std::marker::PhantomData,
    }
}

/// See [`offer_for_tests`]. It can't leave its thread, since what it sets is
/// that thread's alone.
#[cfg(any(test, feature = "test-support"))]
#[must_use = "the switch is set only while the scope is held"]
pub struct Offered {
    before: Option<bool>,
    _thread: std::marker::PhantomData<*const ()>,
}

#[cfg(any(test, feature = "test-support"))]
impl Drop for Offered {
    fn drop(&mut self) {
        SWITCHED.set(self.before);
    }
}

/// How long the form has to stand unchanged before it is asked about, so that
/// typing an address isn't a question for each letter.
pub const PAUSE: Duration = Duration::from_millis(400);

/// Under the sentences of what a press would sign.
pub const EVERYWHERE: &str = "Counts on all your computers.";
/// Where the person has other computers and the rule doesn't reach them.
pub const HERE_ONLY: &str = "Counts on this computer only.";

/// [`HERE_ONLY`], and from when the person can sign a new rule for all of them
/// where that is still to come (`from`, in milliseconds). This one doesn't
/// spread by itself then.
pub fn here_only(from: Option<i64>, now: i64, zone: Zone) -> String {
    match from.filter(|from| *from > now) {
        Some(from) => {
            let from = clock::from_minute(from, now, zone);
            format!("{HERE_ONLY} From {from} you can allow it on all your computers.")
        }
        None => HERE_ONLY.to_owned(),
    }
}

/// The button that sends what was signed once more.
pub const TRY_AGAIN: &str = "Try again";
/// What was signed doesn't count any more, and new sentences are on their way.
pub const CHANGED: &str =
    "Something changed after you confirmed. Read this again before you add it.";
/// What was signed can't be taken yet, for a reason that goes away by itself.
pub const NOT_YET: &str = "Not added yet. Service Connections can\u{2019}t take this right now.";
/// Nobody knows whether what was signed arrived.
pub const UNANSWERED: &str =
    "Service Connections didn\u{2019}t answer, so this rule may not be there yet.";

/// Whether this computer could sign now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Signs {
    Yes,
    /// Whether approvals are set up here is still being read.
    Reading,
    No,
}

/// What stands above the buttons.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Block {
    /// Nothing to say. Its room is kept, so that nothing moves later.
    Empty,
    /// The sentences a press on Add signs.
    Everywhere(Vec<String>),
    /// The rule counts on this computer only, perhaps with the moment from
    /// which one for all of them can be signed ([`here_only`]).
    HereOnly(Option<i64>),
}

/// What Service Connections said of the form as it stands.
#[derive(Debug, PartialEq)]
enum Held {
    Permission(Arc<Prepared>),
    StaysHere(Option<i64>),
    Nothing,
}

/// The question that is out.
#[derive(Debug)]
struct Out {
    number: u64,
    /// The form is still the one it was asked about.
    current: bool,
}

/// How far the press that signs is.
enum Step {
    Idle,
    /// The person is asked. The value is held here alone, so that a signature
    /// is wanted only while this step lasts.
    Checking(Arc<()>),
    /// What was signed is on its way to Service Connections.
    Adding,
    /// It wasn't taken, and the same can go again.
    Again(Arc<Publication>),
}

/// What followed from an answer.
#[derive(Debug, Default, PartialEq)]
pub struct Landed {
    /// The form shows something else now.
    pub changed: bool,
    /// Adding the rule would be refused for this.
    pub refusal: Option<Refusal>,
}

/// What the dialog holds of the form's rule and the person's other computers.
pub struct AllComputers {
    /// The rule of the form once it is complete, and since when it stands.
    wanted: Option<(Wanted, Instant)>,
    /// The connection to the daemon that everything here was read over.
    epoch: Option<u64>,
    out: Option<Out>,
    held: Option<Held>,
    step: Step,
    revision: u64,
    /// What a picture shows in place of all this.
    picture: Option<(Block, bool)>,
}

impl Default for AllComputers {
    fn default() -> Self {
        Self {
            wanted: None,
            epoch: None,
            out: None,
            held: None,
            step: Step::Idle,
            revision: 0,
            picture: None,
        }
    }
}

impl AllComputers {
    /// A picture's block, and whether what was signed can go again there.
    /// Nothing in it can be signed or sent.
    pub fn sample(block: Block, again: bool) -> Self {
        Self {
            picture: Some((block, again)),
            ..Self::default()
        }
    }

    pub fn picture(&self) -> Option<&(Block, bool)> {
        self.picture.as_ref()
    }

    fn is_for(&self, wanted: Option<&Wanted>) -> bool {
        self.wanted.as_ref().map(|(held, _)| held) == wanted
    }

    /// Whether [`Self::settle`] with the same values would change nothing.
    pub fn settled(&self, wanted: Option<&Wanted>, epoch: Option<u64>) -> bool {
        self.is_for(wanted) && self.epoch == epoch
    }

    /// The form's rule is `wanted` at `now`; none while it isn't complete, or
    /// isn't one to ask about. Whatever was said, asked or being signed for
    /// another one is dropped, and so is what came over another connection.
    /// True when a check of the person was under way: it ends, and nothing is
    /// signed.
    pub fn settle(&mut self, wanted: Option<Wanted>, epoch: Option<u64>, now: Instant) -> bool {
        if self.settled(wanted.as_ref(), epoch) {
            return false;
        }
        let another = !self.is_for(wanted.as_ref());
        self.wanted = wanted.map(|wanted| (wanted, now));
        self.epoch = epoch;
        self.forget_answer();
        match self.step {
            Step::Checking(_) => {
                self.step = Step::Idle;
                true
            }
            // What was signed is judged by what it says, whichever connection
            // it goes over.
            Step::Again(_) if another => {
                self.step = Step::Idle;
                false
            }
            _ => false,
        }
    }

    fn forget_answer(&mut self) {
        self.held = None;
        if let Some(out) = &mut self.out {
            out.current = false;
        }
        self.revision += 1;
    }

    /// How long to wait before the form is asked about; none while there is
    /// nothing to ask or another question is out.
    pub fn wait(&self, now: Instant) -> Option<Duration> {
        let (_, since) = self.wanted.as_ref()?;
        let free = self.held.is_none()
            && self.out.is_none()
            && self.epoch.is_some()
            && matches!(self.step, Step::Idle);
        free.then(|| (*since + PAUSE).saturating_duration_since(now))
    }

    /// What to ask about now, whose answer comes back with `number`. No other
    /// question may have had that number, in an earlier opening of the dialog
    /// either.
    pub fn ask(&mut self, number: u64, now: Instant) -> Option<Wanted> {
        if self.wait(now) != Some(Duration::ZERO) {
            return None;
        }
        let (wanted, _) = self.wanted.clone()?;
        self.out = Some(Out {
            number,
            current: true,
        });
        Some(wanted)
    }

    /// The answer to the question numbered `number`. One for a form that has
    /// changed since is dropped.
    pub fn answered(&mut self, number: u64, answer: Answer) -> Landed {
        let Some(out) = self.out.take_if(|out| out.number == number) else {
            return Landed::default();
        };
        if !out.current {
            return Landed::default();
        }
        let (held, refusal) = match answer {
            Answer::Permission(prepared) => (Held::Permission(Arc::from(prepared)), None),
            Answer::StaysHere(from) => (Held::StaysHere(from), None),
            Answer::Refused(refusal) => (Held::Nothing, Some(refusal)),
            Answer::Nothing => (Held::Nothing, None),
        };
        let changed = held != Held::Nothing || refusal.is_some();
        self.held = Some(held);
        // Without anything new to say the button stays what it was, also for a
        // press that is held on it just now.
        self.revision += u64::from(changed);
        Landed { changed, refusal }
    }

    /// The form closed or opened anew. A question that is out stays so, and
    /// its answer is dropped.
    pub fn reset(&mut self) {
        self.wanted = None;
        self.step = Step::Idle;
        self.forget_answer();
    }

    /// Has the form asked about again at once, because what was said of it
    /// doesn't hold any more.
    pub fn ask_again(&mut self) {
        self.step = Step::Idle;
        self.forget_answer();
        if let Some((_, since)) = &mut self.wanted {
            *since = since.checked_sub(PAUSE).unwrap_or(*since);
        }
    }

    /// What a press on the form with the rule `wanted` would sign, while what
    /// was said of exactly that rule stands and no press is under way.
    pub fn prepared(&self, wanted: &Wanted) -> Option<&Arc<Prepared>> {
        match (&self.held, &self.step) {
            (Some(Held::Permission(prepared)), Step::Idle) if self.is_for(Some(wanted)) => {
                Some(prepared)
            }
            _ => None,
        }
    }

    /// The permission that stands for the form with the rule `wanted`,
    /// whether or not a press is under way.
    pub fn permission(&self, wanted: &Wanted) -> Option<&Arc<Prepared>> {
        match &self.held {
            Some(Held::Permission(prepared)) if self.is_for(Some(wanted)) => Some(prepared),
            _ => None,
        }
    }

    /// The rule everything here is about.
    pub fn wanted(&self) -> Option<&Wanted> {
        self.wanted.as_ref().map(|(wanted, _)| wanted)
    }

    /// What the block says for the form with the rule `wanted`.
    pub fn block(&self, wanted: Option<&Wanted>, signs: Signs) -> Block {
        if wanted.is_none() || !self.is_for(wanted) {
            return Block::Empty;
        }
        match (&self.held, signs) {
            (Some(Held::Permission(prepared)), Signs::Yes) => {
                let lines = prepared.records.iter().flat_map(|record| &record.lines);
                Block::Everywhere(lines.map(|line| line.words.clone()).collect())
            }
            (Some(Held::Permission(_)), Signs::No) => Block::HereOnly(None),
            (Some(Held::StaysHere(from)), _) => Block::HereOnly(*from),
            (Some(Held::Permission(_)), Signs::Reading) | (Some(Held::Nothing), _) | (None, _) => {
                Block::Empty
            }
        }
    }

    /// A number that is another one for each answer that says something, so that
    /// a button drawn for one never takes the end of a press on another.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// The press was used and the person is asked, for `opening`.
    pub fn check_started(&mut self, opening: Arc<()>) {
        self.step = Step::Checking(opening);
    }

    /// What was pressed for while the person is asked, and what the wanted
    /// signature belongs to.
    pub fn checking(&self) -> Option<(&Arc<Prepared>, &Arc<()>)> {
        match (&self.held, &self.step) {
            (Some(Held::Permission(prepared)), Step::Checking(opening)) => {
                Some((prepared, opening))
            }
            _ => None,
        }
    }

    /// Nothing was signed. What stands there can be pressed again.
    pub fn check_ended(&mut self) {
        self.step = Step::Idle;
    }

    /// What was signed goes to Service Connections.
    pub fn adding(&mut self) {
        self.step = Step::Adding;
    }

    /// It wasn't taken for a reason that says nothing against it, so the very
    /// same can go again. A form that changed meanwhile isn't about it any
    /// more. Returns whether it is kept.
    pub fn keep(&mut self, wanted: &Wanted, signed: Arc<Publication>) -> bool {
        let kept = self.is_for(Some(wanted));
        self.step = if kept {
            Step::Again(signed)
        } else {
            Step::Idle
        };
        self.revision += 1;
        kept
    }

    /// What was signed for the form with the rule `wanted` and can go again.
    pub fn kept(&self, wanted: Option<&Wanted>) -> Option<&Arc<Publication>> {
        match &self.step {
            Step::Again(signed) if wanted.is_some() && self.is_for(wanted) => Some(signed),
            _ => None,
        }
    }
}

/// `words` as the line a press that signed leaves on the form.
pub fn line(words: &str) -> AddLine {
    AddLine::Danger(words.to_owned())
}

#[cfg(test)]
mod tests;
