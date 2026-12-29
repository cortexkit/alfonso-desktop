//! Sends everything AI Model Routing's own settings page asks for, and
//! holds what came back, for every window: the page itself and each change
//! of its draft (`route.settings_page`), the calls of a save (`config.plan`,
//! `config.apply` and those around them), who would get one job
//! (`route.settings_simulate`) and the models a task's order can hold
//! (`route.ladder_choices`). All go to this computer's own daemon.
//!
//! What is asked, and when, is worked out in core for the draft and its
//! save ([`PageDraft`], [`Save`]), and in [`jobs`] and [`orders`] for the
//! rest. Nothing waits here: a request is sent the moment it is given out,
//! from the window's poll or from the press that caused it, so none goes
//! out over a connection it wasn't meant for.
//!
//! The settings pane says at every poll what each window shows of the page
//! ([`look`]), and passes on what the person does there ([`presses`]).

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;
use std::time::{Duration, Instant};

use alfonso_core::panes::settings::module_row;
use alfonso_core::panes::settings::navigation::Tab;
use alfonso_core::panes::settings::routing_page::draft::{
    self, DragId, HeldId, Off, PageDraft, RequestId,
};
use alfonso_core::panes::settings::routing_page::models::Colours;
use alfonso_core::panes::settings::routing_page::save::{
    self, ApplyAnswer, PlanAnswer, Save, Settings, StepId, show_answer,
};
use alfonso_core::panes::settings::routing_page::words::{self, Names};
use alfonso_core::panes::settings::state::SettingsState;
use alfonso_core::wire::health::ModuleNames;
use alfonso_core::wire::routing_page::{
    self as wire, Base, Catalog, Failure, Page, PageQuery, Simulation, SimulationQuery,
};
use alfonso_core::wire::settings::{DraftKey, Edit, Level, Show, digest, lifecycle};
use alfonso_core::wire::{Op, ladder_choices};
use subc_client_rs::SubcConsumer;

use super::{Data, settings_reads};
use crate::shown::Shown;
use crate::state::{App, WindowId};

pub(crate) mod jobs;
pub(crate) mod orders;
pub(crate) mod paid;
pub(crate) mod presses;
#[cfg(test)]
pub(crate) mod tests;

use jobs::{Job, Trial, Tried};
use orders::{Choices, Orders};

/// How long after the last request the page in sight is due to be read
/// again: the time [`PageDraft::poll`] waits for.
const REFRESH: Duration = Duration::from_secs(60);

/// What one window shows of the page's four tabs.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Sight {
    /// The task whose order of models it shows, on that task's own page.
    pub order: Option<String>,
    /// The job it shows who would get.
    pub job: Option<Job>,
    /// Which of the four tabs it shows.
    pub tab: Option<Tab>,
}

/// A call to make now.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Request {
    Page(draft::Request),
    Save(save::Request),
    Simulation {
        window: WindowId,
        number: u64,
        query: SimulationQuery,
    },
    Choices {
        number: u64,
        query: ladder_choices::Query,
    },
}

/// What came back, by the number of the request it answers.
pub(crate) enum Answer {
    Page(RequestId, Result<Page, Failure>),
    Planned(StepId, PlanAnswer),
    Checked(StepId, Result<Page, Failure>),
    Applied(StepId, ApplyAnswer),
    /// The module's settings, or None when they couldn't be read.
    Shown(StepId, Option<Box<Show>>),
    Simulated {
        window: WindowId,
        number: u64,
        reply: Box<Result<Simulation, Failure>>,
    },
    Choices {
        number: u64,
        reply: Result<ladder_choices::Choices, ladder_choices::Failure>,
    },
}

/// The page's draft and its save, one for the whole app, and what each
/// window asked for on its own.
#[derive(Default)]
pub(crate) struct Inbox {
    draft: PageDraft,
    save: Save,
    colours: Colours,
    /// The windows that show one of the four tabs.
    windows: Vec<Window>,
    orders: Orders,
    behind: Behind,
    /// Whether the last request for a change failed, also while it is sent
    /// once more: until it has a reply nobody knows the draft's effect.
    unresolved: bool,
    /// The last number given to a request for a job or for an order's
    /// choices.
    serial: u64,
    /// When the page was last asked for.
    asked_at: Option<Instant>,
    /// The question whether Fonsos may use a paid key by themselves, which
    /// is asked in other places too.
    pub(crate) paid: paid::Paid,
    /// Stands in for the connection in a test: each request is kept here
    /// instead of sent, and the test answers it ([`take`]).
    #[cfg(test)]
    pub(crate) calls: Option<Vec<Request>>,
    #[cfg(test)]
    pub(crate) now: Option<Instant>,
}

/// A window that shows one of the four tabs.
struct Window {
    id: WindowId,
    sight: Sight,
    trial: Trial,
    /// The presses held and the drag under way in it, which end with it.
    held: Vec<HeldId>,
    drag: Option<DragId>,
}

/// What a simulation showed the page to be behind with.
#[derive(Clone, Debug, PartialEq)]
enum News {
    /// Other settings are saved now than these.
    Settings(Base),
    /// Routing works with this list of models now.
    Models(Catalog),
}

/// The read of the page that a simulation made due. No other simulation is
/// asked for until that read is answered.
#[derive(Default)]
struct Behind {
    news: Option<News>,
    waits: bool,
    /// The last request that reads the whole page since then.
    read: Option<RequestId>,
}

impl Behind {
    /// Notes `news`, for which the page has to be read again. False when it
    /// was read again for the same news already and still doesn't have it:
    /// another read would only bring the same page, without end.
    fn takes(&mut self, news: News) -> bool {
        if self.waits {
            return true;
        }
        if self.news.as_ref() == Some(&news) {
            return false;
        }
        *self = Self {
            news: Some(news),
            waits: true,
            read: None,
        };
        true
    }

    /// Takes a good page, the reply to `id`. Any reply can bring the news,
    /// but only a read of the whole page asked for since can say that there
    /// is none.
    fn page_came(&mut self, id: Option<RequestId>, page: &Page) {
        let has_it = match &self.news {
            Some(News::Settings(base)) => page.base != *base,
            Some(News::Models(catalog)) => page.catalog == *catalog,
            None => true,
        };
        if has_it || (id.is_some() && self.read == id) {
            self.waits = false;
        }
    }
}

/// What the page shows.
impl Inbox {
    pub(crate) fn draft(&self) -> &PageDraft {
        &self.draft
    }

    pub(crate) fn save(&self) -> &Save {
        &self.save
    }

    /// The models' colours, which last as long as the page is open.
    pub(crate) fn colours(&self) -> &Colours {
        &self.colours
    }

    /// The last answer about the job `window` shows, and how it stands to
    /// what the window asks now. None where nothing is asked: no job is
    /// shown, the task has several reviewers, or it is gone.
    pub(crate) fn tried(&self, window: WindowId) -> Option<Tried<'_>> {
        let window = self.windows.iter().find(|each| each.id == window)?;
        let off = self.draft.drawn_off().is_some() || self.behind.waits || self.unresolved;
        window.trial.tried(off)
    }

    /// The models the order of `task` can hold, while a window shows it.
    pub(crate) fn choices(&self, task: &str) -> &Choices {
        self.orders.choices(task)
    }

    /// The settings this page's save is checked against, while a window
    /// shows it: Settings reads them for it.
    pub(super) fn settings_needed(&self) -> Option<DraftKey> {
        (!self.windows.is_empty() && self.draft.stands()).then(key)
    }

    /// Whether a window shows a tab of this page that names an account
    /// routing gave no label for. Sign-ins & keys' own reader of the
    /// vault's list is kept open for such a window (see `wants_vault` in
    /// [`crate::source::connections`]). A window that only looks wants it
    /// too, as on Sign-ins & keys: it only reads, and without the names its
    /// picture would show ids where a person sees names.
    fn wants_vault(&self, s: &App) -> bool {
        // A scene asks for nothing, and there the page keeps what a scene
        // gave it. In a test of the page (`calls`), a window over the sample
        // fleet stands for a real one, as in `sends`.
        fn sends_reads(s: &App, inbox: &Inbox) -> bool {
            #[cfg(test)]
            if inbox.calls.is_some() {
                return true;
            }
            let _ = inbox;
            !s.sample()
        }
        if !sends_reads(s, self) {
            return false;
        }
        let Some(page) = self.draft.page() else {
            return false;
        };
        self.windows.iter().any(|window| {
            if !s.windows.has(window.id) {
                return false;
            }
            let Some(tab) = window.sight.tab else {
                return false;
            };
            let pick = self
                .tried(window.id)
                .and_then(|tried| tried.reply)
                .and_then(|(_, reply)| reply.pick.as_ref());
            words::names_unlabelled(
                page,
                tab,
                pick,
                self.draft.holds_change(),
                self.draft.open_question(),
            )
        })
    }

    /// Whether the page shows a draft, whose plan can name the projects it
    /// changes.
    pub(super) fn has_edits(&self) -> bool {
        self.draft.page().is_some_and(|page| !page.edits.is_empty())
    }

    /// Whether a simulation may be asked for now.
    fn asks_about_jobs(&self) -> bool {
        self.draft.off().is_none() && !self.behind.waits && !self.unresolved
    }
}

/// What travels.
impl Inbox {
    /// What `window` shows now: one of the four tabs, or None of them.
    /// Returns whether that is new.
    fn look(&mut self, id: WindowId, sight: Option<Sight>) -> bool {
        let Some(sight) = sight else {
            return self.leave(|each| each == id);
        };
        let window = match self.windows.iter().position(|each| each.id == id) {
            Some(at) if self.windows[at].sight == sight => return false,
            Some(at) => &mut self.windows[at],
            None => {
                // The page comes into sight in one more window.
                self.draft.read_again();
                self.windows.push(Window {
                    id,
                    sight: Sight::default(),
                    trial: Trial::default(),
                    held: Vec::new(),
                    drag: None,
                });
                self.windows.last_mut().expect("just added")
            }
        };
        if let Some(task) = &sight.order
            && window.sight.order != sight.order
        {
            self.orders.came_into_sight(task);
        }
        window.sight = sight;
        true
    }

    /// The windows `gone` names no longer show the page. What was held or
    /// dragged in them ends without effect.
    fn leave(&mut self, gone: impl Fn(WindowId) -> bool) -> bool {
        let before = self.windows.len();
        let draft = &mut self.draft;
        self.windows.retain(|window| {
            let stays = !gone(window.id);
            if !stays {
                for held in &window.held {
                    draft.let_go(*held);
                }
                if let Some(drag) = window.drag {
                    draft.undo_drag(drag);
                }
            }
            stays
        });
        self.windows.len() != before
    }

    /// Everything to send now, and whether a window may show something else
    /// than before. `here` is whether this computer's connection is up, and
    /// `eligible` whether routing serves the page on it, or None while the
    /// modules are listed again: nothing is asked then, and what stands
    /// stays. `open` are the app's windows.
    fn turn(
        &mut self,
        now: Instant,
        open: &[WindowId],
        here: bool,
        eligible: Option<bool>,
    ) -> (Vec<Request>, bool) {
        let mut changed = self.leave(|window| !open.contains(&window));
        changed |= match (here, eligible) {
            (false, _) => self.draft.out_of_reach(),
            (true, Some(eligible)) => self.draft.set_eligible(eligible),
            (true, None) => return (Vec::new(), changed),
        };
        self.draft.shown_in(self.windows.len());
        // The save first: it has to notice the connection and routing as
        // they are now before it gives out its next call.
        let turn = self.save.poll(&mut self.draft, here);
        changed |= turn.changed;
        let mut requests: Vec<_> = turn.requests.into_iter().map(Request::Save).collect();
        let step = self.draft.poll(now);
        changed |= step.changed;
        if let Some(request) = step.request {
            self.asked_at = Some(now);
            if self.behind.waits && !matches!(request.query, PageQuery::Change { .. }) {
                self.behind.read = Some(request.id);
            }
            requests.push(Request::Page(request));
        }
        changed |= self.ask_about_jobs(now, &mut requests);
        changed |= self.ask_for_choices(&mut requests);
        if !self.draft.stands() {
            self.colours = Colours::default();
        }
        (requests, changed)
    }

    fn ask_about_jobs(&mut self, now: Instant, requests: &mut Vec<Request>) -> bool {
        let asks = self.asks_about_jobs();
        let (page, link) = (self.draft.page(), self.draft.link());
        let mut changed = false;
        for window in &mut self.windows {
            let job = window.sight.job.as_ref();
            changed |= window.trial.settle(job, page, link);
            if asks && let Some((number, query)) = window.trial.next(now, &mut self.serial) {
                requests.push(Request::Simulation {
                    window: window.id,
                    number,
                    query,
                });
                changed = true;
            }
        }
        changed
    }

    fn ask_for_choices(&mut self, requests: &mut Vec<Request>) -> bool {
        let shown = self
            .windows
            .iter()
            .filter_map(|window| window.sight.order.as_deref())
            .collect();
        let (asked, changed) = self.orders.turn(
            shown,
            self.draft.page().map(Arc::as_ref),
            self.draft.link(),
            self.draft.off().is_none(),
            &mut self.serial,
        );
        requests.extend(
            asked
                .into_iter()
                .map(|(number, query)| Request::Choices { number, query }),
        );
        changed
    }

    /// Takes an answer. Returns whether it was still waited for.
    fn answered(&mut self, answer: Answer, now: Settings<'_>) -> bool {
        match answer {
            Answer::Page(id, reply) => {
                let took = self.showing(Some(id), |inbox| inbox.draft.answered(id, reply));
                if took {
                    self.unresolved = matches!(self.draft.off(), Some(Off::Failed(_)));
                }
                took
            }
            Answer::Planned(id, plan) => self.save.planned(id, plan, &mut self.draft, now),
            Answer::Checked(id, reply) => self.showing(None, |inbox| {
                inbox.save.checked(id, reply, &mut inbox.draft)
            }),
            Answer::Applied(id, applied) => self.save.applied(id, applied, &mut self.draft),
            Answer::Shown(id, show) => self.save.shown(id, show.as_deref(), &mut self.draft),
            Answer::Simulated {
                window,
                number,
                reply,
            } => self.simulated(window, number, *reply),
            Answer::Choices { number, reply } => self.orders.answered(number, reply),
        }
    }

    /// Empties the draft, as Discard does. Returns whether there was one.
    fn discard(&mut self) -> bool {
        let discarded = self.save.discard(&mut self.draft);
        self.unresolved &= !discarded;
        discarded
    }

    /// Takes the reply to request `id` with `take`, and notes what is new
    /// when it brings another page.
    fn showing(&mut self, id: Option<RequestId>, take: impl FnOnce(&mut Self) -> bool) -> bool {
        let before = self.draft.page().cloned();
        let took = take(self);
        if let Some(page) = self.draft.page()
            && before.is_none_or(|before| !Arc::ptr_eq(&before, page))
        {
            self.colours.read(page);
            self.behind.page_came(id, page);
        }
        took
    }

    /// Takes the answer to a simulation. It counts only for exactly what
    /// the window asks now; for anything else the next turn asks again.
    fn simulated(
        &mut self,
        window: WindowId,
        number: u64,
        reply: Result<Simulation, Failure>,
    ) -> bool {
        let Some(at) = self.windows.iter().position(|each| each.id == window) else {
            return false;
        };
        let Some(asked) = self.windows[at].trial.answered(number) else {
            return false;
        };
        // After a save or a discard the page on the screen is older than the
        // settings until it is read again. No answer about it counts then.
        if self.draft.draft().is_none() {
            return true;
        }
        let base = &asked.query.draft.base;
        let good = match reply {
            // Routing never answers from other settings than the ones it is
            // asked about.
            Ok(reply) if reply.base == *base => Some(reply),
            Err(Failure::SettingsChanged(_)) if self.settings_moved(base) => return true,
            _ => None,
        };
        let models = self.draft.page().map(|page| page.catalog.clone());
        let good = match good {
            Some(reply) if models.as_ref().is_some_and(|held| *held != reply.catalog) => {
                if self.behind.takes(News::Models(reply.catalog)) {
                    self.draft.read_again();
                    return true;
                }
                None
            }
            good => good,
        };
        let (page, link) = (self.draft.page(), self.draft.link());
        let Window { sight, trial, .. } = &mut self.windows[at];
        trial.settle(sight.job.as_ref(), page, link);
        let Some(reply) = good else {
            trial.failed(asked);
            return true;
        };
        if let Some(reply) = trial.takes(asked, reply)
            && let Some(page) = page
        {
            if let Some(map) = &reply.map {
                self.colours.read_map(page, map);
            }
            self.behind.news = None;
        }
        true
    }

    /// Routing refused a simulation because other settings are saved now
    /// than `base`. A draft can then only be discarded, and without one the
    /// page is read again, once however many windows are told so. False when
    /// that read has already come and still shows `base`.
    fn settings_moved(&mut self, base: &Base) -> bool {
        let on_page = self.draft.page().is_some_and(|page| page.base == *base);
        if self.has_edits() || !on_page {
            self.draft.simulation_refused(base);
            return true;
        }
        if self.behind.waits {
            return true;
        }
        let news = News::Settings(base.clone());
        if self.behind.news.as_ref() == Some(&news) {
            return false;
        }
        if self.draft.simulation_refused(base) {
            self.behind.takes(news);
        }
        true
    }

    /// How long until values the person was changing may be asked about.
    fn jobs_in(&self, now: Instant) -> Option<Duration> {
        let asks = self.asks_about_jobs();
        let windows = self.windows.iter().filter(|_| asks);
        windows
            .filter_map(|window| window.trial.rests_in(now))
            .filter(|left| !left.is_zero())
            .min()
    }

    /// How long until the page is due to be read again, while a window
    /// shows it and something may be asked for.
    fn refresh_in(&self, now: Instant) -> Option<Duration> {
        if self.windows.is_empty() || self.draft.off().is_some() {
            return None;
        }
        let passed = now.saturating_duration_since(self.asked_at?);
        REFRESH.checked_sub(passed).filter(|left| !left.is_zero())
    }
}

/// The module the page belongs to.
fn module() -> &'static str {
    Op::RoutingSettingsPage.module()
}

/// The settings the page shows and saves: the module's own, on this
/// computer, for every project.
fn key() -> DraftKey {
    DraftKey::new(module(), Level::User)
}

/// What Settings holds now, which a draft and its plan are checked against.
fn settings<'a>(
    state: &'a Shown<SettingsState>,
    reads: &'a Shown<settings_reads::Inbox>,
    names: &'a Shown<ModuleNames>,
) -> Settings<'a> {
    let (reads, review) = reads.checks();
    Settings {
        state,
        reads,
        review,
        names,
    }
}

/// Whether the app may ask routing for this page at all. A scene asks for
/// nothing, and there the page keeps what the scene gave it. A run that draws
/// this computer's own page with no window reads it, and only that: its
/// windows only look, and [`presses`] takes nothing from such a window.
fn sends(s: &App) -> bool {
    // Most tests press in a window over the sample fleet, which stands for a
    // real one. Only a window drawn for a picture is a scene there.
    #[cfg(test)]
    if s.data.routing_page.calls.is_some() {
        return !s.sample() || s.run().has_real_window();
    }
    !s.sample()
}

/// Whether this computer's connection is up, and is still the one the app
/// was last told of. Computers paired with this one are reached over other
/// connections, which never stand in for it here.
fn here(s: &App) -> bool {
    if !s.data.link.is_connected() {
        return false;
    }
    let reads = Shown::peek(&s.data.settings_reads);
    #[cfg(test)]
    if s.data.routing_page.calls.is_some() {
        return !reads.dropped();
    }
    let consumer = Shown::peek(&s.live)
        .as_ref()
        .and_then(|live| live.consumer.get());
    // The client can be on its next connection before the app hears of it.
    consumer.is_some_and(|consumer| reads.reads_over(consumer.current_epoch()))
}

/// Whether routing serves the page on the connection there is, as the one
/// provider of routing, and Settings manages the module. None while the
/// modules are listed again, as they are each time one starts or stops: the
/// page would otherwise close and lose its place for that moment.
fn eligible(s: &App) -> Option<bool> {
    let names = Shown::peek(&s.data.module_names);
    if names.relisting() {
        return None;
    }
    let row = module_row(Shown::peek(&s.data.settings), module());
    Some(names.routing_page() && row.is_some_and(|row| row.gated))
}

fn now(_s: &App) -> Instant {
    #[cfg(test)]
    if let Some(now) = Shown::peek(&_s.data.routing_page).now {
        return now;
    }
    Instant::now()
}

/// Tells the page what every window shows of it and what became of the
/// connection, sends what is due, and asks to be called again when the page
/// is next due to be read. Returns whether anything shown may have changed.
pub(crate) fn poll(s: &mut App, tx: &mut rune::Tx) -> bool {
    let changed = travel(s) | paid::poll(s, tx);
    if sends(s) {
        let (page, now) = (Shown::peek(&s.data.routing_page), now(s));
        for wait in [page.refresh_in(now), page.jobs_in(now)]
            .into_iter()
            .flatten()
        {
            tx.wake_after(wait);
        }
    }
    changed
}

/// Sends everything that is due. Called at every poll and after every press.
fn travel(s: &mut App) -> bool {
    if !sends(s) {
        return false;
    }
    let (now, here, eligible) = (now(s), here(s), eligible(s));
    let open = s.windows.ids();
    let mut requests = Vec::new();
    let mut changed = false;
    Shown::apply(&mut s.data.routing_page, |inbox| {
        (requests, changed) = inbox.turn(now, &open, here, eligible);
        changed
    });
    for request in requests {
        send(s, request);
    }
    changed
}

/// Window `window` shows this of the page's four tabs, or none of them. The
/// settings pane says so at every poll, before [`poll`], for each window. A
/// window that only looks asks for nothing on its own: it shows the page as
/// it is read for the others.
pub(crate) fn look(s: &mut App, window: WindowId, sight: Option<Sight>) {
    let looks_only = s.windows.get(window).gate.looks_only();
    let sight = sight.map(|mut sight| {
        if looks_only {
            sight.order = None;
            sight.job = None;
        }
        sight
    });
    let mut changed = false;
    Shown::apply(&mut s.data.routing_page, |inbox| {
        changed = inbox.look(window, sight);
        changed
    });
    if changed {
        s.wake_for_poll();
    }
}

/// The connection Settings reads over dropped or came back, also when the
/// client object is the same one. Whether routing serves the page on the
/// new one is known only once its modules are listed again, and what was read
/// stands until then.
pub(super) fn connection_changed(data: &mut Data) {
    Shown::apply(&mut data.routing_page, |inbox| {
        let stood = inbox.draft.stands();
        inbox.draft.link_unsettled();
        inbox.unresolved = false;
        stood
    });
}

/// A watch of Settings reported a change of `module`'s settings, or None
/// after it started over and any may have changed.
pub(super) fn settings_changed(data: &mut Data, module: Option<&str>) {
    if module.is_none_or(|module| module == self::module()) {
        Shown::quiet(&mut data.routing_page).draft.read_again();
        paid::settings_changed(data);
    }
}

/// The person answered a request to let routing see withheld keys. While the
/// page says that some are, it is read again.
pub(super) fn keys_answered(data: &mut Data) {
    let draft = &mut Shown::quiet(&mut data.routing_page).draft;
    if draft
        .page()
        .is_some_and(|page| !page.keys_withheld.is_empty())
    {
        draft.read_again();
    }
}

/// Makes `request`'s call, or keeps it for the test that stands in for the
/// connection.
fn send(s: &mut App, request: Request) {
    #[cfg(test)]
    if let Some(calls) = &mut Shown::quiet(&mut s.data.routing_page).calls {
        calls.push(request);
        return;
    }
    let Some(live) = Shown::peek(&s.live).as_ref() else {
        return;
    };
    let Some(consumer) = live.consumer.get().cloned() else {
        return;
    };
    let out = live.out.clone();
    live.runtime.spawn(async move {
        if let Some(answer) = ask(&consumer, request).await {
            out.change(move |data| take(data, answer));
        }
    });
}

/// The log gets a failure's code, never the reply's own words.
fn logged<T, E: std::fmt::Display>(what: &str, reply: Result<T, E>) -> Result<T, E> {
    reply.inspect_err(|error| alfonso_core::log_line!("routing settings: {what}: {error}"))
}

async fn ask(consumer: &SubcConsumer, request: Request) -> Option<Answer> {
    Some(match request {
        Request::Page(draft::Request { id, query }) => Answer::Page(
            id,
            logged("the page", wire::read_page(consumer, &query).await),
        ),
        Request::Save(request) => return ask_for_save(consumer, request).await,
        Request::Simulation {
            window,
            number,
            query,
        } => {
            let reply = wire::read_simulation(consumer, &query).await;
            Answer::Simulated {
                window,
                number,
                reply: Box::new(logged("a simulation", reply)),
            }
        }
        Request::Choices { number, query } => {
            let reply = wire::read_choices(consumer, &query).await;
            if let Err(failure) = &reply {
                alfonso_core::log_line!("routing settings: an order's models: {failure:?}");
            }
            Answer::Choices { number, reply }
        }
    })
}

/// Makes one call of a save. None for giving a plan back, whose answer
/// nothing waits for.
async fn ask_for_save(consumer: &SubcConsumer, request: save::Request) -> Option<Answer> {
    Some(match request {
        save::Request::Plan { id, bases, edits } => {
            let bases: BTreeMap<String, u64> = bases;
            let edits = edits.iter().map(Edit::config_edit).collect();
            let reply = consumer.config_plan(Some(bases), Some(edits)).await;
            Answer::Planned(id, PlanAnswer::of(reply))
        }
        save::Request::Check { id, query } => Answer::Checked(
            id,
            logged(
                "the check before a save",
                wire::read_page(consumer, &query).await,
            ),
        ),
        save::Request::Apply { id, digest: plan } => Answer::Applied(
            id,
            match digest(&plan) {
                Ok(plan) => ApplyAnswer::of(consumer.config_apply(plan).await),
                // Nothing was sent.
                Err(_) => ApplyAnswer::Refused(lifecycle::UNREADABLE.into()),
            },
        ),
        save::Request::Show { id, module_id } => {
            let reply = consumer.config_show(module_id, None, None).await;
            Answer::Shown(id, show_answer(reply).map(Box::new))
        }
        save::Request::Discard { digest: plan } => {
            // Pending plans expire, so there is nothing to retry.
            if let Ok(plan) = digest(&plan)
                && let Err(error) = consumer.config_plan_discard(plan).await
            {
                alfonso_core::log_line!(
                    "routing settings: giving a plan back failed ({})",
                    error.code().unwrap_or("no answer")
                );
            }
            return None;
        }
    })
}

pub(crate) fn take(data: &mut Data, answer: Answer) {
    let now = settings(&data.settings, &data.settings_reads, &data.module_names);
    Shown::apply(&mut data.routing_page, |inbox| inbox.answered(answer, now));
}

/// Whether the vault's list and its watch are wanted for a tab of this page
/// that names an account routing gave no label. Hooked into the vault's one
/// reader (`poll_route` in `sign_ins`), so this page opens no reader of its own.
pub(crate) fn wants_vault(s: &App) -> bool {
    Shown::peek(&s.data.routing_page).wants_vault(s)
}

/// The page's names, with the vault's names for accounts where the vault's
/// list is already held and lists them. A label routing gives always comes
/// first; where no row matches, the id stands.
pub(crate) fn names<'a>(s: &App, page: &'a Page) -> Names<'a> {
    Names::of(page).with_accounts(vault_account_names(s, page))
}

/// None while the vault's list hasn't come.
fn vault_account_names(s: &App, page: &Page) -> Option<HashMap<String, String>> {
    let vault = &s.panes.sign_ins.vault;
    let rows = vault.rows()?;
    let mut wanted: Vec<(&str, &str)> = page
        .plans
        .iter()
        .flat_map(|plan| {
            plan.accounts
                .iter()
                .map(move |account| (account.account_id.as_str(), plan.id.as_str()))
        })
        .collect();
    for notice in &page.notices {
        if let Some(account) = &notice.account {
            wanted.push((account.account_id.as_str(), account.plan.as_str()));
        }
    }
    Some(alfonso_core::sign_ins::names::account_names(
        &wanted,
        rows,
        vault.names(),
        s.fleet_model().now,
        s.zone(),
    ))
}

/// For a scene: the page as routing would have answered with `page`. A
/// scene's window sends nothing, so it stays as it is.
pub(crate) fn sample(data: &mut Data, page: Page) {
    Shown::apply(&mut data.routing_page, |inbox| {
        inbox.draft.link_changed(true);
        inbox.draft.shown_in(1);
        let asked = inbox.draft.poll(Instant::now()).request;
        asked.is_some_and(|asked| {
            inbox.showing(None, |inbox| inbox.draft.answered(asked.id, Ok(page)))
        })
    });
}

/// For a scene, after [`sample`]: `reply` as routing's answer about `job`,
/// which `window` shows.
pub(crate) fn sample_job(data: &mut Data, window: WindowId, job: Job, reply: Simulation) {
    Shown::apply(&mut data.routing_page, |inbox| {
        inbox.look(window, Some(Sight::default()));
        let Inbox {
            draft,
            windows,
            colours,
            ..
        } = inbox;
        let (Some(page), Some(shown)) = (
            draft.page(),
            windows.iter_mut().find(|each| each.id == window),
        ) else {
            return false;
        };
        if let Some(map) = &reply.map {
            colours.read_map(page, map);
        }
        shown.trial.sample(&job, page, draft.link(), reply);
        true
    });
}

/// For a scene: the models that the order of `task` can hold.
pub(crate) fn sample_choices(data: &mut Data, task: &str, choices: ladder_choices::Choices) {
    Shown::apply(&mut data.routing_page, |inbox| {
        inbox.orders.sample(task, choices);
        true
    });
}
