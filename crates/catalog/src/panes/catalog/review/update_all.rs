//! Several packages updated by one approval: the dialog that Settings'
//! Updates page opens with "Update all…", from its first frame to the end
//! of the approval it sends.
//!
//! What is approved is always one review that holds exactly the packages
//! shown over the button. The dialog asks for a review of every package the
//! page lists, judges each by the rules of a single update
//! ([`assess_together`](super::assess_together)), and puts it in one of
//! the list, ticked unless the person takes it out, or leaves it out with
//! the reason. Whenever that makes the set another
//! than the one reviewed, a new review is asked for, and nothing can be
//! approved until it is there.
//!
//! The service refuses a whole list for one of its packages. The one its
//! refusal is about is left out and the rest is asked for again. A refusal
//! about none of them is narrowed down by asking for half of the list, then
//! for more on top of what went through. Both have a limit
//! ([`ROUNDS`], [`REVIEWS`]).
//!
//! The approval itself follows a single review's rules: it goes out once,
//! at a press checked against what was drawn, and is kept among the
//! session's approvals ([`Attempts`]), whose status alone says how one with
//! a lost answer ended.

use std::sync::Arc;

use super::attempt::{
    Attempt, AttemptOrigin, Attempts, Moved, ReviewKey, Selections, State, Tuple,
};
use super::computers::{self, Reading, Ready};
use super::opened::{Act, Confirm, Ending, Held, Leave, Now, Point, Sent};
use super::present;
use super::present::update_all::{self as showing, More};
use super::words::{self, Noun};
use super::{Answered, Asked, Blocker, Operation, Ticket, Together, Verdict, assess_together};
use crate::gate;
use crate::wire::projects::review::{
    self as wire, Change, Code, Failure, Named, PackageRef, Refusal, Reply, Review, ReviewDigest,
    ReviewId,
};

pub mod sample;

/// The most packages the service takes in one review.
pub const MOST: usize = 16;
/// How often a package the service names is left out and the rest asked for
/// again, before the dialog stops trying.
pub const ROUNDS: usize = 5;
/// The most reviews asked for in a row without a press of the person's.
pub const REVIEWS: usize = 8;

pub const CAN_DO_MORE: &str = "Can do more";
pub const CHANGED: &str = "This update changed. Check it again.";
pub const SCROLL: &str = "Scroll to see everything new.";
/// The heading over the packages left out.
pub const LEFT_OUT: &str = "Not in this update";
/// What the dialog says when it finds no set the service takes.
pub const APART: &str = "These can\u{2019}t be updated together. Review them one by one.";
/// What the dialog says when a request for a review failed on its way or at
/// the package server.
pub const READ_FAILED: &str = "Couldn\u{2019}t check the updates. Try again.";
/// The mark of a package this computer has at its new version.
pub const UPDATED: &str = "Updated";
/// The mark of a package this computer doesn't have ready yet.
pub const UPDATING: &str = "Updating\u{2026}";
/// The line under the packages once the update was saved.
pub const OTHERS: &str = "Your other computers update when they\u{2019}re on.";
/// What the dialog says when nobody answered the confirmation.
pub const TIMED_OUT: &str = "Verifying it\u{2019}s you took too long.";

/// The dialog's heading, by how many packages the button updates.
pub fn heading(count: usize) -> String {
    match count {
        0 => "Update packages?".into(),
        1 => "Update 1 package?".into(),
        _ => format!("Update {count} packages?"),
    }
}

/// The line while a review of `count` packages is on its way.
pub fn checking(count: usize) -> String {
    match count {
        1 => "Checking 1 update\u{2026}".into(),
        _ => format!("Checking {count} updates\u{2026}"),
    }
}

/// The button that approves.
pub fn confirm(count: usize, total: usize) -> String {
    match count {
        0 if total == 0 => words::confirm_hint(Operation::Update).into(),
        _ if count == total => format!("Update all {count}"),
        _ => format!("Update {count}"),
    }
}

/// The last line when the page lists more than one review takes.
pub fn later(count: usize) -> String {
    format!("{count} more can be updated after these.")
}

/// One update the page offers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Offer {
    pub package: String,
    /// Its name as the page shows it.
    pub name: String,
    pub from: String,
    pub to: String,
}

impl Offer {
    fn release(&self) -> PackageRef {
        PackageRef {
            package: self.package.clone(),
            version: self.to.clone(),
        }
    }
}

/// Where one package stands.
#[derive(Clone, Debug)]
enum Place {
    Pending,
    In {
        ticked: bool,
        shown: Arc<Together>,
        more: More,
        seen: bool,
        changed: bool,
        expanded: bool,
    },
    /// Not in the update, for this reason.
    Out(String),
}

/// The set of a review and of the one before it, by each package's place in
/// the list.
type Set = Vec<usize>;

/// One run of requests that nothing but the service's answers drives.
#[derive(Clone, Debug, Default)]
struct Search {
    reviews: usize,
    rounds: usize,
    /// The part of the last request not known to go through.
    trying: Set,
    /// The parts still to be added once `trying` is settled, the next one
    /// last.
    queue: Vec<Set>,
    /// The sets refused so far with nobody to blame, and the reason last
    /// given.
    refused: Vec<Set>,
    reason: String,
}

/// A review of exactly the set shown, which can be approved.
struct Reviewed {
    together: Arc<Together>,
    set: Set,
    id: ReviewId,
    digest: ReviewDigest,
}

enum Stage {
    Checking {
        ticket: Ticket,
        set: Set,
    },
    /// The review is there, with the key its approval would go out under.
    Ready {
        reviewed: Box<Reviewed>,
        key: String,
    },
    /// No package is in the update.
    Empty,
    /// The dialog stopped looking for a set the service takes.
    Apart,
    /// A request got no usable answer.
    Failed,
    /// Nothing can be reviewed here at all.
    Ended(Ending),
    /// The approval under `key` went out. The dialog that sent it keeps its
    /// review, so that the same press can be made again if it never left.
    Sent {
        key: String,
        reviewed: Option<Box<Reviewed>>,
    },
}

/// What a frame drew: the approval its button would send, when it drew the
/// button ready, and what that rested on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Drawn {
    opening: u64,
    revision: u64,
    approval: Option<(Tuple, Vec<Moved>)>,
    connection: Option<u64>,
    inventory: u64,
}

impl Drawn {
    /// The review, connection and installed list that this approval rests on.
    pub fn revisions(&self) -> (u64, Option<u64>, u64) {
        (self.revision, self.connection, self.inventory)
    }

    pub fn ready(&self) -> bool {
        self.approval.is_some()
    }
}

/// One package of the update.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub package: String,
    pub name: String,
    pub from: String,
    pub to: String,
    /// How the update stands on this computer, once it was saved.
    pub mark: Option<&'static str>,
    /// The packages it brings with it.
    pub brought: Vec<present::Brought>,
    pub ticked: Option<bool>,
    pub more: More,
    pub needs_sight: bool,
    pub changed: bool,
    pub expanded: bool,
    pub shown: Option<Arc<Together>>,
}

impl Row {
    fn plain(package: String, name: String, from: String, to: String) -> Self {
        Self {
            package,
            name,
            from,
            to,
            mark: None,
            brought: Vec::new(),
            ticked: None,
            more: More::default(),
            needs_sight: false,
            changed: false,
            expanded: false,
            shown: None,
        }
    }

    /// "3.0.0 → 3.0.1".
    pub fn versions(&self) -> String {
        format!("{} \u{2192} {}", self.from, self.to)
    }
}

/// One package left out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Left {
    pub row: Row,
    /// Why; its versions where the dialog can't say which package it was.
    pub reason: String,
}

/// The dialog's one line about the last press or review.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Notice {
    pub words: String,
    /// The computer had no way to ask "Verify it's you", so what the service
    /// says about that belongs behind these words.
    cannot_ask: bool,
}

/// What the dialog shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct View {
    pub heading: String,
    /// What stands over the packages, or in their place: the first check, or
    /// how the approval stands.
    pub point: Option<Point>,
    /// One line about the last press or review, over the packages.
    pub notice: Option<Notice>,
    pub rows: Vec<Row>,
    pub left: Vec<Left>,
    /// The quiet last line.
    pub last: Option<String>,
    /// What the foot says while a review of another set is on its way.
    pub busy: Option<String>,
    /// What a press allows, or what must be in view first.
    pub permission: Option<String>,
    pub confirm: Option<Confirm>,
    pub close: &'static str,
}

impl View {
    /// Adds what the service last said about asking on this computer, which
    /// is the one these updates are for.
    pub fn use_operator_prompt(
        &mut self,
        prompt: Option<&crate::wire::settings::lifecycle::OperatorPrompt>,
    ) {
        if let Some(notice) = self.notice.as_mut().filter(|notice| notice.cannot_ask) {
            notice.words =
                crate::wire::projects::cannot_ask_words(&notice.words, prompt).into_owned();
        }
    }
}

/// One opening of the dialog.
pub struct Updates {
    route: String,
    id: u64,
    offers: Vec<Offer>,
    places: Vec<Place>,
    /// How many more updates the page lists than one review takes.
    later: usize,
    stage: Stage,
    search: Search,
    /// The last review the service prepared here and the set it is of. A
    /// new review names it as replaced only when it is of the same set: the
    /// service takes a replacement for the very same change alone.
    last: Option<(ReviewId, Set)>,
    notice: Option<Notice>,
    /// The packages are shown: a first review has answered.
    listed: bool,
    /// The person ticked or unticked an update.
    picked: bool,
    /// Moves on with every change to what the dialog shows, so a press drawn
    /// before a change never acts on what replaced it.
    revision: u64,
}

impl Updates {
    pub fn cannot_ask(&self) -> bool {
        self.notice.as_ref().is_some_and(|notice| notice.cannot_ask)
    }

    pub fn clear_cannot_ask(&mut self) -> bool {
        if !self.cannot_ask() {
            return false;
        }
        self.notice = None;
        true
    }

    /// Opens the dialog for the updates `offers`, in the page's order, over
    /// `route`: with the request for their review, or on an approval of
    /// several updates that hasn't ended and moves one of them, with nothing
    /// to send. A package whose own approval hasn't ended is left out.
    pub fn open(
        route: &str,
        id: u64,
        mut offers: Vec<Offer>,
        attempts: &Attempts,
    ) -> (Self, Option<Asked>) {
        let later = offers.len().saturating_sub(MOST);
        let unresolved = attempts
            .unresolved_updates(route, offers.iter().map(|one| one.package.as_str()))
            .map(|attempt| attempt.tuple.request_key.clone());
        offers.truncate(MOST);
        let mut opened = Self {
            route: route.to_owned(),
            id,
            places: vec![Place::Pending; offers.len()],
            offers,
            later,
            stage: Stage::Empty,
            search: Search::default(),
            last: None,
            notice: None,
            listed: false,
            picked: false,
            revision: 0,
        };
        if let Some(key) = unresolved {
            opened.stage = Stage::Sent {
                key,
                reviewed: None,
            };
            return (opened, None);
        }
        opened.leave_out_pending(attempts);
        let asked = opened.begin();
        (opened, asked)
    }

    /// Whether the updates the person ticked wait for their approval.
    pub fn holds_picks(&self) -> bool {
        self.picked && !matches!(self.stage, Stage::Sent { .. } | Stage::Ended(_))
    }

    pub fn route(&self) -> &str {
        &self.route
    }

    pub fn id(&self) -> u64 {
        self.id
    }

    /// The key of the approval sent, once one was.
    pub fn attempt_key(&self) -> Option<&str> {
        match &self.stage {
            Stage::Sent { key, .. } => Some(key),
            _ => None,
        }
    }

    fn set_stage(&mut self, stage: Stage) {
        if !matches!(stage, Stage::Checking { .. }) {
            self.listed = true;
        }
        self.stage = stage;
        self.revision += 1;
    }

    /// The packages in the update as they stand now.
    fn wanted(&self) -> Set {
        (0..self.places.len())
            .filter(|&at| {
                matches!(
                    self.places[at],
                    Place::Pending | Place::In { ticked: true, .. }
                )
            })
            .collect()
    }

    fn within(&self, set: &[usize]) -> Set {
        let wanted = self.wanted();
        set.iter()
            .copied()
            .filter(|at| wanted.contains(at))
            .collect()
    }

    fn releases(&self, set: &[usize]) -> Vec<PackageRef> {
        set.iter().map(|&at| self.offers[at].release()).collect()
    }

    /// Asks afresh for a review of the packages in the update.
    fn begin(&mut self) -> Option<Asked> {
        let set = self.wanted();
        self.search = Search {
            trying: set.clone(),
            ..Search::default()
        };
        self.ask(set)
    }

    fn ask(&mut self, set: Set) -> Option<Asked> {
        if set.is_empty() {
            self.set_stage(Stage::Empty);
            return None;
        }
        if self.search.reviews == REVIEWS {
            self.set_stage(Stage::Apart);
            return None;
        }
        self.search.reviews += 1;
        let releases = self.releases(&set);
        // One package is asked for as its own review asks for it.
        let change = match releases.as_slice() {
            [one] => Change::Update {
                name: &one.package,
                version: &one.version,
            },
            many => Change::Updates(many),
        };
        let replaces = self
            .last
            .as_ref()
            .filter(|(_, of)| *of == set)
            .map(|(id, _)| id);
        let request = wire::accepting_changelog(wire::accepting_template_text(wire::prepare(
            change, replaces,
        )));
        let ticket = Ticket::next();
        self.set_stage(Stage::Checking { ticket, set });
        Some(Asked {
            ticket,
            route: self.route.clone(),
            request,
        })
    }

    /// Leaves out each package of the update whose own approval hasn't
    /// ended; true when there was one.
    fn leave_out_pending(&mut self, attempts: &Attempts) -> bool {
        let mut found = false;
        for at in 0..self.offers.len() {
            let key = ReviewKey::fleet(&self.route, &self.offers[at].package);
            if !matches!(self.places[at], Place::Out(_)) && attempts.unresolved(&key).is_some() {
                self.places[at] = Place::Out(words::SAVING.into());
                found = true;
            }
        }
        found
    }

    /// Ticks or unticks a package, which asks for a review of the new set.
    /// Not once the approval went out.
    pub fn toggle(&mut self, package: &str) -> Option<Asked> {
        if !self.listed || matches!(self.stage, Stage::Sent { .. } | Stage::Ended(_)) {
            return None;
        }
        let at = self.offers.iter().position(|one| one.package == package)?;
        let Place::In {
            ticked, changed, ..
        } = &mut self.places[at]
        else {
            return None;
        };
        *ticked = !*ticked;
        *changed = false;
        self.picked = true;
        self.notice = None;
        self.revision += 1;
        self.begin()
    }

    /// Details are only a disclosure: they don't change the approval.
    pub fn disclose(&mut self, package: &str) -> bool {
        if matches!(
            self.stage,
            Stage::Sent { .. } | Stage::Ended(_) | Stage::Apart
        ) {
            return false;
        }
        let Some(at) = self.offers.iter().position(|one| one.package == package) else {
            return false;
        };
        let Place::In { expanded, .. } = &mut self.places[at] else {
            return false;
        };
        *expanded = !*expanded;
        true
    }

    /// Records that the summary was in sight, only for the revision that
    /// drew it. Neither a stale layout nor opening a disclosure counts.
    pub fn saw(&mut self, revision: u64, package: &str) {
        if revision != self.revision {
            return;
        }
        if let Some(at) = self.offers.iter().position(|one| one.package == package)
            && let Place::In { seen, .. } = &mut self.places[at]
        {
            *seen = true;
        }
    }

    /// Try again, after a request got no usable answer.
    pub fn again(&mut self) -> Option<Asked> {
        if !matches!(self.stage, Stage::Failed) {
            return None;
        }
        self.begin()
    }

    /// Takes the answer to the request `ticket` names, from `answered`, with
    /// the packages its refusal is about (`named`): the next request, when
    /// the set has to change. An answer to any request but the last is
    /// dropped.
    pub fn prepared(
        &mut self,
        answered: &Answered,
        ticket: Ticket,
        reply: Reply<Review>,
        named: &Named,
        keys: &mut dyn FnMut() -> String,
    ) -> Option<Asked> {
        let set = match &self.stage {
            Stage::Checking { ticket: out, set } if *out == ticket => set.clone(),
            _ => return None,
        };
        if answered.route != self.route || answered.opening != self.id {
            return None;
        }
        match reply {
            Reply::Read(review) => self.judged(answered, set, &review, keys),
            Reply::Refused(refusal) => match refusal.code() {
                Code::UnknownMethod => {
                    self.set_stage(Stage::Ended(Ending::Unsupported));
                    None
                }
                Code::AppTooOld => {
                    self.set_stage(Stage::Ended(Ending::AppTooOld));
                    None
                }
                // The review named as replaced can't be replaced any more:
                // the same set is asked for without naming one.
                Code::ReviewChanged
                | Code::ReviewReplaced
                | Code::ReplaceMismatch
                | Code::ReviewExpired
                | Code::ReviewApplying
                    if self.last.is_some() =>
                {
                    self.last = None;
                    self.ask(set)
                }
                code => {
                    let reason = Ending::of_prepare(&code).label(Noun::Package);
                    self.refused(set, named, reason)
                }
            },
            // An answer that can't be read may be so for one package alone.
            Reply::Unreadable(failure) => {
                let ending = match failure {
                    Failure::TooLarge => Ending::TooLarge,
                    Failure::Malformed(_) => Ending::NotChecked(Vec::new()),
                };
                self.halve(set, ending.label(Noun::Package))
            }
            Reply::NoAnswer(_) => {
                self.set_stage(Stage::Failed);
                None
            }
        }
    }

    fn refused(&mut self, set: Set, named: &Named, reason: String) -> Option<Asked> {
        let releases = self.releases(&set);
        let about: Set = named
            .within(&releases)
            .into_iter()
            .filter_map(|package| self.offers.iter().position(|one| one.package == package))
            .collect();
        if about.is_empty() && named.registry {
            self.set_stage(Stage::Failed);
            return None;
        }
        // A refusal about every one of several says nothing about which.
        if about.is_empty() || (about.len() == set.len() && set.len() > 1) {
            return self.halve(set, reason);
        }
        if self.search.rounds == ROUNDS {
            self.set_stage(Stage::Apart);
            return None;
        }
        self.search.rounds += 1;
        for at in about {
            self.places[at] = Place::Out(reason.clone());
        }
        let set = self.within(&set);
        self.search.trying = self.within(&self.search.trying);
        if self.search.trying.is_empty() {
            return self.next(set);
        }
        self.ask(set)
    }

    /// Narrows down which package keeps `set` from being reviewed, when the
    /// answer doesn't say: half of the part in doubt is asked for, on top of
    /// what went through already. The last package in doubt is left out for
    /// `reason`.
    fn halve(&mut self, set: Set, reason: String) -> Option<Asked> {
        let doubt = std::mem::take(&mut self.search.trying);
        self.search.refused.push(set.clone());
        self.search.reason.clone_from(&reason);
        let mut through: Set = set
            .iter()
            .copied()
            .filter(|at| !doubt.contains(at))
            .collect();
        if let [one] = doubt.as_slice() {
            self.places[*one] = Place::Out(reason);
            // Most often one package was at fault, so the rest is asked for
            // at once rather than part by part.
            let rest: Set = self.search.queue.drain(..).flatten().collect();
            if !rest.is_empty() {
                self.search.queue.push(rest);
            }
            return self.next(through);
        }
        let (first, second) = doubt.split_at(doubt.len().div_ceil(2));
        self.search.queue.push(second.to_vec());
        self.search.trying = first.to_vec();
        through.extend_from_slice(first);
        through.sort_unstable();
        self.ask(through)
    }

    /// Goes on with the next part still to be added to `through`, or asks
    /// for `through` alone when none is left.
    fn next(&mut self, mut through: Set) -> Option<Asked> {
        while let Some(part) = self.search.queue.pop() {
            let part = self.within(&part);
            if part.is_empty() {
                continue;
            }
            through.extend_from_slice(&part);
            through.sort_unstable();
            self.search.trying = part;
            // The first half went through, so what kept the whole from it is
            // in this half: no need to ask for the whole again.
            if self.search.refused.contains(&through) {
                let reason = self.search.reason.clone();
                return self.halve(through, reason);
            }
            return self.ask(through);
        }
        self.search.trying = through.clone();
        self.ask(through)
    }

    /// Puts each package of `set` where its verdict in `review` says, and
    /// shows the review when it holds exactly what is in the update then.
    fn judged(
        &mut self,
        answered: &Answered,
        set: Set,
        review: &Review,
        keys: &mut dyn FnMut() -> String,
    ) -> Option<Asked> {
        let chosen = self.releases(&set);
        let barred: Vec<&str> = (0..self.offers.len())
            .filter(|at| !set.contains(at))
            .map(|at| self.offers[at].package.as_str())
            .collect();
        let together = assess_together(&self.route, self.id, answered, &chosen, &barred, review);
        self.last = Some((review.review_id.clone(), set.clone()));
        if let Some(blocker) = together.whole.first() {
            let another = matches!(blocker, Blocker::NotThisOpening(_));
            if another {
                self.last = None;
            }
            return self.halve(set, blocker.words().into());
        }
        let together = Arc::new(together);
        for &at in &set {
            let package = self.offers[at].package.as_str();
            let place = match together.verdict(package) {
                Some(Verdict::Unchanged | Verdict::Asks) => {
                    let more = showing::more(&together, package);
                    if together.verdict(package) == Some(&Verdict::Asks) && more.lines.is_empty() {
                        self.places[at] = Place::Out(super::ACCESS_UNCHECKED.into());
                        continue;
                    }
                    let (ticked, seen, changed, expanded) = match &self.places[at] {
                        Place::In {
                            ticked,
                            shown,
                            seen,
                            changed,
                            expanded,
                            ..
                        } => {
                            // Withdraw just this tick if the replacement says
                            // something else. Preserve other rows' reading.
                            if self.listed && !showing::same_change(shown, &together, package) {
                                (false, false, true, *expanded)
                            } else {
                                (*ticked, *seen, *changed, *expanded)
                            }
                        }
                        _ => (true, false, false, false),
                    };
                    Place::In {
                        ticked,
                        shown: together.clone(),
                        more,
                        seen,
                        changed,
                        expanded,
                    }
                }
                Some(Verdict::Out(reason)) => Place::Out(reason.clone()),
                None => Place::Out(super::NOT_CHECKED.into()),
            };
            self.places[at] = place;
        }
        let stays = self.within(&set);
        if self.search.queue.is_empty() {
            self.listed = true;
            if stays == set {
                if together.stands() {
                    self.set_stage(Stage::Ready {
                        reviewed: Box::new(Reviewed {
                            together,
                            set,
                            id: review.review_id.clone(),
                            digest: review.review_digest.clone(),
                        }),
                        key: keys(),
                    });
                } else {
                    self.set_stage(Stage::Apart);
                }
                return None;
            }
        }
        self.next(stays)
    }

    /// The packages the review shown moves, with both their versions as the
    /// review itself says them.
    fn moved(&self, reviewed: &Reviewed) -> Option<Vec<Moved>> {
        reviewed
            .set
            .iter()
            .map(|&at| {
                let offer = &self.offers[at];
                let line = reviewed.together.assessment.line(&offer.package)?;
                Some(Moved {
                    package: offer.package.clone(),
                    name: offer.name.clone(),
                    from: reviewed.together.moved_from(&offer.package)?.to_owned(),
                    to: line.version.clone(),
                })
            })
            .collect()
    }

    /// The approval the review shown would send, before the facts of the
    /// moment are checked: only while it holds exactly the packages in the
    /// update.
    fn approval(&self) -> Option<(Tuple, Vec<Moved>)> {
        let Stage::Ready { reviewed, key } = &self.stage else {
            return None;
        };
        if reviewed.set != self.wanted() || !reviewed.together.stands() || self.waits_for_sight() {
            return None;
        }
        let moved = self.moved(reviewed)?;
        let first = moved.first()?;
        Some((
            Tuple {
                route: self.route.clone(),
                operation: Operation::Update,
                package: first.package.clone(),
                version: first.to.clone(),
                review_id: reviewed.id.clone(),
                review_digest: reviewed.digest.clone(),
                selections: Selections::none(),
                request_key: key.clone(),
            },
            moved,
        ))
    }

    fn waits_for_sight(&self) -> bool {
        self.places.iter().any(|place| {
            matches!(place,
            Place::In { ticked: true, more, seen: false, .. } if !more.lines.is_empty())
        })
    }

    fn attempt(
        &self,
        tuple: Tuple,
        moved: Vec<Moved>,
        origin: Option<&AttemptOrigin>,
    ) -> Option<Attempt> {
        let Stage::Ready { reviewed, .. } = &self.stage else {
            return None;
        };
        Some(Attempt::updating(
            tuple,
            &reviewed.together,
            moved,
            origin.cloned(),
        ))
    }

    /// Whether the computer's installed list lets every one of `moved` go
    /// from the version the review moves it from.
    fn installed_allows(moved: &[Moved], now: &Now<'_>) -> bool {
        moved.iter().all(|one| {
            now.inventory
                .allows(Operation::Update, &one.package, Some(&one.from))
        })
    }

    /// The approval the button sends when pressed now, or why it can't be
    /// pressed, when the dialog doesn't say so already.
    fn ready(
        &self,
        attempts: &Attempts,
        now: &Now<'_>,
    ) -> Result<(Tuple, Vec<Moved>), Option<&'static str>> {
        let (tuple, moved) = self.approval().ok_or(None)?;
        let attempt = self
            .attempt(tuple.clone(), moved.clone(), now.origin)
            .ok_or(None)?;
        if now.connection.is_none() || attempts.blocks(&attempt) {
            return Err(None);
        }
        if !Self::installed_allows(&moved, now) {
            return Err(Some(words::UNVERIFIED));
        }
        Ok((tuple, moved))
    }

    /// What a frame drawn now draws, for its press to carry.
    pub fn drawn(&self, attempts: &Attempts, now: &Now<'_>) -> Drawn {
        Drawn {
            opening: self.id,
            revision: self.revision,
            approval: self.ready(attempts, now).ok(),
            connection: now.connection,
            inventory: now.inventory.revision,
        }
    }

    /// Update: sends exactly the approval `drawn` drew, once, when nothing
    /// it rested on has changed, the computer's installed list lets every
    /// package go, and the input gate lets the press through (`allows`,
    /// given the operation it must authorize). Anything else sends nothing.
    pub fn dispatch(
        &mut self,
        drawn: &Drawn,
        now: &Now<'_>,
        attempts: &mut Attempts,
        allows: impl FnOnce(&gate::Operation) -> bool,
    ) -> Result<Sent, Held> {
        let shown = drawn.approval.as_ref().ok_or(Held::NotShown)?;
        if drawn.opening != self.id
            || drawn.revision != self.revision
            || self.approval().as_ref() != Some(shown)
            || now.connection.is_none()
            || now.connection != drawn.connection
        {
            return Err(Held::Stale);
        }
        let (tuple, moved) = shown.clone();
        let attempt = self
            .attempt(tuple.clone(), moved, now.origin)
            .ok_or(Held::Stale)?;
        if attempts.blocks(&attempt) {
            return Err(Held::Pending);
        }
        if !Self::installed_allows(&attempt.moved, now) {
            return Err(Held::Unverified);
        }
        if now.inventory.revision != drawn.inventory {
            return Err(Held::Stale);
        }
        if !allows(&attempt.operation()) {
            return Err(Held::Gate);
        }
        if !attempts.bind(attempt) {
            return Err(Held::Stale);
        }
        let Stage::Ready { reviewed, key } = std::mem::replace(&mut self.stage, Stage::Empty)
        else {
            unreachable!("a review is shown");
        };
        self.notice = None;
        self.set_stage(Stage::Sent {
            key,
            reviewed: Some(reviewed),
        });
        Ok(Sent {
            route: tuple.route.clone(),
            key: tuple.request_key.clone(),
            request: tuple.request(),
        })
    }

    /// Check status: the read of how the approval sent ended, by its own
    /// key, when its ending isn't known.
    pub fn check_status(
        &self,
        attempts: &mut Attempts,
        origin: Option<&AttemptOrigin>,
    ) -> Option<Sent> {
        let key = self.attempt_key()?;
        let (route, request) = attempts.check_status_on(key, origin)?;
        Some(Sent {
            route,
            key: key.to_owned(),
            request,
        })
    }

    /// The poll step: follows what changed outside the dialog, and asks for
    /// a new review where that changes the set. A package approved on its
    /// own meanwhile, or no longer installed at the version the review moves
    /// it from, is left out. An approval that ended without being saved
    /// brings the button back once a new review is there.
    pub fn poll(&mut self, attempts: &Attempts, now: &Now<'_>) -> Option<Asked> {
        if let Stage::Sent { key, .. } = &self.stage {
            let state = attempts.get(key).map(|attempt| attempt.state.clone())?;
            return self.ended(state);
        }
        if !matches!(self.stage, Stage::Ended(_)) && self.leave_out_pending(attempts) {
            self.notice = None;
            return self.begin();
        }
        let Stage::Ready { reviewed, .. } = &self.stage else {
            return None;
        };
        // A list being read again keeps the button off until it is there.
        if !now.inventory.current {
            return None;
        }
        let gone: Set = reviewed
            .set
            .iter()
            .copied()
            .filter(|&at| {
                let package = &self.offers[at].package;
                let from = reviewed.together.moved_from(package);
                !now.inventory.allows(Operation::Update, package, from)
            })
            .collect();
        if gone.is_empty() {
            return None;
        }
        for at in gone {
            self.places[at] = Place::Out(words::UNVERIFIED.into());
        }
        self.notice = None;
        self.begin()
    }

    fn ended(&mut self, state: State) -> Option<Asked> {
        let (code, notice) = match state {
            State::Sent
            | State::Applying
            | State::Lost
            | State::Checking
            | State::Applied { .. } => return None,
            State::Conflict => {
                self.set_stage(Stage::Ended(Ending::Conflict));
                return None;
            }
            State::NotSent => {
                let stage = std::mem::replace(&mut self.stage, Stage::Empty);
                self.notice = Some(nothing_sent());
                match stage {
                    Stage::Sent {
                        key,
                        reviewed: Some(reviewed),
                    } => {
                        self.set_stage(Stage::Ready { reviewed, key });
                        return None;
                    }
                    _ => return self.begin(),
                }
            }
            State::Refused(refusal) => (refusal.code(), refused(&refusal)),
            State::StatusRefused(code) => {
                let notice = refused(&Refusal::Code(code.clone()));
                (code, notice)
            }
            State::NeverArrived => {
                self.last = None;
                self.notice = Some(never_arrived());
                return self.begin();
            }
        };
        if matches!(
            code,
            Code::ReviewChanged | Code::ReviewReplaced | Code::ReplaceMismatch
        ) {
            self.last = None;
        }
        self.notice = Some(notice);
        self.begin()
    }

    /// What Esc does now: before the approval goes out it cancels the
    /// dialog; after, it only dismisses it. Neither sends anything.
    pub fn escape(&self) -> Leave {
        match &self.stage {
            Stage::Sent { .. } | Stage::Ended(Ending::Conflict) => Leave::Dismiss,
            _ => Leave::Cancel,
        }
    }

    fn row(&self, at: usize, review: Option<&Together>) -> Row {
        let offer = &self.offers[at];
        let mut row = Row::plain(
            offer.package.clone(),
            offer.name.clone(),
            review
                .and_then(|review| review.moved_from(&offer.package))
                .unwrap_or(&offer.from)
                .to_owned(),
            offer.to.clone(),
        );
        row.brought = review
            .map(|review| present::brought(review, &offer.package))
            .unwrap_or_default();
        row
    }

    /// What the dialog shows now; `here` is this computer's own installed
    /// list, which says how a saved update stands.
    pub fn view(&self, attempts: &Attempts, now: &Now<'_>, here: Reading<'_>) -> View {
        let wanted = self.wanted();
        let total = self
            .places
            .iter()
            .filter(|place| !matches!(place, Place::Out(_)))
            .count();
        let mut view = View {
            heading: heading(wanted.len()),
            point: None,
            notice: self.notice.clone(),
            rows: Vec::new(),
            left: Vec::new(),
            last: (self.later > 0).then(|| later(self.later)),
            busy: None,
            permission: None,
            confirm: Some(Confirm {
                words: confirm(wanted.len(), total),
                enabled: false,
                held: None,
            }),
            close: words::CANCEL,
        };
        let point = |busy, label: String, act| Point {
            busy,
            label,
            aside: None,
            act,
        };
        match &self.stage {
            Stage::Checking { set, .. } => {
                if !self.listed {
                    view.point = Some(point(true, checking(wanted.len()), None));
                    return view;
                }
                view.busy = Some(checking(set.len()));
            }
            Stage::Ready { .. } => {
                let ready = self.ready(attempts, now);
                if let Some(confirm) = &mut view.confirm {
                    confirm.enabled = ready.is_ok();
                    confirm.held = ready.err().flatten();
                }
            }
            Stage::Empty => {}
            Stage::Apart => view.point = Some(point(false, APART.into(), None)),
            Stage::Failed => {
                view.point = Some(point(false, READ_FAILED.into(), Some(Act::TryAgain)));
            }
            Stage::Ended(ending) => {
                view.point = Some(point(false, ending.label(Noun::Package), None));
                if *ending == Ending::Conflict {
                    view.heading = words::attempt_heading(Operation::Update).into();
                    view.confirm = None;
                    view.close = words::CLOSE;
                }
                view.last = None;
                return view;
            }
            Stage::Sent { key, .. } => {
                self.sent(attempts.get(key), here, &mut view);
                return view;
            }
        }
        let apart = matches!(self.stage, Stage::Apart);
        for (at, place) in self.places.iter().enumerate() {
            match place {
                Place::In {
                    ticked,
                    shown,
                    more,
                    seen,
                    changed,
                    expanded,
                } if !apart => {
                    let mut row = self.row(at, Some(shown));
                    row.ticked = Some(*ticked);
                    row.more = more.clone();
                    row.needs_sight = !more.lines.is_empty() && !*seen;
                    row.changed = *changed;
                    row.expanded = *expanded;
                    row.shown = Some(shown.clone());
                    view.rows.push(row);
                }
                Place::Out(reason) => view.left.push(Left {
                    row: self.row(at, None),
                    reason: reason.clone(),
                }),
                Place::Pending if !apart => {}
                Place::Pending | Place::In { .. } => {
                    let row = self.row(at, None);
                    view.left.push(Left {
                        reason: row.versions(),
                        row,
                    });
                }
            }
        }
        view.rows.sort_by_key(|row| row.more.lines.is_empty());
        if self.waits_for_sight() && !apart {
            view.permission = Some(SCROLL.into());
        } else if view
            .rows
            .iter()
            .any(|row| row.ticked == Some(true) && !row.more.lines.is_empty())
        {
            let action = if wanted.len() == total {
                "Update all".into()
            } else {
                confirm(wanted.len(), total)
            };
            view.permission = Some(format!(
                "With {action}, you allow what’s marked “{CAN_DO_MORE}”."
            ));
        }
        if apart {
            view.heading = heading(0);
            view.confirm = Some(Confirm {
                words: confirm(0, 0),
                enabled: false,
                held: None,
            });
        }
        view
    }

    /// The dialog once the approval `attempt` went out: the packages it
    /// moves, and how it stands.
    fn sent(&self, attempt: Option<&Attempt>, here: Reading<'_>, view: &mut View) {
        view.heading = words::attempt_heading(Operation::Update).into();
        view.confirm = None;
        view.close = words::CLOSE;
        view.last = None;
        let saved = attempt.is_some_and(Attempt::is_saved);
        for one in attempt.into_iter().flat_map(|attempt| &attempt.moved) {
            let release = PackageRef {
                package: one.package.clone(),
                version: one.to.clone(),
            };
            let ready = computers::computer(here, &release, &[])
                .is_some_and(|computer| computer.root == Ready::Ready);
            let mut row = Row::plain(
                one.package.clone(),
                one.name.clone(),
                one.from.clone(),
                one.to.clone(),
            );
            row.mark = saved.then_some(if ready { UPDATED } else { UPDATING });
            view.rows.push(row);
        }
        let saving = |act| Point {
            busy: true,
            label: words::SAVING.into(),
            aside: Some(words::SAVING_ASIDE.into()),
            act,
        };
        let lost = |busy, act| Point {
            busy,
            label: words::LOST.into(),
            aside: Some(words::LOST_ASIDE.into()),
            act,
        };
        view.point = match attempt.map(|attempt| &attempt.state) {
            Some(State::Applied { .. }) => {
                view.last = Some(OTHERS.into());
                view.close = words::DONE;
                None
            }
            Some(State::Sent) => Some(saving(None)),
            Some(State::Applying) => Some(saving(Some(Act::CheckStatus))),
            Some(State::Checking) => Some(lost(true, None)),
            Some(State::Lost) | None => Some(lost(false, Some(Act::CheckStatus))),
            // Shown until the next poll step brings the list back.
            Some(State::Refused(refusal)) => {
                view.notice = Some(refused(refusal));
                None
            }
            Some(State::StatusRefused(code)) => {
                view.notice = Some(refused(&Refusal::Code(code.clone())));
                None
            }
            Some(State::NeverArrived) => {
                view.notice = Some(never_arrived());
                None
            }
            Some(State::Conflict) => Some(Point {
                busy: false,
                label: words::CONFLICT.into(),
                aside: None,
                act: None,
            }),
            Some(State::NotSent) => {
                view.notice = Some(nothing_sent());
                None
            }
        };
    }
}

fn never_arrived() -> Notice {
    Notice {
        words: words::NOT_SAVED.into(),
        cannot_ask: false,
    }
}

fn nothing_sent() -> Notice {
    Notice {
        words: words::nothing_sent(Operation::Update).into(),
        cannot_ask: false,
    }
}

/// The one line for an approval that was refused.
fn refused(refusal: &Refusal) -> Notice {
    let code = refusal.code();
    let words = match code {
        Code::OperatorTimedOut => TIMED_OUT.into(),
        Code::OperatorDeclined
        | Code::OperatorPresenceUnavailable
        | Code::OperatorPresenceBlocked => words::approval_refused(&code, words::THIS_COMPUTER),
        _ => match words::refused_because(&code) {
            Some(why) => format!("{} {why}", words::NOT_SAVED),
            None => words::NOT_SAVED.into(),
        },
    };
    Notice {
        words,
        cannot_ask: code == Code::OperatorPresenceUnavailable,
    }
}

#[cfg(test)]
mod tests;
