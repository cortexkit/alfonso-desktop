//! May Fonsos use a key with a price per use by themselves? Such a key runs
//! only when somebody names its model, so for a person without a
//! subscription every worker, lookup, chat summary and nightly task is
//! refused until somebody says yes.
//!
//! Routing alone says whether the question is open
//! ([`PaidChoice`](crate::wire::routing_page::PaidChoice) in
//! `route.settings_page`). Everything here is read from its last reply:
//! without that member there is no question anywhere.
//!
//! [`Question`] is the app's one copy of it: when the page is read for it,
//! when the dialog may open by itself, and one press of an answer, step by
//! step ([`answer`]). It sends nothing itself. After each event the app
//! calls [`Question::poll`], sends at once what it gives, and hands each
//! answer back by its number. The sentences are in [`words`].

use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant};

use super::check::{edit_of, key};
use super::draft::LinkId;
use crate::wire::routing_page::{Base, CatalogState, Failure, Page, PageQuery, UndecidedPlan};
use crate::wire::settings::Edit;

mod answer;
pub mod notice;
#[cfg(test)]
mod tests;
pub mod words;

use answer::Run;
pub use answer::{Face, KIND, Note};

/// How long after a key was saved the dialog may still open by itself. A
/// dialog that comes later would come up under a press meant for something
/// else.
pub const OPENS_WITHIN: Duration = Duration::from_secs(5);
/// When the page is read after a key was saved, counted from the save.
/// Routing knows a new key only after a moment.
const READS_AFTER_SAVE: [Duration; 3] = [
    Duration::ZERO,
    Duration::from_secs(1),
    Duration::from_secs(3),
];
/// The least time between two reads nobody waits for: the page can be a
/// megabyte, and the vault's list can change often.
const APART: Duration = Duration::from_secs(10);
/// How often a read nobody waits for is made again after it failed.
const TRIES: u8 = 3;
/// How long after a reply the page is read again while it doesn't say yet
/// what a new key can run. Routing learns of the key at once, but of its
/// models only when the list of models is read next, and nothing tells the
/// app when that was. After the last of these it stops asking, because
/// routing never names a key that runs no models, such as one for a website.
const LATER: [Duration; 6] = [
    Duration::from_secs(10),
    Duration::from_secs(20),
    Duration::from_secs(40),
    Duration::from_secs(80),
    Duration::from_secs(160),
    Duration::from_secs(300),
];

/// What the page says that the question needs, without the rest of it.
#[derive(Clone, Debug, PartialEq)]
pub struct Facts {
    base: Base,
    /// Whether routing has its list of models. Without it the question is
    /// left out for that reason alone.
    ready: bool,
    undecided: Vec<UndecidedPlan>,
    jobs_refused: bool,
    plans: Vec<PlanFacts>,
}

#[derive(Clone, Debug, PartialEq)]
struct PlanFacts {
    id: String,
    accounts: Vec<String>,
    /// Whether routing knows a model of it.
    has_models: bool,
    /// Whether tasks may use it by themselves. None for a plan without a
    /// price per use.
    automatic: Option<bool>,
}

impl Facts {
    pub fn of(page: &Page) -> Self {
        let choice = page.paid_choice.as_ref();
        Self {
            base: page.base.clone(),
            ready: page.catalog.state == CatalogState::Ready,
            undecided: choice.map(|c| c.plans.clone()).unwrap_or_default(),
            jobs_refused: choice.is_some_and(|c| c.jobs_refused),
            plans: page
                .plans
                .iter()
                .map(|plan| PlanFacts {
                    id: plan.id.clone(),
                    accounts: plan
                        .accounts
                        .iter()
                        .map(|account| account.account_id.clone())
                        .collect(),
                    has_models: page.models.iter().any(|model| model.plan == plan.id),
                    automatic: plan.paid_automatic.as_ref().map(|setting| setting.value),
                })
                .collect(),
        }
    }

    fn undecided(&self, plan: &str) -> Option<&UndecidedPlan> {
        self.undecided.iter().find(|each| each.id == plan)
    }

    fn holding<'a>(&'a self, account: &'a str) -> impl Iterator<Item = &'a PlanFacts> {
        self.plans
            .iter()
            .filter(move |plan| plan.accounts.iter().any(|each| each == account))
    }

    /// Whether routing knows what `account` can run. Before that, it leaves
    /// the question about it out for that reason alone.
    fn knows(&self, account: &str) -> bool {
        self.ready && self.holding(account).any(|plan| plan.has_models)
    }

    /// The undecided plan that holds `account`.
    fn about(&self, account: &str) -> Option<&UndecidedPlan> {
        self.plans
            .iter()
            .filter(|plan| plan.accounts.iter().any(|each| each == account))
            .find_map(|plan| self.undecided(&plan.id))
    }

    /// Whether the settings hold the answer `on` for `plan`.
    fn answered(&self, plan: &str, on: bool) -> bool {
        self.ready
            && self.undecided(plan).is_none()
            && self
                .plans
                .iter()
                .any(|each| each.id == plan && each.automatic == Some(on))
    }
}

/// Where routing's settings keep what they say of `plan`.
fn entry(plan: &str) -> String {
    format!("/providers/{}", plan.replace('~', "~0").replace('/', "~1"))
}

/// How routing's `accounts` name the vault's entry `id`: by the provider's
/// own account id when the entry has one, and otherwise by the entry's id.
pub fn account_of<'a>(account_id: Option<&'a str>, id: &'a str) -> &'a str {
    account_id.unwrap_or(id)
}

/// A call to make now, over the connection there is now. All go to this
/// computer's own daemon.
#[derive(Clone, Debug, PartialEq)]
pub enum Request {
    /// `route.settings_page`: the page as saved, or with the answer pressed
    /// added to it. [`Question::page_answered`] takes the reply.
    Page { id: u64, query: PageQuery },
    /// The entries in the vault's list.
    Keys { id: u64 },
    /// `config.plan` of these edits on this generation.
    Plan {
        id: u64,
        generation: u64,
        edits: Vec<Edit>,
    },
    /// `config.apply` of the plan with this digest.
    Apply { id: u64, digest: String },
    /// `config.plan_discard` of a plan that won't be applied. Nothing waits
    /// for its answer.
    Discard { digest: String },
}

/// What [`Question::poll`] did.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Turn {
    pub requests: Vec<Request>,
    /// Whether anything a window shows may have changed.
    pub changed: bool,
    /// When to poll again though nothing happens until then.
    pub wake: Option<Duration>,
}

/// Why a page read was made, which says what else its reply decides.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Why {
    /// Something may have changed.
    News,
    /// A key was just saved, and the dialog waits for this read.
    Saved,
    /// An answer ended, and the next one needs the settings as they are now.
    Again,
    /// The answer to an apply was lost, and this read tells what became of
    /// it.
    Lookup,
}

struct Read {
    id: u64,
    why: Why,
}

/// A key that was just saved, while the dialog may still open for it.
struct Saved {
    /// The key as routing's `accounts` name it.
    account: String,
    at: Instant,
    /// How many of [`READS_AFTER_SAVE`] were due so far.
    asked: usize,
    /// The plan to ask about, once a read named it.
    plan: Option<String>,
}

impl Saved {
    fn in_time(&self, now: Instant) -> bool {
        now.saturating_duration_since(self.at) < OPENS_WITHIN
    }
}

/// The entries in the vault's list: each one's id, with the name routing
/// calls it by ([`account_of`]).
pub type Entries = BTreeMap<String, String>;

/// The vault's list as last read. Its news come for every change of an entry,
/// such as a sign-in that renewed itself, and only an entry added or removed
/// can open or close the question.
#[derive(Default)]
struct Keys {
    entries: Option<Entries>,
    due: bool,
    out: Option<u64>,
}

/// The reads that go on until routing says what a new key can run.
#[derive(Default)]
struct Later {
    /// The new keys, as routing calls them. None while it is the whole list
    /// of models that routing doesn't have yet.
    accounts: BTreeSet<String>,
    /// How many of [`LATER`] were read so far.
    read: usize,
    /// When the next one is due; none while a reply is on its way.
    at: Option<Instant>,
}

/// The question, one for the app.
#[derive(Default)]
pub struct Question {
    /// The last number given to a request.
    serial: u64,
    link: LinkId,
    /// Whether routing serves its page on this connection.
    serves: bool,
    facts: Option<Facts>,
    /// The number of the read `facts` are from.
    from: u64,
    reads: Vec<Read>,
    /// Whether a read nobody waits for is due.
    due: bool,
    /// Whether an answer ended, and the settings are to be read at once for
    /// the next one.
    ended: bool,
    /// How often such a read failed in a row.
    failed: u8,
    /// When the page was last asked for.
    asked_at: Option<Instant>,
    keys: Keys,
    saved: Option<Saved>,
    later: Option<Later>,
    run: Option<Run>,
    /// Why the last answer for a plan wasn't saved.
    note: Option<(String, Note)>,
    /// The answer that was just saved, until the app takes it.
    finished: Option<(String, bool)>,
    /// Plans to give back.
    discards: Vec<String>,
}

/// What the app shows.
impl Question {
    /// The plan of the vault's entry that `account` names ([`account_of`]),
    /// while nobody has decided about it.
    pub fn about(&self, account: &str) -> Option<&UndecidedPlan> {
        self.facts.as_ref()?.about(account)
    }

    /// The plans nobody has decided about, while no task can run by itself
    /// for want of an answer.
    pub fn refused(&self) -> Option<&[UndecidedPlan]> {
        let facts = self.facts.as_ref()?;
        (facts.jobs_refused && !facts.undecided.is_empty()).then_some(&facts.undecided[..])
    }

    /// Whether the question about `plan` is open.
    pub fn open(&self, plan: &str) -> bool {
        self.facts
            .as_ref()
            .is_some_and(|facts| facts.undecided(plan).is_some())
    }

    /// Whether nobody needs to be asked about `plan` any more, because it
    /// was answered here or decided elsewhere. While routing can't say, an
    /// open question stays.
    pub fn over(&self, plan: &str) -> bool {
        let runs = self.run.as_ref().is_some_and(|run| run.about(plan));
        !runs
            && self
                .facts
                .as_ref()
                .is_some_and(|facts| facts.ready && facts.undecided(plan).is_none())
    }

    /// Whether no task can run by itself, as far as the last reply says.
    pub fn jobs_refused(&self) -> bool {
        self.facts.as_ref().is_some_and(|facts| facts.jobs_refused)
    }
}

/// What happens around the question.
impl Question {
    /// Routing serves its page on this connection, or doesn't.
    fn set_serves(&mut self, serves: bool) -> bool {
        if self.serves == serves {
            return false;
        }
        self.serves = serves;
        if serves {
            self.read_again();
            self.keys.due = true;
            return false;
        }
        self.saved = None;
        self.later = None;
        self.facts.take().is_some()
    }

    /// The connection ended or is another one. What was asked over the old
    /// one gets no answer any more.
    fn new_link(&mut self, link: LinkId) -> bool {
        self.link = link;
        self.reads.clear();
        self.keys.out = None;
        // Entries can have come and gone meanwhile.
        self.keys.due = true;
        self.saved = None;
        self.later = None;
        self.due = true;
        self.failed = 0;
        self.asked_at = None;
        self.discards.clear();
        self.lose_link()
    }

    /// The vault said that its list may have changed.
    pub fn keys_changed(&mut self) {
        self.keys.due = true;
    }

    /// The settings of routing changed, or a place that shows the question
    /// came into sight.
    pub fn read_again(&mut self) {
        self.due = true;
        self.failed = 0;
    }

    /// A key was saved in the app's own dialog at `now`, and that dialog
    /// closed. `account` is what routing will call it ([`account_of`]).
    pub fn key_saved(&mut self, account: String, now: Instant) {
        self.await_models([account.clone()]);
        self.saved = Some(Saved {
            account,
            at: now,
            asked: 0,
            plan: None,
        });
    }

    /// The window that saved the key shows something else now, so the
    /// dialog doesn't open for that key any more.
    pub fn moved_on(&mut self) {
        if self.saved.take().is_some() {
            // The other places that ask still have to learn of the key.
            self.due = true;
        }
    }

    /// Whether the dialog may still open for a key that was just saved.
    pub fn may_open(&self) -> bool {
        self.saved.is_some()
    }

    /// The plan the dialog opens for now, once: a read made after the save
    /// named it, and the save is less than [`OPENS_WITHIN`] ago.
    pub fn opens(&mut self, now: Instant) -> Option<String> {
        self.saved
            .take_if(|saved| saved.plan.is_some() || !saved.in_time(now))
            .filter(|saved| saved.in_time(now))?
            .plan
    }
}

/// What travels.
impl Question {
    /// The calls to make now. `here` says whether this computer's own
    /// connection is up, `link` which one it is, and `serves` whether
    /// routing serves its page there, or None while that is being found out.
    pub fn poll(&mut self, now: Instant, here: bool, link: LinkId, serves: Option<bool>) -> Turn {
        let mut turn = Turn::default();
        if self.link != link {
            turn.changed |= self.new_link(link);
        }
        if !here {
            turn.changed |= self.lose_link();
            return turn;
        }
        if let Some(serves) = serves {
            turn.changed |= self.set_serves(serves);
        }
        turn.requests.extend(
            self.discards
                .drain(..)
                .map(|digest| Request::Discard { digest }),
        );
        // What became of a lost answer is asked once it is known whether
        // routing serves its page here.
        if (serves.is_some() || !self.looks_up())
            && let Some(request) = self.next_step()
        {
            turn.requests.push(request);
            turn.changed = true;
        }
        if !self.serves {
            return turn;
        }
        if self.saved.take_if(|saved| !saved.in_time(now)).is_some() {
            self.due = true;
        }
        if let Some(later) = &mut self.later
            && later.at.take_if(|at| *at <= now).is_some()
        {
            later.read += 1;
            self.due = true;
        }
        if self.keys.due && self.keys.out.is_none() {
            let id = self.number();
            self.keys.due = false;
            self.keys.out = Some(id);
            turn.requests.push(Request::Keys { id });
        }
        if let Some(why) = self.read_due(now) {
            turn.requests.push(self.read(why, now));
        }
        turn.wake = self.wake(now);
        turn
    }

    /// Why the page is to be read now, if it is.
    fn read_due(&mut self, now: Instant) -> Option<Why> {
        if std::mem::take(&mut self.ended) {
            return Some(Why::Again);
        }
        if let Some(saved) = &mut self.saved {
            // The reads after a save say everything a read for other news
            // would.
            if saved.plan.is_some() {
                return None;
            }
            let passed = now.saturating_duration_since(saved.at);
            let due = READS_AFTER_SAVE.iter().filter(|at| passed >= **at).count();
            let asks = due > saved.asked;
            saved.asked = due;
            return asks.then_some(Why::Saved);
        }
        if !self.due || !self.reads.is_empty() || self.run.is_some() {
            return None;
        }
        self.apart(now).is_none().then_some(Why::News)
    }

    /// How long a read nobody waits for still has to wait.
    fn apart(&self, now: Instant) -> Option<Duration> {
        let passed = now.saturating_duration_since(self.asked_at?);
        APART.checked_sub(passed).filter(|left| !left.is_zero())
    }

    fn wake(&self, now: Instant) -> Option<Duration> {
        let later = self.later.as_ref().and_then(|later| later.at);
        let later = later.and_then(|at| at.checked_duration_since(now));
        [self.next_read(now), later].into_iter().flatten().min()
    }

    fn next_read(&self, now: Instant) -> Option<Duration> {
        let Some(saved) = &self.saved else {
            let waits = self.due && self.reads.is_empty() && self.run.is_none();
            return waits.then(|| self.apart(now)).flatten();
        };
        if saved.plan.is_some() {
            return None;
        }
        let next = READS_AFTER_SAVE.get(saved.asked).unwrap_or(&OPENS_WITHIN);
        (saved.at + *next).checked_duration_since(now)
    }

    fn read(&mut self, why: Why, now: Instant) -> Request {
        let id = self.number();
        self.reads.push(Read { id, why });
        self.asked_at = Some(now);
        self.due = false;
        Request::Page {
            id,
            query: PageQuery::Saved {},
        }
    }

    /// Takes the reply to a [`Request::Page`]. Returns whether it was still
    /// waited for.
    pub fn page_answered(&mut self, id: u64, now: Instant, reply: Result<Page, Failure>) -> bool {
        let Some(at) = self.reads.iter().position(|read| read.id == id) else {
            return self.worked_out(id, reply);
        };
        let Read { why, .. } = self.reads.remove(at);
        let facts = reply.ok().map(|page| Facts::of(&page));
        if let Some(facts) = &facts {
            self.failed = 0;
            // Of two replies the one asked for last says how it is now.
            if id > self.from {
                self.from = id;
                self.facts = Some(facts.clone());
            }
        }
        self.come_back(now, facts.as_ref());
        match why {
            Why::Lookup => self.looked_up(facts.as_ref()),
            Why::Saved => self.after_save(now, facts.as_ref()),
            Why::News if facts.is_none() && self.failed < TRIES => {
                self.failed += 1;
                self.due = true;
            }
            Why::News | Why::Again => {}
        }
        true
    }

    /// The keys `accounts` are new: the page is read again until routing says
    /// what they can run.
    fn await_models(&mut self, accounts: impl IntoIterator<Item = String>) {
        let later = self.later.get_or_insert_default();
        later.accounts.extend(accounts);
        later.read = 0;
    }

    /// After a reply: whether the page has to be read again later, and when.
    fn come_back(&mut self, now: Instant, facts: Option<&Facts>) {
        if let Some(facts) = facts {
            if !facts.ready {
                self.later.get_or_insert_default();
            }
            if let Some(later) = &mut self.later {
                later.accounts.retain(|account| !facts.knows(account));
                if facts.ready && later.accounts.is_empty() {
                    self.later = None;
                }
            }
        }
        if let Some(later) = &mut self.later {
            match LATER.get(later.read) {
                Some(wait) => {
                    crate::log_line!(
                        "routing settings: routing doesn't say yet what {} can run; asking again \
                         in {} s",
                        match later.accounts.len() {
                            0 => "any key".to_owned(),
                            1 => "a new key".to_owned(),
                            more => format!("{more} new keys"),
                        },
                        wait.as_secs()
                    );
                    later.at = Some(now + *wait);
                }
                None => {
                    crate::log_line!(
                        "routing settings: routing hasn't said what a new key can run; the page \
                         isn't read for it any more"
                    );
                    self.later = None;
                }
            }
        }
    }

    /// Whether a read made after the save settles what to ask: once routing
    /// knows a model of the key, its word is final.
    fn after_save(&mut self, now: Instant, facts: Option<&Facts>) {
        let Some(saved) = self.saved.as_mut().filter(|saved| saved.in_time(now)) else {
            self.saved = None;
            return;
        };
        let Some(facts) = facts.filter(|facts| facts.knows(&saved.account)) else {
            return;
        };
        let asks = facts
            .about(&saved.account)
            .filter(|plan| plan.locked.is_none());
        match asks {
            Some(plan) => saved.plan = Some(plan.id.clone()),
            None => self.saved = None,
        }
    }

    /// Takes the entries in the vault's list, or None when they couldn't be
    /// read. The page is read again only when an entry came or went.
    pub fn keys_answered(&mut self, id: u64, entries: Option<Entries>) -> bool {
        if self.keys.out.take_if(|out| *out == id).is_none() {
            return false;
        }
        let Some(entries) = entries else {
            // Whether an entry came or went can't be told.
            self.keys.entries = None;
            self.read_again();
            return true;
        };
        // The first list of a connection says nothing new: the page is read
        // then anyway.
        let Some(before) = self.keys.entries.replace(entries) else {
            return true;
        };
        let now = self.keys.entries.iter().flatten();
        let came: Vec<String> = now
            .filter(|(id, _)| !before.contains_key(*id))
            .map(|(_, account)| account.clone())
            .collect();
        let after = self.keys.entries.as_ref().map_or(0, BTreeMap::len);
        if !came.is_empty() || after != before.len() {
            self.read_again();
        }
        if !came.is_empty() {
            self.await_models(came);
        }
        true
    }

    fn number(&mut self) -> u64 {
        self.serial += 1;
        self.serial
    }
}

/// The edits in `page` when they are nothing but the answer `on` for `plan`,
/// asked for on the settings `base`.
///
/// `changes` names everything the edits would change. A yes also names the
/// rules of the plan and of its own models that start to run by themselves:
/// they are what the yes does. Who would take which job then isn't a setting, so it
/// isn't compared.
fn only_the_answer(page: &Page, base: &Base, plan: &str, on: bool) -> Option<Vec<Edit>> {
    let changes = page.changes.as_ref().filter(|_| page.base == *base)?;
    let own_model = |id: &str| {
        page.models
            .iter()
            .any(|model| model.id == id && model.plan == plan)
    };
    let the_answer = !changes.settings.is_empty()
        && changes.settings.iter().all(|change| {
            matches!(change.kind(), Some("paid_choice" | "paid_automatic"))
                && change.plan() == Some(plan)
                && change.after().and_then(|value| value.as_bool()) == Some(on)
        });
    let nothing_else = changes.other.is_empty()
        && changes.rules.iter().all(|rule| {
            let own = rule.plan() == Some(plan) || rule.model().is_some_and(own_model);
            on && rule.starts_automatic() && own
        });
    if !(the_answer && nothing_else) {
        return None;
    }
    let own = entry(plan);
    page.edits
        .rows()
        .iter()
        .map(|row| {
            edit_of(&key(), row).filter(|edit| super::super::editing::covers(&own, &edit.path))
        })
        .collect::<Option<Vec<_>>>()
        .filter(|edits| !edits.is_empty())
}
