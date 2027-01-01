//! The reads and the one write of the Catalog's review of an install or an
//! update (`catalog.review_*`), and each paired computer's own installed
//! list once a choice is saved.
//!
//! A review is prepared, read and approved on this computer only, over its
//! own connection ([`HERE`]). Each read goes out for the dialog that asked;
//! its answer waits here for the poll of the window whose dialog holds that
//! opening, which takes it only while it still waits for exactly that read.
//! An approval goes out only at a press the dialog checked and the input
//! gate let through. How it ended, and the status read of one whose answer
//! was lost, belong to the session's approvals ([`Attempts`]); nothing is
//! ever sent again by the app by itself.
//!
//! What a saved choice is like on each paired computer comes from that
//! computer's own installed list, read over its own connection while a
//! window shows the result: once per connection, again each time that
//! computer's watch says the list may have changed, and forgotten once no
//! window shows it, the computer is no longer paired, or an approval's
//! outcome changed. The first read usually comes before the other computer
//! has switched to the new version, so without its watch the row would stay
//! "Not ready yet". Each read is numbered: a reply to any read but the one the list waits for is
//! dropped, even over the same connection, and no computer's list stands in
//! for another.

use std::collections::{BTreeMap, HashSet};

use alfonso_core::panes::catalog::review::{
    Answered, Asked, AttemptOrigin, Attempts, Operation, Sent, Ticket,
};
use alfonso_core::wire::Op;
use alfonso_core::wire::projects::Request;
use alfonso_core::wire::projects::installed_watch;
use alfonso_core::wire::projects::kinds::{Answer, Installed};
use alfonso_core::wire::projects::review::{
    self as wire, Applied, Chunk, Comparison, Failure, InstalledList, Reply, Review, Status,
};
use subc_client_rs::CallError;

use super::super::module_catalog::{ApprovalPin, ApprovalPinState, PinContinuity};
use super::{ApprovalReadStamp, Event as CatalogEvent, Held, write};
use crate::shown::Shown;
use crate::state::App;

pub(in crate::source) mod approval;
pub(crate) mod remote;

/// The name a review's opening gives this computer's connection, the only
/// one reviews go over.
pub(crate) const HERE: &str = "here";

/// An answer to one opening's read.
pub(crate) enum Arrival {
    Review(Answered, Ticket, Box<Reply<Review>>),
    Script(Answered, Ticket, Box<Reply<Chunk>>),
    Comparison(Answered, Ticket, Box<Reply<Comparison>>),
    /// The review of several updates, with the packages a refusal of it is
    /// about.
    Updates(Answered, Ticket, Box<Reply<Review>>, wire::Named),
}

impl Arrival {
    /// The opening the read was asked for.
    pub(crate) fn opening(&self) -> u64 {
        match self {
            Self::Review(answered, ..)
            | Self::Script(answered, ..)
            | Self::Comparison(answered, ..)
            | Self::Updates(answered, ..) => answered.opening,
        }
    }
}

pub(crate) enum Event {
    Arrived(Arrival, Option<ApprovalReadStamp>),
    Pinned(Box<approval::Answer>),
    /// What the ticks of the review in this opening give, for the preparation
    /// of this number.
    Picked(u64, u64, Raw),
    /// How the apply sent under this key ended.
    Applied(String, Box<Reply<Applied>>),
    /// How the status read of the approval under this key ended.
    Status(String, Box<Reply<Status>>),
    /// A paired computer's installed list: the computer, the number of the
    /// connection it was read over, and the read it answers; its rows with
    /// readiness, and with selections and approval marks.
    Installed(
        String,
        u64,
        u64,
        Result<InstalledList, Failure>,
        Box<Answer<Vec<Installed>>>,
    ),
    /// A paired computer's watch, over the connection of this number, says
    /// its installed list may have changed.
    Changed(String, u64),
    /// An answer to a read of an approval reviewed on a paired computer,
    /// over that computer's link of this number.
    Remote(String, u64, Arrival),
    /// How the apply sent under this key to this paired computer ended.
    RemoteApplied(String, String, Box<Reply<Applied>>),
    /// How the status read of this key on this paired computer ended.
    RemoteStatus(String, String, Box<Reply<Status>>),
}

/// One paired computer's installed list, as last read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Listed {
    /// The read is out.
    Reading,
    Read(InstalledList),
    /// The read failed, or its answer couldn't be read.
    Failed,
}

/// The reviews of this session.
#[derive(Default)]
pub(crate) struct Reviews {
    /// Every approval sent this session, by its key.
    pub(crate) attempts: Attempts,
    /// Answers waiting for the poll of the window whose dialog holds their
    /// opening.
    pub(crate) arrived: Vec<Arrival>,
    /// Proof for local reads already queued for a window's poll.
    approval_arrived: BTreeMap<u64, ApprovalReadStamp>,
    pub(super) approval: approval::Held,
    /// How many openings this session has made.
    openings: u64,
    /// Each paired computer's installed list, by its fingerprint, with the
    /// number of the connection it was read over.
    pub(crate) paired: BTreeMap<String, (u64, Listed)>,
    /// The read each paired computer's list waits for, or was last answered
    /// by: an answer to any other read is dropped, even over the same
    /// connection.
    paired_reads: BTreeMap<String, u64>,
    /// How many paired reads this session has sent.
    reads: u64,
    /// Each paired computer's installed list as an approval there reads
    /// it, kept and forgotten with `paired`.
    pub(crate) inventories: BTreeMap<String, remote::Listed>,
    /// How many paired installed lists this session has taken in.
    revisions: u64,
    /// The paired computer each open approval review was opened for, by
    /// opening: once no window holds the review, that computer's list is
    /// read again for the result it returns to.
    remote_openings: BTreeMap<u64, String>,
    /// Paired computers whose list is read again while the rows last read
    /// stay shown, so a row and its Review… don't blink out meanwhile.
    refresh: std::collections::BTreeSet<String>,
    /// The watch of each paired computer's list while a window shows a
    /// result, with the number of the connection it runs over.
    follows: BTreeMap<String, (u64, Follow)>,
    /// What came back about the permissions behind a review's ticks, by its
    /// opening and the number of its preparation.
    picked: Vec<(u64, u64, Raw)>,
}

/// A reply as it came.
pub(crate) type Raw = Result<Vec<u8>, CallError>;

/// A running watch, which ends when this is dropped.
struct Follow(tokio::task::AbortHandle);

impl Drop for Follow {
    fn drop(&mut self) {
        self.0.abort();
    }
}

impl Reviews {
    /// Forgets every paired computer's list when an approval's outcome
    /// `changed`: the lists described the choice before it, and are read
    /// again only while a window shows the new result.
    fn forget_paired(&mut self, changed: bool) {
        if changed {
            self.paired.clear();
            self.paired_reads.clear();
            self.inventories.clear();
        }
    }

    /// Forgets `fingerprint`'s list alone, so it is read again while a
    /// window shows a result.
    pub(crate) fn forget_computer(&mut self, fingerprint: &str) {
        self.paired.remove(fingerprint);
        self.paired_reads.remove(fingerprint);
        self.inventories.remove(fingerprint);
    }

    /// Records that opening `opening` reviews an approval on `fingerprint`.
    pub(crate) fn open_remote(&mut self, opening: u64, fingerprint: &str) {
        self.remote_openings.insert(opening, fingerprint.to_owned());
    }

    /// Ends the approval reviews no window holds any more, each having its
    /// computer's list read again; true when any did.
    pub(crate) fn retire_remote(&mut self, held: &HashSet<u64>) -> bool {
        let gone: Vec<(u64, String)> = self
            .remote_openings
            .iter()
            .filter(|(opening, _)| !held.contains(opening))
            .map(|(opening, computer)| (*opening, computer.clone()))
            .collect();
        for (opening, computer) in &gone {
            self.remote_openings.remove(opening);
            self.arrived.retain(|arrival| arrival.opening() != *opening);
            self.refresh.insert(computer.clone());
        }
        !gone.is_empty()
    }

    /// A number no other opening of this session has.
    pub(crate) fn next_opening(&mut self) -> u64 {
        self.openings += 1;
        self.openings
    }

    /// Retire the reads of a closed approval dialog, not the attempt it may
    /// have sent. A reopened dialog uses a new opening number.
    pub(crate) fn retire_approval_opening(&mut self, opening: u64) {
        self.approval.retire_opening(opening);
        self.arrived.retain(|arrival| arrival.opening() != opening);
        self.approval_arrived.remove(&opening);
    }

    pub(crate) fn approval_opening_ids(&self) -> impl Iterator<Item = u64> + '_ {
        self.approval.opening_ids()
    }

    pub(crate) fn approval_pin_for_opening(&self, opening: u64) -> Option<ApprovalPin> {
        self.approval.opening(opening)
    }

    pub(crate) fn queue_approval_arrival(&mut self, arrival: Arrival, stamp: ApprovalReadStamp) {
        let opening = arrival.opening();
        if self.approval_arrived.get(&opening) != Some(&stamp) {
            // A newer range or prepare must not make an older queued answer
            // look like it was requested against the newer inventory.
            self.arrived.retain(|queued| queued.opening() != opening);
            self.approval_arrived.insert(opening, stamp);
        }
        self.arrived.push(arrival);
    }

    pub(crate) fn take_arrivals(
        &mut self,
        opening: u64,
        current: Option<&ApprovalReadStamp>,
    ) -> Vec<Arrival> {
        let stamp = self.approval_arrived.remove(&opening);
        let valid = stamp.as_ref().is_none_or(|stamp| Some(stamp) == current);
        let (mine, others) = std::mem::take(&mut self.arrived)
            .into_iter()
            .partition(|arrival| arrival.opening() == opening);
        self.arrived = others;
        if valid { mine } else { Vec::new() }
    }
}

/// Local approval needs identity even without a Projects page or an open
/// dialog: a lost attempt still has a status entry in this session.
pub(crate) fn approval_directory_wanted(s: &App) -> bool {
    let attempts = &Shown::peek(&s.data.cloud_catalog).reviews.attempts;
    attempts.unresolved_approvals().next().is_some()
        || has_review(s, |_, op| op == Operation::ApproveHere)
        // A saved result names each paired computer by the label the
        // directory's machine ids let it work out, and offers a Review…
        // only for one it can tell apart; the same shared read serves it.
        || (!s.data.links.paired_computers().is_empty()
            && s.windows.ids().into_iter().any(|id| {
                let window = s.windows.get(id);
                window
                    .dialog
                    .iter()
                    .chain(window.covered_dialogs.iter().map(|(dialog, _)| dialog))
                    .any(|dialog| {
                        matches!(dialog, crate::dialog::Dialog::CatalogReview(opened)
                            if opened.dialog.attempt_key().and_then(|key| attempts.get(key))
                                .is_some_and(|attempt| attempt.tuple.operation.is_fleet() && attempt.is_saved()))
                    })
            }))
}

fn has_review(s: &App, matches: impl Fn(u64, Operation) -> bool) -> bool {
    s.windows.ids().into_iter().any(|id| {
        let window = s.windows.get(id);
        window
            .dialog
            .iter()
            .chain(window.covered_dialogs.iter().map(|(dialog, _)| dialog))
            .any(|dialog| {
                matches!(dialog, crate::dialog::Dialog::CatalogReview(opened)
                        if matches(opened.opening_id(), opened.dialog.opening().operation))
            })
    })
}

/// Without a current pin this is not a usable Check status control, even
/// if the original computer could be identified by the directory.
pub(crate) fn approval_status_origin(s: &App, key: &str) -> Option<AttemptOrigin> {
    let held = Shown::peek(&s.data.cloud_catalog);
    let pin = held.approval_pin();
    if !matches!(pin, ApprovalPinState::Ready(_)) {
        return None;
    }
    let current = crate::source::project_computers::approval_origin(&s.data)?;
    let attempt = held.reviews.attempts.get(key)?;
    let original = held.reviews.approval.original(key)?;
    if !attempt.is_on(Some(&current)) {
        return None;
    }
    if held.approval_pin_continuity(&original.pin) == PinContinuity::Replaced {
        let id = current.computer.as_deref()?;
        if attempt.origin.as_ref()?.computer.as_deref() != Some(id) {
            return None;
        }
    }
    Some(current)
}

/// Sends `asked`, a read of the opening `opening`, over this computer's
/// connection. A read for any other connection is never sent.
pub(crate) fn ask(s: &mut App, opening: u64, asked: Asked) {
    if remote::fingerprint(&asked.route).is_some() {
        remote::ask(s, opening, asked);
        return;
    }
    if asked.route != HERE {
        return;
    }
    if let Some(binding) = Shown::peek(&s.data.cloud_catalog)
        .reviews
        .approval
        .opening(opening)
    {
        if !asked.request.is_approval_prepare() {
            ask_approval(s, opening, asked, binding);
        }
        return;
    }
    if asked.request.is_approval_prepare() {
        return;
    }
    // Prepare starts a new dialog. Other reads belong to the review a
    // window still holds, even if it reopened from an earlier attempt.
    if asked.request.op() != Op::CatalogReviewPrepare
        && !has_review(s, |id, operation| id == opening && operation.is_fleet())
    {
        return;
    }
    let request = accepting(s, asked.request.clone());
    write(s, request, move |result| {
        CatalogEvent::Review(Event::Arrived(read(opening, asked, result), None))
    });
}

/// `request`, to this computer's own service, as it takes it: with what this
/// app accepts in a review, where the service says it looks at that. A
/// paired computer's catalog lists operations and no such features, so a
/// request to one always goes out plain.
fn accepting(s: &App, request: Request) -> Request {
    let held = Shown::peek(&s.data.cloud_catalog);
    let request = if held.shared_lists {
        wire::accepting_changelog(wire::accepting_template_text(wire::accepting_growth_text(
            wire::accepting_shared_lists(request),
        )))
    } else {
        request
    };
    if held.signed_picks && s.data.signs_shared_permissions() {
        wire::accepting_signed_picks(request)
    } else {
        request
    }
}

/// Forgets the answers about ticks for reviews that no window holds any more.
pub(crate) fn retire_picked(s: &mut App, held: &HashSet<u64>) {
    let gone = |picked: &[(u64, u64, Raw)]| picked.iter().any(|(id, ..)| !held.contains(id));
    if gone(&Shown::peek(&s.data.cloud_catalog).reviews.picked) {
        let picked = &mut Shown::quiet(&mut s.data.cloud_catalog).reviews.picked;
        picked.retain(|(id, ..)| held.contains(id));
    }
}

/// Asks this computer's service which permissions the ticks of the review in
/// opening `opening` give, for the preparation `number` of that opening.
pub(crate) fn ask_picked(s: &mut App, opening: u64, number: u64, request: Request) {
    if !s.data.signs_shared_permissions() {
        return;
    }
    let arrived = move |result| CatalogEvent::Review(Event::Picked(opening, number, result));
    if !write(s, request, arrived) {
        let lost = CallError::OutcomeUnknown("no connection to this computer’s service".into());
        Shown::quiet(&mut s.data.cloud_catalog)
            .reviews
            .picked
            .push((opening, number, Err(lost)));
        s.wake_for_poll();
    }
}

/// The answers for the opening `opening`, by the preparation each is for.
/// Those for another window's review stay for its own poll.
pub(crate) fn take_picked(s: &mut App, opening: u64) -> Vec<(u64, Raw)> {
    if Shown::peek(&s.data.cloud_catalog).reviews.picked.is_empty() {
        return Vec::new();
    }
    let picked = &mut Shown::quiet(&mut s.data.cloud_catalog).reviews.picked;
    let (own, others) = std::mem::take(picked)
        .into_iter()
        .partition::<Vec<_>, _>(|(id, ..)| *id == opening);
    *picked = others;
    own.into_iter()
        .map(|(_, number, reply)| (number, reply))
        .collect()
}

/// Sends `asked`, the preparing of a review of several updates for the
/// opening `opening`, over this computer's connection, the only one the
/// service takes a list from. With no connection to send it over, the
/// opening is told so instead of waiting.
pub(crate) fn ask_updates(s: &mut App, opening: u64, asked: Asked) {
    if asked.route != HERE || asked.request.op() != Op::CatalogReviewPrepare {
        return;
    }
    let ticket = asked.ticket;
    let answered = Answered {
        route: asked.route,
        opening,
    };
    let unsent = answered.clone();
    let request = accepting(s, asked.request);
    let sent = write(s, request, move |result| {
        CatalogEvent::Review(Event::Arrived(updates(answered, ticket, result), None))
    });
    if !sent {
        let lost = CallError::OutcomeUnknown("no connection to this computer’s service".into());
        let arrival = updates(unsent, ticket, Err(lost));
        Shown::quiet(&mut s.data.cloud_catalog)
            .events
            .push(CatalogEvent::Review(Event::Arrived(arrival, None)));
        s.wake_for_poll();
    }
}

fn updates(answered: Answered, ticket: Ticket, result: Result<Vec<u8>, CallError>) -> Arrival {
    let (reply, named) = wire::updates_reply(Op::CatalogReviewPrepare, result);
    Arrival::Updates(answered, ticket, Box::new(reply), named)
}

fn read(opening: u64, asked: Asked, result: Result<Vec<u8>, CallError>) -> Arrival {
    let answered = Answered {
        route: asked.route,
        opening,
    };
    let ticket = asked.ticket;
    match asked.request.op() {
        Op::CatalogReviewSource => {
            Arrival::Script(answered, ticket, Box::new(wire::source_reply(result)))
        }
        Op::CatalogReviewCompare => {
            Arrival::Comparison(answered, ticket, Box::new(wire::compare_reply(result)))
        }
        op => Arrival::Review(answered, ticket, Box::new(wire::review_reply(op, result))),
    }
}

/// Bind approval reads to the pin the opening checked. Source and recheck
/// requests do not identify their operation on the wire.
pub(crate) fn ask_approval(s: &mut App, opening: u64, asked: Asked, pin: ApprovalPin) {
    approval::ask(s, opening, asked, pin);
}

/// Sends the approval or the status read `sent`, under its key, over this
/// computer's connection.
pub(crate) fn send(s: &mut App, sent: Sent) {
    if remote::fingerprint(&sent.route).is_some() {
        remote::send(s, sent);
        return;
    }
    if sent.route != HERE {
        return;
    }
    let held = Shown::peek(&s.data.cloud_catalog);
    if held.reviews.attempts.get(&sent.key).is_none() {
        return;
    }
    if super::is_local_approval(held, &sent.key) {
        if sent.request.op() == Op::CatalogReviewStatus {
            if let ApprovalPinState::Ready(pin) = held.approval_pin()
                && let Some(origin) = approval_status_origin(s, &sent.key)
            {
                send_approval(s, sent, None, pin, origin);
            } else {
                approval::not_started(s, &sent);
            }
        } else if held.reviews.approval.original(&sent.key).is_none() {
            approval::not_started(s, &sent);
        }
        return;
    }
    let key = sent.key;
    let op = sent.request.op();
    write(s, sent.request, move |result| {
        CatalogEvent::Review(match op {
            Op::CatalogReviewStatus => Event::Status(key, Box::new(wire::status_reply(result))),
            _ => Event::Applied(key, Box::new(wire::apply_reply(result))),
        })
    });
}

/// Send once under the approval attempt's key, on the pin and origin checked
/// by the press. Status may use a new pin only with proof of the original computer.
/// For status after a possible replacement, the caller must withhold `origin`
/// until a directory read started after that replacement proves its computer id.
pub(crate) fn send_approval(
    s: &mut App,
    sent: Sent,
    opening: Option<u64>,
    pin: ApprovalPin,
    origin: alfonso_core::panes::catalog::review::AttemptOrigin,
) {
    approval::send(s, sent, opening, pin, origin);
}

/// Applies one answer; true when what a window draws changed.
pub(super) fn apply(held: &mut Held, event: Event) -> bool {
    match event {
        // Taken by the arrivals step, which knows each computer's link.
        Event::Remote(..) => false,
        Event::RemoteApplied(key, computer, reply) => {
            remote::answered(held, &key, &computer, Ok(*reply))
        }
        Event::RemoteStatus(key, computer, reply) => {
            remote::answered(held, &key, &computer, Err(*reply))
        }
        event => apply_here(held, event),
    }
}

fn apply_here(held: &mut Held, event: Event) -> bool {
    let reviews = &mut held.reviews;
    match event {
        Event::Arrived(arrival, None) => {
            reviews.arrived.push(arrival);
            false
        }
        // The source poll checks a local approval read after draining notices.
        Event::Arrived(_, Some(_)) => false,
        Event::Picked(opening, number, reply) => {
            reviews.picked.push((opening, number, reply));
            false
        }
        Event::Pinned(_) => false,
        Event::Remote(..) | Event::RemoteApplied(..) | Event::RemoteStatus(..) => false,
        Event::Applied(key, reply) => {
            let changed = reviews.attempts.apply_answered(&key, *reply);
            reviews.forget_paired(changed);
            changed
        }
        Event::Status(key, reply) => {
            let changed = reviews.attempts.status_answered(&key, *reply);
            reviews.forget_paired(changed);
            changed
        }
        Event::Changed(computer, number) => {
            if reviews
                .paired
                .get(&computer)
                .is_some_and(|(over, _)| *over == number)
            {
                reviews.refresh.insert(computer);
            }
            false
        }
        Event::Installed(computer, number, read, result, full) => {
            match reviews.paired.get_mut(&computer) {
                Some((read_over, listed))
                    if *read_over == number
                        && reviews.paired_reads.get(&computer) == Some(&read) =>
                {
                    reviews.revisions += 1;
                    let taken = remote::Listed {
                        number,
                        revision: reviews.revisions,
                        answer: *full,
                    };
                    let full_differs = reviews.inventories.get(&computer) != Some(&taken);
                    reviews.inventories.insert(computer.clone(), taken);
                    let now = match result {
                        Ok(rows) => Listed::Read(rows),
                        Err(failure) => {
                            alfonso_core::log_line!("catalog.installed on {computer}: {failure:?}");
                            // A list read again keeps its rows: a failure
                            // doesn't say that any of them changed.
                            if matches!(listed, Listed::Read(_)) {
                                return full_differs;
                            }
                            Listed::Failed
                        }
                    };
                    let differs = *listed != now || full_differs;
                    *listed = now;
                    differs
                }
                // Read over a connection since replaced, before the window last
                // left the result, or for a computer no longer shown: dropped.
                _ => false,
            }
        }
    }
}

/// Reads each paired computer's installed list over its own connection,
/// while some window shows a saved choice's results (`wanted`): once per
/// connection. Lists read over a connection since replaced, and those of
/// computers no longer paired, are forgotten; so is everything once no
/// window shows results.
pub(super) fn poll_paired(s: &mut App, wanted: bool) {
    let bindings: Vec<(String, u64)> = s
        .data
        .computer_bindings
        .iter()
        .map(|(computer, binding)| (computer.to_owned(), binding.number))
        .collect();
    let current: HashSet<(String, u64)> = bindings.iter().cloned().collect();
    let held = &s.data.cloud_catalog.reviews.paired;
    let stale = held
        .iter()
        .any(|(computer, (number, _))| !wanted || !current.contains(&(computer.clone(), *number)));
    if stale {
        Shown::apply(&mut s.data.cloud_catalog, |held| {
            let reviews = &mut held.reviews;
            reviews.paired.retain(|computer, (number, _)| {
                wanted && current.contains(&(computer.clone(), *number))
            });
            let paired = &reviews.paired;
            reviews
                .paired_reads
                .retain(|computer, _| paired.contains_key(computer));
            reviews
                .inventories
                .retain(|computer, _| paired.contains_key(computer));
            true
        });
    }
    follow(s, wanted.then_some(&bindings));
    if !wanted {
        if !s.data.cloud_catalog.reviews.refresh.is_empty() {
            Shown::quiet(&mut s.data.cloud_catalog)
                .reviews
                .refresh
                .clear();
        }
        return;
    }
    for (computer, number) in bindings {
        let reviews = &s.data.cloud_catalog.reviews;
        let again = reviews.refresh.contains(&computer);
        if reviews.paired.contains_key(&computer) && !again {
            continue;
        }
        let reviews = &mut Shown::quiet(&mut s.data.cloud_catalog).reviews;
        reviews.refresh.remove(&computer);
        reviews.reads += 1;
        let read = reviews.reads;
        // A list read again keeps its rows until the new answer replaces
        // them; only the read it waits for changes.
        reviews
            .paired
            .entry(computer.clone())
            .or_insert((number, Listed::Reading));
        reviews.paired_reads.insert(computer.clone(), read);
        read_paired(s, computer, number, read);
    }
}

/// Watches the installed list of each computer of `bindings` over its
/// connection, and ends every other watch: all of them once no window shows
/// results (none).
fn follow(s: &mut App, bindings: Option<&Vec<(String, u64)>>) {
    let wanted = bindings.map_or(&[][..], Vec::as_slice);
    let follows = &s.data.cloud_catalog.reviews.follows;
    let runs = |computer: &str, number: u64| {
        follows
            .get(computer)
            .is_some_and(|(over, _)| *over == number)
    };
    let new: Vec<_> = wanted
        .iter()
        .filter(|(computer, number)| !runs(computer, *number))
        .cloned()
        .collect();
    if new.is_empty() && follows.len() == wanted.len() {
        return;
    }
    let follows = &mut Shown::quiet(&mut s.data.cloud_catalog).reviews.follows;
    follows.retain(|computer, (over, _)| {
        wanted
            .iter()
            .any(|(wanted, number)| wanted == computer && number == over)
    });
    for (computer, number) in new {
        let Some(conn) = s
            .data
            .computer_bindings
            .get(&computer)
            .filter(|binding| binding.number == number)
            .and_then(|binding| crate::source::computer_lists::paired_conn(&s.data, binding))
        else {
            continue;
        };
        let Some(live) = s.live.as_ref() else {
            return;
        };
        let out = live.out.clone();
        let of = computer.clone();
        let task = live.runtime.spawn(async move {
            installed_watch::follow_paired(&conn, |update| {
                if let installed_watch::Update::Cursor(_) = update {
                    let event = Event::Changed(of.clone(), number);
                    out.change(move |data| {
                        Shown::quiet(&mut data.cloud_catalog)
                            .events
                            .push(CatalogEvent::Review(event));
                    });
                }
            })
            .await;
        });
        let follow = Follow(task.abort_handle());
        Shown::quiet(&mut s.data.cloud_catalog)
            .reviews
            .follows
            .insert(computer, (number, follow));
    }
}

/// Reads `computer`'s installed list over its connection numbered
/// `number`, as the read numbered `read`; a test's stand-in answers at
/// once.
fn read_paired(s: &mut App, computer: String, number: u64, read: u64) {
    #[cfg(test)]
    if let Some(call) = Shown::peek(&s.data.cloud_catalog).paired_calls.clone() {
        let (result, full) = remote::decode(call(&computer));
        Shown::quiet(&mut s.data.cloud_catalog)
            .events
            .push(CatalogEvent::Review(Event::Installed(
                computer,
                number,
                read,
                result,
                Box::new(full),
            )));
        s.wake_for_poll();
        return;
    }
    let Some(conn) = s
        .data
        .computer_bindings
        .get(&computer)
        .filter(|binding| binding.number == number)
        .and_then(|binding| crate::source::computer_lists::paired_conn(&s.data, binding))
    else {
        return;
    };
    let Some(live) = s.live.as_ref() else {
        return;
    };
    let out = live.out.clone();
    live.runtime.spawn(async move {
        let result = conn
            .call(
                Op::CatalogInstalled,
                &serde_json::json!({}),
                alfonso_core::wire::call_options(),
            )
            .await;
        let (result, full) = remote::decode(result);
        let event = Event::Installed(computer, number, read, result, Box::new(full));
        out.change(move |data| {
            Shown::quiet(&mut data.cloud_catalog)
                .events
                .push(CatalogEvent::Review(event));
        });
    });
}

/// Stands in for a paired computer's connection in a test: the answer of
/// `catalog.installed` on the computer named.
#[cfg(test)]
pub(crate) type PairedCalls =
    std::sync::Arc<dyn Fn(&str) -> Result<Vec<u8>, CallError> + Send + Sync>;

/// Stands in for a paired computer's connection in a test: the answer of
/// a review's read, its apply or its status read on the computer named.
#[cfg(test)]
pub(crate) type PairedReviewCalls = std::sync::Arc<
    dyn Fn(&str, &alfonso_core::wire::projects::Request) -> Result<Vec<u8>, CallError>
        + Send
        + Sync,
>;

#[cfg(test)]
tests_in! { source: mod tests; }
