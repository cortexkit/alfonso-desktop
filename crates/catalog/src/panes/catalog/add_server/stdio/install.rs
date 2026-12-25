//! After a program is saved: waiting, with reads alone, until the adapter
//! that runs local servers has loaded it, and then the one press that
//! installs it for the Alfonsos picked to use it.
//!
//! [`Install`] is that page for one opening of the dialog. Install server
//! can be pressed once two reads agree with what the person reviewed:
//!
//! - The adapter's settings (`config.show`), read after the save, hold the
//!   reviewed entry ([`holds_reviewed`]). The digest the install names is
//!   made from what they hold, never from what the person typed.
//! - The adapter's list ([`crate::wire::mcp_adapter::list`]) holds one row for
//!   the program, with the sandbox and the folders reviewed.
//!
//! The page waits for the list by itself for [`WAIT`] after the save. After
//! that, after a failed read, and after Service Connections answered that it
//! can't reach the program yet, only Try again reads once more. A press sends
//! one `connections.add_mcp` through [`local`], and nothing here ever sends
//! it again. The program stays in the settings whatever becomes of the press.
//!
//! Installing a program the Catalog lists is another opening
//! ([`super::super::dialog::Dialog::local`]), with rules of its own.
//!
//! # Joining it to the window
//!
//! - When the program is saved, the window makes the [`Install`] and sends
//!   [`Install::reads`]. When it read the settings already, after the save's
//!   own answer was lost, it answers [`Reads::settings`] with that reply in
//!   place of a second read.
//! - Each event of the adapter's watch sends [`Install::list_changed`], and
//!   Try again [`Install::try_again`]. A read that can't be sent is answered
//!   as failed.
//! - At [`Install::deadline`], [`Install::expire`] ends the wait.
//! - A press the input gate let through takes the program's hold
//!   ([`local::Adopts`]), goes to [`Install::pressed`], and sends the plan's
//!   request once. However it ends, the hold ends, and then the opening that
//!   pressed hears of it ([`Install::report`]).
//! - Every overview that answers goes to [`Install::overview_answered`] with
//!   its stamp.
//! - When the daemon link changes, [`Install::link_changed`] is called before
//!   anything is sent on the new link, and [`Install::reads`] go again there.
//! - Closing the dialog drops the [`Install`]. A request already out keeps
//!   its hold, and its answer finds no opening to change.

use std::time::{Duration, Instant};

use super::super::dialog::Notice;
use super::super::local::{self, After, LocalApproval, LocalPlan};
use super::super::picks::{self, Candidate};
use super::entry::{self, Entry};
use super::save::holds_reviewed;
use super::{Asked, Latest};
use crate::panes::connections::tools::shared::Stamp;
use crate::wire::connections::Overview;
use crate::wire::connections::add_mcp::{self, Outcome, Refusal};
use crate::wire::mcp_adapter::{List, MODULE_ID};
use crate::wire::settings::Show;

/// How long after the save the page waits for the adapter by itself.
pub const WAIT: Duration = Duration::from_secs(30);

/// What the page says over the picks.
pub const CHOOSE_WHO: &str = "The program is configured. Choose who can use it before connecting.";
/// Why Install server can't be pressed while the page waits.
pub const WAITING: &str = "Waiting for this computer to load the program\u{2026}";
/// What the page says, beside Try again, once the wait ended without the
/// program.
pub const NOT_LOADED: &str = "The program is saved, but this computer hasn\u{2019}t loaded it yet, so it isn\u{2019}t installed.";
/// What it says once the settings hold another entry than the one reviewed.
/// Only Close is left.
pub const CHANGED: &str = "The program\u{2019}s settings changed after you saved them, so it isn\u{2019}t installed. Close this and install it from the list.";
/// What closing the page now leaves ([`Install::closing`]).
pub const SAVED: &str = "The program is saved. You can install it later from the list.";

/// The words for a refusal of this page's install, or none where the dialog
/// says what any install's refusal says. A program just saved is neither
/// gone from the settings nor changed since the Catalog listed it, so those
/// refusals have words of their own here.
pub fn refused(refusal: &Refusal) -> Option<&'static str> {
    match refusal {
        Refusal::ServerNotConfigured | Refusal::AdapterUnavailable => Some(NOT_LOADED),
        Refusal::ServerChanged => Some(CHANGED),
        other => local::refused(other),
    }
}

/// Reads for the window to send, each when its number is there.
#[must_use]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Reads {
    /// The adapter's whole settings in effect for this person, in no project
    /// (`config.show`), for [`Install::settings_answered`].
    pub settings: Option<Asked>,
    /// The adapter's list, for [`Install::list_answered`].
    pub list: Option<Asked>,
}

/// Where the page stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shows {
    /// The reads haven't shown the program loaded yet.
    Waiting,
    /// The wait ended without the program: Try again reads once more.
    NotLoaded,
    /// The settings hold another entry than the one reviewed: only Close is
    /// left.
    Changed,
    /// Install server can be pressed, unless something [`Blocked`] names
    /// holds it back.
    Ready,
    /// A press is out, or it isn't known yet what became of one.
    Pressed,
    /// Service Connections already has the program: nothing is left to
    /// press.
    Installed,
}

impl Shows {
    pub fn words(self) -> Option<&'static str> {
        match self {
            Self::Waiting => Some(WAITING),
            Self::NotLoaded => Some(NOT_LOADED),
            Self::Changed => Some(CHANGED),
            Self::Ready | Self::Pressed | Self::Installed => None,
        }
    }
}

/// Why Install server can't be pressed now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Blocked {
    /// The page isn't ready for a press, for what it shows.
    Page(Shows),
    /// A press from another opening is installing the program.
    Held,
    /// The name breaks the rules ([`add_mcp::name_ok`]).
    Name,
    /// These picks changed or are no longer offered: the person reviews
    /// them first.
    Picks(Vec<String>),
    /// An Alfonso among the last picks wasn't in the fleet: the person
    /// reviews the picks first.
    ReviewPicks,
    /// No link to the daemon.
    NoLink,
}

/// How the page waits for the reads to show the program loaded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Wait {
    /// By itself, reading again after each event of the watch, until this
    /// moment.
    Until(Instant),
    /// For the reads Try again sent: their answers decide.
    Again,
    /// No more: only Try again reads.
    Over,
}

/// What a read of the settings found at the program's slug.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Held {
    /// The reviewed entry, with the digest that names it.
    Reviewed { digest: String },
    /// Nothing. The settings may not show the save yet.
    Nothing,
    /// Another entry.
    Another,
}

/// How far an install whose outcome was unknown is settled.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Settle {
    /// The overview read that settles it hasn't been sent yet.
    Unsent,
    /// It was sent as this stamp: only an answer to a read sent then or
    /// later can say that the program isn't installed.
    Sent(Stamp),
}

/// The page that installs a program just saved, for one opening of the
/// dialog.
#[derive(Debug)]
pub struct Install {
    opening: u64,
    revision: u64,
    name: String,
    slug: String,
    reviewed: Entry,
    wait: Wait,
    settings: Latest<Held>,
    /// Whether the adapter's list holds the program as it was reviewed.
    listed: Latest<bool>,
    /// The settings hold another entry, or Service Connections said so. It
    /// stays that way for the whole opening.
    changed: bool,
    installed: bool,
    picks: Vec<Candidate>,
    review_picks: bool,
    notice: Option<Notice>,
    /// This opening's press while it is out.
    pressed: Option<u64>,
    settling: Option<Settle>,
}

impl Install {
    /// The program `reviewed` was saved as the server `slug`: the save was
    /// answered, or found in the settings, at `saved`. `reviewed` is the
    /// whole entry, with the vault's ids of its keys. `name` is the server's
    /// name as typed, and `opening` the dialog's number.
    pub fn new(opening: u64, name: &str, slug: &str, reviewed: Entry, saved: Instant) -> Self {
        Self {
            opening,
            revision: 0,
            name: name.to_owned(),
            slug: slug.to_owned(),
            reviewed,
            wait: Wait::Until(saved + WAIT),
            settings: Latest::default(),
            listed: Latest::default(),
            changed: false,
            installed: false,
            picks: Vec::new(),
            review_picks: false,
            notice: None,
            pressed: None,
            settling: None,
        }
    }

    /// The dialog moved to another window at `now`, as the opening numbered
    /// `opening`: the same program and picks, with every read to be sent
    /// again. A press still out stays with the opening that made it.
    pub fn moved(&self, opening: u64, now: Instant) -> Self {
        Self {
            wait: self.wait_anew(now),
            changed: self.changed,
            installed: self.installed,
            picks: self.picks.clone(),
            review_picks: self.review_picks,
            ..Self::new(opening, &self.name, &self.slug, self.reviewed.clone(), now)
        }
    }

    pub fn opening(&self) -> u64 {
        self.opening
    }

    /// Goes up whenever a press drawn before would no longer be the one the
    /// page offers.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// The server's name, exactly as typed.
    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn slug(&self) -> &str {
        &self.slug
    }

    pub fn picks(&self) -> &[Candidate] {
        &self.picks
    }

    /// What the last press came to. A refusal the page itself shows
    /// ([`Install::shows`]) isn't among them.
    pub fn notice(&self) -> Option<&Notice> {
        self.notice.as_ref()
    }

    /// What the page says of the check an install asks for, which depends on
    /// whether any Alfonso is picked.
    pub fn asks(&self) -> &'static str {
        if self.picks.is_empty() {
            local::NO_PICKS
        } else {
            local::WITH_PICKS
        }
    }

    /// Where the page stands.
    pub fn shows(&self) -> Shows {
        if self.pressed.is_some() || self.settling.is_some() {
            Shows::Pressed
        } else if self.installed {
            Shows::Installed
        } else if self.changed {
            Shows::Changed
        } else if self.wait == Wait::Over {
            Shows::NotLoaded
        } else if self.loaded() {
            Shows::Ready
        } else {
            Shows::Waiting
        }
    }

    /// What closing the page now leaves, for the page to say. None where it
    /// can't be said that the program is saved and not installed, or where
    /// the page already says to install it from the list.
    pub fn closing(&self) -> Option<&'static str> {
        let unknown = self.notice == Some(Notice::MaybeNotAdded);
        match self.shows() {
            Shows::Waiting | Shows::NotLoaded | Shows::Ready if !unknown => Some(SAVED),
            _ => None,
        }
    }

    /// The digest of the entry in the settings, once they hold the one
    /// reviewed.
    fn digest(&self) -> Option<&str> {
        match self.settings.value()? {
            Held::Reviewed { digest } => Some(digest),
            Held::Nothing | Held::Another => None,
        }
    }

    /// Whether both reads show the program as it was reviewed.
    fn loaded(&self) -> bool {
        self.digest().is_some() && self.listed.value() == Some(&true)
    }

    /// The wait when every read has to be sent again at `now`: as long as
    /// the first for a program that was loaded, otherwise what is left.
    fn wait_anew(&self, now: Instant) -> Wait {
        match self.wait {
            Wait::Over => Wait::Over,
            _ if self.loaded() => Wait::Until(now + WAIT),
            // The reads Try again sent are lost.
            Wait::Again => Wait::Over,
            Wait::Until(end) => Wait::Until(end),
        }
    }

    /// Makes `change`, and says whether the page shows something else since.
    fn changing(&mut self, change: impl FnOnce(&mut Self)) -> bool {
        let before = self.shows();
        change(self);
        let changed = self.shows() != before;
        if changed {
            self.revision += 1;
        }
        changed
    }

    /// Whether reads still matter: the program isn't installed, and can
    /// still be from here.
    fn may_read(&self) -> bool {
        !self.changed && !self.installed
    }

    /// Both reads, for the page when it opens and once more for each new
    /// daemon link. None while only Try again reads.
    pub fn reads(&mut self) -> Reads {
        if !self.may_read() || self.wait == Wait::Over {
            return Reads::default();
        }
        Reads {
            settings: Some(self.settings.ask()),
            list: Some(self.listed.ask()),
        }
    }

    /// The adapter's watch said that its list changed: the list is read
    /// again, and so are settings that didn't show the save yet.
    pub fn list_changed(&mut self) -> Reads {
        if !self.may_read() || self.wait == Wait::Over {
            return Reads::default();
        }
        let unseen = self.settings.value() == Some(&Held::Nothing);
        Reads {
            settings: unseen.then(|| self.settings.ask()),
            list: Some(self.listed.ask()),
        }
    }

    /// Try again: reads once more, and sends nothing else. Nothing the list
    /// said before counts, so only a row read from now on lets the person
    /// press again.
    pub fn try_again(&mut self) -> Reads {
        if self.shows() != Shows::NotLoaded {
            return Reads::default();
        }
        self.changing(|page| {
            page.wait = Wait::Again;
            page.listed.retire();
        });
        Reads {
            settings: self.digest().is_none().then(|| self.settings.ask()),
            list: Some(self.listed.ask()),
        }
    }

    /// The settings read as `asked` answered, or failed (none). True when
    /// the page shows something else.
    pub fn settings_answered(&mut self, asked: Asked, show: Option<&Show>) -> bool {
        if self.settings.asked != Some(asked) {
            return false;
        }
        let held = show.and_then(|show| self.held(show));
        self.changing(|page| {
            page.changed |= held == Some(Held::Another);
            if held.is_none() || (held == Some(Held::Nothing) && page.wait == Wait::Again) {
                page.wait = Wait::Over;
            }
            page.settings.answer(asked, held);
        })
    }

    /// What `show` says of the program, or none when it isn't the adapter's
    /// own settings for this person, or the entry has no digest.
    fn held(&self, show: &Show) -> Option<Held> {
        if show.module_id != MODULE_ID || show.project_id.is_some() || show.through.is_some() {
            return None;
        }
        Some(match show.value_at(&entry::path(&self.slug)) {
            None => Held::Nothing,
            Some(held) if holds_reviewed(show, &self.slug, &self.reviewed) => Held::Reviewed {
                digest: add_mcp::server_digest(held)?,
            },
            Some(_) => Held::Another,
        })
    }

    /// The list read as `asked` answered, or failed (none). True when the
    /// page shows something else.
    pub fn list_answered(&mut self, asked: Asked, list: Option<&List>) -> bool {
        if self.listed.asked != Some(asked) {
            return false;
        }
        let listed = list.map(|list| self.listed_in(list));
        self.changing(|page| {
            if listed.is_none() || (listed == Some(false) && page.wait == Wait::Again) {
                page.wait = Wait::Over;
            }
            page.listed.answer(asked, listed);
        })
    }

    /// Whether `list` holds exactly one readable row of the program, with
    /// the sandbox and the folders reviewed.
    fn listed_in(&self, list: &List) -> bool {
        let access = self.reviewed.access;
        // Without a sandbox no folders are written, whatever was picked.
        let folders: &[String] = if access.limited() {
            &self.reviewed.folders
        } else {
            &[]
        };
        list.server(&self.slug)
            .is_ok_and(|row| row.access() == Some(access) && row.folders == folders)
    }

    /// When [`Install::expire`] is due: only while the page waits by itself.
    pub fn deadline(&self) -> Option<Instant> {
        match self.wait {
            Wait::Until(end) if self.shows() == Shows::Waiting => Some(end),
            _ => None,
        }
    }

    /// Ends the wait once its time is over. True when it did.
    pub fn expire(&mut self, now: Instant) -> bool {
        let due = self.deadline().is_some_and(|end| now >= end);
        due && self.changing(|page| page.wait = Wait::Over)
    }

    /// The daemon link changed or went: nothing read on the old one counts
    /// any more, nor does an answer still to come. A press still out ends
    /// when the runtime hands over what became of it.
    pub fn link_changed(&mut self, now: Instant) {
        self.wait = self.wait_anew(now);
        self.settings.retire();
        self.listed.retire();
        // The read settling an install may have gone with the old link.
        self.settle_unsent();
        self.revision += 1;
    }

    /// Picks or unpicks `id`, kept in the order `candidates` lists them.
    /// Only an Alfonso offered now can be picked.
    pub fn toggle_pick(&mut self, id: &str, candidates: &[Candidate]) -> bool {
        let place = |id: &str| candidates.iter().position(|candidate| candidate.id == id);
        if let Some(at) = self.picks.iter().position(|pick| pick.id == id) {
            self.picks.remove(at);
        } else if let Some(at) = place(id) {
            self.picks.push(candidates[at].clone());
            self.picks
                .sort_by_key(|pick| place(&pick.id).unwrap_or(usize::MAX));
        } else {
            return false;
        }
        self.review_picks = false;
        self.revision += 1;
        true
    }

    /// What Install server approves now, or why it can't be pressed. `held`
    /// says whether a press, from any opening, is out for the same program
    /// ([`local::Adopts::held`]); `candidates` the Alfonsos offered now;
    /// `link` the daemon link's number, if there is one.
    pub fn approval(
        &self,
        held: bool,
        candidates: &[Candidate],
        link: Option<u64>,
    ) -> Result<LocalApproval, Blocked> {
        let shows = self.shows();
        let (Shows::Ready, Some(digest)) = (shows, self.digest()) else {
            return Err(Blocked::Page(shows));
        };
        if held {
            return Err(Blocked::Held);
        }
        if !add_mcp::name_ok(&self.name) {
            return Err(Blocked::Name);
        }
        let changed = picks::changed(&self.picks, candidates);
        if !changed.is_empty() {
            return Err(Blocked::Picks(
                changed.into_iter().map(str::to_owned).collect(),
            ));
        }
        if self.review_picks {
            return Err(Blocked::ReviewPicks);
        }
        if link.is_none() {
            return Err(Blocked::NoLink);
        }
        let plan = LocalPlan {
            name: self.name.clone(),
            server: self.slug.clone(),
            server_digest: digest.to_owned(),
            picks: picks::ids(&self.picks),
        };
        Ok(LocalApproval {
            opening: self.opening,
            operation: local::operation(&plan),
            plan,
        })
    }

    /// The press went out as `attempt`.
    pub fn pressed(&mut self, attempt: u64) {
        self.pressed = Some(attempt);
        self.notice = None;
    }

    /// What the press `attempt` came to, and what the window does next. An
    /// answer to another press, or to none, changes nothing.
    pub fn report(&mut self, attempt: u64, outcome: &Outcome) -> After {
        if self.pressed.take_if(|out| *out == attempt).is_none() {
            return After::Nothing;
        }
        self.revision += 1;
        match outcome {
            Outcome::Added(_) => {
                self.installed = true;
                After::Close
            }
            Outcome::Refused(refusal) => self.refused(refusal),
            Outcome::NotSent { words } => {
                self.notice = Some(Notice::NotSent {
                    words: words.clone(),
                    key_saved: false,
                });
                After::Nothing
            }
            Outcome::Uncertain => {
                self.notice = Some(Notice::Uncertain);
                self.settling = Some(Settle::Unsent);
                After::Settle
            }
        }
    }

    fn refused(&mut self, refusal: &Refusal) -> After {
        match refusal {
            Refusal::ServerNotConfigured | Refusal::AdapterUnavailable => {
                self.wait = Wait::Over;
                return After::Nothing;
            }
            Refusal::ServerChanged => {
                self.changed = true;
                return After::Nothing;
            }
            _ => {}
        }
        self.notice = Some(Notice::Refused {
            refusal: refusal.clone(),
            key_saved: false,
        });
        match refusal {
            Refusal::AlreadyAdded { .. } => {
                self.installed = true;
                After::ReadOverview
            }
            Refusal::UnknownAgent => {
                self.review_picks = true;
                After::Nothing
            }
            _ => After::Nothing,
        }
    }

    /// The overview read that settles an install whose outcome was unknown
    /// went as `sent`.
    pub fn settle_sent(&mut self, sent: Stamp) {
        if self.settling == Some(Settle::Unsent) {
            self.settling = Some(Settle::Sent(sent));
        }
    }

    /// That read couldn't go, or failed: the page says the server may not
    /// have been installed, and the person may press again. Service
    /// Connections refuses to install a program twice.
    pub fn settle_unsent(&mut self) {
        if self.settling.take().is_some() {
            self.notice = Some(Notice::MaybeNotAdded);
            self.revision += 1;
        }
    }

    /// An overview read sent as `sent` answered, or failed (none). One that
    /// lists the program as installed ends what this page can do, whichever
    /// press installed it. True when the page shows something else.
    pub fn overview_answered(&mut self, sent: Stamp, overview: Option<&Overview>) -> bool {
        if self.pressed.is_some() || self.installed {
            return false;
        }
        let plugin = local::plugin(&self.slug);
        let installed = overview.is_some_and(|overview| {
            overview
                .connections
                .iter()
                .any(|row| row.local() && row.plugin.as_deref() == Some(plugin.as_str()))
        });
        if installed {
            self.settling = None;
            self.installed = true;
            self.notice = Some(Notice::InList);
            self.revision += 1;
            return true;
        }
        let settles = matches!(self.settling, Some(Settle::Sent(at)) if sent >= at);
        if settles {
            self.settle_unsent();
        }
        settles
    }
}

#[cfg(test)]
mod tests;
