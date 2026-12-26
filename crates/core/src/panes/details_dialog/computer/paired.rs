//! A move to another computer of an Alfonso that a paired computer holds,
//! and of one whose move started on a paired computer: where each read
//! goes, which list a fresh opening of the details found the move in, and
//! the link the move is followed over.
//!
//! A move started on a paired computer is followed there, over the link it
//! was captured on, whoever holds the Alfonso later. A new link to the same
//! pair is used only once a fresh status read over it has answered for the
//! same move; a computer paired again, or gone, leaves the move unavailable
//! here, and nothing is asked of the new holder or of this computer
//! instead. Nothing is ever sent again on its own.

use super::super::shown_source::ComputerLink;
use super::{ANOTHER, Follow, Listing, Picker, Tile, tiles};
use crate::computer_labels::Machines;
use crate::panes::approval_key;
use crate::wire::agent_move::{self as wire, Failure, Move, SOURCE};
use crate::wire::archive::{Target, Targets};
use crate::wire::health::ModuleNames;

/// What the choice says when a start the person pressed was never sent.
pub const NOT_STARTED: &str = "The move didn\u{2019}t start.";

/// The paired computer a followed move started on, with the link it was
/// captured on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Origin {
    pub link: ComputerLink,
    /// Its name as shown, for the row's words.
    pub name: Option<String>,
}

impl Origin {
    /// Its name in a sentence.
    pub fn named(&self) -> &str {
        self.name
            .as_deref()
            .filter(|name| !name.trim().is_empty())
            .unwrap_or(ANOTHER)
    }
}

/// Where one of the row's reads goes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum At {
    /// This computer, as for every move before.
    Here,
    /// The computer that holds the Alfonso now, over the link the Alfonso
    /// is read through.
    Holder,
    /// The computer the followed move started on, over its link of that
    /// generation.
    Origin(ComputerLink),
}

/// The link to the followed move's starting computer, as the app holds it
/// now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Link {
    /// The link the move was captured on.
    Same,
    /// A new link to the same pair, by its generation.
    New(u64),
    /// A link to the same pair, the captured one or a new one, whose offers
    /// aren't known yet: nothing can be read over it until they are.
    Waiting,
    /// No link, or the computer there was paired again.
    Gone,
}

/// The paired holder's own list of moves: whether it was asked, and what
/// it showed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) enum Check {
    #[default]
    Idle,
    /// Due, for the holder named, whose move it would be.
    Queued(Origin),
    InFlight(Origin),
    /// Read: whether it shows no move leaving the holder with the Alfonso,
    /// and no row this app couldn't read.
    Read {
        clear: bool,
    },
    Failed,
    /// Read through a connection the Alfonso is no longer read through.
    Stale,
}

/// Which list a fresh opening found the followed move in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Found {
    Here,
    Holder,
}

/// The computers an Alfonso held on the paired computer `holder` may move
/// to: every member that computer lists but itself, by member id. This
/// computer is one of them.
pub fn holder_tiles(
    targets: &Targets,
    holder: &str,
    computers: &Machines<'_>,
    names: &ModuleNames,
) -> Vec<Tile> {
    tiles(targets, Some(holder), None, computers, names)
}

/// What the move does, as the person confirms it on this computer.
pub fn sentence_from(name: &str, from: &str, to: &str) -> String {
    format!("Move {name} from {from} to {to}. This computer asks you to verify it\u{2019}s you.")
}

/// The words for a move a fresh opening couldn't place: checking while one
/// of its lists is still being read, else that how it went isn't known.
pub(super) fn unsure(follow: &Follow, holder: Option<&str>) -> String {
    let computer = follow
        .origin()
        .map(Origin::named)
        .or(holder)
        .unwrap_or(ANOTHER);
    if follow.finding || matches!(follow.check, Check::Queued(_) | Check::InFlight(_)) {
        approval_key::checking(computer)
    } else {
        approval_key::outcome_unknown(computer, false)
    }
}

/// The open moves taking `agent` away from the computer that lists them.
fn leaving(moves: Vec<Move>, agent: &str) -> Vec<Move> {
    moves
        .into_iter()
        .filter(|record| record.agent_id == agent && record.side == SOURCE && record.open())
        .collect()
}

impl Follow {
    /// The paired computer the followed move started on; none for this
    /// computer.
    pub fn origin(&self) -> Option<&Origin> {
        self.origin.as_ref()
    }

    /// Whether a fresh opening found the move in more than one place, or
    /// near rows this app can't read.
    pub fn ambiguous(&self) -> bool {
        self.ambiguous
    }

    /// Whether the followed move's computer can't be reached as it was.
    pub fn origin_lost(&self) -> bool {
        self.origin_lost
    }

    /// The generation of the new link a fresh status read goes over, while
    /// it hasn't answered.
    pub fn relinking(&self) -> Option<u64> {
        self.relinking
    }

    /// Whether the followed move's computer can't be read now: its link is
    /// gone, or a new one's offers aren't known yet.
    pub(super) fn origin_unread(&self) -> bool {
        self.origin_lost || self.origin_waiting
    }

    pub fn cut_id(&self) -> Option<&str> {
        self.cut_id.as_deref()
    }

    /// The computer and key of the last start not yet accepted.
    pub fn start_key(&self) -> Option<(&str, &str)> {
        self.start_key
            .as_ref()
            .map(|(member, key)| (member.as_str(), key.as_str()))
    }

    /// The key of the last stop or try not yet accepted.
    pub fn stop_key(&self) -> Option<&str> {
        self.presses.key.as_deref()
    }

    /// The computer `member` as the list read names it.
    pub fn target(&self, member: &str) -> Option<&Target> {
        match &self.targets {
            Listing::Read(targets) => targets
                .targets
                .iter()
                .find(|target| target.box_id == member),
            _ => None,
        }
    }

    /// The tiles of the list once read from the paired holder `holder`.
    pub fn holder_tiles(
        &self,
        holder: &str,
        computers: &Machines<'_>,
        names: &ModuleNames,
    ) -> Vec<Tile> {
        match &self.targets {
            Listing::Read(targets) => holder_tiles(targets, holder, computers, names),
            _ => Vec::new(),
        }
    }

    /// The paired holder's choice opens: its list of computers and its own
    /// list of moves are read again, through the link the Alfonso is read
    /// through now.
    pub fn open_holder_choice(&mut self, holder: Origin) {
        if self.targets != Listing::InFlight {
            self.targets = Listing::Queued;
        }
        self.queue_check(holder);
    }

    /// Asks the paired holder `holder` for its own list of moves. Returns
    /// whether it was asked anew.
    pub fn queue_check(&mut self, holder: Origin) -> bool {
        if matches!(self.check, Check::Queued(_) | Check::InFlight(_)) {
            return false;
        }
        self.check = Check::Queued(holder);
        true
    }

    /// Whether the holder's own list was never asked in this opening.
    pub fn check_unasked(&self) -> bool {
        self.check == Check::Idle
    }

    /// Whether the holder's own list was read through the link the Alfonso
    /// is read through now, and shows no move leaving it with the Alfonso:
    /// what a start there needs.
    pub fn source_clear(&self) -> bool {
        self.check == Check::Read { clear: true }
    }

    /// The Alfonso is read through another connection: what its holder
    /// said is read again before a start relies on it. A move this opening
    /// follows stays followed.
    pub fn rebound(&mut self) {
        self.targets = Listing::Queued;
        self.check = Check::Stale;
    }

    /// The holder's own list of moves. A fresh opening follows the move it
    /// finds there, when no other list has one.
    pub fn checked(&mut self, agent: &str, result: Result<wire::Listing, Failure>) -> bool {
        let holder = match std::mem::take(&mut self.check) {
            Check::InFlight(holder) => holder,
            other => {
                self.check = other;
                return false;
            }
        };
        let Ok(listing) = result else {
            self.check = Check::Failed;
            return true;
        };
        let unreadable = listing.unreadable > 0;
        // A reopened dialog may still remember a start whose final status
        // it missed. The source's list can prove that exact move ended even
        // when the individual status read is unavailable. Absence cannot.
        if !unreadable
            && self.shows_open()
            && self
                .origin
                .as_ref()
                .is_some_and(|origin| origin.link.pair == holder.link.pair)
            && self.takes_read(Some(holder.link.generation))
            && !self.origin_unread()
        {
            let mut matching = listing
                .moves
                .iter()
                .filter(|record| self.owns(agent, record));
            if let Some(record) = matching.next()
                && matching.next().is_none()
                && !record.open()
            {
                let record = record.clone();
                if let Some(origin) = self.origin.as_mut() {
                    origin.link.generation = holder.link.generation;
                }
                self.relinking = None;
                self.take(record);
                self.status_due = false;
            }
        }
        let found = leaving(listing.moves, agent);
        self.check = Check::Read {
            clear: found.is_empty() && !unreadable,
        };
        self.fresh(Found::Holder, Some(holder), found, unreadable);
        true
    }

    /// This computer's list of moves, read when the Alfonso's place says a
    /// move leaves here while another computer holds it.
    pub fn found_here(&mut self, agent: &str, result: Result<wire::Listing, Failure>) -> bool {
        self.finding = false;
        let Ok(listing) = result else {
            return true;
        };
        let found = leaving(listing.moves, agent);
        self.fresh(Found::Here, None, found, listing.unreadable > 0);
        true
    }

    /// What one list read at a fresh opening found. The move is followed
    /// where it is the only one found; when another list found it too, more
    /// than one is found, or rows can't be read, nothing is offered for it.
    fn fresh(&mut self, side: Found, origin: Option<Origin>, found: Vec<Move>, unreadable: bool) {
        // A start whose answer was lost is known only by its own record,
        // read from the computer it was sent to: no other move stands in.
        if self.lost {
            return;
        }
        if self.following() || self.starting() {
            // A move this opening started is its own; one another list
            // already found makes this one a second place.
            let other = self.found_in.is_some_and(|held| held != side);
            if other && (!found.is_empty() || unreadable) {
                self.ambiguous = true;
            }
            return;
        }
        let mut found = found;
        if found.len() > 1 || unreadable {
            self.ambiguous = true;
            return;
        }
        let Some(record) = found.pop() else {
            return;
        };
        self.cut_id = Some(record.cut_id.clone());
        self.record = Some(record);
        self.origin = origin;
        self.found_in = Some(side);
    }

    /// The move this app started on the paired computer `origin` was
    /// accepted there: it is followed there from now on.
    pub fn adopt(&mut self, origin: Origin) {
        self.origin = Some(origin);
        self.relinking = None;
        self.origin_lost = false;
        self.lost = false;
        self.origin_find_due = false;
    }

    /// A start this app sent to the paired computer `origin` went
    /// unanswered: that computer's own list of moves is read for it, and
    /// read again at each notice that something moved, until a record of
    /// that start is found there. Nothing is sent again by itself.
    pub fn lost_start(&mut self, origin: Origin) {
        if self.following() {
            return;
        }
        self.origin = Some(origin);
        self.lost = true;
        self.origin_find_due = true;
    }

    /// The same, in a fresh opening, for a start sent from an opening since
    /// closed: its key is kept for an explicit try of the same start.
    pub fn resume_lost(&mut self, origin: Origin, request_key: String, to: String, name: String) {
        self.start_key = Some((to, request_key));
        self.to = Some(name);
        self.starting = None;
        self.lost_start(origin);
    }

    /// Whether a start's answer was lost and no list has shown it started.
    pub fn lost(&self) -> bool {
        self.lost && !self.following()
    }

    /// The starting computer's own list of moves, read for a start whose
    /// answer was lost, over its link of `generation`. Only that start's
    /// own record, the one source record of this agent with its key and
    /// the computer it went to, says it started; it is then followed, and
    /// its id is returned. Anything else, a list over another link, or rows
    /// that couldn't be read, say nothing.
    pub fn found_at_origin(
        &mut self,
        agent: &str,
        result: Result<wire::Listing, Failure>,
        generation: u64,
    ) -> Option<String> {
        let expected = self
            .origin
            .as_ref()
            .map(|origin| self.relinking.unwrap_or(origin.link.generation));
        if expected != Some(generation) {
            return None;
        }
        self.origin_finding = false;
        if !self.lost() {
            return None;
        }
        let listing = result.ok()?;
        let (to, key) = self.start_key.as_ref()?;
        let record = wire::started_by(&listing, agent, key, to)?.clone();
        if let (Some(generation), Some(origin)) = (self.relinking.take(), &mut self.origin) {
            origin.link.generation = generation;
        }
        let cut = record.cut_id.clone();
        self.lost = false;
        self.start_key = None;
        self.starting = None;
        self.started = None;
        self.cut_id = Some(cut.clone());
        self.record = Some(record);
        self.presses = super::Presses::default();
        Some(cut)
    }

    /// The key of a stop or a try whose answer was lost, kept for an
    /// explicit try of the same one.
    pub fn uncertain_abort(&self) -> Option<&str> {
        (self.presses.failure == Some(Failure::Unanswered))
            .then_some(self.presses.key.as_deref())
            .flatten()
    }

    /// Whether `record`, read after a stop or a try whose answer was lost
    /// had ended, shows how it went: the move ended, or for Stop it was
    /// asked to stop, for Try again it no longer waits on the stuck stop.
    /// A record of another move, another Alfonso or the receiving side, or
    /// one that still waits as before, says nothing.
    pub fn proves_abort(&self, agent: &str, record: &Move) -> bool {
        let presses = &self.presses;
        if self.uncertain_abort().is_none()
            || presses.cut.as_deref() != Some(&record.cut_id)
            || !self.owns(agent, record)
        {
            return false;
        }
        !record.open()
            || if presses.retry {
                record.held() != Some(super::ABORT_STUCK)
            } else {
                record.abort_requested.is_some()
            }
    }

    /// Whether `record` is the followed move as the computer it leaves
    /// holds it: its id, this Alfonso, and the source side.
    fn owns(&self, agent: &str, record: &Move) -> bool {
        self.cut_id.as_deref() == Some(record.cut_id.as_str())
            && record.agent_id == agent
            && record.side == SOURCE
    }

    /// Whether a status read over `generation` that answered `record` is
    /// taken as the followed move's: over the link it must come by, with no
    /// later answer taken since it was asked, and the move's own record.
    pub fn status_fits(&self, agent: &str, record: &Move, generation: Option<u64>) -> bool {
        self.takes_read(generation) && self.owns(agent, record)
    }

    /// A read proved how the lost stop or try went: its key is no longer
    /// kept, and its note goes.
    pub fn abort_settled(&mut self) {
        self.presses.key = None;
        self.presses.failure = None;
    }

    /// In a fresh opening, a stop or a try of the followed move sent from
    /// an opening since closed, whose answer was lost: its key `key` is
    /// kept for an explicit try of the same one.
    pub fn resume_abort(&mut self, key: String, retry: bool) {
        self.presses = super::Presses {
            key: Some(key),
            failure: Some(Failure::Unanswered),
            cut: self.cut_id.clone(),
            retry,
            ..super::Presses::default()
        };
    }

    /// The move the last stop or try was pressed for, by its id.
    pub fn pressed_cut(&self) -> Option<&str> {
        self.presses.cut.as_deref()
    }

    /// Whether a read over `generation` would be taken as the followed
    /// move's: the link it must come over, and no later answer taken since
    /// it was asked.
    pub fn takes_read(&self, generation: Option<u64>) -> bool {
        let expected = self
            .origin
            .as_ref()
            .map(|origin| self.relinking.unwrap_or(origin.link.generation));
        generation == expected && !self.superseded
    }

    /// Follows, in a fresh opening, the move this app started on the paired
    /// computer `origin` from an opening since closed: by its id once its
    /// start has answered, else waiting for that answer.
    pub fn resume(&mut self, origin: Origin, cut: Option<String>, to: Option<String>) {
        self.origin = Some(origin);
        self.to = to;
        self.lost = false;
        self.origin_find_due = false;
        match cut {
            Some(cut) => {
                self.starting = None;
                self.cut_id = Some(cut);
                self.record = None;
                self.started = None;
                self.status_due = true;
            }
            None => self.starting = Some(self.to.clone().unwrap_or_else(|| ANOTHER.into())),
        }
    }

    /// A resumed start whose outcome no longer says it started, or a lost
    /// one no longer kept: nothing is followed.
    pub fn abandon(&mut self) {
        if self.cut_id.is_none() {
            self.starting = None;
            self.origin = None;
            self.lost = false;
            self.origin_find_due = false;
        }
    }

    /// Whether this opening waits for a start it didn't send itself.
    pub fn resumed_start(&self) -> bool {
        self.starting() && self.origin.is_some()
    }

    /// A start the person pressed was never sent, so nothing changed: the
    /// choice says only `notice`, when it says anything.
    pub fn start_unsent(&mut self, picker: Option<&mut Picker>, notice: Option<String>) {
        self.starting = None;
        if let Some(picker) = picker {
            picker.sending = false;
            picker.failure = None;
            picker.notice = notice;
        }
    }

    /// Takes in the link the followed move's starting computer is reached
    /// over now. Returns whether what the row shows changed.
    pub fn observe_origin(&mut self, link: Link) -> bool {
        if self.origin.is_none() {
            return false;
        }
        let before = (self.relinking, self.origin_lost, self.origin_waiting);
        self.origin_waiting = link == Link::Waiting;
        match link {
            Link::Same | Link::Waiting => self.origin_lost = false,
            Link::Gone => self.origin_lost = true,
            Link::New(generation) => {
                self.origin_lost = false;
                if self.relinking != Some(generation) {
                    // What is on its way over the old link never lands. The
                    // move is read afresh over the new one before Stop is
                    // offered again.
                    self.relinking = Some(generation);
                    self.reading = false;
                    self.superseded = false;
                    self.status_due = self.cut_id.is_some();
                }
            }
        }
        before != (self.relinking, self.origin_lost, self.origin_waiting)
    }

    /// Where the next status read goes: this computer, or the starting
    /// computer over its new link while one waits for its first answer.
    pub(super) fn status_at(&self) -> At {
        match &self.origin {
            None => At::Here,
            Some(origin) => At::Origin(ComputerLink {
                pair: origin.link.pair.clone(),
                generation: self.relinking.unwrap_or(origin.link.generation),
            }),
        }
    }

    /// A read of the followed move, over the starting computer's link of
    /// `generation`, none for this computer. One over any other link than
    /// the status read went over is dropped; so, for a move from a paired
    /// computer, is a record of another Alfonso or of the receiving side,
    /// whatever its id. The first answer over a new link that is the move's
    /// own record makes it the move's link.
    pub fn read_on(
        &mut self,
        agent: &str,
        result: Result<Move, Failure>,
        generation: Option<u64>,
    ) -> bool {
        self.read_status(result, generation, Some(agent))
    }

    pub(super) fn read_status(
        &mut self,
        result: Result<Move, Failure>,
        generation: Option<u64>,
        agent: Option<&str>,
    ) -> bool {
        let expected = self
            .origin
            .as_ref()
            .map(|origin| self.relinking.unwrap_or(origin.link.generation));
        if generation != expected {
            return false;
        }
        self.reading = false;
        if std::mem::take(&mut self.superseded) {
            return false;
        }
        let Ok(record) = result else {
            return false;
        };
        if self.cut_id.as_deref() != Some(record.cut_id.as_str()) {
            return false;
        }
        if self.origin.is_some() && !agent.is_some_and(|agent| self.owns(agent, &record)) {
            return false;
        }
        let relinked = match (self.relinking.take(), &mut self.origin) {
            (Some(generation), Some(origin)) => {
                origin.link.generation = generation;
                true
            }
            _ => false,
        };
        self.take(record) || relinked
    }
}

#[cfg(test)]
mod tests;
