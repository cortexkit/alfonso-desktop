//! One main computer for all of a person's computers. Computers share rooms,
//! moves of Fonsos and memories through one of them, which the services call
//! the hub and people read as the main computer. Two computers that were each
//! set up alone each lead themselves, and pairing them alone changes nothing
//! about that: Callosum's reply about paired computers then names the
//! conflict, and one of the two has to join the other.
//!
//! An app lets only its own computer join, by running
//! `ck hub join <computer> --stream` ([`crate::setup::join`]). A computer
//! that has nothing of its own joins by itself, right after a person paired
//! the two here. Otherwise the person chooses. The program says what this
//! computer has, asks before it changes anything, and follows the join to its
//! end.
//!
//! A computer that is being added with a code brings its own main computer
//! along until somebody presses Continue there, and then it asks there what to
//! do about it. So this one says nothing of it meanwhile ([`Arriving`]).
//!
//! These rules decide when the program starts, what it is answered, and what
//! the page shows ([`view`]). They run nothing and read no clock: the caller
//! tells [`Held::follow`] and [`Held::press`] the time and carries out what
//! they return. There is one run for the whole app, whichever windows show
//! it.

use crate::computer_labels::Called;
use std::collections::{BTreeMap, BTreeSet};

use sha2::{Digest, Sha256};

use crate::gate::Operation;
use crate::setup::inputs::Input;
use crate::setup::join::{self, Before, Done, Failed, JoinState, Line, Outcome, Phase, Step};
use crate::setup::{Id, Question, QuestionKind};
use crate::wire::computers::{Computers, Inventory};

use super::hub::{Group, groups};

mod view;
pub use view::*;

/// A card for unfinished main computer setup can be above the viewport after
/// pairing the same computer.
/// Once deferred, the reveal belongs to a later visit, not to the end of a
/// typing or scrolling pause in the current visit.
#[derive(Default)]
pub struct ResumeSight {
    target: Option<String>,
    deferred: bool,
}

impl ResumeSight {
    pub fn paired(&mut self, computer: String) {
        self.target = Some(computer);
        self.deferred = false;
    }

    pub fn target(&self) -> Option<&str> {
        self.target.as_deref()
    }

    pub fn visit(&mut self, open: bool, has_card: bool, busy: bool) -> bool {
        if !open {
            self.deferred = false;
        } else if has_card && self.target.is_some() && !self.deferred {
            if busy {
                self.deferred = true;
            } else {
                self.target = None;
                return true;
            }
        }
        false
    }
}

#[cfg(test)]
#[test]
fn computers_resume_waits_for_the_next_visit_if_the_person_is_busy() {
    let mut reveal = ResumeSight::default();
    reveal.paired("studio".into());
    assert!(!reveal.visit(true, true, true));
    assert!(
        !reveal.visit(true, true, false),
        "ending a pause is not a new visit"
    );
    assert!(!reveal.visit(false, false, false));
    assert!(reveal.visit(true, true, false));
    assert!(
        !reveal.visit(true, true, false),
        "only once for that pairing"
    );
    reveal.paired("studio".into());
    assert!(
        reveal.visit(true, true, false),
        "once more for another pairing"
    );
}

#[cfg(test)]
mod tests;

/// Whether a computer with nothing of its own joins the one it was just paired
/// with here without being asked. Without it the person chooses every time.
const BY_ITSELF: bool = true;

/// How long the strip looks for a computer that settles it by itself, before
/// it asks the person, in seconds.
pub const FINDING_OUT: f64 = 20.;
/// How long a question stands that no window shows, in seconds. Then its
/// input is closed, which is a "Not now".
pub const UNSEEN: f64 = 60.;
/// How long a conflict may still be named after the join is through, because
/// the two computers haven't told each other yet, in seconds. If it is still
/// there then, it is a new one.
const LAGS: f64 = 60.;
/// The shortest time between two starts that nobody pressed for, in seconds.
/// Only a program that is broken ends so soon that this matters.
const AGAIN: f64 = 60.;

/// How long a new computer has after Continue to ask there which one leads,
/// before this page asks as well, in seconds.
const ARRIVES: f64 = 120.;

/// The computers that are being added with a code, by their fingerprints, and
/// since when each isn't one any more.
#[derive(Debug, Default)]
struct Arriving(BTreeMap<String, Option<f64>>);

impl Arriving {
    fn follow(&mut self, facts: &Facts<'_>, done: &mut Followed) {
        for computer in facts.arriving {
            done.changed |= self.0.insert(computer.clone(), None).is_none();
        }
        self.0.retain(|computer, ended| {
            if facts.arriving.contains(computer) {
                return true;
            }
            let until = *ended.get_or_insert(facts.now) + ARRIVES;
            if facts.now < until {
                done.look_at(until);
                return true;
            }
            done.changed = true;
            false
        });
    }

    /// The conflicts that are this computer's to settle.
    fn groups<'a>(&self, inventory: &'a Inventory) -> Vec<Group<'a>> {
        let mut found = groups(inventory);
        found.retain(|group| !self.0.contains_key(group.hub));
        found
    }
}

/// What the caller does next, in this order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Next {
    /// Start the program with `args`. Its lines are those of the run
    /// `number`. The input of any run before it closes.
    Start { number: u64, args: Vec<String> },
    /// Answer the question `id` with the choice at `choice`, or leave it.
    Answer { id: Id, choice: Option<usize> },
    /// Close the program's input, which leaves its question.
    Close,
    /// Stop the program as Ctrl+C does.
    Stop,
}

impl Next {
    /// The line the program gets, when this is one.
    pub fn input(&self) -> Option<Input<'_>> {
        match self {
            Self::Answer { id, choice } => Some(Input::Answer {
                id,
                choice: *choice,
            }),
            Self::Stop => Some(Input::Stop),
            Self::Start { .. } | Self::Close => None,
        }
    }
}

/// A join that got as far as choosing the other computer and hasn't ended.
/// The app keeps it in its own folder, so that the card goes on with it after
/// a restart.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Note {
    /// The fingerprint of the computer that is joined.
    pub computer: String,
    pub name: Option<String>,
}

/// The file that keeps the [`Note`]. It holds null while there is none.
pub const NOTE_FILE: &str = "main-computer.json";

/// What [`Held::follow`] goes by.
pub struct Facts<'a> {
    /// Seconds on a clock that only goes forward.
    pub now: f64,
    pub computers: &'a Computers,
    /// Whether this computer's CortexKit has `ck hub join`; none until it
    /// has answered.
    pub commands: Option<bool>,
    /// The computers that this app has just paired, whose rows go on to what
    /// follows the pairing.
    pub ways: &'a [String],
    /// The computers that are being added with a code, until Continue is
    /// pressed on them.
    pub arriving: &'a [String],
    /// Whether a window shows the page.
    pub in_sight: bool,
}

/// What [`Held::follow`] came to.
#[derive(Debug, Default)]
pub struct Followed {
    /// Something the page shows is different now.
    pub changed: bool,
    pub next: Vec<Next>,
    /// When to look again though nothing else happens.
    pub wake: Option<f64>,
}

impl Followed {
    fn look_at(&mut self, at: f64) {
        self.wake = Some(self.wake.map_or(at, |wake| wake.min(at)));
    }
}

/// Which computer leads, once it is settled.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Leads {
    /// This computer joined the other one.
    Other,
    /// The other one joined this computer.
    Here,
    /// The two agreed already; the program's sentence says so.
    Agreed(String),
}

/// One run of the program.
#[derive(Debug)]
struct Session {
    number: u64,
    /// The fingerprint of the computer to join.
    hub: String,
    name: Option<String>,
    started: f64,
    /// It may join without a question when this computer has nothing.
    by_itself: bool,
    /// It goes on with a join that was begun earlier.
    resumed: bool,
    /// The person pressed Join and saw this. When the program asks and has
    /// read the same, that press is its answer.
    pressed: Option<Before>,
    /// The program's first question has its yes.
    confirmed: bool,
    /// The steps of the run before, when this one follows the same join.
    earlier: Vec<Step>,
    state: JoinState,
    /// Why the program couldn't be started.
    cant_start: Option<&'static str>,
    /// Its end has been taken into account.
    ended: bool,
}

impl Session {
    /// Whether the run does something now: its first question has an answer,
    /// or it needs none.
    fn at_work(&self) -> bool {
        self.pressed.is_some()
            || self.confirmed
            || self.resumed
            || self.state.may_have_changed()
            || (self.by_itself
                && self
                    .state
                    .before
                    .as_ref()
                    .is_some_and(|before| before.empty))
    }

    fn over(&self) -> bool {
        self.cant_start.is_some() || self.state.outcome().is_some()
    }

    /// How the run ended, with what is certain about it.
    fn end(&self) -> Option<End<'_>> {
        if let Some(words) = self.cant_start {
            return Some(End::Broken {
                words,
                goes_on: self.resumed,
            });
        }
        Some(match self.state.outcome()? {
            Outcome::Done(done) => End::Settled(Leads::Other, Some(done)),
            Outcome::Stays => End::Settled(Leads::Here, None),
            Outcome::AlreadyJoined(text) => End::Settled(Leads::Agreed(text.clone()), None),
            Outcome::Continues => End::Continues,
            Outcome::NothingToJoin => End::Nothing,
            Outcome::TooOld => End::TooOld,
            Outcome::NotNow { changed } | Outcome::Stopped { changed } => {
                if *changed {
                    End::Waits
                } else {
                    End::Unchanged
                }
            }
            Outcome::Failed(failed) => End::Failed(failed),
            Outcome::Lost => End::Broken {
                words: LOST,
                goes_on: self.resumed || self.state.may_have_changed(),
            },
        })
    }

    /// The steps to show. A run that follows the same join as the one before
    /// starts over with steps the person has seen, so those stand until it
    /// has caught up.
    fn steps(&self) -> &[Step] {
        let steps = self.state.steps();
        let caught_up = self
            .earlier
            .last()
            .is_none_or(|last| steps.iter().any(|step| step.phase == last.phase));
        if caught_up || self.state.question().is_some() {
            steps
        } else {
            &self.earlier
        }
    }

    /// The question of `kind` that is open now.
    fn asks(&self, kind: QuestionKind) -> Option<&Question> {
        self.state
            .question()
            .filter(|question| question.kind == kind)
    }

    /// Whether the person can still leave without a trace. From the choice of
    /// the other computer on, something may have changed.
    fn can_cancel(&self) -> bool {
        !self.over()
            && matches!(
                self.state.phase(),
                Some(Phase::WaitingForComputer | Phase::WaitingToBeJoined)
            )
    }
}

enum End<'a> {
    Settled(Leads, Option<&'a Done>),
    Continues,
    Nothing,
    TooOld,
    /// Left or stopped, with nothing changed.
    Unchanged,
    /// This computer uses the other one already, and its own things wait.
    Waits,
    Failed(&'a Failed),
    /// The program couldn't be started, or stopped without a word.
    Broken {
        words: &'static str,
        /// Something may have changed, so the next run goes on with it.
        goes_on: bool,
    },
}

/// Settling the main computer as a step in the row of a computer that was
/// just paired.
#[derive(Clone, Debug, PartialEq)]
struct Settling {
    /// The main computer the paired one uses.
    hub: String,
    since: f64,
    /// [`FINDING_OUT`] is over.
    waited: bool,
    leads: Option<Leads>,
    /// The Fonsos that are called something else now.
    renamed: Vec<(String, String)>,
    /// The person went on from this step.
    over: bool,
}

/// All the app knows about settling the main computer.
#[derive(Debug, Default)]
pub struct Held {
    session: Option<Session>,
    /// How many runs there were, which numbers the next.
    runs: u64,
    /// What this computer has, as a run last read it.
    before: Option<Before>,
    /// The steps in the rows of paired computers, by their fingerprints.
    settling: BTreeMap<String, Settling>,
    /// The main computer settled last, and when, while the conflict with it
    /// may still be named.
    settled: Option<(String, f64)>,
    /// Main computers the person left or that refused: with these, this
    /// computer doesn't join by itself again.
    asked: BTreeSet<String>,
    /// Since when no window has shown a question that is open.
    unseen: Option<f64>,
    /// This computer's `ck` is from before the stream.
    too_old: bool,
    /// The join to go on with after a restart.
    note: Option<Note>,
    /// The join the note names was taken up since the app started.
    taken_up: bool,
    /// The main computer the page last started finding out about by itself,
    /// and when. One that ends at once isn't started over and over.
    found_out: Option<(String, f64)>,
    arriving: Arriving,
}

impl Held {
    /// What the app holds at its start, with the note it kept.
    pub fn starting(note: Option<Note>) -> Self {
        Self {
            note,
            ..Self::default()
        }
    }

    /// The note to keep now.
    pub fn note(&self) -> Option<&Note> {
        self.note.as_ref()
    }

    /// Whether this page settles it. Otherwise the card with the two
    /// commands stands ([`super::hub`]): for a `ck` from before the stream,
    /// and until the service has said what it has.
    pub fn serves(&self, commands: Option<bool>) -> bool {
        commands == Some(true) && !self.too_old
    }

    /// This computer's `ck` is from before the stream, for a picture.
    pub fn is_too_old(&mut self) {
        self.too_old = true;
    }

    /// Applies one line of the run `number`. Returns whether anything the
    /// page shows changed.
    pub fn heard(&mut self, number: u64, line: Line) -> bool {
        let Some(session) = self.run(number) else {
            return false;
        };
        let changed = session.state.apply(line);
        if let Some(before) = &session.state.before {
            self.before = Some(before.clone());
        }
        changed
    }

    /// The program of the run `number` has ended.
    pub fn process_ended(&mut self, number: u64, exit_code: Option<i32>) -> bool {
        let Some(session) = self.run(number) else {
            return false;
        };
        session.state.process_ended(exit_code);
        true
    }

    /// The program of the run `number` couldn't be started, for the reason
    /// in `words`.
    pub fn cant_start(&mut self, number: u64, words: &'static str) -> bool {
        let Some(session) = self.run(number) else {
            return false;
        };
        session.cant_start = Some(words);
        true
    }

    fn run(&mut self, number: u64) -> Option<&mut Session> {
        self.session
            .as_mut()
            .filter(|session| session.number == number)
    }

    /// Goes on with what happened since the last call.
    pub fn follow(&mut self, facts: &Facts<'_>) -> Followed {
        let mut done = Followed::default();
        if !self.serves(facts.commands) {
            done.changed = !self.settling.is_empty();
            self.settling.clear();
            return done;
        }
        self.take_end(facts.now, &mut done);
        if self.too_old {
            self.settling.clear();
            done.changed = true;
            return done;
        }
        // Without the inventory nothing is known of any conflict, neither
        // that one is there nor that one is gone.
        if let Some(inventory) = &facts.computers.inventory {
            self.arriving.follow(facts, &mut done);
            let found = self.arriving.groups(inventory);
            self.follow_conflicts(&found, facts, &mut done);
            self.follow_rows(&found, facts, &mut done);
        }
        self.answer_pressed(&mut done);
        self.close_unseen(facts, &mut done);
        self.go_on(facts, &mut done);
        if let Some(inventory) = &facts.computers.inventory {
            self.start_finding(&self.arriving.groups(inventory), facts, &mut done);
        }
        done
    }

    /// Takes the end of a run into account, once.
    fn take_end(&mut self, now: f64, done: &mut Followed) {
        let Some(session) = self.session.as_mut() else {
            return;
        };
        if session.state.may_have_changed() && !session.ended {
            let note = Note {
                computer: session.hub.clone(),
                name: session.name.clone(),
            };
            self.note = Some(note);
            self.taken_up = true;
        }
        if session.ended || !session.over() {
            return;
        }
        session.ended = true;
        done.changed = true;
        let hub = session.hub.clone();
        let at_work = session.at_work();
        match session.end() {
            Some(End::Settled(leads, end)) => {
                let renamed: Vec<_> = end
                    .into_iter()
                    .flat_map(Done::renamed)
                    .map(|(old, new)| (old.to_owned(), new.to_owned()))
                    .collect();
                for step in self.settling.values_mut().filter(|step| step.hub == hub) {
                    step.leads = Some(leads.clone());
                    step.renamed.clone_from(&renamed);
                }
                self.note = None;
                self.settled = Some((hub, now));
                // Nobody saw this run do anything, so its end says nothing.
                if !at_work {
                    self.session = None;
                }
            }
            Some(End::Nothing) => {
                self.note = None;
                self.session = None;
            }
            Some(End::TooOld) => {
                self.too_old = true;
                self.session = None;
            }
            Some(End::Unchanged) => {
                self.note = None;
                self.asked.insert(hub);
                self.session = None;
            }
            Some(End::Failed(failed)) => {
                if !failed.changed {
                    self.note = None;
                }
                self.asked.insert(hub);
            }
            Some(End::Waits | End::Broken { .. } | End::Continues) | None => {
                self.asked.insert(hub);
            }
        }
    }

    /// The conflict with a main computer is gone. When this computer didn't
    /// do it, the other one has joined this one.
    fn follow_conflicts(&mut self, found: &[Group<'_>], facts: &Facts<'_>, done: &mut Followed) {
        let named = |hub: &str| found.iter().any(|group| group.hub == hub);
        if let Some((hub, at)) = &self.settled {
            let until = at + LAGS;
            if !named(hub) || facts.now >= until {
                self.settled = None;
                done.changed = true;
            } else {
                done.look_at(until);
            }
        }
        self.asked.retain(|hub| named(hub));
        let gone = |hub: &str| !named(hub);
        if let Some(session) = &self.session {
            let failed_unchanged = matches!(
                session.end(),
                Some(
                    End::Failed(Failed { changed: false, .. }) | End::Broken { goes_on: false, .. }
                )
            );
            if gone(&session.hub) && (!session.at_work() || failed_unchanged) {
                if !session.over() {
                    done.next.push(Next::Close);
                }
                self.session = None;
                done.changed = true;
            }
        }
        let busy = self.session.as_ref().map(|session| session.hub.as_str());
        for step in self.settling.values_mut() {
            if step.leads.is_none() && gone(&step.hub) && busy != Some(step.hub.as_str()) {
                step.leads = Some(Leads::Here);
                done.changed = true;
            }
        }
    }

    /// The rows of computers that were just paired: a conflict begins this
    /// step there, and it goes with the row's way.
    fn follow_rows(&mut self, found: &[Group<'_>], facts: &Facts<'_>, done: &mut Followed) {
        let before = self.settling.len();
        self.settling
            .retain(|computer, _| facts.ways.contains(computer));
        done.changed |= self.settling.len() != before;
        for computer in facts.ways {
            let Some(group) = found.iter().find(|group| {
                group
                    .members
                    .iter()
                    .any(|member| member.fingerprint == *computer)
            }) else {
                continue;
            };
            let same = self
                .settling
                .get(computer)
                .is_some_and(|step| step.hub == group.hub || step.over || step.leads.is_some());
            if same {
                continue;
            }
            let step = Settling {
                hub: group.hub.to_owned(),
                since: facts.now,
                waited: false,
                leads: None,
                renamed: Vec::new(),
                over: false,
            };
            self.settling.insert(computer.clone(), step);
            done.changed = true;
        }
        for step in self.settling.values_mut() {
            if step.waited || step.over || step.leads.is_some() {
                continue;
            }
            let until = step.since + FINDING_OUT;
            if facts.now >= until {
                step.waited = true;
                done.changed = true;
            } else {
                done.look_at(until);
            }
        }
    }

    /// The program asks whether to join, and the person pressed Join before
    /// it did. The press counts while this computer still has what it named.
    fn answer_pressed(&mut self, done: &mut Followed) {
        let Some(session) = self.session.as_mut() else {
            return;
        };
        if session.over() || session.asks(QuestionKind::ConfirmJoin).is_none() {
            return;
        }
        let Some(pressed) = session.pressed.take() else {
            return;
        };
        done.changed = true;
        if session.state.before.as_ref() == Some(&pressed) {
            done.next
                .extend(answer(session, QuestionKind::ConfirmJoin, true));
        }
    }

    /// Leaves a question that no window has shown for [`UNSEEN`], and a
    /// failure that changed nothing with it, so the card starts afresh when
    /// the person comes back.
    fn close_unseen(&mut self, facts: &Facts<'_>, done: &mut Followed) {
        let waits = self.session.as_ref().is_some_and(|session| {
            session.state.question().is_some()
                || matches!(
                    session.end(),
                    Some(
                        End::Failed(Failed { changed: false, .. })
                            | End::Broken { goes_on: false, .. }
                    )
                )
        });
        if facts.in_sight || !waits {
            self.unseen = None;
            return;
        }
        let until = *self.unseen.get_or_insert(facts.now) + UNSEEN;
        if facts.now < until {
            done.look_at(until);
            return;
        }
        self.unseen = None;
        done.changed = true;
        let Some(session) = self.session.as_mut() else {
            return;
        };
        if session.over() {
            self.session = None;
        } else if let Some(id) = session.state.question().map(|question| question.id.clone()) {
            session.state.answered(&id);
            done.next.push(Next::Close);
        }
    }

    /// Goes on with a join: one that was under way when the app closed, and
    /// one whose program reached its time limit.
    fn go_on(&mut self, facts: &Facts<'_>, done: &mut Followed) {
        match &self.session {
            None => {
                if let Some(note) = self.note.clone().filter(|_| !self.taken_up) {
                    self.taken_up = true;
                    let next = self.resume(note, Vec::new(), facts.now);
                    done.next.push(next);
                    done.changed = true;
                }
            }
            Some(session) if matches!(session.end(), Some(End::Continues)) => {
                let at = session.started + AGAIN;
                if facts.now < at {
                    done.look_at(at);
                    return;
                }
                let note = Note {
                    computer: session.hub.clone(),
                    name: session.name.clone(),
                };
                let earlier = session.steps().to_vec();
                let next = self.resume(note, earlier, facts.now);
                done.next.push(next);
                done.changed = true;
            }
            Some(_) => {}
        }
    }

    /// Starts finding out about a conflict that nothing runs for yet: the one
    /// of a computer that was just paired first, and otherwise the first the
    /// page shows. The program then stands at its question with nothing
    /// changed, so this needs nobody's yes.
    fn start_finding(&mut self, found: &[Group<'_>], facts: &Facts<'_>, done: &mut Followed) {
        if self.session.is_some() {
            return;
        }
        let paired = |group: &&Group<'_>| {
            let inventory = facts.computers.inventory.as_ref();
            super::details(inventory, group.hub).is_some()
        };
        let wanted = |group: &&Group<'_>| {
            self.settled
                .as_ref()
                .is_none_or(|(hub, _)| hub != group.hub)
        };
        let in_row = |group: &&Group<'_>| {
            self.settling
                .values()
                .any(|step| step.hub == group.hub && step.leads.is_none() && !step.over)
        };
        let mut joinable = found.iter().filter(paired).filter(wanted);
        let next = joinable
            .clone()
            .find(in_row)
            .or_else(|| joinable.next().filter(|_| facts.in_sight));
        let Some(group) = next else {
            return;
        };
        if let Some((hub, at)) = &self.found_out
            && hub == group.hub
            && facts.now < at + AGAIN
        {
            done.look_at(at + AGAIN);
            return;
        }
        self.found_out = Some((group.hub.to_owned(), facts.now));
        let name = group.name(facts.computers).map(Called::into_label);
        let paired_here = in_row(&group);
        let by_itself = BY_ITSELF && paired_here && !self.asked.contains(group.hub);
        let next = self.start(group.hub.to_owned(), name, by_itself, None, facts.now);
        done.next.push(next);
        done.changed = true;
    }

    fn start(
        &mut self,
        hub: String,
        name: Option<String>,
        by_itself: bool,
        pressed: Option<Before>,
        now: f64,
    ) -> Next {
        let args = join::start_args(&hub, by_itself);
        self.begin(
            Session {
                number: 0,
                hub,
                name,
                started: now,
                by_itself,
                resumed: false,
                pressed,
                confirmed: false,
                earlier: Vec::new(),
                state: JoinState::default(),
                cant_start: None,
                ended: false,
            },
            args,
        )
    }

    fn resume(&mut self, note: Note, earlier: Vec<Step>, now: f64) -> Next {
        self.begin(
            Session {
                number: 0,
                hub: note.computer,
                name: note.name,
                started: now,
                by_itself: false,
                resumed: true,
                pressed: None,
                confirmed: false,
                earlier,
                state: JoinState::default(),
                cant_start: None,
                ended: false,
            },
            join::resume_args(),
        )
    }

    fn begin(&mut self, session: Session, args: Vec<String>) -> Next {
        self.runs += 1;
        let number = self.runs;
        self.session = Some(Session { number, ..session });
        self.unseen = None;
        Next::Start { number, args }
    }

    /// The operation that a press of `action` on the card about the main
    /// computer `hub` stands for, over the daemon connection `link`. It names
    /// what the person was shown, so that a press drawn for something else
    /// does nothing. None for a press that only changes what the page shows.
    pub fn operation(&self, hub: &str, action: Action, link: Option<u64>) -> Option<Operation> {
        let report = || {
            let report = self.at(hub)?.state.report.as_ref()?;
            Some(report.report.report_digest.clone())
        };
        let (answer, shown) = match action {
            Action::Join | Action::TryAgain => {
                let before = self.before.as_ref().map(|before| format!("{before:?}"));
                ("join", before)
            }
            Action::Confirm | Action::NotNow => {
                let asked = self.at(hub)?.asks(QuestionKind::ConfirmReport)?;
                let answer = if action == Action::Confirm {
                    "join"
                } else {
                    "not_now"
                };
                (answer, Some(format!("{:?}{:?}", report(), asked.body)))
            }
            Action::GoOn => ("resume", None),
            Action::Cancel => ("cancel", None),
            Action::Done => return None,
        };
        let shown = shown.map(|shown| {
            let digest = Sha256::digest(shown.as_bytes());
            digest.iter().map(|byte| format!("{byte:02x}")).collect()
        });
        let choice = serde_json::json!({
            "answer": answer,
            "report": shown.unwrap_or_else(String::new),
            "link": link,
        });
        Some(Operation {
            kind: "hub.join",
            target: hub.to_owned(),
            choice: choice.to_string(),
        })
    }

    /// A press of `action` on the card about `hub`, which the input gate has
    /// admitted. `name` is what the card calls that computer.
    pub fn press(&mut self, hub: &str, action: Action, name: Option<&str>, now: f64) -> Vec<Next> {
        match action {
            Action::Join => {
                if self.busy() {
                    return Vec::new();
                }
                if let Some(session) = self
                    .session
                    .as_mut()
                    .filter(|session| session.hub == hub && !session.over())
                {
                    if session.asks(QuestionKind::ConfirmJoin).is_some() {
                        return answer(session, QuestionKind::ConfirmJoin, true)
                            .into_iter()
                            .collect();
                    }
                    // What the person saw, which an earlier run may have read:
                    // this one asks again if it reads anything else.
                    session.pressed.clone_from(&self.before);
                    return Vec::new();
                }
                self.join_again(hub, name, now)
            }
            Action::TryAgain if self.busy() => Vec::new(),
            Action::TryAgain => self.join_again(hub, name, now),
            Action::GoOn => {
                if self.at(hub).is_none_or(|session| !session.over()) {
                    return Vec::new();
                }
                let note = Note {
                    computer: hub.to_owned(),
                    name: name.map(str::to_owned),
                };
                vec![self.resume(note, Vec::new(), now)]
            }
            Action::Confirm | Action::NotNow => self
                .session
                .as_mut()
                .filter(|session| session.hub == hub && !session.over())
                .and_then(|session| {
                    let yes = action == Action::Confirm;
                    answer(session, QuestionKind::ConfirmReport, yes)
                })
                .into_iter()
                .collect(),
            Action::Cancel => {
                let cancels = self.at(hub).is_some_and(Session::can_cancel);
                cancels.then_some(Next::Stop).into_iter().collect()
            }
            Action::Done => {
                if self.at(hub).is_some_and(Session::over) {
                    self.session = None;
                }
                Vec::new()
            }
        }
    }

    /// Starts a run that the press just made answers, once it has read the
    /// same as the person saw. What was never read can't be answered for, so
    /// then the run stops at its question.
    fn join_again(&mut self, hub: &str, name: Option<&str>, now: f64) -> Vec<Next> {
        let pressed = self.before.clone();
        let name = name.map(str::to_owned);
        vec![self.start(hub.to_owned(), name, false, pressed, now)]
    }

    /// The person goes on from this step in the row of `computer`. A choice
    /// that is left there stands at the top of the page.
    pub fn leave_row(&mut self, computer: &str) {
        let Some(step) = self.settling.get_mut(computer) else {
            return;
        };
        step.over = true;
        if step.leads.is_some() {
            let hub = step.hub.clone();
            if self.at(&hub).is_some_and(Session::over) {
                self.session = None;
            }
        }
    }

    /// The main computer that the step in the row of `computer` is about,
    /// while the row shows it.
    pub fn row_hub(&self, computer: &str) -> Option<&str> {
        let step = self.settling.get(computer).filter(|step| !step.over)?;
        Some(&step.hub)
    }

    /// Whether a run does something that another must not cross, or left
    /// this computer's own things waiting.
    fn busy(&self) -> bool {
        self.session
            .as_ref()
            .is_some_and(|session| match session.end() {
                None => session.at_work() && session.asks(QuestionKind::ConfirmJoin).is_none(),
                Some(End::Failed(failed)) => failed.changed,
                Some(End::Waits | End::Continues | End::Broken { goes_on: true, .. }) => true,
                Some(_) => false,
            })
    }

    /// The run about the main computer `hub`.
    fn at(&self, hub: &str) -> Option<&Session> {
        self.session.as_ref().filter(|session| session.hub == hub)
    }
}

/// The answer to the open question of `kind`: its first choice that isn't
/// the way out, or the way out.
fn answer(session: &mut Session, kind: QuestionKind, yes: bool) -> Option<Next> {
    let question = session.asks(kind)?;
    let id = question.id.clone();
    let choice = if yes {
        let leave = question.leave.as_deref();
        let at = question
            .choices
            .iter()
            .position(|choice| Some(choice.label.as_str()) != leave)?;
        Some(at)
    } else {
        None
    };
    session.state.answered(&id);
    session.confirmed |= yes;
    Some(Next::Answer { id, choice })
}
