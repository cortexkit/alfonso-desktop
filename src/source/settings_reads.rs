//! Runs the Settings watch and reads from the window's poll, not its draw.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::sync::Arc;
use std::time::{Duration, Instant};

use alfonso_core::gate::Operation;
use alfonso_core::panes::settings::state::SettingsState;
use alfonso_core::panes::settings::{Visibility, editing, levels, review, search, setup};
use alfonso_core::wire::catalog::{ModelEntry, read_model_catalog};
use alfonso_core::wire::connectors::{Connector, decode_list};
use alfonso_core::wire::projects::{self, Listing};
use alfonso_core::wire::settings::{
    DraftKey, DraftPart, Level, Modules, Schema, Show, WatchEvent, digest, lifecycle as rules,
    plan_of, said, schema_of, show_of, watch_of,
};
use alfonso_core::wire::{self, Op};
use subc_client_rs::{
    CallError, ConfigEdit, ConfigPlanView, ConfigThrough, ConnectionState, SubcConsumer,
};
use tokio::{
    sync::{Notify, OnceCell},
    task::AbortHandle,
};

use super::{Data, Live};
use crate::state::Which;
use crate::{shown::Shown, state::App, views::Component};

/// How long the model list is shown before an open Settings asks for it
/// again: a new model comes out while Alfonso runs, and a new computer's
/// first list is short until its Model Catalog has loaded the rest.
const MODELS_FOR: Duration = Duration::from_secs(600);

/// Routing's list of the accounts a preferred account order can name, read
/// for each window on an account-order page.
pub(crate) mod accounts;
/// Apply's one press for a Budgets review that starts a new one-off media
/// amount: the press, its fresh plan, the checks in the window that pressed,
/// and the one apply.
mod chain;
pub(super) mod eligibility;
/// Native window tests stand in for the catalog watch and the daemon's
/// Remote Builds answer through this.
#[cfg(test)]
pub(crate) use eligibility::offline as remote_builds_offline;
/// Routing's lists of the models a Settings model choice offers, and their
/// names.
mod model_offers;
mod schema_retries;
pub(crate) mod shared;

pub(crate) use model_offers::{Answer as ModelAnswer, take_model_names, take_model_offers};

#[derive(Default)]
pub(crate) struct Driver {
    following: bool,
    watch: Option<AbortHandle>,
    watch_generation: u64,
    registry_attempt: u64,
    hidden_until: Option<Instant>,
    transport: Transport,
    warmup: Warmup,
    description: Arc<OnceCell<rules::Description>>,
    disk_task: Option<AbortHandle>,
    describe_again: Arc<Notify>,
    model_task: Option<AbortHandle>,
    model_serial: u64,
    /// When the last read of the model list was asked for.
    models_asked: Option<Instant>,
    offers: model_offers::Reads,
    #[cfg(test)]
    pub calls: Option<Vec<Request>>,
    #[cfg(test)]
    pub now: Option<Instant>,
}

/// The only requests the Settings driver can send. Closing drops a stream.
#[derive(Debug, PartialEq)]
pub(crate) enum Request {
    Watch,
    Close,
    Modules,
    RefreshOperatorPrompt,
    Discard(String),
    Shows(levels::Read),
    Schema(String),
    Registry,
    Connectors,
    LevelPlan {
        id: review::PlanId,
        bases: BTreeMap<String, u64>,
        edits: Vec<ConfigEdit>,
    },
    LevelApply {
        id: review::ApplyId,
        operation: Operation,
    },
    AccountChoices(accounts::Call),
    /// This computer's AI Model Routing's models for `runner`, for the
    /// model choice whose attempt is `attempt`.
    ModelOffers {
        attempt: u64,
        runner: &'static str,
    },
    /// The names of these models, for the model choices open.
    ModelNames(Vec<String>),
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Transport {
    #[default]
    Initial,
    Dropped,
    Restored(u64),
}

/// Which connection Settings reads over: see [`Driver::connection`].
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct Connection(Transport);

#[derive(Default)]
enum Warmup {
    #[default]
    WaitingForLink,
    WaitUntil(Instant),
    Started,
}

#[derive(Default)]
pub(super) struct Inbox {
    transport: Transport,
    operator_prompt: Option<rules::OperatorPrompt>,
    /// Whether the service listed the capability for running the
    /// `operator_prompt` setup part alone.
    operator_prompt_setup: bool,
    operator_prompt_due: bool,
    /// Windows whose operator-prompt sheet closed, waiting for `ready`.
    operator_setup_recheck: Vec<crate::state::WindowId>,
    levels: LevelInbox,
    watch_resynced: bool,
    watch_generation: u64,
    watch_outage: bool,
    model_request: Option<u64>,
    models: Option<Result<Vec<ModelEntry>, ()>>,
    model_offers: model_offers::Inbox,
    shared_answers: Vec<shared::Answer>,
    delivery: shared::delivery::Reads,
    accounts: accounts::Reads,
    /// Counts every moment after which what the app last read of the
    /// Credential Vault's settings may no longer hold: the vault's settings
    /// changed, the watch that would say so closed, reopened or resynced,
    /// or the connection changed. Sign-ins & keys compares it to the count
    /// its read of `secrets_sync` was asked under.
    vault_settings: u64,
}

#[derive(Default)]
struct LevelInbox {
    reads: levels::Reads,
    review: review::LevelReview,
    /// The modules and levels in sight in some window, each with the
    /// project the window showing it was opened from.
    shown: BTreeMap<DraftKey, Option<String>>,
    /// The project the first window that has one was opened from, for the
    /// reads of a level no window shows.
    opened_from: Option<String>,
    reading: BTreeSet<DraftKey>,
    due: BTreeSet<DraftKey>,
    // Keep the watch closed until the read requested by a stale-base refusal returns.
    without_watch: BTreeSet<DraftKey>,
    applying: Option<review::ApplyId>,
    recovering: BTreeSet<DraftKey>,
    schemas_reading: HashSet<String>,
    schemas_requested: HashSet<String>,
    schema_retries: schema_retries::Retries,
    // Two changes can arrive before the next draw. Keep both transitions:
    // restoring a mark must not restore a page the first change retired.
    replaced_schemas: BTreeMap<String, Vec<Schema>>,
    registry: Registry,
    personal_projects: BTreeSet<DraftKey>,
    level_menu: bool,
    /// Whether the shown page names a refused project the registry hasn't
    /// named yet.
    unnamed_projects: bool,
    /// The pointers of the key rows in sight in some window.
    key_rows: BTreeSet<String>,
    /// The modules a search asked to read at a window's scope, while some
    /// window searches: each is asked for once, until no window searches.
    searched: BTreeSet<DraftKey>,
    vault_due: bool,
    vault_reading: bool,
    vault_reply: Option<Result<Vec<Connector>, ()>>,
    /// Whether any window showed Budgets at the last poll. Read sign-ins
    /// on entry only if the app has no list yet.
    budgets: bool,
    /// Where the Apply press under way for a review that starts a new
    /// one-off amount was made, while its fresh plan is made and checked.
    pressed: Option<chain::Pressed>,
}

#[derive(Default)]
struct Registry {
    list: Option<Listing>,
    serial: u64,
    attempt: u64,
    reading: bool,
    due: bool,
    personal_due: bool,
    before_watch_loss: u64,
    failed: bool,
    retried_anchor: bool,
}

impl Registry {
    fn invalidate(&mut self) {
        self.attempt += 1;
        self.reading = false;
        self.due = true;
    }
}

impl Inbox {
    /// What a plan of a draft is checked against, beside the settings.
    pub(super) fn checks(&self) -> (&levels::Reads, &review::LevelReview) {
        (&self.levels.reads, &self.levels.review)
    }

    /// A plan can only be checked once the projects were listed. If that
    /// failed the last time, the press that makes a plan asks once more.
    pub(super) fn list_projects_again(&mut self) {
        let registry = &mut self.levels.registry;
        registry.failed &= registry.list.is_some();
    }

    /// Whether the connection ended and hasn't come back yet.
    #[cfg(test)]
    pub(super) fn dropped(&self) -> bool {
        self.transport == Transport::Dropped
    }

    /// Whether Settings reads over the connection with this epoch. A client
    /// that connects again stays the same object and counts its epoch on.
    pub(super) fn reads_over(&self, epoch: u64) -> bool {
        self.transport == Transport::Restored(epoch)
    }

    fn next_watch(&mut self) -> u64 {
        self.watch_generation += 1;
        self.watch_generation
    }
}

impl LevelInbox {
    fn refresh(&mut self, refresh: review::Refresh) {
        if refresh.close_watch {
            self.without_watch.insert(refresh.key.clone());
        }
        self.due.insert(refresh.key);
    }

    fn slots_used(&self) -> usize {
        self.reading.len() + self.schemas_reading.len()
    }

    fn user_document_changed(&mut self, state: &SettingsState, module: &str) {
        for key in self.reads.user_document_changed(module) {
            self.reading.remove(&key);
        }
        self.due.extend(levels::refresh_keys(state, module, None));
        self.due.extend(
            self.shown
                .keys()
                .filter(|key| key.module_id == module)
                .cloned(),
        );
        self.due.extend(
            self.searched
                .iter()
                .filter(|key| key.module_id == module)
                .cloned(),
        );
        self.review.user_document_changed(module);
    }
}

pub(super) fn connection_changed(data: &mut Data, state: &ConnectionState) {
    let inbox = Shown::quiet(&mut data.settings_reads);
    let transport = match state {
        ConnectionState::Dropped => Transport::Dropped,
        ConnectionState::Restored { epoch } => Transport::Restored(*epoch),
    };
    if inbox.transport != transport {
        inbox.transport = transport;
        inbox.operator_prompt = None;
        inbox.operator_prompt_setup = false;
        inbox.operator_prompt_due = false;
        inbox.next_watch();
        data.approval_keys.shared_description(None);
        inbox.watch_resynced = false;
        inbox.model_request = None;
        inbox.model_offers.disconnect();
        let level = &mut inbox.levels;
        level.reads.personal_connection_changed();
        level.due.append(&mut level.reading);
        level.due.extend(level.shown.keys().cloned());
        level.due.extend(level.recovering.iter().cloned());
        level.schemas_reading.clear();
        level.schemas_requested.clear();
        level.schema_retries.link_changed();
        level.registry.invalidate();
        level.registry.retried_anchor = false;
        level.vault_due |= level.vault_reading || !level.key_rows.is_empty();
        level.vault_reading = false;
        let applying = level.applying.clone();
        lose_watch(data);
        if transport == Transport::Dropped {
            if let Some(id) = applying {
                take_level_apply(data, &id, review::ApplyAnswer::Lost);
            } else {
                // A drop with no review open must not rebuild Settings.
                Shown::apply(&mut data.settings_reads, |reads| {
                    reads.levels.review.close()
                });
            }
        }
        shared::delivery::disconnect(data);
        super::routing_page::connection_changed(data);
    }
}

impl Data {
    pub(crate) fn operator_prompt(&self) -> Option<&rules::OperatorPrompt> {
        self.settings_reads.operator_prompt.as_ref()
    }

    /// Whether `server.describe` listed the capability for running the
    /// `operator_prompt` setup part alone.
    pub(crate) fn operator_prompt_setup_capability(&self) -> bool {
        self.settings_reads.operator_prompt_setup
    }

    pub(crate) fn mark_operator_setup_recheck(&mut self, window: crate::state::WindowId) {
        let inbox = Shown::quiet(&mut self.settings_reads);
        if !inbox.operator_setup_recheck.contains(&window) {
            inbox.operator_setup_recheck.push(window);
        }
    }

    pub(crate) fn operator_setup_recheck_windows(&self) -> Vec<crate::state::WindowId> {
        self.settings_reads.operator_setup_recheck.clone()
    }

    pub(crate) fn take_operator_setup_recheck(&mut self) -> Vec<crate::state::WindowId> {
        std::mem::take(&mut Shown::quiet(&mut self.settings_reads).operator_setup_recheck)
    }

    /// Word a refusal from the last answer; ask again in case setup has changed.
    pub(crate) fn operator_prompt_after_refusal(
        &mut self,
        cannot_ask_here: bool,
    ) -> Option<&rules::OperatorPrompt> {
        if !cannot_ask_here {
            return None;
        }
        Shown::quiet(&mut self.settings_reads).operator_prompt_due = true;
        self.operator_prompt()
    }
}

/// What every open window shows of Settings, each window's own part kept
/// apart. The reads every window needs are shared; a request only some
/// windows may make (the model catalog, a model choice's lists, a plan
/// given back) is allowed or not for each window before the windows' needs
/// are put together, so a window that only looks never makes one through
/// another window.
pub(crate) struct Demand {
    windows: Vec<WindowDemand>,
    /// Some window shows a place that needs only what the settings watch
    /// tells: Sign-ins & keys, which follows the Credential Vault's
    /// `secrets_sync` setting, or the command list, which has a row for each
    /// module's page. It holds the watch open and asks for nothing else.
    watch_alone: bool,
}

/// What one window shows of Settings: the module and level it draws, the
/// key row in sight, its menus and model choice, and the modules its
/// search page shows.
pub(crate) struct WindowDemand {
    window: review::Owner,
    /// A script drives the window, or it is drawn for a picture: nothing it
    /// shows may make a request that only the person may cause.
    looks_only: bool,
    shown: bool,
    key: Option<DraftKey>,
    opened_from: Option<String>,
    key_row: Option<String>,
    level_menu: bool,
    /// The attempt at listing Routing's models that the window's model
    /// choice waits for.
    model_offers: Option<u64>,
    /// The catalog ids of the models the window's model choice offers,
    /// whose names it shows.
    model_names: Vec<String>,
    unnamed_projects: bool,
    /// The modules the window's search needs read at its scope.
    searched: Vec<DraftKey>,
    /// The window's search box holds words.
    searching: bool,
    /// The window shows Check a task, whose rows name models as the model
    /// catalog does.
    checking: bool,
    /// Budgets in Analytics is shown, or one of its dialogs is open, which
    /// lists the vault's sign-ins and shows the Spending Tracker's limits
    /// against its accepted settings, read through `budgets_key` while this
    /// computer's Spending Tracker takes its settings from here.
    budgets: bool,
    budgets_key: Option<DraftKey>,
    /// Where the level of questions stands that holds for the Fonso whose
    /// details the window shows, while that Fonso follows Settings.
    level_key: Option<DraftKey>,
    /// The pointer of the preferred account order the window's page shows,
    /// if it shows one: Routing's accounts are read for it.
    account_order: Option<String>,
}

impl Demand {
    /// Every open window's own demand, in the order the windows opened.
    pub(crate) fn of(windows: Vec<WindowDemand>) -> Self {
        Self {
            windows,
            watch_alone: false,
        }
    }

    /// The demand with a place shown in some window, or not, that needs only
    /// the watch.
    pub(crate) fn with_watch_alone(mut self, shown: bool) -> Self {
        self.watch_alone = shown;
        self
    }

    #[cfg(test)]
    pub(crate) fn watches_alone(&self) -> bool {
        self.watch_alone && !self.shown()
    }

    fn shown(&self) -> bool {
        self.windows
            .iter()
            .any(|window| window.shown || window.budgets)
    }

    /// The modules and levels in sight in some window, each with the
    /// project the first window showing it was opened from. Budgets shows
    /// the Spending Tracker's own settings beside whatever Settings shows.
    fn keys(&self) -> BTreeMap<DraftKey, Option<String>> {
        let mut keys = BTreeMap::new();
        for window in &self.windows {
            if let Some(key) = &window.key {
                keys.entry(key.clone())
                    .or_insert_with(|| window.opened_from.clone());
            }
            if let Some(key) = &window.budgets_key {
                keys.entry(key.clone()).or_insert(None);
            }
        }
        keys
    }

    /// The levels the shown details follow. They are read apart from the pages
    /// of Settings: nothing is edited there, so no project's own part of the
    /// person's settings is read with them.
    fn level_keys(&self) -> impl Iterator<Item = &DraftKey> {
        self.windows
            .iter()
            .filter_map(|window| window.level_key.as_ref())
    }

    /// Whether `window`, while it is open, may cause a request that only
    /// the person may cause. A window that has closed asks nothing more of
    /// its own; what it left (a plan to give back) it began as the person's.
    fn trusted(&self, window: review::Owner) -> bool {
        self.windows
            .iter()
            .find(|seen| seen.window == window)
            .is_none_or(|seen| !seen.looks_only)
    }

    /// Whether a window that may make protected requests needs the model
    /// catalog: its search holds words and matches provider and model
    /// names against it, or it shows Check a task. A model choice never
    /// asks for the catalog: it offers only what Routing lists.
    pub(crate) fn model_catalog(&self) -> bool {
        self.windows
            .iter()
            .any(|window| (window.searching || window.checking) && !window.looks_only)
    }

    /// The attempts at listing Routing's models that the model choices of
    /// windows that may make protected requests wait for.
    fn model_offers(&self) -> BTreeSet<u64> {
        self.windows
            .iter()
            .filter(|window| !window.looks_only)
            .filter_map(|window| window.model_offers)
            .collect()
    }

    /// The catalog ids of the models those windows' choices offer.
    fn model_names(&self) -> Vec<String> {
        self.windows
            .iter()
            .filter(|window| !window.looks_only)
            .flat_map(|window| window.model_names.iter().cloned())
            .collect()
    }
}

impl WindowDemand {
    fn is_shown(s: &App, which: impl Which) -> bool {
        s.shown_panes(which)
            .iter()
            .any(|(_, part)| *part == Component::Settings)
    }

    /// Window `which`'s demand: the module and level it drew and the
    /// pointer of its visible key row, while it shows a Settings pane.
    pub(crate) fn for_level(
        s: &App,
        which: impl Which,
        key: Option<DraftKey>,
        opened_from: Option<String>,
        key_row: Option<String>,
        level_menu: bool,
    ) -> Self {
        let shown = Self::is_shown(s, which);
        Self {
            window: Driver::owner(s, which),
            looks_only: s.windows.get(which).gate.looks_only(),
            shown,
            key: key.filter(|_| shown),
            opened_from,
            key_row: key_row.filter(|_| shown),
            level_menu: shown && level_menu,
            model_offers: None,
            model_names: Vec::new(),
            unnamed_projects: false,
            searched: Vec::new(),
            searching: false,
            checking: false,
            budgets: false,
            budgets_key: None,
            level_key: None,
            account_order: None,
        }
    }

    /// Ask for Spending Tracker's settings through `key` while Budgets is
    /// visible. The page also needs sign-ins, even if it can't edit limits.
    pub(crate) fn with_budgets(mut self, budgets: bool, key: Option<DraftKey>) -> Self {
        self.budgets = budgets;
        self.budgets_key = key.filter(|_| budgets);
        self
    }

    /// Reads the settings at `key` as long as the window shows the details of
    /// a Fonso that follows them, and again whenever they change.
    pub(crate) fn with_level(mut self, key: Option<DraftKey>) -> Self {
        self.level_key = key;
        self
    }

    /// Asks this computer's Routing for its runners' models for `attempt`,
    /// the attempt the window's model choice waits for, while the window
    /// shows Settings; the choice gives one only while the window shows
    /// the page it was opened on.
    pub(crate) fn with_model_offers(mut self, attempt: Option<u64>) -> Self {
        self.model_offers = attempt.filter(|_| self.shown);
        self
    }

    /// Asks for the names of the models the window's model choice offers,
    /// under the same condition.
    pub(crate) fn with_model_names(mut self, ids: Vec<String>) -> Self {
        self.model_names = if self.shown { ids } else { Vec::new() };
        self
    }

    /// The pointer of the setting the window's page opens, while that page
    /// is the routing provider's and shows the draft the window drew. Only
    /// a preferred account order's pointer ([`accounts::Page::of`]) reads
    /// Routing's accounts; any other pointer reads nothing.
    pub(crate) fn with_account_order(mut self, order: Option<&str>) -> Self {
        self.account_order = order.filter(|_| self.shown).map(str::to_owned);
        self
    }

    /// Asks for the project registry when the shown page names a refused
    /// project that neither the level picker's read nor the Projects page
    /// has named.
    pub(crate) fn with_unnamed_projects(mut self, unnamed: bool) -> Self {
        self.unnamed_projects = self.shown && unnamed;
        self
    }

    /// Asks for the settings of each module a search needs read at the
    /// window's scope: those whose map entries or whose matches' visibility
    /// depend on them.
    pub(crate) fn with_searched(mut self, keys: Vec<DraftKey>) -> Self {
        self.searched = if self.shown { keys } else { Vec::new() };
        self
    }

    /// The window's search box holds words. Each module a search asks for
    /// is read once for as long as some window searches, however its words
    /// change; and the search may ask for the model catalog.
    pub(crate) fn with_search(mut self, searching: bool) -> Self {
        self.searching = self.shown && searching;
        self
    }

    /// The window shows Check a task, which names models from the model
    /// catalog Settings reads, never by a read of its own per row.
    pub(crate) fn with_check(mut self, checking: bool) -> Self {
        self.checking = self.shown && checking;
        self
    }
}

impl Driver {
    fn linked(&self, live: Option<&Live>, _data: &Data) -> bool {
        #[cfg(test)]
        if self.calls.is_some() && matches!(*_data.link, alfonso_core::wire::Link::Connected { .. })
        {
            return true;
        }
        live.is_some_and(|live| live.consumer.get().is_some())
    }

    pub(crate) fn level_reads(data: &Data) -> &levels::Reads {
        &data.settings_reads.levels.reads
    }

    /// Account names belong to one window's visit, not to the shared draft.
    pub(crate) fn accounts<'a>(
        data: &'a Data,
        window: review::Owner,
        key: &DraftKey,
        path: &str,
    ) -> Option<&'a accounts::Visit> {
        data.settings_reads.accounts.visit(window, key, path)
    }

    /// Request a refresh on the next poll without discarding the last names.
    pub(crate) fn read_accounts_again(
        data: &mut Data,
        window: review::Owner,
        key: &DraftKey,
        path: &str,
    ) -> bool {
        let mut asked = false;
        Shown::apply(&mut data.settings_reads, |inbox| {
            asked = inbox.accounts.ask(window, key, path);
            asked
        });
        asked
    }

    /// Drop the visit before a queued reply can reach a reopened order.
    pub(crate) fn leave_accounts(data: &mut Data, window: review::Owner) -> bool {
        let mut left = false;
        Shown::apply(&mut data.settings_reads, |inbox| {
            left = inbox.accounts.leave(window);
            left
        });
        left
    }

    pub(crate) fn level_review(data: &Data) -> &review::LevelReview {
        &data.settings_reads.levels.review
    }

    /// Proof for an affected control at the moment it is pressed, not the
    /// proof from the last frame. A press can arrive before the expiry wake
    /// is polled, for example when a computer has just resumed from sleep.
    pub(crate) fn remote_builds_proof_for_press(s: &mut App) -> Option<u64> {
        Shown::peek(&s.data.remote_builds).proof_revision()?;
        let wall_ms = s.app_clock_ms();
        if eligibility::expire_for_press(&mut s.data, wall_ms, Instant::now()) {
            s.wake_for_poll();
        }
        Shown::peek(&s.data.remote_builds).proof_revision()
    }

    fn visibility_for_press(s: &mut App, key: &DraftKey) -> Visibility {
        let affected_module =
            key.part == DraftPart::Module && !Visibility::default().cache_key(&key.module_id);
        Visibility::new(affected_module && Self::remote_builds_proof_for_press(s).is_some())
    }

    /// Window `which` as a review's owner: the number it was registered
    /// under, which no later window takes.
    pub(crate) fn owner(s: &App, which: impl Which) -> review::Owner {
        review::Owner(s.windows.number(which))
    }

    /// Only an offline sample has a scratch draft: typing in a sample can
    /// never affect a real setting or a real draft in another window. A live
    /// app keeps its shared drafts protected even during a disconnect.
    pub(crate) fn read_only(s: &App, which: impl Which) -> bool {
        s.windows.get(which).gate.looks_only()
            && (s.live.is_some()
                || !s.sample()
                || matches!(*s.data.link, alfonso_core::wire::Link::Connected { .. }))
    }

    pub(crate) fn level_registry(data: &Data) -> (Option<&Listing>, bool) {
        let registry = &data.settings_reads.levels.registry;
        (registry.list.as_ref(), registry.failed)
    }

    /// The selected module's proof, independent of the window's cached name
    /// and of the user document used to stage the eventual edit.
    #[cfg(test)]
    pub(crate) fn personal_project(
        data: &Data,
        module: &str,
        id: &str,
    ) -> Option<levels::PersonalProof> {
        let (listing, failed) = Self::level_registry(data);
        listing.filter(|_| !failed)?;
        Self::level_reads(data)
            .personal_proof(&data.settings, &DraftKey::personal_project(module, id))
    }

    /// The label a project's own rows are drawn under, also while its proof
    /// is read again. Only [`Self::personal_project`] permits a change.
    pub(crate) fn personal_drawn<'a>(data: &'a Data, module: &str, id: &str) -> Option<&'a str> {
        Self::level_reads(data)
            .personal_drawn(&data.settings, &DraftKey::personal_project(module, id))
    }

    /// Install recorded replies through the same pair checks as live reads.
    pub(crate) fn sample_shows(data: &mut Data, key: &DraftKey, shown: Show, above: Show) {
        let level = &mut Shown::quiet(&mut data.settings_reads).levels;
        let projects = level
            .registry
            .list
            .as_ref()
            .and_then(|list| list.projects.as_deref())
            .unwrap_or_default();
        if let Some(read) = level
            .reads
            .begin(key.clone(), None, projects, level.registry.serial)
        {
            level.reading.insert(key.clone());
            take_shows(data, &read, Some(shown), Some(above));
        }
    }

    /// For a scene: window `window` shows `choices` as Routing's accounts
    /// for the order at `path` of `key`'s draft, as if its read had
    /// answered, and sends no read for it. Returns the request number the
    /// list stands as the answer to, for a pick made from it; None when
    /// `path` is no account order.
    pub(crate) fn sample_accounts(
        data: &mut Data,
        window: review::Owner,
        key: &DraftKey,
        path: &str,
        choices: &alfonso_core::wire::account_choices::Choices,
    ) -> Option<u64> {
        let page = accounts::Page::of(key.clone(), path)?;
        let mut request = None;
        Shown::apply(&mut data.settings_reads, |inbox| {
            request = Some(inbox.accounts.sample(window, page, choices));
            true
        });
        request
    }

    /// Build a recorded review, owned by the window `owner`, without using
    /// the driver's request path.
    pub(crate) fn sample_review(
        data: &mut Data,
        owner: review::Owner,
        key: &DraftKey,
        plan: alfonso_core::wire::settings::PlanView,
        outcome: Option<review::ApplyAnswer>,
    ) {
        let level = &mut data.settings_reads.levels;
        // The level counts as in sight already, so the scene's first poll
        // doesn't read it again and hold the recorded review while it does.
        level.shown.insert(key.clone(), None);
        if let Ok(request) = level.review.begin(&data.settings, &level.reads, key, owner) {
            level.review.receive_plan(
                &data.settings,
                &level.reads,
                &request.id,
                review::PlanAnswer::Plan(plan),
            );
            if let Some(outcome) = outcome
                && let Some((plan, operation)) = level
                    .review
                    .card(&data.settings, &level.reads, key, owner)
                    .and_then(|card| card.approve)
                    .map(|approve| (approve.plan, approve.operation))
                && let Some(id) =
                    level
                        .review
                        .apply_sent(&data.settings, &level.reads, &plan, &operation)
                && !matches!(outcome, review::ApplyAnswer::Applied)
            {
                level
                    .review
                    .receive_apply(&mut data.settings, &level.reads, &id, outcome);
            }
        }
    }

    /// Window `which`'s press of Review for `key`'s draft: the review is
    /// that window's from here on. A window that only looks sends nothing.
    /// After the saved settings changed under the draft's last review, the
    /// press opens the comparison of the settings read since with the
    /// draft instead, which plans and sends nothing.
    pub(crate) fn review_level(s: &mut App, which: impl Which, key: &DraftKey) {
        if !crate::panes::settings::shows_draft(s, which, key)
            || s.windows.get(which).gate.looks_only()
        {
            return;
        }
        let visibility = Self::visibility_for_press(s, key);
        if !visibility.draft_edits_visible(&s.data.settings, key) {
            return;
        }
        let owner = Self::owner(s, which);
        let state = Shown::peek(&s.data.settings);
        let mut compared = false;
        Shown::apply(&mut s.data.settings_reads, |inbox| {
            let level = &mut inbox.levels;
            compared = level.review.compare(state, &level.reads, key, owner);
            compared
        });
        if compared {
            s.wake_for_poll();
            return;
        }
        if !s.settings_reads.linked(s.live.as_ref(), &s.data) {
            return;
        }
        let driver = Shown::quiet(&mut s.settings_reads);
        driver.plan_level(s.live.as_ref(), &mut s.data, key, owner);
    }

    /// Window `which`'s press of Revise draft… in its comparison: the draft
    /// moves onto the exact read the comparison showed and keeps its edits
    /// ([`review::LevelReview::revise`]). Only the window that owns the
    /// comparison, still showing that draft and able to change it, moves
    /// it; nothing is sent, and a new review is the person's next press.
    pub(crate) fn revise_level(s: &mut App, which: impl Which, revision: &review::Revision) {
        let key = &revision.compare.key;
        if !crate::panes::settings::shows_draft(s, which, key)
            || Self::read_only(s, which)
            || Self::owner(s, which) != revision.compare.owner
        {
            return;
        }
        let visibility = Self::visibility_for_press(s, key);
        if !visibility.draft_edits_visible(&s.data.settings, key) {
            return;
        }
        let mut revised = false;
        let data = &mut s.data;
        Shown::apply(&mut data.settings_reads, |inbox| {
            let level = &mut inbox.levels;
            Shown::apply(&mut data.settings, |state| {
                revised = level.review.revise(state, &level.reads, revision);
                revised
            });
            revised
        });
        if revised {
            s.wake_for_poll();
        }
    }

    /// Window `which`'s press of Back to editing in its comparison: it
    /// closes, and the draft and the changed settings it waits on stay.
    pub(crate) fn close_comparison(s: &mut App, which: impl Which, id: &review::CompareId) {
        if !s.windows.has(which) || Self::owner(s, which) != id.owner {
            return;
        }
        let mut closed = false;
        Shown::apply(&mut s.data.settings_reads, |inbox| {
            closed = inbox.levels.review.close_comparison(id);
            closed
        });
        if closed {
            s.wake_for_poll();
        }
    }

    fn plan_level(
        &mut self,
        live: Option<&Live>,
        data: &mut Data,
        key: &DraftKey,
        owner: review::Owner,
    ) {
        let visibility = eligibility::visibility(data);
        let mut plan = None;
        Shown::apply(&mut data.settings_reads, |inbox| {
            let mut moved = false;
            if inbox.transport != Transport::Dropped {
                let level = &mut inbox.levels;
                Shown::apply(&mut data.settings, |state| {
                    moved = level.review.adopt_read(state, &level.reads, key, owner);
                    moved
                });
            }
            let state = Shown::peek(&data.settings);
            if inbox.transport != Transport::Dropped {
                plan = inbox
                    .levels
                    .review
                    .begin_visible(state, &inbox.levels.reads, key, owner, visibility)
                    .ok();
            }
            // An Everywhere plan's projects are checked against the
            // registry; if it has never been listed because the last ask
            // failed, this press asks once more, and only this press.
            if plan.is_some() && everywhere_edits(state, Some(key)) {
                inbox.list_projects_again();
            }
            moved || plan.is_some()
        });
        if let Some(review::PlanRequest { id, bases, edits }) = plan {
            self.send(live, Request::LevelPlan { id, bases, edits });
        }
    }

    pub(crate) fn update_level_review(s: &mut App, update: impl FnOnce(&mut review::LevelReview)) {
        update(&mut s.data.settings_reads.levels.review);
        s.wake_for_poll();
    }

    pub(crate) fn press_feature(
        data: &mut Data,
        feature: &setup::GroupFeature,
        fold: &mut setup::FeatureFold,
        key: &DraftKey,
        on: bool,
    ) -> bool {
        let visibility = eligibility::visibility(data);
        if data
            .settings_reads
            .levels
            .review
            .sibling_claims(&data.settings, key)
            || !visibility.field_allowed(&key.module_id, &feature.id)
            || !feature
                .setup
                .recommended
                .keys()
                .all(|path| visibility.edit_allowed(&key.module_id, path))
        {
            return false;
        }
        fold.press(
            feature,
            &mut data.settings,
            &data.settings_reads.levels.reads,
            key,
            on,
        )
    }

    /// A press on a control of a project's Settings page in window `which`,
    /// for the project file or for the person's own settings for that
    /// project. `press` is the page authority the control was drawn under;
    /// the edit is staged only while it still holds for the page the window
    /// shows ([`review::LevelReview::edit_page`]). A window that only looks
    /// stages nothing.
    pub(crate) fn edit_page<R>(
        s: &mut App,
        which: impl Which,
        display: &review::PageDisplay,
        press: &review::PagePress,
        edit: impl FnOnce(&mut editing::DraftForms<'_>) -> R,
    ) -> Option<R> {
        if !s.windows.has(which)
            || Self::read_only(s, which)
            || Self::owner(s, which) != display.owner
        {
            return None;
        }
        let mut edit = Some(edit);
        let mut result = None;
        let data = &mut s.data;
        Shown::apply(&mut data.settings_reads, |inbox| {
            let level = &mut inbox.levels;
            let mut staged = false;
            Shown::apply(&mut data.settings, |state| {
                let before = state.drafts.clone();
                result = edit.take().and_then(|edit| {
                    level
                        .review
                        .edit_page(state, &level.reads, display, press, edit)
                });
                staged = before != state.drafts;
                staged
            });
            staged
        });
        if result.is_some() {
            s.wake_for_poll();
        }
        result
    }

    /// Window `which`'s press of Discard for `key`'s draft, which another
    /// window's review of it or a sent approval keeps.
    pub(crate) fn discard_draft(s: &mut App, which: impl Which, key: &DraftKey) -> bool {
        Self::discard_shown(s, which, key, None)
    }

    pub(crate) fn discard_pressed(s: &mut App, which: impl Which, press: &review::Discard) -> bool {
        Self::discard_shown(s, which, press.key(), Some(press))
    }

    fn discard_shown(
        s: &mut App,
        which: impl Which,
        key: &DraftKey,
        press: Option<&review::Discard>,
    ) -> bool {
        // Discard of a stranded draft of the person's own settings is
        // pressed from the foot that names it on any page of its module;
        // the press still names that exact draft as it was drawn.
        let stranded = press.is_some() && crate::panes::settings::shows_stranded(s, which, key);
        if !(stranded || crate::panes::settings::shows_draft(s, which, key))
            || Self::read_only(s, which)
        {
            return false;
        }
        let visibility = Self::visibility_for_press(s, key);
        if !visibility.draft_page_allowed(&s.data.settings, key) {
            return false;
        }
        let owner = Self::owner(s, which);
        let review = &mut s.data.settings_reads.levels.review;
        let changed = match press {
            Some(press) => review.discard_pressed(&mut s.data.settings, press, owner),
            None if matches!(key.part, DraftPart::PersonalProject(_)) => false,
            None => review.discard_draft(&mut s.data.settings, key, owner),
        };
        if changed {
            s.wake_for_poll();
        }
        changed
    }

    /// A press of Cancel on the card drawn for the review `plan`: it closes
    /// that review, and only in the window that owns it. A press from a card
    /// of an earlier review, or from another window, closes nothing.
    pub(crate) fn cancel_level(s: &mut App, plan: &review::PlanId, tx: &rune::Tx) {
        if !s.windows.has(tx.window_key()) || Self::owner(s, tx.window_key()) != plan.owner {
            return;
        }
        let mut cancelled = false;
        Shown::apply(&mut s.data.settings_reads, |inbox| {
            cancelled = inbox.levels.review.cancel(plan);
            cancelled
        });
        if cancelled {
            s.wake_for_poll();
        }
    }

    /// Window `number` closed: a review it began and hasn't sent is
    /// cancelled, and the draft stays. A sent approval stays locked in every
    /// window until its answer, or a fresh read after a lost one, settles it.
    pub(crate) fn window_closed(s: &mut App, number: u64) {
        let owner = review::Owner(number);
        eligibility::window_closed(&mut s.data, owner);
        Self::leave_accounts(&mut s.data, owner);
        let mut cancelled = false;
        Shown::apply(&mut s.data.settings_reads, |inbox| {
            let review = &mut inbox.levels.review;
            if let Some(plan) = review.unsent().filter(|plan| plan.owner == owner).cloned() {
                cancelled = review.cancel(&plan);
            }
            // Its comparisons close with it; the drafts keep waiting.
            let compared: Vec<_> = review
                .comparisons()
                .filter(|id| id.owner == owner)
                .collect();
            for id in compared {
                cancelled |= review.close_comparison(&id);
            }
            cancelled
        });
        if cancelled {
            s.wake_for_poll();
        }
    }

    pub(crate) fn refresh_keys(s: &mut App) {
        Shown::quiet(&mut s.data.settings_reads).levels.vault_due = true;
        s.wake_for_poll();
    }

    /// Window `which`'s press of Read again on the page of `key`: that one
    /// module's settings at that one scope are read once more, unless a read
    /// of them is under way, and what the module can be set to as well where
    /// that couldn't be read. Only a window showing `key` asks. A read is all
    /// it does: no draft changes and nothing is written. The answer lands on
    /// `key` alone, however the window has moved since, and an answer to an
    /// earlier read never replaces a later one's.
    pub(crate) fn read_again(s: &mut App, which: impl Which, key: &DraftKey) {
        if !crate::panes::settings::shows_draft(s, which, key) {
            return;
        }
        let mut asked = false;
        let module = &key.module_id;
        let undescribed = matches!(s.data.settings.schemas.get(module), Some(Err(_)));
        if undescribed
            && !s
                .data
                .settings_reads
                .levels
                .schemas_reading
                .contains(module)
        {
            // The page says it is being read again, until the answer.
            s.data.settings.schemas.remove(module);
            let level = &mut Shown::quiet(&mut s.data.settings_reads).levels;
            level.schemas_requested.remove(module);
            asked = true;
        }
        Shown::apply(&mut s.data.settings_reads, |inbox| {
            let level = &mut inbox.levels;
            if level.reading.contains(key) {
                return false;
            }
            let due = level.due.insert(key.clone());
            asked |= due;
            // After a project moves, the workspace read stays due but cannot
            // start on the rejected listing. Once the automatic retry is
            // spent, Read again must request the list that can unblock it.
            if level.reads.status(key) == levels::Status::WorkspaceMismatch
                && !level.registry.reading
                && !level.registry.due
            {
                level.registry.due = true;
                asked = true;
                return true;
            }
            due
        });
        if asked {
            s.wake_for_poll();
        }
    }

    pub(crate) fn approve_level(
        s: &mut App,
        plan: &review::PlanId,
        control: &str,
        operation: Operation,
        tx: &rune::Tx,
    ) {
        let key = &plan.key;
        let visibility = Self::visibility_for_press(s, key);
        let inbox = Shown::peek(&s.data.settings_reads);
        // A press counts only in the window that owns the review, and only
        // for the review it was made on: an earlier review of the same draft
        // can have had the same digest.
        if !crate::panes::settings::shows_draft(s, tx.window_key(), key)
            || Self::owner(s, tx.window_key()) != plan.owner
            || inbox.transport == Transport::Dropped
            || inbox.levels.applying.is_some()
            || inbox.levels.review.locked(key)
            || inbox.levels.review.chained().is_some()
            || !inbox
                .levels
                .review
                .card_visible(
                    &s.data.settings,
                    &inbox.levels.reads,
                    key,
                    plan.owner,
                    visibility,
                )
                .and_then(|card| card.approve)
                .is_some_and(|approve| approve.operation == operation && approve.plan == *plan)
            || !s.settings_reads.linked(s.live.as_ref(), &s.data)
            || digest(&operation.target).is_err()
            || tx.key_repeat()
        {
            return;
        }
        // A review that starts a new one-off amount is applied by a fresh
        // plan with the press's time as its start, not by its own plan.
        if inbox.levels.review.starts_at_apply(&s.data.settings, plan) {
            Self::press_chain(s, plan, control, operation, tx);
            return;
        }
        if !s.allows(control, &operation, tx) {
            return;
        }
        let visibility = eligibility::visibility(&s.data);
        let level = &mut s.data.settings_reads.levels;
        if let Some(id) = level.review.apply_sent_visible(
            &s.data.settings,
            &level.reads,
            plan,
            &operation,
            visibility,
        ) {
            level.applying = Some(id.clone());
            Shown::quiet(&mut s.settings_reads)
                .send(s.live.as_ref(), Request::LevelApply { id, operation });
        }
    }

    /// Take the Remote Builds proof after connection and account arrivals,
    /// before the window handles queued commands.
    pub(crate) fn poll_eligibility(
        live: Option<&Live>,
        data: &mut Data,
        demand: &Demand,
        wall_ms: i64,
        mono: Instant,
    ) -> bool {
        let before = crate::shown::write_stamp();
        eligibility::poll(live, data, demand, wall_ms, mono);
        crate::shown::write_stamp() != before
    }

    pub(crate) fn poll(
        &mut self,
        live: Option<&Live>,
        data: &mut Data,
        demand: Demand,
    ) -> (bool, Option<Duration>) {
        let now = Instant::now();
        #[cfg(test)]
        let now = self.now.unwrap_or(now);
        let transport = data.settings_reads.transport;
        if self.transport != transport {
            self.transport = transport;
            self.warmup = Warmup::default();
            self.description = Arc::default();
            self.describe_again = Arc::default();
            if let Some(task) = self.disk_task.take() {
                task.abort();
            }
            self.stop_model_catalog();
            self.offers.stop();
            if self.following {
                self.send(live, Request::Close);
                self.following = false;
                self.hidden_until = None;
            }
            vault_settings_moved(data);
        }
        let linked = transport != Transport::Dropped && self.linked(live, data);
        if linked && std::mem::take(&mut Shown::quiet(&mut data.settings_reads).operator_prompt_due)
        {
            self.send(live, Request::RefreshOperatorPrompt);
        }
        self.poll_model_catalog(live, data, linked && demand.model_catalog());
        let offers_due = self.poll_model_offers(live, data, &demand, linked, now);
        Self::select_level(data, &demand, linked);
        for call in accounts::poll(data, &demand.windows, linked) {
            self.send(live, Request::AccountChoices(call));
        }
        if self.following && !data.settings_reads.levels.without_watch.is_empty() {
            Shown::quiet(&mut data.settings_reads).next_watch();
            lose_watch(data);
            self.send(live, Request::Close);
            self.following = false;
            vault_settings_moved(data);
            self.hidden_until = None;
        }
        // An open plan the settings as read now no longer admit is set
        // aside before anyone can approve it; its discard goes out below
        // with the others. The review of a change made in the settings
        // files owns the plans it names, so they are passed on first.
        let files = Shown::peek(&data.settings_waiting).waiting.named();
        let state = Shown::peek(&data.settings);
        Shown::apply(&mut data.settings_reads, |inbox| {
            let review = &mut inbox.levels.review;
            review.files_review(files) | review.revalidate(state, &inbox.levels.reads)
        });
        if linked {
            let level = &mut Shown::quiet(&mut data.settings_reads).levels;
            let state = Shown::peek(&data.settings);
            for (digest, owner) in level.review.take_discards() {
                // A plan is given back only for the window whose review it
                // was, and never for a window that only looks. A plan
                // another review names as waiting is that review's to
                // approve or drop.
                if demand.trusted(owner) && !level.review.named_elsewhere(state, &digest) {
                    self.send(live, Request::Discard(digest));
                }
            }
        }
        let shown = demand.shown();
        let schemas_due = if linked {
            let due = Self::retry_schemas(data, now);
            self.poll_levels(live, data, shown);
            due
        } else {
            None
        };
        let mut changed = false;
        let mut close_due = None;
        // Sign-ins & keys and the command list hold the watch open too, and
        // ask for no level, model or schema.
        // So do the details of a Fonso that follows a level in Settings.
        let wanted = shown || demand.watch_alone || demand.level_keys().next().is_some();
        if wanted {
            self.hidden_until = None;
        } else if self.following {
            let remaining = self
                .hidden_until
                .get_or_insert(now + rules::UNSHOWN_FOR)
                .saturating_duration_since(now);
            if rules::watch_close_due(wanted, Some(remaining)) {
                Shown::quiet(&mut data.settings_reads).next_watch();
                lose_watch(data);
                self.send(live, Request::Close);
                self.following = false;
                self.hidden_until = None;
                vault_settings_moved(data);
            } else {
                close_due = Some(remaining);
            }
        }
        let watch_shown = wanted && data.settings_reads.levels.without_watch.is_empty();
        match rules::watch_interest(watch_shown, linked, self.following) {
            rules::WatchInterest::Keep => {}
            rules::WatchInterest::Open => {
                changed = data
                    .settings
                    .modules
                    .as_ref()
                    .is_some_and(|reply| matches!(reply, Err(why) if why == rules::NO_LINK));
                alfonso_core::panes::settings::state::watch_opened(&mut data.settings);
                self.watch_generation = Shown::quiet(&mut data.settings_reads).next_watch();
                self.send(live, Request::Watch);
                self.following = true;
                // Whatever changed while no watch was open went unseen.
                vault_settings_moved(data);
            }
            rules::WatchInterest::NoLink => {
                if shown && data.settings.modules.is_none() {
                    Shown::apply(&mut data.settings, |state| {
                        alfonso_core::panes::settings::state::watch_failed(
                            state,
                            rules::NO_LINK.into(),
                        )
                    });
                    changed = true;
                }
            }
        }
        let warm_due = if linked && data.link.is_connected() {
            self.warm(live, now)
        } else {
            None
        };
        (
            changed,
            close_due
                .into_iter()
                .chain(warm_due)
                .chain(offers_due)
                .chain(schemas_due)
                .min(),
        )
    }

    /// The connection Settings reads over now. It changes whenever the
    /// connection drops or comes back, and a model choice opened over one
    /// connection closes on the next.
    pub(crate) fn connection(data: &Data) -> Connection {
        Connection(data.settings_reads.transport)
    }

    pub(crate) fn models(data: &Data) -> Option<&[ModelEntry]> {
        data.settings_reads.models.as_ref()?.as_deref().ok()
    }

    /// The model catalog as window `which`'s search may use it: held; being
    /// read, for a window that may ask for it while there is a link to ask
    /// over; or not to be had, when it couldn't be read or the window only
    /// looks and has no catalog read for it to use.
    pub(crate) fn search_catalog(s: &App, which: impl Which) -> search::Catalog<'_> {
        match &s.data.settings_reads.models {
            Some(Ok(models)) => search::Catalog::Held(models),
            None if !s.windows.get(which).gate.looks_only() && s.data.link.is_connected() => {
                search::Catalog::Reading
            }
            _ => search::Catalog::Unavailable,
        }
    }

    /// Counts each change to what Settings has read or asked for that a
    /// page can show, so a search built from it is built again only after
    /// one.
    pub(crate) fn reads_version(data: &Data) -> u64 {
        Shown::version(&data.settings_reads)
    }

    pub(crate) fn sample_models(data: &mut Data, models: Vec<ModelEntry>) {
        data.settings_reads.models = Some(Ok(models));
    }

    fn stop_model_catalog(&mut self) {
        if let Some(task) = self.model_task.take() {
            task.abort();
        }
    }

    fn poll_model_catalog(&mut self, live: Option<&Live>, data: &mut Data, open: bool) {
        if !open {
            self.stop_model_catalog();
            let inbox = Shown::quiet(&mut data.settings_reads);
            inbox.model_request = None;
            if inbox.models.as_ref().is_some_and(Result::is_err) {
                inbox.models = None;
            }
            return;
        }
        let stale = self
            .models_asked
            .is_some_and(|asked| asked.elapsed() >= MODELS_FOR);
        if data.settings_reads.model_request.is_some()
            || (data.settings_reads.models.is_some() && !stale)
        {
            return;
        }
        let Some(live) = live else { return };
        let Some(consumer) = live.consumer.get().cloned() else {
            return;
        };
        self.model_serial += 1;
        self.models_asked = Some(Instant::now());
        let id = self.model_serial;
        Shown::quiet(&mut data.settings_reads).model_request = Some(id);
        let out = live.out.clone();
        self.model_task = Some(
            live.runtime
                .spawn(async move {
                    let models = read_model_catalog(&consumer).await.map_err(|error| {
                        alfonso_core::log_line!("settings: {error}");
                    });
                    out.change(move |data| {
                        if data.settings_reads.model_request == Some(id) {
                            take_models(data, models);
                        }
                    });
                })
                .abort_handle(),
        );
    }

    fn select_level(data: &mut Data, demand: &Demand, linked: bool) {
        let state = Shown::peek(&data.settings);
        // AI Model Routing's own page checks its save against these reads.
        let routing_page = Shown::peek(&data.routing_page).settings_needed();
        let cold = state.credential_keys.list().is_none();
        Shown::apply(&mut data.settings_reads, |inbox| {
            let level = &mut inbox.levels;
            // Only the owner can keep a review open: the window showing its
            // draft, or for Budgets' draft, showing Budgets or holding its
            // dialog. Losing the ability to act also ends an unsent review.
            // A sample scene has no daemon connection. Keep its example
            // review visible even though the window can't send changes.
            let left = level.review.unsent().filter(|plan| {
                !demand.windows.iter().any(|window| {
                    window.window == plan.owner
                        && (window.key.as_ref() == Some(&plan.key)
                            || window.budgets_key.as_ref() == Some(&plan.key)
                            || window.key.as_ref().is_some_and(|key| {
                                level.review.page_claim(state, key).as_ref() == Some(&plan.key)
                            }))
                        && !(linked && window.looks_only)
                })
            });
            let cancelled = match left.cloned() {
                Some(plan) => level.review.cancel(&plan),
                None => false,
            };
            // A comparison closes, too, once its window no longer shows the
            // draft it compares; the draft keeps waiting for the next one.
            let shows = |id: &review::CompareId| {
                demand.windows.iter().any(|window| {
                    window.window == id.owner
                        && window.key.as_ref() == Some(&id.key)
                        && !(linked && window.looks_only)
                })
            };
            let unseen: Vec<_> = level.review.comparisons().filter(|id| !shows(id)).collect();
            let mut closed = false;
            for id in unseen {
                closed |= level.review.close_comparison(&id);
            }
            let cancelled = cancelled || closed;
            let mut keys = demand.keys();
            if let Some(key) = routing_page {
                keys.entry(key).or_insert(None);
            }
            let personal: Vec<_> = keys
                .keys()
                .filter_map(|key| {
                    let Level::Project(id) = &key.level else {
                        return None;
                    };
                    if key.part != DraftPart::Module
                        || !state
                            .schemas
                            .get(&key.module_id)
                            .and_then(|schema| schema.as_ref().ok())
                            .is_some_and(|schema| editing::personal::overlaps_marked(schema, ""))
                    {
                        return None;
                    }
                    Some(DraftKey::personal_project(&key.module_id, id))
                })
                .collect();
            keys.extend(personal.into_iter().map(|key| (key, None)));
            for key in demand.level_keys() {
                keys.entry(key.clone()).or_insert(None);
            }
            let arrived: Vec<DraftKey> = keys
                .keys()
                .filter(|key| !level.shown.contains_key(*key))
                .cloned()
                .collect();
            let changed = level.shown != keys;
            if changed {
                for key in &arrived {
                    level.due.insert(key.clone());
                    if matches!(key.level, Level::Workspace(_)) {
                        level.registry.due = true;
                        level.registry.retried_anchor = false;
                    }
                }
                level.shown = keys;
            }
            let level_menu = demand.windows.iter().any(|window| window.level_menu);
            if level_menu
                && !level.level_menu
                && (level.registry.list.is_none()
                    || (level.registry.failed && !level.personal_projects.is_empty()))
            {
                level.registry.due = true;
                level.registry.failed &= level.registry.list.is_some();
            }
            // Read once when a refused project first needs a name: a later
            // poll that still lacks it doesn't read again.
            let unnamed = demand.windows.iter().any(|window| window.unnamed_projects);
            if unnamed && !level.unnamed_projects {
                level.registry.due = true;
            }
            level.unnamed_projects = unnamed;
            // Each module a search asks for is read once while any window
            // searches, whatever is typed meanwhile, unless its settings at
            // that scope are held already; a read that fails isn't asked
            // again until the searches end.
            let mut searched_changed = false;
            if demand.windows.iter().any(|window| window.searching) {
                for key in demand.windows.iter().flat_map(|window| &window.searched) {
                    if level.searched.insert(key.clone()) && level.reads.shown(state, key).is_none()
                    {
                        level.due.insert(key.clone());
                        searched_changed = true;
                    }
                }
            } else if !level.searched.is_empty() {
                level.searched.clear();
            }
            let menu_changed = level.level_menu != level_menu;
            level.level_menu = level_menu;
            let opened_from = demand
                .windows
                .iter()
                .find_map(|window| window.opened_from.clone());
            level.opened_from = opened_from;
            let key_rows: BTreeSet<String> = demand
                .windows
                .iter()
                .filter_map(|window| window.key_row.clone())
                .collect();
            if changed || level.key_rows != key_rows {
                level.vault_due |= !key_rows.is_empty();
                level.key_rows = key_rows;
            }
            // Windows share one list. Opening another Budgets tab must not
            // request it again while the first read is in progress.
            let budgets = demand.windows.iter().any(|window| window.budgets);
            if budgets && !level.budgets && cold {
                level.vault_due = true;
            }
            level.budgets = budgets;
            cancelled || changed || menu_changed || searched_changed
        });
    }

    /// Has the descriptions that couldn't be read asked for again whose module
    /// a window shows: at once as its page comes into sight or the module
    /// starts, and after a pause while the page stays. Returns how long the
    /// next one still waits.
    fn retry_schemas(data: &mut Data, now: Instant) -> Option<Duration> {
        let level = &mut Shown::quiet(&mut data.settings_reads).levels;
        let state = Shown::peek(&data.settings);
        let shown = level.shown.keys().map(|key| &key.module_id).collect();
        let failed = |module: &String| {
            matches!(state.schemas.get(module), Some(Err(_)))
                && !level.schemas_reading.contains(module)
        };
        let names = Shown::peek(&data.module_names);
        let runs = |module: &String| names.runs(module).unwrap_or(true);
        let (due, wait) = level.schema_retries.poll(&shown, failed, runs, now);
        for module in due {
            level.schemas_requested.remove(&module);
        }
        wait
    }

    fn poll_levels(&mut self, live: Option<&Live>, data: &mut Data, shown: bool) {
        let level = &mut Shown::quiet(&mut data.settings_reads).levels;
        // When Subconscious reports `stamped: true`, an Everywhere plan
        // can list effects for each registered project. Read the registry
        // once before review so we can check those project identities.
        let state = Shown::peek(&data.settings);
        let everywhere_edits = level
            .shown
            .keys()
            .any(|key| everywhere_edits(state, Some(key)))
            || stamped(state) && Shown::peek(&data.routing_page).has_edits();
        let personal_projects: BTreeSet<_> = level
            .shown
            .keys()
            .filter(|key| {
                matches!(key.level, Level::Project(_))
                    && state
                        .schemas
                        .get(&key.module_id)
                        .and_then(|schema| schema.as_ref().ok())
                        .is_some_and(|schema| editing::personal::overlaps_marked(schema, ""))
            })
            .cloned()
            .collect();
        if !personal_projects.is_subset(&level.personal_projects)
            && (level.registry.list.is_none() || level.registry.failed)
        {
            level.registry.personal_due = true;
        }
        level.personal_projects = personal_projects;
        if everywhere_edits
            && level.registry.list.is_none()
            && !level.registry.failed
            && !level.registry.reading
        {
            level.registry.due = true;
        }
        let wanted = level.level_menu
            || level.unnamed_projects
            || everywhere_edits
            || !level.personal_projects.is_empty()
            || level
                .shown
                .keys()
                .any(|key| matches!(key.level, Level::Workspace(_)));
        if (level.registry.due && wanted
            || level.registry.personal_due && !level.personal_projects.is_empty())
            && !level.registry.reading
        {
            level.registry.due = false;
            level.registry.personal_due = false;
            level.registry.reading = true;
            level.registry.attempt += 1;
            self.registry_attempt = level.registry.attempt;
            level.reads.registry_asked();
            self.send(live, Request::Registry);
        }
        if shown && level.vault_due && !level.vault_reading {
            level.vault_due = false;
            level.vault_reading = true;
            self.send(live, Request::Connectors);
        }

        let keys: Vec<_> = level
            .shown
            .keys()
            .chain(&level.due)
            .filter(|key| level.due.contains(*key) && !level.reading.contains(*key))
            .cloned()
            .collect();
        for key in keys {
            let mut read = None;
            Shown::apply(&mut data.settings_reads, |inbox| {
                let level = &mut inbox.levels;
                if level.slots_used() >= rules::PAGE_READ_LIMIT || !level.due.contains(&key) {
                    return false;
                }
                let projects = level
                    .registry
                    .list
                    .as_ref()
                    .and_then(|list| list.projects.as_deref())
                    .unwrap_or_default();
                // A level in sight reads through the project its window was
                // opened from; any other through the first window's.
                let opened_from = level
                    .shown
                    .get(&key)
                    .cloned()
                    .flatten()
                    .or_else(|| level.opened_from.clone());
                read = level.reads.begin(
                    key.clone(),
                    opened_from.as_deref(),
                    projects,
                    level.registry.serial,
                );
                if read.is_some() {
                    level.due.remove(&key);
                    level.reading.insert(key.clone());
                } else {
                    // A workspace without a project to read through must not keep the watch closed.
                    level.without_watch.remove(&key);
                }
                read.is_some()
            });
            if let Some(read) = read {
                self.send(live, Request::Shows(read));
            }
        }

        let level = &mut Shown::quiet(&mut data.settings_reads).levels;
        let state = Shown::peek(&data.settings);
        let listed = state.modules.as_ref().and_then(|list| list.as_ref().ok());
        for module in level.shown.keys().map(|key| &key.module_id).chain(
            listed
                .into_iter()
                .flat_map(|list| list.modules.iter().map(|row| &row.module_id)),
        ) {
            if level.slots_used() >= rules::PAGE_READ_LIMIT {
                break;
            }
            if !level.schemas_reading.contains(module)
                && level.schemas_requested.insert(module.clone())
            {
                level.schemas_reading.insert(module.clone());
                let runs = Shown::peek(&data.module_names).runs(module);
                level.schema_retries.asked(module, runs.unwrap_or(true));
                self.send(live, Request::Schema(module.clone()));
            }
        }
    }

    fn warm(&mut self, live: Option<&Live>, now: Instant) -> Option<Duration> {
        if matches!(self.warmup, Warmup::WaitingForLink) {
            self.warmup = Warmup::WaitUntil(now + rules::WARM_AFTER);
        }
        if let Warmup::WaitUntil(at) = self.warmup {
            if at > now {
                return Some(at - now);
            }
            self.warmup = Warmup::Started;
            self.send(live, Request::Modules);
        }
        None
    }

    /// Share the initial description with Settings, then keep disk space and
    /// confirmation setup current even while Settings is closed.
    fn follow_disk(&mut self, live: &Live) {
        if self.disk_task.is_some() {
            return;
        }
        let Some(consumer) = live.consumer.get().cloned() else {
            return;
        };
        let description = self.description.clone();
        let describe_again = self.describe_again.clone();
        let transport = self.transport;
        let out = live.out.clone();
        self.disk_task = Some(
            live.runtime
                .spawn(async move {
                    let epoch = consumer.current_epoch();
                    let mut first = true;
                    loop {
                        let answer = if first {
                            first = false;
                            description
                                .get_or_try_init(|| rules::describe_typed(&consumer))
                                .await
                                .map(|d| {
                                    (
                                        d.disk.clone(),
                                        d.operator_prompt.clone(),
                                        d.operator_prompt_setup,
                                    )
                                })
                        } else {
                            rules::describe_typed(&consumer)
                                .await
                                .map(|d| (d.disk, d.operator_prompt, d.operator_prompt_setup))
                        };
                        if consumer.current_epoch() != epoch {
                            return;
                        }
                        match answer {
                            Ok((disk, prompt, operator_prompt_setup)) => {
                                if !out.change(move |data| {
                                    if data.settings_reads.transport == transport {
                                        take_news(data, rules::News::Disk(disk));
                                        take_operator_prompt_offer(
                                            data,
                                            prompt,
                                            operator_prompt_setup,
                                        );
                                    }
                                }) {
                                    return;
                                }
                            }
                            Err(why) => {
                                alfonso_core::log_line!("computer information: {why}");
                                // An unreadable answer can't vouch for the previous advice.
                                // In particular, the typed reader requires a message even
                                // from a state it doesn't recognise.
                                if why.not_sent_cause()
                                    == Some(subc_client_rs::NotSentCause::InvalidResponse)
                                    && !out.change(move |data| {
                                        if data.settings_reads.transport == transport {
                                            take_operator_prompt(data, None);
                                        }
                                    })
                                {
                                    return;
                                }
                            }
                        }
                        tokio::select! {
                            () = tokio::time::sleep(Duration::from_secs(60)) => {},
                            () = describe_again.notified() => {},
                        }
                    }
                })
                .abort_handle(),
        );
    }

    fn send(&mut self, live: Option<&Live>, request: Request) {
        #[cfg(test)]
        if let Some(calls) = &mut self.calls {
            calls.push(request);
            return;
        }
        if let Request::Close = request {
            if let Some(watch) = self.watch.take() {
                watch.abort();
            }
            return;
        }
        let Some(live) = live else {
            return;
        };
        let Some(consumer) = live.consumer.get().cloned() else {
            return;
        };
        let out = live.out.clone();
        match request {
            Request::RefreshOperatorPrompt => {
                if self.disk_task.is_some() {
                    self.describe_again.notify_one();
                } else {
                    self.follow_disk(live);
                }
            }
            request @ (Request::Watch | Request::Modules) => {
                self.follow_disk(live);
                let watch = request == Request::Watch;
                let transport = self.transport;
                let generation = self.watch_generation;
                let description = self.description.clone();
                let task = live.runtime.spawn(async move {
                    let publish = |news| {
                        out.change(move |data| {
                            if data.settings_reads.transport == transport {
                                if watch {
                                    take_watch_news(data, generation, news);
                                } else {
                                    take_news(data, news);
                                }
                            }
                        })
                    };
                    let epoch = consumer.current_epoch();
                    let described = match description
                        .get_or_try_init(|| rules::describe(&consumer))
                        .await
                    {
                        Ok(described) => described,
                        Err(why) => {
                            if transport == Transport::Restored(epoch)
                                && consumer.current_epoch() == epoch
                            {
                                out.change(move |data| {
                                    if data.settings_reads.transport == transport
                                        && data.sign_ins_transport_epoch == Some(epoch)
                                    {
                                        data.approval_keys.shared_description_answered(epoch, None);
                                    }
                                });
                            }
                            publish(rules::News::Failed(why));
                            return;
                        }
                    };
                    // A description returned after reconnect cannot describe the new link.
                    if transport == Transport::Restored(epoch) && consumer.current_epoch() == epoch
                    {
                        let machine = described.machine_id.clone();
                        out.change(move |data| {
                            if data.settings_reads.transport == transport
                                && data.sign_ins_transport_epoch == Some(epoch)
                            {
                                data.approval_keys
                                    .shared_description_answered(epoch, machine);
                            }
                        });
                    }
                    if !publish(rules::News::HubCommands(described.hub_commands)) {
                        return;
                    }
                    let Some(projects) = described.projects else {
                        publish(rules::News::NotServed);
                        return;
                    };
                    if watch {
                        alfonso_core::log_line!("settings: following the list of modules");
                        rules::follow_with_end(&consumer, projects, publish, || {
                            out.change(move |data| {
                                if data.settings_reads.transport == transport {
                                    take_watch_end(data, generation);
                                }
                            })
                        })
                        .await;
                    } else {
                        match rules::read_modules(&consumer).await {
                            Ok(list) => {
                                out.change(move |data| {
                                    if data.settings_reads.transport == transport {
                                        take_modules(data, list);
                                    }
                                });
                            }
                            Err(why) => {
                                publish(rules::News::Failed(why));
                            }
                        }
                    }
                });
                if watch {
                    self.watch = Some(task.abort_handle());
                }
            }
            Request::Shows(read) => {
                let transport = self.transport;
                live.runtime.spawn(async move {
                    let (shown, above) = tokio::join!(
                        read_show(&consumer, &read, levels::Half::Shown),
                        read_show(&consumer, &read, levels::Half::Above),
                    );
                    out.change(move |data| {
                        if data.settings_reads.transport == transport {
                            take_shows(data, &read, shown, above);
                        }
                    });
                });
            }
            Request::Schema(module) => {
                let transport = self.transport;
                live.runtime.spawn(async move {
                    let reply = consumer
                        .config_schema(module.clone())
                        .await
                        .map_err(|error| {
                            alfonso_core::wire::settings::schema_failure(&module, &error)
                        })
                        .and_then(|reply| schema_of(reply).map_err(unreadable));
                    out.change(move |data| {
                        if data.settings_reads.transport == transport {
                            take_schema(data, module, reply);
                        }
                    });
                });
            }
            Request::Registry => {
                let transport = self.transport;
                let attempt = self.registry_attempt;
                live.runtime.spawn(async move {
                    let reply = projects::enumerate()
                        .call(&consumer)
                        .await
                        .map_err(settings_read_failed)
                        .and_then(|body| projects::listing(&body).map_err(unreadable))
                        .ok();
                    out.change(move |data| {
                        if data.settings_reads.transport == transport {
                            take_current_registry(data, attempt, reply);
                        }
                    });
                });
            }
            Request::Connectors => {
                let transport = self.transport;
                live.runtime.spawn(async move {
                    let (target, identity, body) =
                        wire::request(Op::ConnectorsList, &serde_json::json!({}));
                    let reply = wire::call(&consumer, target, identity, body, wire::call_options())
                        .await
                        .map_err(settings_read_failed)
                        .and_then(|body| decode_list(&body).map_err(vault_unreadable))
                        .map_err(|_| ());
                    out.change(move |data| {
                        if data.settings_reads.transport == transport {
                            take_connectors(data, reply);
                        }
                    });
                });
            }
            Request::LevelPlan { id, bases, edits } => {
                live.runtime.spawn(async move {
                    let answer = plan_answer(consumer.config_plan(Some(bases), Some(edits)).await);
                    out.change(move |data| take_level_plan(data, &id, answer));
                });
            }
            Request::Discard(target) => {
                let Ok(digest) = digest(&target) else { return };
                // Pending plans expire, so there is nothing to retry.
                live.runtime.spawn(async move {
                    if let Err(error) = consumer.config_plan_discard(digest).await {
                        alfonso_core::log_line!("settings: discarding a plan failed: {error}");
                    }
                });
            }
            Request::LevelApply { id, operation } => {
                let Ok(digest) = digest(&operation.target) else {
                    return;
                };
                live.runtime.spawn(async move {
                    let answer = apply_answer(consumer.config_apply(digest).await);
                    out.change(move |data| take_level_apply(data, &id, answer));
                });
            }
            Request::AccountChoices(call) => {
                live.runtime.spawn(async move {
                    let reply = call.read(&consumer).await;
                    out.change(move |data| accounts::take(data, &call, reply));
                });
            }
            Request::ModelOffers { attempt, runner } => {
                let task = live.runtime.spawn(async move {
                    let settled =
                        alfonso_core::panes::settings::models::read_runner(&consumer, runner).await;
                    out.change(move |data| take_model_offers(data, attempt, runner, settled));
                });
                self.offers.running(attempt, task.abort_handle());
            }
            Request::ModelNames(ids) => {
                // Never stopped: the app's names cache waits for this
                // batch's answer, or its failure, before it asks again.
                live.runtime.spawn(async move {
                    let reply = alfonso_core::wire::model_names::read(&consumer, &ids).await;
                    out.change(move |data| take_model_names(data, reply));
                });
            }
            Request::Close => unreachable!(),
        }
    }
}

async fn read_show(
    consumer: &SubcConsumer,
    read: &levels::Read,
    half: levels::Half,
) -> Option<Show> {
    let target = read.target(half);
    let through = match target.through {
        None => None,
        Some("fleet") => Some(ConfigThrough::Fleet),
        Some("user") => Some(ConfigThrough::User),
        Some("workspace") => Some(ConfigThrough::Workspace),
        Some(_) => unreachable!("a level read only uses its defined cutoffs"),
    };
    consumer
        .config_show(
            read.key().module_id.clone(),
            target.project_id.clone(),
            through,
        )
        .await
        .map_err(settings_read_failed)
        .and_then(|reply| show_of(reply).map_err(unreadable))
        .ok()
}

fn settings_read_failed(error: CallError) -> String {
    alfonso_core::log_line!("settings: {error}");
    rules::UNREADABLE.into()
}

fn unreadable(error: serde_json::Error) -> String {
    alfonso_core::log_line!("settings: an unreadable reply: {error}");
    rules::UNREADABLE.into()
}

/// The vault's key list as the shared connectors decoder refuses it: a
/// refusal, an unreadable reply or every row unreadable. Only its kind is
/// logged, never the vault's message.
fn vault_unreadable(error: alfonso_core::wire::connectors::ReplyError) -> String {
    alfonso_core::log_line!("settings: the vault's key list couldn't be read: {error:?}");
    rules::UNREADABLE.into()
}

fn base_changed(error: &CallError) -> bool {
    matches!(error, CallError::Module(refusal) if refusal.code == "config_changed_since_review")
}

/// What the typed `config.plan` call's result means for the review. Tests
/// play recorded replies back through it, so they are read exactly as a
/// live reply is.
pub(crate) fn plan_answer(reply: Result<ConfigPlanView, CallError>) -> review::PlanAnswer {
    match reply {
        Ok(reply) => match plan_of(reply) {
            Ok(plan) => review::PlanAnswer::Plan(plan),
            Err(error) => review::PlanAnswer::Refused(unreadable(error)),
        },
        Err(error) if base_changed(&error) => review::PlanAnswer::BaseChanged,
        Err(error) => review::PlanAnswer::Refused(said(&error)),
    }
}

/// What the typed `config.apply` call's result means for the sent
/// approval; tests play recorded results back through it too.
pub(crate) fn apply_answer<T>(reply: Result<T, CallError>) -> review::ApplyAnswer {
    match reply {
        Ok(_) => review::ApplyAnswer::Applied,
        Err(CallError::Module(body)) if body.code == "plan_stale" => {
            review::ApplyAnswer::SharedRecordChanged
        }
        Err(error) if base_changed(&error) => review::ApplyAnswer::BaseChanged,
        // An answer that came but couldn't be read reaches the app as
        // `NotSent`, though the plan may have been applied.
        Err(error) if alfonso_core::wire::maybe_sent(&error) => {
            settings_read_failed(error);
            review::ApplyAnswer::Lost
        }
        Err(error @ CallError::Module(_)) if alfonso_core::panes::spending::declined(&error) => {
            review::ApplyAnswer::Declined(said(&error))
        }
        Err(error) => review::ApplyAnswer::Refused(said(&error)),
    }
}

pub(crate) fn take_shows(
    data: &mut Data,
    read: &levels::Read,
    shown: Option<Show>,
    above: Option<Show>,
) {
    let key = read.key();
    Shown::apply(&mut data.settings_reads, |inbox| {
        let level = &mut inbox.levels;
        if !level.reads.latest(read) || !level.reading.remove(key) {
            return false;
        }
        if !level.due.contains(key) {
            level.without_watch.remove(key);
        }
        let mut read_changed = false;
        let mut set_aside = false;
        // An answer older than the settings held is never taken, but once
        // both halves have answered it ends the read all the same: the
        // Settings page and the bar of unsaved changes under it say so,
        // though neither answer changed what is held.
        let status_before = level.reads.status(key);
        Shown::apply(&mut data.settings, |state| {
            let same_pair = state.show_pairs.get(key).is_some_and(|pair| {
                Some(&pair.shown) == shown.as_ref() && Some(&pair.above) == above.as_ref()
            });
            let before = (!same_pair).then(|| state.drafts.get(key).cloned());
            read_changed |= level.reads.receive(state, read, levels::Half::Shown, shown);
            read_changed |= level.reads.receive(state, read, levels::Half::Above, above);
            if before.is_some_and(|before| before.as_ref() != state.drafts.get(key)) {
                level.review.draft_refreshed(key);
            }
            let ready = level.reads.status(key) == levels::Status::Ready;
            // A review this answer no longer supports is set aside at once,
            // before anything can approve it.
            set_aside = level.review.read_answered(state, &level.reads, read);
            let released = level.review.after_read(state, &level.reads, key);
            if released && !level.review.locked(key) {
                level.recovering.remove(key);
            }
            read_changed |= released;
            (read_changed && ready && !same_pair) || released
        });
        read_changed |= set_aside || level.reads.status(key) != status_before;
        if level.reads.status(key) == levels::Status::WorkspaceMismatch {
            level.due.insert(key.clone());
            // Ask the registry again when the project we read through reports
            // a different workspace. If that still fails, wait for a new visit or link.
            if level.shown.contains_key(key) && !level.registry.retried_anchor {
                level.registry.retried_anchor = true;
                level.registry.due = true;
            }
        }
        read_changed
    });
}

pub(crate) fn take_schema(data: &mut Data, module: String, reply: Result<Schema, String>) {
    let level = &mut Shown::quiet(&mut data.settings_reads).levels;
    level.schemas_reading.remove(&module);
    let reply = reply.and_then(|schema| {
        if schema.module_id == module {
            Ok(schema)
        } else {
            alfonso_core::log_line!(
                "settings: the schema for {module} named {}",
                schema.module_id
            );
            Err(rules::UNREADABLE.into())
        }
    });
    level.schema_retries.answered(&module, reply.is_ok());
    Shown::apply(&mut data.settings, |state| {
        if let (Some(Ok(previous)), Ok(next)) = (state.schemas.get(&module), &reply)
            && previous.schema_digest != next.schema_digest
        {
            level.reads.personal_schema_changed(&module);
            level.review.schema_replaced(state, previous, next);
        }
        let (changed, old) =
            alfonso_core::panes::settings::state::replace_schema(state, module, reply);
        if let Some(old) = old {
            level
                .replaced_schemas
                .entry(old.module_id.clone())
                .or_default()
                .push(old);
        }
        changed
    });
}

pub(crate) fn replaced_schemas(data: &mut Data) -> BTreeMap<String, Vec<Schema>> {
    std::mem::take(
        &mut Shown::quiet(&mut data.settings_reads)
            .levels
            .replaced_schemas,
    )
}

pub(crate) fn take_registry(data: &mut Data, reply: Option<Listing>) {
    receive_registry(data, reply, true);
}

fn receive_registry(data: &mut Data, reply: Option<Listing>, after_watch_loss: bool) {
    Shown::apply(&mut data.settings_reads, |inbox| {
        let registry = &mut inbox.levels.registry;
        registry.reading = false;
        let failed = reply.is_none();
        let mut changed = registry.failed != failed;
        registry.failed = failed;
        if failed {
            inbox.levels.reads.registry_failed();
        }
        if let Some(listing) = reply {
            registry.serial += 1;
            let projects = listing.projects.as_deref().unwrap_or_default();
            inbox.levels.reads.listed(projects, registry.serial);
            if registry.list.as_ref() != Some(&listing) {
                registry.list = Some(listing);
                changed = true;
            }
        }
        let current = registry
            .list
            .as_ref()
            .filter(|list| !failed && list.projects.is_some());
        if after_watch_loss {
            changed |= inbox.levels.reads.personal_registry(current);
        }
        // A listing that disagrees with what a review was checked against
        // sets it aside now, before a later listing could agree again.
        let level = &mut inbox.levels;
        changed | recheck_personal(&mut data.settings, level)
    });
}

fn take_current_registry(data: &mut Data, attempt: u64, reply: Option<Listing>) {
    let registry = &data.settings_reads.levels.registry;
    if registry.reading && registry.attempt == attempt {
        // A pending directory read can still answer the scope picker or a
        // workspace read. Personal project settings need a directory read
        // started after the settings watch stopped.
        let after_watch_loss = attempt > registry.before_watch_loss;
        receive_registry(data, reply, after_watch_loss);
    }
}

fn recheck_personal(state: &mut Shown<SettingsState>, level: &mut LevelInbox) -> bool {
    Shown::apply(state, |state| level.reads.recheck_personal(state));
    level.review.revalidate(Shown::peek(state), &level.reads)
}

/// Whether the page shows an Everywhere draft with edits on an install that
/// carries Subconscious's release stamp, whose plan can name the projects
/// it changes.
fn everywhere_edits(state: &SettingsState, shown: Option<&DraftKey>) -> bool {
    shown.is_some_and(|key| {
        key.level == Level::User
            && key.part == DraftPart::Module
            && state
                .drafts
                .get(key)
                .is_some_and(|draft| !draft.held().is_empty())
    }) && stamped(state)
}

fn stamped(state: &SettingsState) -> bool {
    state
        .modules
        .as_ref()
        .is_some_and(|modules| modules.as_ref().is_ok_and(|modules| modules.stamped))
}

pub(crate) fn take_connectors(data: &mut Data, reply: Result<Vec<Connector>, ()>) {
    let level = &mut Shown::quiet(&mut data.settings_reads).levels;
    level.vault_reading = false;
    if level.vault_reply.as_ref() != Some(&reply) {
        data.settings.credential_keys.receive(reply.clone());
        level.vault_reply = Some(reply);
    }
}

pub(crate) fn take_level_plan(data: &mut Data, id: &review::PlanId, answer: review::PlanAnswer) {
    let state = Shown::peek(&data.settings);
    Shown::apply(&mut data.settings_reads, |inbox| {
        let level = &mut inbox.levels;
        // The fresh plan of an Apply press under way changes neither
        // whether a review may begin nor what its card shows, but its
        // answer must reach the poll of the window that pressed, which
        // checks it and sends the apply.
        let before = (
            level
                .review
                .available(state, &level.reads, &id.key, id.owner),
            level.review.chain_answered(),
        );
        if let Some(refresh) = level.review.receive_plan(state, &level.reads, id, answer) {
            level.refresh(refresh);
            true
        } else {
            before
                != (
                    level
                        .review
                        .available(state, &level.reads, &id.key, id.owner),
                    level.review.chain_answered(),
                )
        }
    });
}

pub(crate) fn take_level_apply(data: &mut Data, id: &review::ApplyId, answer: review::ApplyAnswer) {
    // A save of Budgets' draft, in any window, changes the rules a media
    // check showed.
    if matches!(answer, review::ApplyAnswer::Applied)
        && data.settings_reads.levels.applying.as_ref() == Some(id)
        && *id.key() == alfonso_core::panes::spending::settings::key()
    {
        super::spending_reads::media_check::applied(data);
    }
    Shown::apply(&mut data.settings_reads, |inbox| {
        let level = &mut inbox.levels;
        if level.applying.as_ref() != Some(id) {
            return false;
        }
        level.applying = None;
        let lost = matches!(answer, review::ApplyAnswer::Lost);
        let user_document_may_have_changed = id.key().level == Level::User
            && (lost || matches!(answer, review::ApplyAnswer::Applied));
        if lost {
            level.recovering.insert(id.key().clone());
        }
        Shown::apply(&mut data.settings, |state| {
            let had_draft = state.drafts.contains_key(id.key());
            if let Some(refresh) = level.review.receive_apply(state, &level.reads, id, answer) {
                if user_document_may_have_changed {
                    level.user_document_changed(state, &id.key().module_id);
                }
                level.refresh(refresh);
            }
            had_draft != state.drafts.contains_key(id.key())
        });
        true
    });
}

pub(crate) fn take_operator_prompt(data: &mut Data, prompt: Option<rules::OperatorPrompt>) {
    take_operator_prompt_offer(data, prompt, false);
}

pub(crate) fn take_operator_prompt_offer(
    data: &mut Data,
    prompt: Option<rules::OperatorPrompt>,
    operator_prompt_setup: bool,
) {
    Shown::apply(&mut data.settings_reads, |inbox| {
        if inbox.operator_prompt == prompt && inbox.operator_prompt_setup == operator_prompt_setup {
            return false;
        }
        inbox.operator_prompt = prompt;
        inbox.operator_prompt_setup = operator_prompt_setup;
        true
    });
}

pub(crate) fn take_news(data: &mut Data, news: rules::News) {
    match news {
        rules::News::Disk(reading) => {
            if data.disk_reading() != reading.as_ref() {
                *data.disk = reading;
            }
        }
        rules::News::HubCommands(listed) => {
            if *data.hub_commands != Some(listed) {
                *data.hub_commands = Some(listed);
            }
        }
        rules::News::NotServed => {
            alfonso_core::log_line!("settings: this Subconscious doesn't serve them");
            Shown::apply(&mut data.settings, |state| {
                alfonso_core::panes::settings::state::watch_failed(state, rules::NOT_SERVED.into())
            });
        }
        rules::News::Failed(why) => {
            alfonso_core::log_line!("settings: the list of modules failed: {why}");
            Shown::apply(&mut data.settings, |state| {
                alfonso_core::panes::settings::state::watch_failed(state, why)
            });
        }
        rules::News::Event(event) => match watch_of(*event) {
            Ok(Some(event)) => {
                if let WatchEvent::Resync(list) = &event {
                    alfonso_core::log_line!("settings: {} modules", list.modules.len());
                }
                take_watch(data, event);
            }
            Ok(None) => {}
            Err(error) => alfonso_core::log_line!("settings: an unreadable watch event: {error}"),
        },
    }
}

/// Marks that what the app last read of the Credential Vault's settings may
/// no longer hold ([`Inbox::vault_settings`]).
fn vault_settings_moved(data: &mut Data) {
    Shown::quiet(&mut data.settings_reads).vault_settings += 1;
}

/// The count a read of the Credential Vault's settings is proven under: it
/// holds while this count stays the same.
pub(crate) fn vault_settings_seen(data: &Data) -> u64 {
    Shown::peek(&data.settings_reads).vault_settings
}

fn take_watch_news(data: &mut Data, generation: u64, news: rules::News) {
    if data.settings_reads.watch_generation != generation {
        return;
    }
    if matches!(news, rules::News::Failed(_) | rules::News::NotServed) {
        lose_watch(data);
    }
    take_news(data, news);
}

fn take_watch_end(data: &mut Data, generation: u64) {
    if data.settings_reads.watch_generation == generation {
        lose_watch(data);
    }
}

fn lose_watch(data: &mut Data) {
    Shown::apply(&mut data.settings_reads, |inbox| {
        let level = &mut inbox.levels;
        let changed = level.reads.personal_watch(false);
        if !inbox.watch_outage || changed {
            level.registry.before_watch_loss = level.registry.attempt;
            level.registry.personal_due = true;
        }
        inbox.watch_outage = true;
        changed
            | level
                .review
                .revalidate(Shown::peek(&data.settings), &level.reads)
    });
}

/// The answer to the model list's read. A list read before stays when a
/// later read fails: it is only a while old, and it still names models.
fn take_models(data: &mut Data, models: Result<Vec<ModelEntry>, ()>) {
    data.settings_reads.model_request = None;
    if models.is_ok() || !matches!(data.settings_reads.models, Some(Ok(_))) {
        data.settings_reads.models = Some(models);
    }
}

pub(crate) fn take_modules(data: &mut Data, list: Modules) {
    if !data.settings_reads.watch_resynced {
        Shown::apply(&mut data.settings, |state| {
            alfonso_core::panes::settings::state::take_watch(state, WatchEvent::Resync(list))
        });
    }
}

pub(crate) fn take_watch(data: &mut Data, event: WatchEvent) {
    // A change to the Credential Vault's settings, or a resync that may
    // hide one, makes its `secrets_sync` as last read unproven.
    let vault = match &event {
        WatchEvent::Change { module_id, .. } => {
            module_id == alfonso_core::sign_ins::secrets::VAULT_MODULE
        }
        WatchEvent::Resync(_) => true,
    };
    if vault {
        vault_settings_moved(data);
    }
    data.approval_keys.shared_reviews.notice(&event);
    shared::delivery::notice(data, &event);
    let changed = match &event {
        WatchEvent::Change { module_id, .. } => Some(module_id.as_str()),
        WatchEvent::Resync(_) => None,
    };
    super::routing_page::settings_changed(data, changed);
    let inbox = Shown::quiet(&mut data.settings_reads);
    match &event {
        WatchEvent::Change { module_id, .. } => {
            // Every level of the module in sight in some window, and every
            // draft of it.
            let shown = &inbox.levels.shown;
            let mut due = levels::refresh_keys(Shown::peek(&data.settings), module_id, None);
            due.extend(
                shown
                    .keys()
                    .filter(|key| key.module_id == *module_id)
                    .cloned(),
            );
            inbox.levels.due.extend(due);
            inbox.levels.schemas_requested.remove(module_id);
        }
        WatchEvent::Resync(_) => {
            let state = Shown::peek(&data.settings);
            inbox.levels.due.extend(
                inbox
                    .levels
                    .shown
                    .keys()
                    .chain(state.drafts.keys())
                    .cloned(),
            );
            inbox.levels.schemas_requested.clear();
        }
    }
    let snapshot = matches!(event, WatchEvent::Resync(_));
    if snapshot {
        inbox.watch_resynced = true;
        inbox.watch_outage = false;
    }
    Shown::apply(&mut data.settings, |state| {
        if !alfonso_core::panes::settings::state::take_watch(state, event) {
            return false;
        }
        inbox.levels.reads.personal_watch_changed(state);
        true
    });
    // A watch that no longer supports a review (another generation or
    // schema, or a project placed where the registry doesn't place it)
    // sets it aside now, before a later event could put things back.
    Shown::apply(&mut data.settings_reads, |inbox| {
        let level = &mut inbox.levels;
        if snapshot && level.registry.failed && !level.personal_projects.is_empty() {
            level.registry.personal_due = true;
        }
        (snapshot && level.reads.personal_watch(true)) | recheck_personal(&mut data.settings, level)
    });
    // The Safety level page and the Settings protection page read again after
    // any settings change.
    super::settings_safety::read_again(data);
    super::settings_approval::read_again(data);
}

#[cfg(tests_in = "settings_reads")]
#[cfg(test)]
mod tests {
    use super::*;
    use alfonso_core::panes::settings::words;
    use alfonso_core::wire::Link;
    use alfonso_core::wire::settings::{
        EditAction, PlanView, decode_modules, decode_plan, decode_schema,
    };
    use levels::{Half, ShowTarget};
    use serde_json::{Value, json};

    /// An apply with no proof that it stayed here may have been made, so the
    /// review reads the settings again and doesn't offer it as refused.
    #[test]
    fn an_apply_that_may_have_arrived_is_lost_and_one_that_never_left_is_refused() {
        let answer = |error| apply_answer::<()>(Err(error));
        assert!(matches!(
            answer(CallError::NotSent("the answer couldn't be read".into())),
            review::ApplyAnswer::Lost
        ));
        assert!(matches!(
            answer(alfonso_core::wire::no_link()),
            review::ApplyAnswer::Refused(_)
        ));
    }

    fn stamp_sample(name: &str) -> Value {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("fixtures/config-stamp-v1")
            .join(format!("{name}.json"));
        serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
    }

    fn module_refusal(reply: &Value) -> CallError {
        CallError::Module(serde_json::from_value(reply.clone()).unwrap())
    }

    /// Replies recorded from the real stamp/unstamp handlers, played through
    /// the functions that turn a typed call's result into settings-page text.
    #[test]
    fn config_stamp_plan_and_status_replies_read_as_settings_pages_expect() {
        for (name, fields) in [
            ("stamp", 5),
            ("plan-get-stamp", 5),
            ("unstamp", 1),
            ("plan-get-unstamp", 1),
            ("pending-proposal", 2),
        ] {
            let sample = stamp_sample(name);
            let view: ConfigPlanView =
                serde_json::from_value(sample["reply"]["view"].clone()).unwrap();
            match plan_answer(Ok(view)) {
                review::PlanAnswer::Plan(plan) => {
                    assert_eq!(plan.fields.len(), fields, "{name}");
                    assert_eq!(
                        plan.digest,
                        sample["reply"]["view"]["digest"].as_str().unwrap()
                    );
                }
                _ => panic!("{name}: plan reply was not read as a plan"),
            }
        }
        let refused = stamp_sample("stamp-unreadable");
        match plan_answer(Err(module_refusal(&refused["reply"]))) {
            review::PlanAnswer::Refused(words) => {
                assert!(
                    words.contains("configuration input must be a regular non-symlink file"),
                    "{words}"
                );
            }
            _ => panic!("path_invalid refusal was not read as a refusal"),
        }

        for (name, state, pending) in [
            ("status-unstamped", "unstamped", 0),
            ("status-stamped", "stamped", 0),
            ("status-hand-edited", "stamped", 1),
            ("status-after-unstamp", "unstamped", 0),
        ] {
            let sample = stamp_sample(name);
            let status: subc_client_rs::ConfigStatus =
                serde_json::from_value(sample["reply"]["status"].clone()).unwrap();
            assert_eq!(status.state.as_str(), state, "{name}");
            assert_eq!(status.pending_proposals, pending, "{name}");
        }
    }

    #[test]
    fn config_stamp_apply_replies_read_as_applied_or_why_nothing_applied() {
        for name in ["apply-stamp-approved", "apply-unstamp-approved"] {
            let sample = stamp_sample(name);
            let reply = &sample["reply"];
            assert_eq!(reply["op"], "config.apply");
            assert_eq!(reply["restart_required"], false);
            let response = subc_client_rs::ConfigApplyResponse {
                generation: reply["generation"].as_u64().unwrap(),
                restart_required: reply["restart_required"].as_bool().unwrap(),
            };
            assert!(
                matches!(apply_answer(Ok(response)), review::ApplyAnswer::Applied),
                "{name}"
            );
        }
        assert!(matches!(
            apply_answer::<()>(Err(module_refusal(&stamp_sample("apply-stale")["reply"]))),
            review::ApplyAnswer::SharedRecordChanged
        ));
        assert!(matches!(
            apply_answer::<()>(Err(module_refusal(
                &stamp_sample("apply-changed-since-review")["reply"]
            ))),
            review::ApplyAnswer::BaseChanged
        ));
        match apply_answer::<()>(Err(module_refusal(
            &stamp_sample("apply-declined")["reply"],
        ))) {
            review::ApplyAnswer::Declined(words) => {
                assert!(
                    words.contains("approval was declined or unanswered"),
                    "{words}"
                );
            }
            _ => panic!("approval_declined was not read as declined"),
        }
        match apply_answer::<()>(Err(module_refusal(
            &stamp_sample("apply-terminal")["reply"],
        ))) {
            review::ApplyAnswer::Refused(words) => assert_eq!(
                words,
                "There is no way to approve this change right now: neither this computer's prompt nor your phone can take it."
            ),
            _ => panic!("approval_surface_unavailable was not read as refused"),
        }
        match apply_answer::<()>(Err(module_refusal(
            &stamp_sample("apply-non-owner")["reply"],
        ))) {
            review::ApplyAnswer::Refused(words) => assert_eq!(
                words,
                "Only the user that CortexKit runs as can change its settings."
            ),
            _ => panic!("owner_required was not read as refused"),
        }
    }

    fn driver() -> (Driver, Data) {
        (
            Driver {
                calls: Some(Vec::new()),
                now: Some(Instant::now()),
                ..Driver::default()
            },
            Data::new(Link::Connected {
                modules: 1,
                ready: 1,
            }),
        )
    }

    /// The one window these tests show Settings in.
    const HERE: review::Owner = review::Owner(1);

    fn poll(
        driver: &mut Driver,
        data: &mut Data,
        key: Option<&DraftKey>,
        key_row: Option<&str>,
        looks_only: bool,
    ) -> Vec<Request> {
        driver.poll(
            None,
            data,
            Demand::of(vec![WindowDemand {
                window: HERE,
                shown: key.is_some(),
                key: key.cloned(),
                opened_from: Some("B".into()),
                key_row: key_row.map(str::to_owned),
                level_menu: false,
                looks_only,
                model_offers: None,
                model_names: Vec::new(),
                unnamed_projects: false,
                searched: Vec::new(),
                searching: false,
                checking: false,
                budgets: false,
                budgets_key: None,
                level_key: None,
                account_order: None,
            }]),
        );
        calls(driver)
    }

    fn calls(driver: &mut Driver) -> Vec<Request> {
        std::mem::take(driver.calls.as_mut().unwrap())
    }

    fn read_for(calls: &[Request], key: &DraftKey) -> levels::Read {
        calls
            .iter()
            .find_map(|request| match request {
                Request::Shows(read) if read.key() == key => Some(read.clone()),
                _ => None,
            })
            .unwrap_or_else(|| panic!("expected a show pair for {key:?}, got {calls:?}"))
    }

    fn schema() -> Schema {
        decode_schema(br#"{"module_id":"a","schema_digest":"example","schema":{"properties":{"limit":{"type":"integer"}}}}"#).unwrap()
    }

    fn answer_show(read: &levels::Read, half: Half, generation: u64) -> Show {
        let target = read.target(half);
        serde_json::from_value(json!({
            "module_id": read.key().module_id,
            "project_id": target.project_id,
            "through": target.through,
            "base_generation": generation,
            "effective": {"limit": 1},
            "sources": {"/limit": "default"},
            "layers": [],
            "stamped": true
        }))
        .unwrap()
    }

    fn answer_pair(data: &mut Data, read: &levels::Read, generation: u64) {
        take_shows(
            data,
            read,
            Some(answer_show(read, Half::Shown, generation)),
            Some(answer_show(read, Half::Above, generation)),
        );
    }

    fn stage(data: &mut Data, key: &DraftKey, value: u64) {
        assert!(
            data.settings
                .draft_forms(key)
                .unwrap()
                .stage("/limit", EditAction::Set(json!(value)))
        );
    }

    mod personal_proof {
        use super::*;

        /// What was drawn before the settings, the registry, the watch or the
        /// daemon changed, pressed after.
        mod stale_bindings;

        const A: &str = "pj-0123456789abcdef";
        const B: &str = "pj-fedcba9876543210";
        const MODULE: &str = "sample-display-hints";

        fn listing(projects: &[(&str, &str, &str)]) -> Listing {
            let projects: Vec<_> = projects
                .iter()
                .map(|(id, name, workspace)| {
                    json!({
                        "projectId": id, "name": name, "workspaceId": workspace
                    })
                })
                .collect();
            serde_json::from_value(json!({"projects": projects, "workspaces": [
                {"workspaceId": "W", "name": "Studio"}, {"workspaceId": "X", "name": "Other"}
            ]}))
            .unwrap()
        }

        fn both() -> Listing {
            listing(&[(A, "Atlas Web", "W"), (B, "Atlas Web", "W")])
        }

        fn snapshot(watched: &[(&str, &str)]) -> Modules {
            let row = || {
                json!({"module_id": MODULE, "gated": true, "status": "adopted",
                "approved_generation": 1, "active_generation": 1})
            };
            let mut rows = vec![row()];
            rows.extend(watched.iter().map(|(project, workspace)| {
                let mut row = row();
                row["project_id"] = json!(project);
                row["workspace_id"] = json!(workspace);
                row
            }));
            decode_modules(&serde_json::to_vec(&json!({"stamped": true, "modules": rows})).unwrap())
                .unwrap()
        }

        fn key(id: &str) -> DraftKey {
            DraftKey::personal_project(MODULE, id)
        }

        fn path(id: &str) -> String {
            format!("/maintenance/{id}/enabled")
        }

        fn pair(data: &mut Data, id: &str) {
            let key = key(id);
            let read = levels::Reads::default()
                .begin(key.clone(), None, &[], 0)
                .unwrap();
            let saved = json!({"maintenance": {(id): {"enabled": false}}});
            let mut shown = answer_show(&read, Half::Shown, 1);
            shown.effective = saved.clone();
            shown.sources = BTreeMap::from([(path(id), "user".into())]);
            shown.layers.push(alfonso_core::wire::settings::Layer {
                layer: "user".into(),
                workspace_id: None,
                project_id: None,
                document: saved,
            });
            let mut above = answer_show(&read, Half::Above, 1);
            above.effective = json!({});
            above.sources.clear();
            Driver::sample_shows(data, &key, shown, above);
        }

        fn setup() -> (Driver, Data) {
            let (driver, mut data) = driver();
            take_schema(
                &mut data,
                MODULE.into(),
                Ok(decode_schema(include_bytes!(
                    "../../fixtures/config-settings-v1/schema-display-hints.reply.json"
                ))
                .unwrap()),
            );
            pair(&mut data, A);
            pair(&mut data, B);
            (driver, data)
        }

        fn live(data: &mut Data) {
            take_watch(data, WatchEvent::Resync(snapshot(&[])));
            take_registry(data, Some(both()));
        }

        fn announced_change(
            project: Option<&str>,
            digest: Option<&str>,
            generation: u64,
        ) -> WatchEvent {
            WatchEvent::Change {
                module_id: MODULE.into(),
                project_id: project.map(str::to_owned),
                workspace_id: project.map(|_| "W".into()),
                approved_generation: Some(generation),
                active_generation: Some(generation),
                status: alfonso_core::wire::settings::Status::Adopted,
                status_reason: None,
                schema_digest: digest.map(str::to_owned),
                pending_plan: None,
                file_error: None,
            }
        }

        fn proof(data: &Data, id: &str) -> Option<levels::PersonalProof> {
            Driver::personal_project(data, MODULE, id)
        }

        fn edit(data: &mut Data, press: &levels::PersonalProof, id: &str) -> Option<bool> {
            data.settings_reads
                .levels
                .reads
                .edit_personal(&mut data.settings, press, |forms| {
                    forms.stage(&path(id), EditAction::Set(json!(true)))
                })
        }

        fn review(driver: &mut Driver, data: &mut Data, id: &str) -> review::PlanId {
            driver.plan_level(None, data, &key(id), HERE);
            let requests = calls(driver);
            let [
                Request::LevelPlan {
                    id: plan,
                    bases,
                    edits,
                },
            ] = requests.as_slice()
            else {
                panic!("expected one personal plan, got {requests:?}");
            };
            assert_eq!(*bases, BTreeMap::from([(MODULE.to_owned(), 1)]));
            assert_eq!(
                serde_json::to_value(edits).unwrap(),
                json!([{
                    "module_id":MODULE, "layer":"user", "path":path(id), "set":true
                }])
            );
            plan.clone()
        }

        fn no_plan(driver: &mut Driver, data: &mut Data, id: &str) {
            driver.plan_level(None, data, &key(id), HERE);
            assert!(calls(driver).is_empty());
        }

        fn open_card(data: &mut Data, plan: &review::PlanId, project: &str) -> Operation {
            let mut answer = everywhere_plan(
                json!([{
                    "module_id": MODULE, "project_id": null, "path": path(project),
                    "old": {"kind": "value", "value": false}, "old_source": "user",
                    "new": {"kind": "value", "value": true}, "new_source": "user",
                    "apply": "live", "reasons": []
                }]),
                "sha256:personal",
            );
            answer.raw["plan"]["changeset"]["apply_plan"]["edit_plan"]["write_back"][0]["module_id"] =
                json!(MODULE);
            take_level_plan(data, plan, review::PlanAnswer::Plan(answer));
            approval(data, &key(project)).expect("the matching user-file plan can be approved")
        }

        fn discard_press(data: &Data, key: &DraftKey) -> review::Discard {
            Driver::level_review(data)
                .discard_press(&data.settings, key, HERE)
                .unwrap()
        }

        fn discard(data: &mut Data, press: &review::Discard) -> bool {
            data.settings_reads
                .levels
                .review
                .discard_pressed(&mut data.settings, press, HERE)
        }

        fn dispatch_apply(driver: &mut Driver, data: &mut Data, project: &str) -> review::ApplyId {
            let press = proof(data, project).unwrap();
            assert_eq!(edit(data, &press, project), Some(true));
            let plan = review(driver, data, project);
            let operation = open_card(data, &plan, project);
            let level = &mut data.settings_reads.levels;
            let id = level
                .review
                .apply_sent(&data.settings, &level.reads, &plan, &operation)
                .unwrap();
            level.applying = Some(id.clone());
            driver.send(
                None,
                Request::LevelApply {
                    id: id.clone(),
                    operation,
                },
            );
            assert!(
                matches!(calls(driver).as_slice(), [Request::LevelApply { id: sent, .. }] if sent == &id)
            );
            id
        }

        fn read_personal(driver: &mut Driver, data: &mut Data, key: &DraftKey) -> levels::Read {
            let requests = poll(driver, data, Some(key), None, false);
            assert!(
                !requests
                    .iter()
                    .any(|r| matches!(r, Request::LevelApply { .. } | Request::LevelPlan { .. }))
            );
            read_for(&requests, key)
        }

        fn project_key(id: &str) -> DraftKey {
            DraftKey::new(MODULE, Level::Project(id.into()))
        }

        fn mixed() -> (Driver, Data) {
            let (mut driver, mut data) = setup();
            let mut declaration: serde_json::Value = serde_json::from_slice(include_bytes!(
                "../../fixtures/config-settings-v1/schema-display-hints.reply.json"
            ))
            .unwrap();
            declaration["schema_digest"] = json!("mixed");
            declaration["schema"]["x-ck-layers"] = json!(["user", "workspace", "project"]);
            declaration["schema"]["properties"]["limit"] =
                json!({"type":"integer", "minimum":1, "x-ck-layers":["project"]});
            declaration["schema"]["properties"]["items"] = json!({
                "type":"array", "items":{"type":"string"}, "x-ck-layers":["project"]
            });
            let schema = decode_schema(&serde_json::to_vec(&declaration).unwrap()).unwrap();
            take_schema(&mut data, MODULE.into(), Ok(schema));
            live(&mut data);
            for id in [A, B] {
                let key = project_key(id);
                let read = read_personal(&mut driver, &mut data, &key);
                answer_pair(&mut data, &read, 1);
            }
            pair(&mut data, A);
            pair(&mut data, B);
            (driver, data)
        }

        fn display(owner: review::Owner, id: &str, values: bool) -> review::PageDisplay {
            use alfonso_core::panes::settings::Page;
            review::PageDisplay {
                owner,
                visit: 0,
                page: if values {
                    Page::Values(MODULE.into(), "/items".into())
                } else {
                    Page::Module(MODULE.into())
                },
                level: Level::Project(id.into()),
            }
        }

        fn page_press(
            data: &Data,
            display: &review::PageDisplay,
            key: &DraftKey,
        ) -> review::PagePress {
            Driver::level_review(data)
                .page_press(&data.settings, Driver::level_reads(data), display, key)
                .unwrap()
        }

        fn page_edit<R>(
            data: &mut Data,
            display: &review::PageDisplay,
            press: &review::PagePress,
            change: impl FnOnce(&mut editing::DraftForms<'_>) -> R,
        ) -> Option<R> {
            let level = &mut data.settings_reads.levels;
            level
                .review
                .edit_page(&mut data.settings, &level.reads, display, press, change)
        }

        #[test]
        fn settings_reads_interlock_blocks_search_edits_in_both_directions_across_windows() {
            let (mut driver, mut data) = mixed();
            let project = project_key(A);
            let personal = key(A);
            let module = display(HERE, A, false);
            let values = display(review::Owner(2), A, true);
            let personal_press = page_press(&data, &module, &personal);
            let search_destination = page_press(&data, &values, &project);
            assert_eq!(
                page_edit(&mut data, &module, &personal_press, |forms| {
                    forms.stage(&path(A), EditAction::Set(json!(true)))
                }),
                Some(true)
            );
            assert_eq!(
                Driver::level_review(&data).page_claim(&data.settings, &project),
                Some(personal.clone())
            );
            assert!(
                data.settings.draft_forms(&project).is_none(),
                "ordinary staging through a search destination must honor the personal claim"
            );
            let after_claim = page_press(&data, &values, &project);
            for press in [&search_destination, &after_claim] {
                assert_eq!(page_edit(&mut data, &values, press, |_| ()), None);
            }
            let plan = review(&mut driver, &mut data, A);
            assert!(data.settings_reads.levels.review.cancel(&plan));
            assert_eq!(
                Driver::level_review(&data).page_claim(&data.settings, &project),
                Some(personal.clone())
            );
            let drop_personal = discard_press(&data, &personal);
            assert!(discard(&mut data, &drop_personal));
            assert_eq!(
                page_edit(&mut data, &values, &search_destination, |_| ()),
                None,
                "a press made before the sibling claimed the page must not revive after Discard"
            );

            let fresh = page_press(&data, &values, &project);
            assert_eq!(
                page_edit(&mut data, &values, &fresh, |forms| forms
                    .type_value("/limit", "bad")),
                Some(true)
            );
            assert!(data.settings.drafts[&project].held().is_empty());
            assert!(!data.settings.drafts[&project].issues().is_empty());
            assert_eq!(
                Driver::level_review(&data).page_claim(&data.settings, &project),
                Some(project.clone())
            );
            let blocked = page_press(&data, &module, &personal);
            assert_eq!(page_edit(&mut data, &module, &blocked, |_| ()), None);
            assert!(!data.settings.drafts.contains_key(&personal));
            assert!(Driver::level_review(&data).can_stage(&data.settings, &key(B), HERE));
            assert!(Driver::level_review(&data).can_stage(
                &data.settings,
                &DraftKey::personal_project("another-module", A),
                HERE
            ));
            assert!(calls(&mut driver).is_empty());
        }

        #[test]
        fn settings_reads_interlock_invalidates_open_add_on_sibling_claim() {
            use editing::complete_add::Place;
            let (mut driver, mut data) = mixed();
            let project = project_key(A);
            let other_window = display(review::Owner(2), A, true);
            let add = data
                .settings
                .open_add(0, &project, "/items", Place::List("/items"))
                .unwrap();
            let add_press = page_press(&data, &other_window, &project);
            let proof = proof(&data, A).unwrap();
            assert_eq!(edit(&mut data, &proof, A), Some(true));
            assert!(!data.settings.add_holds(&add, 0));
            assert!(calls(&mut driver).is_empty());
            let drop_personal = discard_press(&data, &key(A));
            assert!(discard(&mut data, &drop_personal));
            assert!(!data.settings.add_holds(&add, 0));
            assert_eq!(
                page_edit(&mut data, &other_window, &add_press, |_| ()),
                None
            );
            assert!(data.settings.drafts.is_empty());
        }

        #[test]
        fn settings_reads_interlock_owner_visit_revision_and_registry_must_still_match() {
            let (mut driver, mut data) = mixed();
            let project_a = key(A);
            let shown = display(HERE, A, false);
            let second = display(review::Owner(2), A, false);
            let press = page_press(&data, &shown, &project_a);
            let other_project = display(HERE, B, false);
            assert_eq!(page_edit(&mut data, &other_project, &press, |_| ()), None);
            assert_eq!(page_edit(&mut data, &second, &press, |_| ()), None);
            let revisited = review::PageDisplay {
                visit: 2,
                ..shown.clone()
            };
            assert_eq!(page_edit(&mut data, &revisited, &press, |_| ()), None);

            take_registry(&mut data, Some(both()));
            let after_focus = page_press(&data, &second, &project_a);
            assert_eq!(
                page_edit(&mut data, &shown, &press, |forms| {
                    forms.stage(&path(A), EditAction::Set(json!(true)))
                }),
                Some(true),
                "the same listing and a press in the owning window still count"
            );
            assert_eq!(page_edit(&mut data, &second, &after_focus, |_| ()), None);
            let next = page_press(&data, &second, &project_a);
            let held = data.settings.drafts[&project_a].clone();
            take_registry(&mut data, None);
            take_registry(&mut data, Some(both()));
            assert_eq!(page_edit(&mut data, &second, &next, |_| ()), None);
            let next = page_press(&data, &second, &project_a);
            take_watch(&mut data, announced_change(None, None, 2));
            take_watch(&mut data, announced_change(None, None, 1));
            assert_eq!(page_edit(&mut data, &second, &next, |_| ()), None);
            assert_eq!(data.settings.drafts[&project_a], held);
            assert!(calls(&mut driver).is_empty());
        }

        #[test]
        fn settings_reads_interlock_notice_does_not_claim_the_page() {
            let (mut driver, mut data) = mixed();
            let ordinary = project_key(A);
            let shown = display(HERE, A, false);
            let ordinary_press = page_press(&data, &shown, &ordinary);
            assert_eq!(
                page_edit(&mut data, &shown, &ordinary_press, |forms| {
                    forms.stage("/limit", EditAction::Set(json!(2)))
                }),
                Some(true)
            );
            take_schema(
                &mut data,
                MODULE.into(),
                Ok(decode_schema(include_bytes!(
                    "../../fixtures/config-settings-v1/schema-display-hints.reply.json"
                ))
                .unwrap()),
            );
            assert!(data.settings.drafts[&ordinary].schema_notice().is_some());
            assert_eq!(
                Driver::level_review(&data).page_claim(&data.settings, &ordinary),
                None
            );
            let press = proof(&data, A).unwrap();
            assert_eq!(edit(&mut data, &press, A), Some(true));
            assert_eq!(
                Driver::level_review(&data).page_claim(&data.settings, &ordinary),
                Some(key(A))
            );
            assert!(calls(&mut driver).is_empty());
        }

        #[test]
        fn settings_reads_interlock_commit_retires_another_views_review_and_late_reads() {
            let (mut driver, mut data) = mixed();
            let press = proof(&data, B).unwrap();
            assert_eq!(edit(&mut data, &press, B), Some(true));
            let other = review(&mut driver, &mut data, B);
            let operation = open_card(&mut data, &other, B);
            data.settings_reads.levels.due.insert(key(B));
            let old = read_personal(&mut driver, &mut data, &key(B));
            let before = data.settings.drafts[&key(B)].clone();
            // A commit to the same user document can arrive from a different
            // view while this review and its refresh are still in flight.
            data.settings_reads
                .levels
                .user_document_changed(&data.settings, MODULE);
            assert!(
                Driver::level_review(&data).unsent().is_none(),
                "a user commit must retire the other view's review immediately"
            );
            let fresh = read_personal(&mut driver, &mut data, &key(B));
            answer_pair(&mut data, &old, 1);
            assert_eq!(
                Driver::level_reads(&data).status(&key(B)),
                levels::Status::Reading
            );
            let level = &mut data.settings_reads.levels;
            assert!(
                level
                    .review
                    .apply_sent(&data.settings, &level.reads, &other, &operation)
                    .is_none()
            );
            answer_pair(&mut data, &fresh, 1);
            assert_eq!(
                Driver::level_reads(&data).status(&key(B)),
                levels::Status::Ready
            );
            assert_eq!(data.settings.drafts[&key(B)], before);
            let level = &mut data.settings_reads.levels;
            assert!(
                level
                    .review
                    .apply_sent(&data.settings, &level.reads, &other, &operation)
                    .is_none()
            );
            assert!(calls(&mut driver).is_empty());
        }

        #[test]
        fn settings_reads_interlock_a_lost_user_apply_retires_another_projects_held_edit() {
            let (mut driver, mut data) = mixed();
            let b = project_key(B);
            let window = display(review::Owner(2), B, false);
            let old = page_press(&data, &window, &b);
            let id = dispatch_apply(&mut driver, &mut data, A);
            take_level_apply(&mut data, &id, review::ApplyAnswer::Lost);
            assert!(Driver::level_review(&data).locked(id.key()));
            assert!(page_edit(&mut data, &window, &old, |_| ()).is_none());
            let reads = poll(&mut driver, &mut data, Some(&b), None, false);
            assert!(
                !reads
                    .iter()
                    .any(|r| matches!(r, Request::LevelPlan { .. } | Request::LevelApply { .. }))
            );
            let refreshed = read_for(&reads, &b);
            answer_pair(&mut data, &refreshed, 1);
            assert!(page_edit(&mut data, &window, &old, |_| ()).is_none());
            let fresh = page_press(&data, &window, &b);
            assert_eq!(
                page_edit(&mut data, &window, &fresh, |forms| {
                    forms.stage("/limit", EditAction::Set(json!(7)))
                }),
                Some(true)
            );
            assert!(data.settings.drafts.contains_key(&key(A)));
            assert!(calls(&mut driver).is_empty());
        }

        #[test]
        fn settings_reads_interlock_save_releases_claim_and_rereads_user_document_readers() {
            let (mut driver, mut data) = mixed();
            let project = project_key(A);
            let press = proof(&data, B).unwrap();
            assert_eq!(edit(&mut data, &press, B), Some(true));
            let b_draft = data.settings.drafts[&key(B)].clone();
            let id = dispatch_apply(&mut driver, &mut data, A);
            assert_eq!(
                Driver::level_review(&data).page_claim(&data.settings, &project),
                Some(key(A))
            );
            take_level_apply(&mut data, &id, review::ApplyAnswer::Applied);
            assert_eq!(
                Driver::level_review(&data).page_claim(&data.settings, &project),
                None
            );
            assert_eq!(data.settings.drafts[&key(B)], b_draft);
            let requests = poll(&mut driver, &mut data, Some(&project), None, false);
            for key in [&project, &key(A), &key(B)] {
                read_for(&requests, key);
            }
            assert!(
                !requests
                    .iter()
                    .any(|r| matches!(r, Request::LevelPlan { .. } | Request::LevelApply { .. }))
            );
        }

        #[test]
        fn settings_reads_personal_resync_with_pending_schema_blocks_authority_until_matching_reply()
         {
            let (mut driver, mut data) = setup();
            live(&mut data);
            let press = proof(&data, A).unwrap();
            assert_eq!(edit(&mut data, &press, A), Some(true));
            let before = data.settings.drafts[&key(A)].clone();
            let plan = review(&mut driver, &mut data, A);
            let operation = open_card(&mut data, &plan, A);
            let mut announced = snapshot(&[]);
            announced.modules[0].schema_digest = Some("new-declaration".into());
            take_watch(&mut data, WatchEvent::Resync(announced));
            assert!(
                proof(&data, A).is_none(),
                "the watch announced a schema we haven't read"
            );
            assert!(Driver::level_review(&data).unsent().is_none());
            assert_eq!(edit(&mut data, &press, A), None);
            no_plan(&mut driver, &mut data, A);
            let level = &mut data.settings_reads.levels;
            assert!(
                level
                    .review
                    .apply_sent(&data.settings, &level.reads, &plan, &operation)
                    .is_none()
            );

            take_schema(&mut data, MODULE.into(), Err("read failed".into()));
            assert!(proof(&data, A).is_none());
            no_plan(&mut driver, &mut data, A);
            assert_eq!(data.settings.drafts[&key(A)], before);

            let mut next = data.settings.schemas[MODULE].as_ref().unwrap().clone();
            next.schema_digest = "new-declaration".into();
            take_schema(&mut data, MODULE.into(), Ok(next));
            assert!(proof(&data, A).is_some());
            assert_eq!(edit(&mut data, &press, A), None);
            assert_eq!(data.settings.drafts[&key(A)], before);
            let fresh = review(&mut driver, &mut data, A);
            assert_ne!(fresh, plan);
            open_card(&mut data, &fresh, A);
        }

        #[test]
        fn settings_reads_personal_schema_change_and_return_still_retires_held_press() {
            let (mut driver, mut data) = setup();
            live(&mut data);
            let digest = data.settings.schemas[MODULE]
                .as_ref()
                .unwrap()
                .schema_digest
                .clone();
            take_watch(&mut data, announced_change(None, Some(&digest), 1));
            let press = proof(&data, A).unwrap();
            assert_eq!(edit(&mut data, &press, A), Some(true));

            take_watch(&mut data, announced_change(None, Some("unmarked"), 1));
            assert!(proof(&data, A).is_none());
            no_plan(&mut driver, &mut data, A);
            take_watch(&mut data, announced_change(None, Some(&digest), 1));
            assert!(proof(&data, A).is_some());
            assert_eq!(
                edit(&mut data, &press, A),
                None,
                "a restored digest revived a held press"
            );
            let fresh = proof(&data, A).unwrap();
            let plan = review(&mut driver, &mut data, A);
            open_card(&mut data, &plan, A);

            take_watch(&mut data, announced_change(None, Some(&digest), 1));
            assert_eq!(proof(&data, A).as_ref(), Some(&fresh));
            assert!(approval(&data, &key(A)).is_some());
            let mut rows = snapshot(&[(B, "W")]);
            rows.modules[0].schema_digest = Some(digest);
            take_watch(&mut data, WatchEvent::Resync(rows));
            take_watch(
                &mut data,
                announced_change(Some(B), Some("project-file-only"), 1),
            );
            assert_eq!(proof(&data, A).as_ref(), Some(&fresh));
            assert!(approval(&data, &key(A)).is_some());

            take_watch(&mut data, announced_change(None, None, 1));
            assert!(
                proof(&data, A).is_some(),
                "an omitted digest is not a mismatch"
            );
        }

        #[test]
        fn settings_reads_personal_review_requires_the_approved_generation_of_its_user_pair() {
            let (mut driver, mut data) = setup();
            live(&mut data);
            let press = proof(&data, A).unwrap();
            assert_eq!(edit(&mut data, &press, A), Some(true));
            let before = data.settings.drafts[&key(A)].clone();
            take_watch(&mut data, announced_change(None, None, 2));
            assert_eq!(edit(&mut data, &press, A), None);
            no_plan(&mut driver, &mut data, A);
            assert_eq!(data.settings.drafts[&key(A)], before);
            take_watch(&mut data, announced_change(None, None, 1));
            review(&mut driver, &mut data, A);
        }

        #[test]
        fn settings_reads_personal_discard_rejects_replaced_revision_during_listing_loss() {
            let (mut driver, mut data) = setup();
            live(&mut data);
            for id in [A, B] {
                let press = proof(&data, id).unwrap();
                assert_eq!(edit(&mut data, &press, id), Some(true));
            }
            let old = discard_press(&data, &key(A));
            let before = data.settings.drafts[&key(A)].clone();
            let proof = proof(&data, A).unwrap();
            assert_eq!(
                data.settings_reads.levels.reads.edit_personal(
                    &mut data.settings,
                    &proof,
                    |forms| {
                        forms.revert(&path(A));
                    }
                ),
                Some(())
            );
            assert_eq!(edit(&mut data, &proof, A), Some(true));
            assert_eq!(data.settings.drafts[&key(A)], before);
            take_registry(&mut data, None);
            let other = data.settings.drafts[&key(B)].clone();
            assert!(
                !discard(&mut data, &old),
                "old Discard removed an identical replacement draft"
            );
            assert_eq!(data.settings.drafts[&key(A)], before);
            let fresh = discard_press(&data, &key(A));
            assert!(!data.settings_reads.levels.review.discard_pressed(
                &mut data.settings,
                &fresh,
                review::Owner(2),
            ));
            assert!(discard(&mut data, &fresh));
            assert!(!data.settings.drafts.contains_key(&key(A)));
            assert_eq!(data.settings.drafts[&key(B)], other);
            assert!(calls(&mut driver).is_empty());
        }

        #[test]
        fn settings_reads_personal_stranded_apply_success_clears_the_draft() {
            let (mut driver, mut data) = setup();
            live(&mut data);
            let press = proof(&data, B).unwrap();
            assert_eq!(edit(&mut data, &press, B), Some(true));
            let other = data.settings.drafts[&key(B)].held().to_vec();
            let id = dispatch_apply(&mut driver, &mut data, A);
            take_registry(&mut data, Some(listing(&[(B, "Atlas Web", "W")])));
            let press = discard_press(&data, id.key());
            assert!(Driver::level_review(&data).locked(id.key()));
            assert!(!discard(&mut data, &press));
            take_level_apply(&mut data, &id, review::ApplyAnswer::Applied);
            assert!(!data.settings.drafts.contains_key(id.key()));
            assert_eq!(data.settings.drafts[&key(B)].held(), other);
            assert!(!discard(&mut data, &press));
            assert!(!Driver::level_review(&data).locked(id.key()));
            let read = read_personal(&mut driver, &mut data, id.key());
            answer_pair(&mut data, &read, 2);
            assert!(!data.settings.drafts.contains_key(id.key()));
        }

        #[test]
        fn settings_reads_personal_stranded_lost_apply_waits_for_a_fresh_pair() {
            let (mut driver, mut data) = setup();
            live(&mut data);
            let id = dispatch_apply(&mut driver, &mut data, A);
            let old = read_personal(&mut driver, &mut data, id.key());
            take_registry(&mut data, Some(listing(&[(B, "Atlas Web", "W")])));
            take_level_apply(&mut data, &id, review::ApplyAnswer::Lost);
            let press = discard_press(&data, id.key());
            assert!(!discard(&mut data, &press));
            connection_changed(&mut data, &ConnectionState::Restored { epoch: 5 });
            let current = read_personal(&mut driver, &mut data, id.key());
            answer_pair(&mut data, &old, 1);
            assert!(Driver::level_review(&data).locked(id.key()));
            assert!(!discard(&mut data, &press));
            answer_pair(&mut data, &current, 2);
            assert!(
                !Driver::level_review(&data).locked(id.key()),
                "late pre-loss reply stole the read-again slot"
            );
            assert!(data.settings.drafts[id.key()].personal_stranded());
            assert_eq!(
                Driver::level_review(&data).notice(id.key()),
                Some(words::APPLY_NO_REPLY)
            );
            live(&mut data);
            assert!(proof(&data, A).is_none());
            no_plan(&mut driver, &mut data, A);
            let fresh = discard_press(&data, id.key());
            assert!(discard(&mut data, &fresh));
            assert!(proof(&data, A).is_some());
            assert!(calls(&mut driver).is_empty());
        }

        #[test]
        fn settings_reads_personal_stranded_base_refusal_requires_read_again_before_discard() {
            let (mut driver, mut data) = setup();
            live(&mut data);
            let id = dispatch_apply(&mut driver, &mut data, A);
            let old = read_personal(&mut driver, &mut data, id.key());
            take_registry(&mut data, Some(listing(&[(B, "Atlas Web", "W")])));
            take_level_apply(&mut data, &id, review::ApplyAnswer::BaseChanged);
            let press = discard_press(&data, id.key());
            assert_eq!(
                Driver::level_review(&data).available(
                    &data.settings,
                    Driver::level_reads(&data),
                    id.key(),
                    HERE
                ),
                Err(review::Waiting::BaseChanged)
            );
            assert!(
                !discard(&mut data, &press),
                "Discard bypassed the required read-again"
            );
            answer_pair(&mut data, &old, 1);
            assert!(!discard(&mut data, &press));
            let current = read_personal(&mut driver, &mut data, id.key());
            take_shows(&mut data, &current, None, None);
            assert!(!discard(&mut data, &press));
            Shown::quiet(&mut data.settings_reads)
                .levels
                .due
                .insert(id.key().clone());
            let retry = read_personal(&mut driver, &mut data, id.key());
            answer_pair(&mut data, &retry, 2);
            assert!(data.settings.drafts[id.key()].personal_stranded());
            let fresh = discard_press(&data, id.key());
            assert!(discard(&mut data, &fresh));
        }

        #[test]
        fn settings_reads_personal_refused_apply_does_not_restore_retired_review() {
            let (mut driver, mut data) = setup();
            live(&mut data);
            let id = dispatch_apply(&mut driver, &mut data, A);
            take_registry(&mut data, None);
            take_registry(&mut data, Some(both()));
            assert!(Driver::level_review(&data).locked(id.key()));
            take_level_apply(
                &mut data,
                &id,
                review::ApplyAnswer::Refused("not saved".into()),
            );
            assert!(Driver::level_review(&data).unsent().is_none());
            assert!(!data.settings.drafts[id.key()].personal_stranded());
            review(&mut driver, &mut data, A);
        }

        #[test]
        fn settings_reads_personal_stranding_needs_no_open_review_and_discard_releases_only_that_id()
         {
            let transitions: [fn(&mut Data); 3] = [
                |data| take_registry(data, Some(listing(&[(B, "Atlas Web", "W")]))),
                |data| {
                    take_registry(
                        data,
                        Some(listing(&[(A, "Atlas Web", "X"), (B, "Atlas Web", "W")])),
                    )
                },
                |data| take_watch(data, WatchEvent::Resync(snapshot(&[(A, "X")]))),
            ];
            for transition in transitions {
                let (mut driver, mut data) = setup();
                live(&mut data);
                let old = proof(&data, A).unwrap();
                let other = proof(&data, B).unwrap();
                assert_eq!(edit(&mut data, &old, A), Some(true));
                assert_eq!(edit(&mut data, &other, B), Some(true));
                transition(&mut data);
                live(&mut data);
                assert!(data.settings.drafts[&key(A)].personal_stranded());
                assert_eq!(
                    data.settings.drafts[&key(A)].personal_label(),
                    Some(old.label())
                );
                assert!(data.settings.draft_forms(&key(A)).is_none());
                assert_eq!(edit(&mut data, &old, A), None);
                assert!(!data.settings.drafts[&key(B)].personal_stranded());
                no_plan(&mut driver, &mut data, A);
                let press = discard_press(&data, &key(A));
                assert!(discard(&mut data, &press));
                assert!(data.settings.drafts.contains_key(&key(B)));
                let fresh = proof(&data, A).unwrap();
                assert_eq!(edit(&mut data, &fresh, A), Some(true));
                review(&mut driver, &mut data, A);
            }
        }

        fn unmarked_schema() -> Schema {
            let mut raw: Value = serde_json::from_slice(include_bytes!(
                "../../fixtures/config-settings-v1/schema-display-hints.reply.json"
            ))
            .unwrap();
            raw["schema_digest"] = json!("unmarked");
            raw["schema"]["properties"]["maintenance"]
                .as_object_mut()
                .unwrap()
                .remove("x-ck-key-kind");
            decode_schema(&serde_json::to_vec(&raw).unwrap()).unwrap()
        }

        #[test]
        fn settings_reads_personal_gaining_mark_invalidates_ordinary_sets_and_removes() {
            for (path, action) in [
                (path(A), EditAction::Set(json!(true))),
                (format!("/maintenance/{A}"), EditAction::Remove),
            ] {
                let (mut driver, mut data) = setup();
                let marked = data.settings.schemas[MODULE].as_ref().unwrap().clone();
                take_schema(&mut data, MODULE.into(), Ok(unmarked_schema()));
                live(&mut data);
                let ordinary = DraftKey::new(MODULE, Level::User);
                let saved = data.settings.show_pairs[&key(A)].clone();
                Driver::sample_shows(&mut data, &ordinary, saved.shown, saved.above);
                let mut forms = data.settings.draft_forms(&ordinary).unwrap();
                assert!(forms.stage(&path, action.clone()));
                assert!(forms.stage("/idle_timeout", EditAction::Set(json!(42))));
                driver.plan_level(None, &mut data, &ordinary, HERE);
                let requests = calls(&mut driver);
                let [Request::LevelPlan { id, edits, .. }] = requests.as_slice() else {
                    panic!("expected one ordinary plan, got {requests:?}");
                };
                let expected = match action {
                    EditAction::Set(value) => {
                        json!({"module_id": MODULE, "layer": "user", "path": path, "set": value})
                    }
                    EditAction::Remove => {
                        json!({"module_id": MODULE, "layer": "user", "path": path, "remove": true})
                    }
                };
                assert_eq!(
                    serde_json::to_value(edits).unwrap(),
                    json!([
                        expected,
                        {"module_id": MODULE, "layer": "user", "path": "/idle_timeout", "set": 42}
                    ])
                );
                take_schema(&mut data, MODULE.into(), Ok(marked));
                assert_eq!(
                    Driver::level_review(&data).set_aside(&ordinary),
                    Some(words::PLAN_MISMATCH)
                );
                let draft = &data.settings.drafts[&ordinary];
                assert_eq!(draft.schema_dropped(), 1);
                assert_eq!(
                    draft.held(),
                    &[ordinary.edit("/idle_timeout".into(), EditAction::Set(json!(42)))]
                );
                assert!(!data.settings.drafts.contains_key(&key(A)));
                take_level_plan(
                    &mut data,
                    id,
                    review::PlanAnswer::Plan(everywhere_plan(json!([]), "sha256:old-ordinary")),
                );
                assert!(Driver::level_review(&data).unsent().is_none());
                assert!(approval(&data, &ordinary).is_none());
                assert!(calls(&mut driver).is_empty());
                take_schema(&mut data, MODULE.into(), Ok(unmarked_schema()));
                assert!(data.settings.drafts[&ordinary].change_at(&path).is_none());
            }
        }

        #[test]
        fn settings_reads_personal_losing_mark_does_not_replay_a_draft_or_old_press() {
            let (mut driver, mut data) = setup();
            let marked = data.settings.schemas[MODULE].as_ref().unwrap().clone();
            live(&mut data);
            let press = proof(&data, A).unwrap();
            assert_eq!(edit(&mut data, &press, A), Some(true));
            let plan = review(&mut driver, &mut data, A);
            open_card(&mut data, &plan, A);
            take_schema(&mut data, MODULE.into(), Err("read failed".into()));
            assert_eq!(Driver::level_review(&data).unsent(), Some(&plan));
            take_schema(&mut data, MODULE.into(), Ok(unmarked_schema()));
            assert!(Driver::level_review(&data).unsent().is_none());
            assert_eq!(
                Driver::level_review(&data).set_aside(&key(A)),
                Some(words::PLAN_MISMATCH)
            );
            assert_eq!(data.settings.drafts[&key(A)].schema_dropped(), 1);
            assert!(data.settings.drafts[&key(A)].held().is_empty());
            assert!(
                !data
                    .settings
                    .drafts
                    .contains_key(&DraftKey::new(MODULE, Level::User))
            );
            no_plan(&mut driver, &mut data, A);
            take_schema(&mut data, MODULE.into(), Ok(marked));
            assert_eq!(
                edit(&mut data, &press, A),
                None,
                "old edit press survived the schema round trip"
            );
            assert!(data.settings.drafts[&key(A)].change_at(&path(A)).is_none());
            no_plan(&mut driver, &mut data, A);
        }

        #[test]
        fn settings_reads_personal_watch_end_needs_new_snapshot_and_listing_and_retires_authority()
        {
            let (mut driver, mut data) = setup();
            live(&mut data);
            let press = proof(&data, A).unwrap();
            assert_eq!(edit(&mut data, &press, A), Some(true));
            let plan = review(&mut driver, &mut data, A);
            let operation = open_card(&mut data, &plan, A);
            let generation = data.settings_reads.watch_generation;
            take_watch_end(&mut data, generation);
            assert!(
                proof(&data, A).is_none(),
                "a stopped watch still authorized the selected project"
            );
            assert!(Driver::level_review(&data).unsent().is_none());
            assert!(
                data.settings.modules.as_ref().unwrap().is_ok(),
                "keep the last good module list"
            );
            assert_eq!(
                data.settings.drafts[&key(A)].personal_label(),
                Some("Studio / Atlas Web")
            );
            let before = data.settings.drafts[&key(A)].clone();
            take_registry(&mut data, Some(both()));
            take_modules(&mut data, snapshot(&[]));
            assert!(
                proof(&data, A).is_none(),
                "a one-shot list is not a live watch snapshot"
            );
            no_plan(&mut driver, &mut data, A);
            take_watch(&mut data, WatchEvent::Resync(snapshot(&[])));
            assert!(proof(&data, A).is_some());
            {
                let level = &mut Shown::quiet(&mut data.settings_reads).levels;
                assert!(
                    level
                        .review
                        .apply_sent(&data.settings, &level.reads, &plan, &operation)
                        .is_none()
                );
            }
            assert_eq!(
                edit(&mut data, &press, A),
                None,
                "old press after identical recovery"
            );
            assert_eq!(data.settings.drafts[&key(A)], before);
            assert_ne!(review(&mut driver, &mut data, A), plan);
        }

        #[test]
        fn settings_reads_personal_late_watch_end_and_pre_loss_registry_reply_do_not_count() {
            let (mut driver, mut data) = setup();
            live(&mut data);
            let selected = DraftKey::new(MODULE, Level::Project(A.into()));
            poll(&mut driver, &mut data, Some(&selected), None, false);
            Shown::quiet(&mut data.settings_reads).levels.registry.due = true;
            assert!(
                poll(&mut driver, &mut data, Some(&selected), None, false)
                    .contains(&Request::Registry)
            );
            let old_attempt = driver.registry_attempt;
            let old_watch = driver.watch_generation;
            take_watch_end(&mut data, old_watch);
            let new_watch = Shown::quiet(&mut data.settings_reads).next_watch();
            take_watch(&mut data, WatchEvent::Resync(snapshot(&[])));
            take_current_registry(&mut data, old_attempt, Some(both()));
            assert!(
                proof(&data, A).is_none(),
                "the pre-loss listing was accepted"
            );
            assert!(
                poll(&mut driver, &mut data, Some(&selected), None, false)
                    .contains(&Request::Registry)
            );
            take_current_registry(&mut data, driver.registry_attempt, Some(both()));
            let current = proof(&data, A).unwrap();
            take_watch_end(&mut data, old_watch);
            assert_ne!(old_watch, new_watch);
            assert_eq!(proof(&data, A).as_ref(), Some(&current));
        }

        #[test]
        fn settings_reads_personal_failed_registry_keeps_the_label_but_not_the_review() {
            let (mut driver, mut data) = setup();
            take_watch(&mut data, WatchEvent::Resync(snapshot(&[])));
            assert!(proof(&data, A).is_none(), "no listing yet");
            take_registry(&mut data, Some(both()));
            let press = proof(&data, A).unwrap();
            assert_eq!(edit(&mut data, &press, A), Some(true));
            review(&mut driver, &mut data, A);
            take_registry(&mut data, None);
            let (listing, failed) = Driver::level_registry(&data);
            assert!(listing.is_some() && failed);
            assert!(proof(&data, A).is_none());
            assert!(Driver::level_review(&data).unsent().is_none());
            no_plan(&mut driver, &mut data, A);
            let held = &data.settings.drafts[&key(A)];
            assert!(!held.personal_stranded());
            assert_eq!(held.personal_label(), Some("Studio / Atlas Web"));
            let before = held.clone();
            take_registry(&mut data, Some(both()));
            assert_eq!(
                edit(&mut data, &press, A),
                None,
                "old press after listing failure"
            );
            assert_eq!(data.settings.drafts[&key(A)], before);
            review(&mut driver, &mut data, A);
        }

        #[test]
        fn settings_reads_personal_identical_listing_keeps_review_but_numbering_change_retires_it()
        {
            let (mut driver, mut data) = setup();
            live(&mut data);
            let press = proof(&data, A).unwrap();
            take_registry(&mut data, Some(both()));
            assert_eq!(edit(&mut data, &press, A), Some(true));
            let plan = review(&mut driver, &mut data, A);
            let serial = data.settings_reads.levels.registry.serial;
            take_registry(&mut data, Some(both()));
            assert!(data.settings_reads.levels.registry.serial > serial);
            assert_eq!(Driver::level_review(&data).unsent(), Some(&plan));
            assert_eq!(proof(&data, A).as_ref(), Some(&press));
            take_registry(
                &mut data,
                Some(listing(&[(B, "Atlas Web", "W"), (A, "Atlas Web", "W")])),
            );
            assert!(Driver::level_review(&data).unsent().is_none());
            assert_eq!(
                edit(&mut data, &press, A),
                None,
                "old press under the old label"
            );
            let held = &data.settings.drafts[&key(A)];
            assert_eq!(held.personal_label(), Some("Studio / Atlas Web (2)"));
            assert!(!held.personal_stranded());
            assert_eq!(held.held()[0].path, path(A));
            assert_ne!(review(&mut driver, &mut data, A), plan);
        }

        #[test]
        fn settings_reads_personal_same_name_replacement_never_revives_the_old_draft() {
            let (mut driver, mut data) = setup();
            live(&mut data);
            let press = proof(&data, A).unwrap();
            assert_eq!(edit(&mut data, &press, A), Some(true));
            review(&mut driver, &mut data, A);
            take_registry(&mut data, Some(listing(&[(B, "Atlas Web", "W")])));
            assert!(proof(&data, A).is_none());
            assert_eq!(proof(&data, B).unwrap().label(), press.label());
            assert_eq!(
                edit(&mut data, &press, B),
                None,
                "press for the removed project"
            );
            assert!(Driver::level_review(&data).unsent().is_none());
            take_registry(&mut data, Some(both()));
            assert!(data.settings.drafts[&key(A)].personal_stranded());
            assert!(proof(&data, A).is_none());
            no_plan(&mut driver, &mut data, A);
            assert!(!data.settings.drafts.contains_key(&key(B)));
        }

        #[test]
        fn settings_reads_personal_contradiction_strands_only_its_project() {
            let (mut driver, mut data) = setup();
            live(&mut data);
            for id in [A, B] {
                let press = proof(&data, id).unwrap();
                assert_eq!(edit(&mut data, &press, id), Some(true));
            }
            review(&mut driver, &mut data, B);
            take_watch(&mut data, WatchEvent::Resync(snapshot(&[(B, "X")])));
            assert!(Driver::level_review(&data).unsent().is_none());
            assert!(data.settings.drafts[&key(B)].personal_stranded());
            assert!(!data.settings.drafts[&key(A)].personal_stranded());
            review(&mut driver, &mut data, A);
            take_watch(&mut data, WatchEvent::Resync(snapshot(&[])));
            assert!(proof(&data, B).is_none());
            no_plan(&mut driver, &mut data, B);
        }

        #[test]
        fn settings_reads_personal_rechecks_document_after_connection_replacement_and_strands_on_remapping()
         {
            let (mut driver, mut data) = setup();
            live(&mut data);
            let press = proof(&data, A).unwrap();
            assert_eq!(edit(&mut data, &press, A), Some(true));
            connection_changed(&mut data, &ConnectionState::Restored { epoch: 7 });
            assert!(proof(&data, A).is_none());
            live(&mut data);
            assert!(proof(&data, A).is_some());
            no_plan(&mut driver, &mut data, A);
            pair(&mut data, A);
            review(&mut driver, &mut data, A);
            take_registry(
                &mut data,
                Some(listing(&[(A, "Atlas Web", "X"), (B, "Atlas Web", "W")])),
            );
            assert!(Driver::level_review(&data).unsent().is_none());
            assert!(data.settings.drafts[&key(A)].personal_stranded());
            assert_eq!(
                data.settings.drafts[&key(A)].personal_label(),
                Some("Studio / Atlas Web")
            );
            no_plan(&mut driver, &mut data, A);
        }
    }

    #[test]
    fn settings_reads_watch_refreshes_shown_and_hidden_drafts_for_project_changes() {
        let (mut driver, mut data) = driver();
        take_schema(&mut data, "a".into(), Ok(schema()));
        let user = DraftKey::new("a", Level::User);
        let workspace = DraftKey::new("a", Level::Workspace("W".into()));
        let project = DraftKey::new("a", Level::Project("B".into()));
        let opening = poll(&mut driver, &mut data, Some(&workspace), None, false);
        assert!(opening.contains(&Request::Registry));
        assert!(
            !opening
                .iter()
                .any(|request| matches!(request, Request::Shows(_)))
        );
        take_registry(
            &mut data,
            Some(
                serde_json::from_value(json!({"projects": [
                    {"projectId": "A", "workspaceId": "W", "name": "First"},
                    {"projectId": "B", "workspaceId": "W", "name": "Opening project"}
                ]}))
                .unwrap(),
            ),
        );
        for key in [&workspace, &project, &user] {
            let requests = poll(&mut driver, &mut data, Some(key), None, false);
            let read = read_for(&requests, key);
            let expected = match key.level {
                Level::Workspace(_) => (Some("B"), Some("workspace"), Some("user")),
                Level::Project(_) => (Some("B"), None, Some("workspace")),
                Level::User => (None, None, Some("fleet")),
            };
            assert_eq!(
                read.target(Half::Shown),
                &ShowTarget {
                    project_id: expected.0.map(str::to_owned),
                    through: expected.1
                }
            );
            assert_eq!(
                read.target(Half::Above),
                &ShowTarget {
                    project_id: expected.0.map(str::to_owned),
                    through: expected.2
                }
            );
            answer_pair(&mut data, &read, 5);
        }
        stage(&mut data, &workspace, 3);
        stage(&mut data, &project, 4);
        let change = alfonso_core::wire::settings::decode_watch(include_bytes!(
            "../../fixtures/config-settings-v1/project-watch.change.json"
        ))
        .unwrap()
        .unwrap();
        assert!(matches!(
            change,
            WatchEvent::Change {
                project_id: Some(_),
                ..
            }
        ));
        take_watch(&mut data, change);
        let requests = poll(&mut driver, &mut data, Some(&user), None, false);
        let read_keys: BTreeSet<_> = requests
            .iter()
            .filter_map(|request| match request {
                Request::Shows(read) => Some(read.key().clone()),
                _ => None,
            })
            .collect();
        assert_eq!(
            read_keys,
            BTreeSet::from([user.clone(), workspace, project]),
            "a project change must re-read every draft of the module as well as the shown level"
        );
        let read = read_for(&requests, &user);
        answer_pair(&mut data, &read, 4);
        assert_eq!(
            Driver::level_reads(&data)
                .shown(&data.settings, &user)
                .unwrap()
                .base_generation,
            5
        );
        assert!(
            Driver::level_reads(&data)
                .pair(&data.settings, &user)
                .is_none()
        );
    }

    /// Without the description of its settings a module's page has nothing to
    /// show. One that couldn't be read is asked for again as its page opens,
    /// and while it stays open after a pause that grows, never at every poll.
    #[test]
    fn a_description_that_couldnt_be_read_is_asked_for_again_while_its_page_shows() {
        let (mut driver, mut data) = driver();
        let page = DraftKey::new("a", Level::User);
        let page = Some(&page);
        let mut asked = |data: &mut Data, page: Option<&DraftKey>, after: u64| {
            driver.now = driver.now.map(|now| now + Duration::from_secs(after));
            let batch = poll(&mut driver, data, page, None, false);
            let schemas = batch
                .iter()
                .filter(|request| matches!(request, Request::Schema(_)));
            schemas.count()
        };
        let refuse = |data: &mut Data, why: &str| {
            take_schema(data, "a".into(), Err(why.into()));
            assert_eq!(data.settings.schemas["a"], Err(why.to_owned()));
        };
        assert_eq!(asked(&mut data, page, 0), 1);
        refuse(
            &mut data,
            "AI Model Routing isn\u{2019}t running right now.",
        );
        assert_eq!(asked(&mut data, page, 0), 0, "asked again at once");
        assert_eq!(asked(&mut data, page, 29), 0);
        assert_eq!(asked(&mut data, page, 1), 1);
        // The words follow the last refusal, and the pause grows.
        refuse(
            &mut data,
            "AI Model Routing couldn\u{2019}t give its settings.",
        );
        assert_eq!(asked(&mut data, page, 0), 0);
        assert_eq!(asked(&mut data, page, 59), 0);
        assert_eq!(asked(&mut data, page, 1), 1);
        refuse(&mut data, "AI Model Routing didn\u{2019}t answer in time.");
        assert_eq!(asked(&mut data, page, 1), 0);
        assert_eq!(asked(&mut data, None, 1), 0);
        assert_eq!(asked(&mut data, page, 1), 1, "opening the page asks");
        take_schema(&mut data, "a".into(), Ok(schema()));
        assert_eq!(asked(&mut data, page, 10_000), 0);
        assert_eq!(asked(&mut data, None, 1), 0);
        assert_eq!(asked(&mut data, page, 1), 0, "it is held now");
    }

    /// Without settings protection the service knows a module's settings only
    /// while it runs. One that starts under its open page is asked at once,
    /// also when it started before the refusal came.
    #[test]
    fn a_description_is_asked_for_again_as_its_module_starts() {
        let (mut driver, mut data) = driver();
        let page = DraftKey::new("a", Level::User);
        let mut asked = |data: &mut Data, after: u64| {
            driver.now = driver.now.map(|now| now + Duration::from_secs(after));
            let batch = poll(&mut driver, data, Some(&page), None, false);
            batch.contains(&Request::Schema("a".into()))
        };
        let lists = |data: &mut Data, state: &str| {
            let list = json!({"op": "catalog.list", "generation": 3, "modules": [{
                "module_id": "a", "roles": [], "control_ops": [], "state": state,
                "ready": state == "running", "nonce_verified": true,
            }]});
            let list = serde_json::from_value(list).unwrap();
            let names = alfonso_core::wire::health::ModuleNames::from_catalog(&list);
            data.apply_module_names(names);
        };
        let refuse = |data: &mut Data| {
            let why = alfonso_core::wire::settings::NO_DESCRIPTION;
            take_schema(data, "a".into(), Err(why.into()));
        };
        lists(&mut data, "stopped");
        assert!(asked(&mut data, 0));
        refuse(&mut data);
        assert!(!asked(&mut data, 0), "it still isn't running");
        lists(&mut data, "running");
        assert!(asked(&mut data, 0));
        refuse(&mut data);
        assert!(!asked(&mut data, 0), "it runs and has no settings");

        lists(&mut data, "stopped");
        assert!(!asked(&mut data, 0));
        assert!(asked(&mut data, 1_000));
        lists(&mut data, "running");
        refuse(&mut data);
        assert!(asked(&mut data, 0), "it started while it was asked");
    }

    #[test]
    fn settings_reads_schema_roster_and_vault_inventory_have_independent_demands() {
        let (mut driver, mut data) = driver();
        let mut sample: Value = serde_json::from_slice(include_bytes!(
            "../../fixtures/config-settings-v1/modules.reply.json"
        ))
        .unwrap();
        let rows = sample["modules"].as_array_mut().unwrap();
        let mut row = rows
            .iter()
            .find(|row| row["module_id"] == "sample-reader")
            .unwrap()
            .clone();
        row["gated"] = json!(false);
        for id in ["b", "c", "d", "e", "f"] {
            row["module_id"] = json!(id);
            rows.push(row.clone());
        }
        let roster = decode_modules(&serde_json::to_vec(&sample).unwrap()).unwrap();
        let listed: HashSet<_> = roster
            .modules
            .iter()
            .map(|row| row.module_id.clone())
            .collect();
        take_modules(&mut data, roster);
        let mut requested = HashSet::new();
        for count in [4, 3, 0] {
            let batch = poll(&mut driver, &mut data, None, None, false);
            assert_eq!(batch.len(), count);
            for request in batch {
                let Request::Schema(module) = request else {
                    panic!("a list needs only schemas, got {request:?}")
                };
                assert!(requested.insert(module.clone()));
                take_schema(&mut data, module, Err(rules::UNREADABLE.into()));
            }
        }
        assert!(!listed.is_empty());
        assert_eq!(requested, listed);
        let key = DraftKey::new("sample-reader", Level::User);
        let batch = poll(
            &mut driver,
            &mut data,
            Some(&key),
            Some("/credential"),
            false,
        );
        assert!(batch.contains(&Request::Connectors));
        let key_value = json!({"vault_ref": "apikey:openai"});
        take_connectors(
            &mut data,
            decode_list(include_bytes!(
                "../../fixtures/connectors-v1/inventory.json"
            ))
            .map_err(|_| ()),
        );
        assert_eq!(
            data.settings.credential_keys.line(Some(&key_value)),
            setup::KeyLine::Key {
                text: Some("OpenAI (API Key)"),
                warning: None,
                can_pick: true,
            }
        );
        assert!(
            !poll(
                &mut driver,
                &mut data,
                Some(&key),
                Some("/credential"),
                false
            )
            .contains(&Request::Connectors)
        );
        Shown::quiet(&mut data.settings_reads).levels.vault_due = true;
        assert!(
            poll(
                &mut driver,
                &mut data,
                Some(&key),
                Some("/credential"),
                false
            )
            .contains(&Request::Connectors)
        );
        take_connectors(&mut data, Err(()));
        assert_eq!(
            data.settings.credential_keys.line(Some(&key_value)),
            setup::KeyLine::Key {
                text: Some("OpenAI (API Key)"),
                warning: Some(words::VAULT_FAILED),
                can_pick: true,
            }
        );
    }

    fn plan(driver: &mut Driver, data: &mut Data, key: &DraftKey) -> review::PlanId {
        driver.plan_level(None, data, key, HERE);
        let requests = calls(driver);
        let [Request::LevelPlan { id, bases, edits }] = requests.as_slice() else {
            panic!("expected one level-aware plan, got {requests:?}");
        };
        assert_eq!(&id.key, key);
        assert_eq!(bases.get("a"), Some(&5));
        assert_eq!(
            serde_json::to_value(edits).unwrap(),
            json!([
                {"module_id": "a", "layer": "project", "project_id": "B", "path": "/limit", "set": 7}
            ])
        );
        id.clone()
    }

    /// A plan for the project draft these tests hold: `/limit` from the
    /// default 1 to 7 in project B. It keeps the pinned workspace plan's
    /// envelope with its rows replaced and its one file write retargeted at
    /// project B's file; no project-layer edit plan is pinned yet.
    fn plan_reply() -> PlanView {
        project_plan("a", "B")
    }

    /// [`plan_reply`] for `module`'s `/limit` in `project`.
    fn project_plan(module: &str, project: &str) -> PlanView {
        let mut fixture: Value = serde_json::from_slice(include_bytes!(
            "../../fixtures/config-settings-v1/project-plan-edit.json"
        ))
        .unwrap();
        let changeset = &mut fixture["reply"]["view"]["plan"]["changeset"];
        changeset["fields"] = json!([{
            "module_id": module, "project_id": project, "path": "/limit",
            "old": {"kind": "value", "value": 1}, "old_source": "default",
            "new": {"kind": "value", "value": 7}, "new_source": "project",
            "apply": "live", "reasons": []
        }]);
        let target = &mut changeset["apply_plan"]["project_file_approvals"][0]["target"];
        target["layer"] = json!("project");
        target["module"] = json!(module);
        target["project_id"] = json!(project);
        target.as_object_mut().unwrap().shift_remove("workspace_id");
        decode_plan(&serde_json::to_vec(&fixture["reply"]).unwrap()).unwrap()
    }

    #[test]
    fn settings_reads_dropped_plan_is_discarded_and_stale_base_closes_watch_before_refresh() {
        let (mut driver, mut data) = driver();
        let key = DraftKey::new("a", Level::Project("B".into()));
        let initial = poll(&mut driver, &mut data, Some(&key), None, false);
        take_schema(&mut data, "a".into(), Ok(schema()));
        answer_pair(&mut data, &read_for(&initial, &key), 5);
        stage(&mut data, &key, 7);
        let late = plan(&mut driver, &mut data, &key);
        let other = DraftKey::new("a", Level::User);
        poll(&mut driver, &mut data, Some(&other), None, false);
        let reply = plan_reply();
        let digest = reply.digest.clone();
        take_level_plan(&mut data, &late, review::PlanAnswer::Plan(reply));
        let back = poll(&mut driver, &mut data, Some(&key), None, false);
        assert!(back.contains(&Request::Discard(digest)));
        assert!(
            Driver::level_review(&data)
                .card(&data.settings, Driver::level_reads(&data), &key, HERE)
                .is_none()
        );
        answer_pair(&mut data, &read_for(&back, &key), 5);

        let again = plan(&mut driver, &mut data, &key);
        take_level_plan(&mut data, &again, review::PlanAnswer::BaseChanged);
        let refresh = poll(&mut driver, &mut data, Some(&key), None, false);
        assert!(
            matches!(refresh.as_slice(), [Request::Close, Request::Shows(read)] if read.key() == &key)
        );
        answer_pair(&mut data, &read_for(&refresh, &key), 6);
        // The draft doesn't move onto the newer read by itself: the review
        // that met the change is now the window's comparison of the two,
        // and only the person's Revise draft… moves it.
        let review = Driver::level_review(&data);
        assert_eq!(
            review.available(&data.settings, Driver::level_reads(&data), &key, HERE),
            Err(review::Waiting::Comparing)
        );
        assert_eq!(data.settings.drafts[&key].base_generation(), 5);
        let Some(review::Comparison {
            state: review::CompareState::Fresh(revision),
            ..
        }) = review.comparison(&data.settings, Driver::level_reads(&data), &key, HERE)
        else {
            panic!("the comparison should show the read after the refusal");
        };
        let level = &mut Shown::quiet(&mut data.settings_reads).levels;
        assert!(
            level
                .review
                .revise(&mut data.settings, &level.reads, &revision)
        );
        assert!(
            !poll(&mut driver, &mut data, Some(&key), None, false)
                .iter()
                .any(|request| matches!(request, Request::LevelPlan { .. })),
            "revising sends nothing"
        );
        assert_eq!(
            Driver::level_review(&data).available(
                &data.settings,
                Driver::level_reads(&data),
                &key,
                HERE
            ),
            Ok(())
        );
        assert_eq!(data.settings.drafts[&key].base_generation(), 6);
    }

    #[test]
    fn settings_reads_lost_apply_refreshes_its_hidden_level_after_reconnect_without_resending() {
        let (mut driver, mut data) = driver();
        let key = DraftKey::new("a", Level::Project("B".into()));
        let other = DraftKey::new("a", Level::User);
        let initial = poll(&mut driver, &mut data, Some(&other), None, false);
        take_schema(&mut data, "a".into(), Ok(schema()));
        answer_pair(&mut data, &read_for(&initial, &other), 5);
        stage(&mut data, &other, 8);
        let project = poll(&mut driver, &mut data, Some(&key), None, false);
        answer_pair(&mut data, &read_for(&project, &key), 5);
        stage(&mut data, &key, 7);
        let plan = plan(&mut driver, &mut data, &key);
        take_level_plan(&mut data, &plan, review::PlanAnswer::Plan(plan_reply()));
        // Model the reply to an already authorized send without sending a write.
        let level = &mut Shown::quiet(&mut data.settings_reads).levels;
        let operation = level
            .review
            .card(&data.settings, &level.reads, &key, HERE)
            .unwrap()
            .approve
            .unwrap();
        let apply = level
            .review
            .apply_sent(
                &data.settings,
                &level.reads,
                &operation.plan,
                &operation.operation,
            )
            .unwrap();
        level.applying = Some(apply.clone());
        poll(&mut driver, &mut data, Some(&other), None, false);
        connection_changed(&mut data, &ConnectionState::Dropped);
        let disconnected = poll(&mut driver, &mut data, Some(&other), None, false);
        assert!(
            !disconnected
                .iter()
                .any(|request| matches!(request, Request::Shows(_)))
        );
        assert!(Driver::level_review(&data).locked(&key));

        connection_changed(&mut data, &ConnectionState::Restored { epoch: 1 });
        let refresh = poll(&mut driver, &mut data, Some(&other), None, false);
        let recovered = read_for(&refresh, &key);
        assert!(Driver::level_review(&data).locked(&key));
        take_level_apply(&mut data, &apply, review::ApplyAnswer::Applied);
        assert!(
            data.settings.drafts.contains_key(&key),
            "a reply from the dropped send cannot clear the draft"
        );
        answer_pair(&mut data, &recovered, 6);
        assert!(!Driver::level_review(&data).locked(&key));
        assert_eq!(
            Driver::level_review(&data).notice(&key),
            Some(words::APPLY_NO_REPLY)
        );
        let later = poll(&mut driver, &mut data, Some(&other), None, false);
        assert!(
            !refresh
                .iter()
                .chain(&later)
                .any(|request| matches!(request, Request::LevelApply { .. }))
        );
        assert_eq!(
            data.settings.drafts[&other].held()[0].action,
            EditAction::Set(json!(8))
        );
    }

    /// An Everywhere plan from `plan-edit.json` made over to module `a`
    /// with these rows, under `digest`.
    fn everywhere_plan(rows: Value, digest: &str) -> PlanView {
        let mut fixture: Value = serde_json::from_slice(include_bytes!(
            "../../fixtures/config-settings-v1/plan-edit.json"
        ))
        .unwrap();
        let changeset = &mut fixture["reply"]["view"]["plan"]["changeset"];
        changeset["apply_plan"]["edit_plan"]["write_back"][0]["module_id"] = json!("a");
        changeset["fields"] = rows;
        let mut plan = decode_plan(&serde_json::to_vec(&fixture["reply"]).unwrap()).unwrap();
        plan.digest = digest.into();
        plan
    }

    /// `/limit` from the default 1 to 8 everywhere, as `project` sees it.
    fn limit_row(project: Option<&str>) -> Value {
        json!({
            "module_id": "a", "project_id": project, "path": "/limit",
            "old": {"kind": "value", "value": 1}, "old_source": "default",
            "new": {"kind": "value", "value": 8}, "new_source": "user",
            "apply": "live", "reasons": []
        })
    }

    fn everywhere_review(driver: &mut Driver, data: &mut Data, key: &DraftKey) -> review::PlanId {
        driver.plan_level(None, data, key, HERE);
        let requests = calls(driver);
        let [Request::LevelPlan { id, .. }] = requests.as_slice() else {
            panic!("expected one plan, got {requests:?}");
        };
        id.clone()
    }

    fn approval(data: &Data, key: &DraftKey) -> Option<Operation> {
        Driver::level_review(data)
            .card(&data.settings, Driver::level_reads(data), key, HERE)?
            .approve
            .map(|approve| approve.operation)
    }

    /// On a stamped install an Everywhere edit's plan can name every
    /// registered project, so the registry is read once for it even when
    /// the level menu never opened. A registered project's row is then
    /// checked and approvable; a project the registry doesn't list gets no
    /// Approve, its plan is discarded, and no apply goes out. A read that
    /// brings another value sets an open plan aside and discards it.
    #[test]
    fn settings_reads_everywhere_plans_check_projects_against_the_registry() {
        let (mut driver, mut data) = driver();
        take_modules(
            &mut data,
            decode_modules(
                &serde_json::to_vec(&json!({"stamped": true, "modules": [
                    {"module_id": "a", "status": "adopted", "gated": true}
                ]}))
                .unwrap(),
            )
            .unwrap(),
        );
        take_schema(&mut data, "a".into(), Ok(schema()));
        let user = DraftKey::new("a", Level::User);
        let initial = poll(&mut driver, &mut data, Some(&user), None, false);
        assert!(
            !initial.contains(&Request::Registry),
            "no edit names a project yet"
        );
        answer_pair(&mut data, &read_for(&initial, &user), 5);
        stage(&mut data, &user, 8);
        let registry_reads = |calls: &[Request]| {
            calls
                .iter()
                .filter(|request| **request == Request::Registry)
                .count()
        };
        assert_eq!(
            registry_reads(&poll(&mut driver, &mut data, Some(&user), None, false)),
            1
        );
        assert_eq!(
            registry_reads(&poll(&mut driver, &mut data, Some(&user), None, false)),
            0,
            "one read is waiting"
        );
        take_registry(
            &mut data,
            Some(
                serde_json::from_value(json!({"projects": [
                    {"projectId": "A", "workspaceId": "W", "name": "First"},
                    {"projectId": "B", "workspaceId": "W", "name": "Second"}
                ]}))
                .unwrap(),
            ),
        );
        assert_eq!(
            registry_reads(&poll(&mut driver, &mut data, Some(&user), None, false)),
            0
        );

        let registered = everywhere_review(&mut driver, &mut data, &user);
        take_level_plan(
            &mut data,
            &registered,
            review::PlanAnswer::Plan(everywhere_plan(
                json!([limit_row(None), limit_row(Some("B"))]),
                "sha256:registered",
            )),
        );
        assert_eq!(
            approval(&data, &user).map(|operation| operation.target),
            Some("sha256:registered".to_owned())
        );
        Shown::quiet(&mut data.settings_reads).levels.review.close();
        assert!(
            poll(&mut driver, &mut data, Some(&user), None, false)
                .contains(&Request::Discard("sha256:registered".into()))
        );

        let foreign = everywhere_review(&mut driver, &mut data, &user);
        take_level_plan(
            &mut data,
            &foreign,
            review::PlanAnswer::Plan(everywhere_plan(
                json!([limit_row(None), limit_row(Some("Z"))]),
                "sha256:foreign",
            )),
        );
        assert!(approval(&data, &user).is_none());
        assert_eq!(
            Driver::level_review(&data).set_aside(&user),
            Some(words::PLAN_UNVERIFIED)
        );
        let after = poll(&mut driver, &mut data, Some(&user), None, false);
        assert!(after.contains(&Request::Discard("sha256:foreign".into())));
        assert!(
            !after
                .iter()
                .any(|request| matches!(request, Request::LevelApply { .. }))
        );
        assert_eq!(data.settings.drafts[&user].held().len(), 1);

        let admitted = everywhere_review(&mut driver, &mut data, &user);
        take_level_plan(
            &mut data,
            &admitted,
            review::PlanAnswer::Plan(everywhere_plan(json!([limit_row(None)]), "sha256:admitted")),
        );
        assert!(approval(&data, &user).is_some());
        Shown::quiet(&mut data.settings_reads)
            .levels
            .due
            .insert(user.clone());
        let read = read_for(
            &poll(&mut driver, &mut data, Some(&user), None, false),
            &user,
        );
        let mut shown = answer_show(&read, Half::Shown, 5);
        shown.effective = json!({"limit": 3});
        shown.sources = [("/limit".to_owned(), "user".to_owned())].into();
        take_shows(
            &mut data,
            &read,
            Some(shown),
            Some(answer_show(&read, Half::Above, 5)),
        );
        assert!(approval(&data, &user).is_none());
        let after = poll(&mut driver, &mut data, Some(&user), None, false);
        assert!(after.contains(&Request::Discard("sha256:admitted".into())));
        assert_eq!(
            Driver::level_review(&data).set_aside(&user),
            Some(words::PLAN_BASE_CHANGED)
        );
        assert_eq!(
            Driver::level_review(&data).available(
                &data.settings,
                Driver::level_reads(&data),
                &user,
                HERE
            ),
            Ok(())
        );
    }

    /// A registry read that fails is not asked again on every poll; the next
    /// Review of the Everywhere edits asks once more, and only once.
    #[test]
    fn settings_reads_a_failed_registry_is_asked_again_only_by_the_next_review() {
        let (mut driver, mut data) = driver();
        take_modules(
            &mut data,
            decode_modules(
                &serde_json::to_vec(&json!({"stamped": true, "modules": [
                    {"module_id": "a", "status": "adopted", "gated": true}
                ]}))
                .unwrap(),
            )
            .unwrap(),
        );
        take_schema(&mut data, "a".into(), Ok(schema()));
        let user = DraftKey::new("a", Level::User);
        let initial = poll(&mut driver, &mut data, Some(&user), None, false);
        answer_pair(&mut data, &read_for(&initial, &user), 5);
        stage(&mut data, &user, 8);
        let registry_reads = |calls: &[Request]| {
            calls
                .iter()
                .filter(|request| **request == Request::Registry)
                .count()
        };
        assert_eq!(
            registry_reads(&poll(&mut driver, &mut data, Some(&user), None, false)),
            1
        );
        take_registry(&mut data, None);
        for _ in 0..2 {
            assert_eq!(
                registry_reads(&poll(&mut driver, &mut data, Some(&user), None, false)),
                0,
                "a failed read is not asked again by itself"
            );
        }
        everywhere_review(&mut driver, &mut data, &user);
        assert_eq!(
            registry_reads(&poll(&mut driver, &mut data, Some(&user), None, false)),
            1
        );
        assert_eq!(
            registry_reads(&poll(&mut driver, &mut data, Some(&user), None, false)),
            0
        );
    }

    /// A refused project's notice names the project from the registry. When
    /// neither the level picker's read nor the Projects page has named it,
    /// the page asks for the registry once, not on every poll, even while
    /// the answer still lacks the name.
    #[test]
    fn settings_reads_ask_the_registry_once_for_an_unnamed_refused_project() {
        let (mut driver, mut data) = driver();
        let demand = |unnamed: bool| {
            Demand::of(vec![WindowDemand {
                window: HERE,
                shown: true,
                key: None,
                opened_from: None,
                key_row: None,
                level_menu: false,
                looks_only: false,
                model_offers: None,
                model_names: Vec::new(),
                unnamed_projects: unnamed,
                searched: Vec::new(),
                searching: false,
                checking: false,
                budgets: false,
                budgets_key: None,
                level_key: None,
                account_order: None,
            }])
        };
        let registry_reads = |calls: &[Request]| {
            calls
                .iter()
                .filter(|request| **request == Request::Registry)
                .count()
        };
        driver.poll(None, &mut data, demand(false));
        assert_eq!(registry_reads(&calls(&mut driver)), 0);
        driver.poll(None, &mut data, demand(true));
        assert_eq!(registry_reads(&calls(&mut driver)), 1);
        driver.poll(None, &mut data, demand(true));
        assert_eq!(
            registry_reads(&calls(&mut driver)),
            0,
            "one read is waiting"
        );
        take_registry(
            &mut data,
            Some(
                serde_json::from_value(json!({"projects": [
                    {"projectId": "other", "workspaceId": "W", "name": "Other"}
                ]}))
                .unwrap(),
            ),
        );
        for _ in 0..3 {
            driver.poll(None, &mut data, demand(true));
            assert_eq!(registry_reads(&calls(&mut driver)), 0, "read once");
        }
    }

    /// A request only the person may cause is allowed for each window on
    /// its own before the windows' needs are put together. A window that
    /// only looks, beside an idle window that may ask, causes none; the
    /// window that may ask causes its own whatever the other does; and once
    /// it closes, its demand goes with it. A plan given back is sent for
    /// the window whose review it was, unless that window only looks.
    #[test]
    fn settings_reads_protected_requests_follow_each_windows_own_permission() {
        let window = |number: u64, looks_only: bool, picker: bool| WindowDemand {
            window: review::Owner(number),
            looks_only,
            shown: true,
            key: Some(DraftKey::new("a", Level::User)),
            opened_from: None,
            key_row: None,
            level_menu: false,
            model_offers: picker.then_some(number),
            model_names: if picker {
                vec![format!("named/{number}")]
            } else {
                Vec::new()
            },
            unnamed_projects: false,
            searched: Vec::new(),
            searching: false,
            checking: false,
            budgets: false,
            budgets_key: None,
            level_key: None,
            account_order: None,
        };
        let looking = Demand::of(vec![window(1, false, false), window(2, true, true)]);
        assert!(
            looking.model_offers().is_empty() && looking.model_names().is_empty(),
            "the window that only looks asks nothing"
        );
        let asking = Demand::of(vec![window(1, false, true), window(2, true, false)]);
        assert_eq!(
            asking.model_offers(),
            BTreeSet::from([1]),
            "the trusted window's own model choice reads"
        );
        assert_eq!(asking.model_names(), ["named/1"]);
        assert!(
            !asking.model_catalog(),
            "a model choice never asks for the catalog"
        );
        let closed = Demand::of(vec![window(2, true, true)]);
        assert!(closed.model_offers().is_empty(), "its demand went with it");
        assert!(looking.trusted(review::Owner(1)));
        assert!(!looking.trusted(review::Owner(2)));
        assert!(
            closed.trusted(review::Owner(1)),
            "a closed owner's plan still goes back"
        );
    }

    /// One window's search, with what it asks to have read.
    fn searching(number: u64, looks_only: bool, searched: Vec<DraftKey>) -> WindowDemand {
        WindowDemand {
            window: review::Owner(number),
            looks_only,
            shown: true,
            key: None,
            opened_from: None,
            key_row: None,
            level_menu: false,
            model_offers: None,
            model_names: Vec::new(),
            unnamed_projects: false,
            searched,
            searching: true,
            checking: false,
            budgets: false,
            budgets_key: None,
            level_key: None,
            account_order: None,
        }
    }

    /// A search asks for the model catalog only for a window that may make
    /// protected requests: a looks-only window's search, beside an idle
    /// window that may ask, causes none, and the demand ends with the
    /// search.
    #[test]
    fn settings_reads_a_search_asks_for_the_catalog_only_for_a_window_that_may_ask() {
        let idle = |number: u64| WindowDemand {
            searching: false,
            ..searching(number, false, Vec::new())
        };
        assert!(
            !Demand::of(vec![idle(1), searching(2, true, Vec::new())]).model_catalog(),
            "the window that only looks asks nothing through the trusted one"
        );
        assert!(Demand::of(vec![searching(1, false, Vec::new())]).model_catalog());
        assert!(!Demand::of(vec![idle(1)]).model_catalog());
    }

    /// Check a task names models from the model catalog Settings reads:
    /// a window showing it asks for the catalog, unless it only looks.
    #[test]
    fn settings_reads_check_a_task_asks_for_the_catalog_only_for_a_window_that_may_ask() {
        let checking = |number: u64, looks_only: bool| WindowDemand {
            searching: false,
            checking: true,
            ..searching(number, looks_only, Vec::new())
        };
        assert!(Demand::of(vec![checking(1, false)]).model_catalog());
        assert!(!Demand::of(vec![checking(1, true)]).model_catalog());
    }

    /// Each module a search asks for is read once while some window
    /// searches, however the typed words change what it asks for; a read
    /// that failed isn't asked again until the searches end; a module whose
    /// settings at that scope are held isn't read at all.
    #[test]
    fn settings_reads_a_search_reads_each_module_it_asks_for_once() {
        let (mut driver, mut data) = driver();
        let wanted = DraftKey::new("a", Level::User);
        let reads = |driver: &mut Driver, data: &mut Data, demand: Demand| {
            driver.poll(None, data, demand);
            calls(driver)
                .into_iter()
                .filter_map(|call| match call {
                    Request::Shows(read) => Some(read),
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        let search = |keys: Vec<DraftKey>| Demand::of(vec![searching(1, false, keys)]);
        let sent = reads(&mut driver, &mut data, search(vec![wanted.clone()]));
        assert_eq!(
            sent.iter().map(levels::Read::key).collect::<Vec<_>>(),
            [&wanted]
        );
        take_shows(&mut data, &sent[0], None, None);
        for keys in [vec![], vec![wanted.clone()], vec![wanted.clone()]] {
            assert!(
                reads(&mut driver, &mut data, search(keys)).is_empty(),
                "neither typing nor a failed read asks again"
            );
        }
        let ended = Demand::of(vec![WindowDemand {
            searching: false,
            ..searching(1, false, Vec::new())
        }]);
        assert!(reads(&mut driver, &mut data, ended).is_empty());
        assert_eq!(
            reads(&mut driver, &mut data, search(vec![wanted.clone()])).len(),
            1,
            "a new search asks once more"
        );
    }

    fn watches(calls: &[Request]) -> usize {
        calls
            .iter()
            .filter(|request| **request == Request::Watch)
            .count()
    }

    /// Sign-ins & keys, shown alone, holds the one settings watch open for
    /// the vault's sync setting and asks for nothing else Settings reads:
    /// its polls ask exactly what an idle poll asks, and the watch. With
    /// Settings shown in another window too there is still one watch.
    #[test]
    fn sign_ins_alone_opens_the_one_watch_and_asks_nothing_else_of_settings() {
        let (mut idle, mut idle_data) = driver();
        let (mut sign_ins, mut data) = driver();
        let mut asked = Vec::new();
        let mut idle_asked = Vec::new();
        for _ in 0..3 {
            idle.poll(None, &mut idle_data, Demand::of(Vec::new()));
            idle_asked.extend(calls(&mut idle));
            sign_ins.poll(
                None,
                &mut data,
                Demand::of(Vec::new()).with_watch_alone(true),
            );
            asked.extend(calls(&mut sign_ins));
        }
        assert_eq!(watches(&idle_asked), 0);
        assert_eq!(watches(&asked), 1, "{asked:?}");
        let others = asked
            .into_iter()
            .filter(|request| *request != Request::Watch)
            .collect::<Vec<_>>();
        assert_eq!(others, idle_asked, "Sign-ins asked Settings for more");

        // Settings shown in a second window shares the one watch.
        let settings = WindowDemand {
            window: HERE,
            shown: true,
            key: None,
            opened_from: None,
            key_row: None,
            level_menu: false,
            looks_only: false,
            model_offers: None,
            model_names: Vec::new(),
            unnamed_projects: false,
            searched: Vec::new(),
            searching: false,
            checking: false,
            budgets: false,
            budgets_key: None,
            level_key: None,
            account_order: None,
        };
        sign_ins.poll(
            None,
            &mut data,
            Demand::of(vec![settings]).with_watch_alone(true),
        );
        assert_eq!(watches(&calls(&mut sign_ins)), 0, "a second watch opened");
    }

    /// The details of a Fonso that follows Settings ask for the one level that
    /// holds for it, once, and again when the module says that it changed.
    #[test]
    fn details_read_the_level_they_follow_once_and_after_each_change() {
        let (mut driver, mut data) = driver();
        let key = DraftKey::new("prefrontal", Level::Project("P".into()));
        let window = || searching(1, true, Vec::new()).with_level(Some(key.clone()));
        let mut asked = Vec::new();
        let mut poll = |driver: &mut Driver, data: &mut Data| {
            driver.poll(None, data, Demand::of(vec![window()]));
            asked.extend(calls(driver));
            std::mem::take(&mut asked)
        };
        let mut first = Vec::new();
        for _ in 0..3 {
            first.extend(poll(&mut driver, &mut data));
        }
        let shows = |calls: &[Request]| {
            calls
                .iter()
                .filter(|call| matches!(call, Request::Shows(read) if *read.key() == key))
                .count()
        };
        assert_eq!((watches(&first), shows(&first)), (1, 1), "{first:?}");
        answer_pair(&mut data, &read_for(&first, &key), 1);
        assert_eq!(shows(&poll(&mut driver, &mut data)), 0, "it is read");
        take_watch(
            &mut data,
            alfonso_core::wire::settings::decode_watch(
                &serde_json::to_vec(&json!({
                    "event": "change", "module_id": "prefrontal", "status": "adopted",
                }))
                .unwrap(),
            )
            .unwrap()
            .unwrap(),
        );
        let mut again = Vec::new();
        for _ in 0..3 {
            again.extend(poll(&mut driver, &mut data));
        }
        assert_eq!(shows(&again), 1, "{again:?}");
    }

    /// A change to the Credential Vault's settings, and a resync, make its
    /// sync setting as last read unproven; another module's change doesn't.
    /// So does the watch opening, which may have missed one.
    #[test]
    fn the_vault_settings_count_moves_on_the_vaults_change_and_on_a_watch_gap() {
        let (mut sign_ins, mut data) = driver();
        let start = vault_settings_seen(&data);
        sign_ins.poll(
            None,
            &mut data,
            Demand::of(Vec::new()).with_watch_alone(true),
        );
        let opened = vault_settings_seen(&data);
        assert!(opened > start, "the watch opening is a gap");
        let change = |module: &str| {
            alfonso_core::wire::settings::decode_watch(
                &serde_json::to_vec(&json!({
                    "event": "change", "module_id": module, "status": "adopted",
                }))
                .unwrap(),
            )
            .unwrap()
            .unwrap()
        };
        take_watch(&mut data, change("routing"));
        assert_eq!(vault_settings_seen(&data), opened);
        take_watch(&mut data, change("claustrum"));
        assert!(vault_settings_seen(&data) > opened);
    }

    /// A later read of the model list that fails leaves the list read before
    /// in place; only a first read that fails leaves none.
    #[test]
    fn a_failed_read_keeps_the_model_list_read_before() {
        let (_, mut data) = driver();
        take_models(&mut data, Err(()));
        assert!(matches!(data.settings_reads.models, Some(Err(()))));
        let list = |id: &str| {
            Ok(vec![ModelEntry {
                id: id.into(),
                name: None,
                provider: "Example".into(),
                retired: false,
            }])
        };
        take_models(&mut data, list("example/one"));
        take_models(&mut data, Err(()));
        assert_eq!(data.settings_reads.models, Some(list("example/one")));
        take_models(&mut data, list("example/two"));
        assert_eq!(data.settings_reads.models, Some(list("example/two")));
    }
}
