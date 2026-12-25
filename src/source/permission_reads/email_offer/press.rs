//! One press of Allow sending, as far as the senders go: the press reads
//! the senders of the computer the reviewed rule sends through once more,
//! over the same connection and under the same watch, and only a read that
//! leaves the reviewed rule exactly as drawn hands it on, once
//! ([`Data::take_email_press_match`]). Asking the input gate, using the
//! press's authorization and saving the rule are the save's to do.
//!
//! Each press has a read of its own, named by an [`AttemptId`] no other
//! press is given, even one made over exactly the same choices. No press
//! reads while a change the watch told of hasn't been read yet. A read
//! ends without a match, for good, as soon as anything it stood on goes:
//! the form closes, is covered or chooses another computer; the watch
//! changes or ends; the computer's connection or offers change; the Fonso
//! moves, even if it moves back before the read answers; or the senders
//! held change under it. A reply that comes after that counts for nothing.
//!
//! A read that fails, or answers with senders that can't be trusted whole,
//! makes the whole offer a failed one, and the senders are read once more.
//! One that answers with other senders than were drawn ends without a
//! match, and its senders are taken in as any read's, so the form shows
//! what is offered now. Only a read that leaves the reviewed rule exactly as
//! drawn matches. A press read that answers after a read begun later was
//! taken in, such as another form's press, changes nothing offered: it
//! can only match the senders that later read gave.

use alfonso_core::panes::email_rule::{Form, MethodKind, Review, Senders};
use alfonso_core::wire::connection_rules::email::EmailRule;
use alfonso_core::wire::connections::email_senders::{OverviewRead, OverviewTag};

use super::super::pairs::PermissionsAt;
use super::{Opening, Residence, Route, Transport, Way, computers, current, read, residence};
use crate::source::Data;
use crate::state::App;

/// Names one press's read of the senders. No two presses share one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(crate) struct AttemptId(u64);

/// Where a press's read stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PressRead {
    /// It hasn't answered: the drawn review stays, and can't be pressed.
    Reading,
    /// It left the reviewed rule exactly as drawn: the match waits to be
    /// taken, once.
    Matched,
    /// It ended without a match. The press is spent for nothing: only a new
    /// press can read again.
    Retired,
}

/// Why a press's read ended without a match. Said only in the log, and to
/// tests.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Why {
    /// The read failed, or its senders can't be trusted whole.
    ReadFailed,
    /// The read gave other senders than the rule was reviewed over.
    Changed,
    /// The watch said the overview changed after the press.
    WatchChanged,
    /// The watch ended.
    WatchEnded,
    /// The computer's connection or offers changed.
    RouteChanged,
    /// The Fonso moved, or its place can no longer be trusted.
    FonsoMoved,
    /// The form closed, was covered, or chose another computer.
    Closed,
    /// A read of the senders taken in after the press changed them.
    SnapshotChanged,
    /// Another press took the computer and Fonso to save a rule first.
    Reserved,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    Reading,
    Matched,
    Retired(Why),
}

/// Everything a press stood on, as it stood at the press.
#[derive(Clone)]
struct Bound {
    opening: Opening,
    machine: String,
    way: Way,
    /// The watch's number, and how many changes it had told of.
    watch: u64,
    changes: u64,
    agent: String,
    residence: Residence,
}

impl Bound {
    /// Whether everything the press stood on still stands, and if not, why.
    fn check(&self, data: &Data) -> Result<(), Why> {
        let offers = &data.permission_reads.offers;
        if offers
            .openings
            .get(&self.opening)
            .and_then(Option::as_deref)
            != Some(self.machine.as_str())
        {
            return Err(Why::Closed);
        }
        let Some(watched) = offers.computers.get(&self.machine) else {
            return Err(Why::Closed);
        };
        if !watched
            .over
            .as_ref()
            .is_some_and(|over| over.same(&self.way))
            || !current(data, &self.machine, &self.way)
        {
            return Err(Why::RouteChanged);
        }
        match &watched.watch {
            Some(watch) if watch.number == self.watch && watch.open => {
                if watch.changes != self.changes {
                    return Err(Why::WatchChanged);
                }
            }
            _ => return Err(Why::WatchEnded),
        }
        let now = computers(data).and_then(|computers| residence(data, &computers, &self.agent));
        if now.as_ref() != Some(&self.residence) {
            return Err(Why::FonsoMoved);
        }
        Ok(())
    }
}

/// One press's read of the senders.
pub(super) struct Attempt {
    bound: Bound,
    /// The form as it was drawn when pressed, and what was typed under To.
    form: Form,
    typed: String,
    review: Review,
    rule: EmailRule,
    /// The tag of the overview read with the press's senders.
    tag: OverviewTag,
    /// The senders the read matched with.
    matched: Option<Senders>,
    state: State,
}

impl Attempt {
    pub(super) fn opening(&self) -> Opening {
        self.bound.opening
    }

    fn live(&self) -> bool {
        matches!(self.state, State::Reading | State::Matched)
    }

    /// Whether `read`, in place of the senders the form was drawn with,
    /// leaves the reviewed rule exactly as it was: the same accounts, drawn
    /// the same, in any order, saved in the order reviewed, with the same
    /// sentence. The form's own rules for a newer read decide.
    fn leaves_review(&self, read: &Senders) -> bool {
        let mut offer = self.form.offer().clone();
        for computer in &mut offer.computers {
            if computer.machine_id != self.bound.machine {
                continue;
            }
            for method in &mut computer.methods {
                if method.kind == MethodKind::Gmail {
                    method.senders = read.clone();
                }
            }
        }
        let mut form = self.form.clone();
        form.refresh(offer);
        form.review(&self.typed).as_ref() == Some(&self.review)
    }
}

/// Ends, without a match, every live press read on `machine` but the one
/// numbered `keep`.
pub(super) fn retire_on(
    presses: &mut std::collections::BTreeMap<u64, Attempt>,
    machine: &str,
    keep: Option<u64>,
    why: Why,
) {
    for (serial, attempt) in presses.iter_mut() {
        if attempt.bound.machine == machine && Some(*serial) != keep && attempt.live() {
            retire(attempt, why);
        }
    }
}

/// Ends, without a match, the live press read of the form in `opening`.
pub(super) fn retire_opening(
    presses: &mut std::collections::BTreeMap<u64, Attempt>,
    opening: Opening,
    why: Why,
) {
    for attempt in presses.values_mut() {
        if attempt.bound.opening == opening && attempt.live() {
            retire(attempt, why);
        }
    }
}

fn retire(attempt: &mut Attempt, why: Why) {
    alfonso_core::log_line!("email offer: a press's sender read ended without a match: {why:?}");
    attempt.state = State::Retired(why);
}

/// Ends, without a match, every live press read whose press no longer
/// stands.
pub(super) fn check(data: &mut Data) {
    let ended: Vec<(u64, Why)> = data
        .permission_reads
        .offers
        .presses
        .iter()
        .filter(|(_, attempt)| attempt.live())
        .filter_map(|(serial, attempt)| attempt.bound.check(data).err().map(|why| (*serial, why)))
        .collect();
    let presses = &mut data.permission_reads.offers.presses;
    for (serial, why) in ended {
        if let Some(attempt) = presses.get_mut(&serial) {
            retire(attempt, why);
        }
    }
}

impl App {
    /// The press on Allow sending in the form open in `opening`, drawn as
    /// `form` with `typed` under To, which the caller's gate has already
    /// authorized without using. Reads the senders of the computer the
    /// reviewed rule sends through once more, over the connection and
    /// under the watch they were drawn from. None, and nothing read, unless
    /// the form was drawn over exactly what is offered now and reviews a
    /// rule that can be saved, through the computer the form chose, with
    /// senders a press may rely on, for a Fonso whose place can be trusted;
    /// none either while the form's previous press is still reading or its
    /// match waits to be taken.
    pub(crate) fn start_email_press_read(
        &mut self,
        opening: Opening,
        form: &Form,
        typed: &str,
    ) -> Option<AttemptId> {
        if self.sample() {
            return None;
        }
        let live = self.live.as_ref()?;
        let data = &mut self.data;
        let review = form.review(typed)?;
        let rule = review.rule()?;
        let machine = review.computer.clone();
        if *form.offer() != data.email_offer() || !data.email_senders_usable(&machine) {
            return None;
        }
        let offers = &data.permission_reads.offers;
        if offers.openings.get(&opening).and_then(Option::as_deref) != Some(machine.as_str())
            || offers
                .presses
                .values()
                .any(|attempt| attempt.bound.opening == opening && attempt.live())
        {
            return None;
        }
        let computers = computers(data)?;
        let residence = residence(data, &computers, &review.agent_id)?;
        let watched = offers.computers.get(&machine)?;
        let way = watched.over.clone()?;
        let watch = watched.watch.as_ref()?;
        let bound = Bound {
            opening,
            machine: machine.clone(),
            way: way.clone(),
            watch: watch.number,
            changes: watch.changes,
            agent: review.agent_id.clone(),
            residence,
        };
        let transport = Transport::of(live, &way, &machine)?;
        let offers = &mut data.permission_reads.offers;
        // The form's earlier presses, all ended, are let go.
        offers
            .presses
            .retain(|_, attempt| attempt.bound.opening != opening);
        let serial = offers.next_serial();
        let tag = OverviewTag::new(machine, way.generation(), serial);
        offers.presses.insert(
            serial,
            Attempt {
                bound,
                form: form.clone(),
                typed: typed.to_owned(),
                review,
                rule,
                tag: tag.clone(),
                matched: None,
                state: State::Reading,
            },
        );
        read(live, transport, tag, move |data, senders, overview| {
            landed(data, serial, senders, overview);
        });
        Some(AttemptId(serial))
    }
}

/// Takes in the reply to the press read numbered `serial`.
fn landed(data: &mut Data, serial: u64, senders: Senders, overview: OverviewRead) {
    let Some(attempt) = data.permission_reads.offers.presses.get(&serial) else {
        return;
    };
    if attempt.state != State::Reading {
        // It ended without a match while the read was on its way.
        return;
    }
    let stands = attempt.bound.check(data);
    let offers = &mut data.permission_reads.offers;
    let Some(attempt) = offers.presses.get_mut(&serial) else {
        return;
    };
    if let Err(why) = stands {
        retire(attempt, why);
        return;
    }
    let machine = attempt.bound.machine.clone();
    let read = overview.enrich(&attempt.tag, &senders).unwrap_or(senders);
    let Some(watched) = offers.computers.get_mut(&machine) else {
        return;
    };
    if serial <= watched.applied {
        // A read begun after this one was taken in first, as another
        // form's press can be: this older answer changes nothing offered,
        // and matches only the senders that newer read gave too.
        if read.list().is_some() && read == watched.senders && attempt.leaves_review(&read) {
            attempt.state = State::Matched;
            attempt.matched = Some(read);
        } else if read.list().is_none() {
            retire(attempt, Why::ReadFailed);
        } else {
            retire(attempt, Why::Changed);
        }
        return;
    }
    watched.applied = serial;
    if read.list().is_none() {
        // Nothing on the offer can be relied on now: it shows as failed,
        // and the senders are read once more.
        watched.senders = Senders::invalid();
        watched.fresh = false;
        watched.due = true;
        retire_on(&mut offers.presses, &machine, None, Why::ReadFailed);
        return;
    }
    let matched = attempt.leaves_review(&read);
    if matched {
        attempt.state = State::Matched;
        attempt.matched = Some(read.clone());
    } else {
        retire(attempt, Why::Changed);
    }
    if read != watched.senders {
        retire_on(
            &mut offers.presses,
            &machine,
            Some(serial),
            Why::SnapshotChanged,
        );
    }
    watched.senders = read;
    watched.fresh = true;
}

/// The reviewed rule a press's read matched, handed on once, to be saved
/// on the computer it sends through. It names the press and the form it
/// was made in, and what it stood on, for the save's own last checks.
pub(crate) struct Matched {
    attempt: AttemptId,
    bound: Bound,
    review: Review,
    rule: EmailRule,
    senders: Senders,
}

impl Matched {
    pub(crate) fn attempt(&self) -> AttemptId {
        self.attempt
    }

    pub(crate) fn opening(&self) -> Opening {
        self.bound.opening
    }

    /// The review the press was made on, exactly as drawn.
    pub(crate) fn review(&self) -> &Review {
        &self.review
    }

    /// The one `rules.add` the review describes, whose operation the press
    /// authorized.
    pub(crate) fn rule(&self) -> &EmailRule {
        &self.rule
    }

    /// The computer the rule is saved on, as its reservation and its owed
    /// read name it.
    pub(crate) fn at(&self) -> PermissionsAt {
        match self.bound.way {
            Way::Here { .. } => PermissionsAt::Here,
            Way::Paired(_) => PermissionsAt::Paired(self.bound.machine.clone()),
        }
    }

    /// The Fonso the rule is for.
    pub(crate) fn agent(&self) -> &str {
        &self.bound.agent
    }

    /// This computer's connection the senders were read over, by its
    /// number; none for a paired computer.
    pub(crate) fn local_link(&self) -> Option<u64> {
        match self.bound.way {
            Way::Here { link } => Some(link),
            Way::Paired(_) => None,
        }
    }

    /// The paired computer's link and offers the senders were read over;
    /// none for this computer.
    pub(crate) fn paired_route(&self) -> Option<&Route> {
        match &self.bound.way {
            Way::Here { .. } => None,
            Way::Paired(route) => Some(route),
        }
    }

    /// Whether everything the match stood on still stands now: the form
    /// still chooses the computer, the same watch is open and has told of
    /// no change since the press, no read of the senders is due or on its
    /// way, the same connection reaches the computer with the same offers,
    /// the Fonso hasn't moved, and the senders held are the ones the read
    /// matched with.
    pub(crate) fn stands(&self, data: &Data) -> bool {
        self.bound.check(data).is_ok()
            && data
                .permission_reads
                .offers
                .computers
                .get(&self.bound.machine)
                .is_some_and(|watched| watched.settled() && watched.senders == self.senders)
    }
}

impl Data {
    /// Where the press read `attempt` stands; none once its match was
    /// taken, or once its form let it go.
    pub(crate) fn email_press(&self, attempt: AttemptId) -> Option<PressRead> {
        let attempt = self.permission_reads.offers.presses.get(&attempt.0)?;
        Some(match attempt.state {
            State::Reading => PressRead::Reading,
            State::Matched => PressRead::Matched,
            State::Retired(_) => PressRead::Retired,
        })
    }

    /// Whether the form in `opening` has a press whose read hasn't
    /// answered, or whose match waits to be taken: Allow sending can't be
    /// pressed again meanwhile.
    pub(crate) fn email_press_live(&self, opening: Opening) -> bool {
        self.permission_reads
            .offers
            .presses
            .values()
            .any(|attempt| attempt.bound.opening == opening && attempt.live())
    }

    /// The match of the press read `attempt`, once, while everything it
    /// stood on still stands. None for a read still on its way, one that
    /// ended without a match, or one already taken.
    pub(crate) fn take_email_press_match(&mut self, attempt: AttemptId) -> Option<Matched> {
        check(self);
        let presses = &mut self.permission_reads.offers.presses;
        if presses.get(&attempt.0)?.state != State::Matched {
            return None;
        }
        let taken = presses.remove(&attempt.0)?;
        Some(Matched {
            attempt,
            bound: taken.bound,
            review: taken.review,
            rule: taken.rule,
            senders: taken.matched?,
        })
    }

    /// Why the press read `attempt` ended without a match, for a test.
    #[cfg(test)]
    pub(super) fn email_press_why(&self, attempt: AttemptId) -> Option<Why> {
        match self.permission_reads.offers.presses.get(&attempt.0)?.state {
            State::Retired(why) => Some(why),
            State::Reading | State::Matched => None,
        }
    }
}
