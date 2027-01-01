//! Runs the Settings watch and reads from the window's poll, not its draw.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::sync::Arc;
use std::time::{Duration, Instant};

use alfonso_core::gate::Operation;
use alfonso_core::panes::settings::state::SettingsState;
use alfonso_core::panes::settings::{
    self as settings, Visibility, editing, levels, remember_modules, review, search, setup,
};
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

pub(crate) use model_offers::{
    Answer as ModelAnswer, List as ModelList, Source as ModelSource, take_model_names,
    take_model_offers, take_speech_models, take_task_models,
};

#[derive(Default)]
pub(crate) struct Driver {
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) replay_link: bool,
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
    module_entry_inputs: Option<(u64, u64)>,
    opening_list_at: Option<Instant>,
    list_inputs: Option<(bool, u64, u64)>,
    saved_list: Option<crate::state::saved_files::SettingsListFile>,
    saved_list_inputs: Option<([u64; 3], settings::Listed, bool)>,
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
    TaskModels {
        attempt: u64,
        query: wire::ladder_choices::Query,
    },
    SpeechModels {
        attempt: u64,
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
    opening_list: Option<OpeningList>,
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

struct OpeningList {
    saved: Option<crate::state::saved_files::SettingsList>,
    released: bool,
}

#[derive(Default)]
struct LevelInbox {
    reads: levels::Reads,
    review: review::LevelReview,
    /// The modules and levels in sight in some window, each with the
    /// project the window showing it was opened from.
    shown: BTreeMap<DraftKey, Option<String>>,
    review_levels: Vec<DraftKey>,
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
    /// A visible spending card or paused chat needs a name from the vault.
    spend_sign_ins: bool,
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
        super::update::describe_drain(data, false);
        super::settings_safety::describe(data, None);
        super::routing_page::connection_changed(data);
    }
}

impl Data {
    pub fn operator_prompt(&self) -> Option<&rules::OperatorPrompt> {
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
    review_levels: Vec<DraftKey>,
    spend_sign_ins: bool,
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
    /// What this window's model picker still needs and which service supplies it.
    model_offers: Option<(u64, ModelSource)>,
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
            review_levels: Vec::new(),
            spend_sign_ins: false,
        }
    }

    /// Also reads the effective settings that an open review follows.
    pub(crate) fn with_review_level(mut self, key: Option<DraftKey>) -> Self {
        self.review_levels.extend(key);
        self
    }

    /// The demand with a place shown in some window, or not, that needs only
    /// the watch.
    pub(crate) fn with_watch_alone(mut self, shown: bool) -> Self {
        self.watch_alone = shown;
        self
    }

    pub(crate) fn with_spend_sign_ins(mut self, shown: bool) -> Self {
        self.spend_sign_ins = shown;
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

    /// The levels the shown details and Catalog reviews follow. Nothing is
    /// edited there, so no project's own part of the person's settings is
    /// read with them.
    fn level_keys(&self) -> impl Iterator<Item = &DraftKey> {
        self.windows
            .iter()
            .filter_map(|window| window.level_key.as_ref())
            .chain(&self.review_levels)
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

    /// Only windows that may make protected requests can ask for models.
    fn model_offers(&self) -> BTreeMap<u64, &ModelSource> {
        self.windows
            .iter()
            .filter(|window| !window.looks_only)
            .filter_map(|window| {
                window
                    .model_offers
                    .as_ref()
                    .map(|(id, source)| (*id, source))
            })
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
    pub(crate) fn with_model_offers(mut self, attempt: Option<(u64, ModelSource)>) -> Self {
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
        #[cfg(any(test, feature = "test-support"))]
        if self.replay_link {
            return _data.link.is_connected();
        }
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

    pub(crate) fn level_retry_waiting(data: &Data, key: &DraftKey) -> bool {
        let level = &data.settings_reads.levels;
        // A missing schema still has its own retry even if the value read
        // is already out. Only dim a link when neither can be started.
        let can_retry_schema = matches!(data.settings.schemas.get(&key.module_id), Some(Err(_)))
            && !level.schemas_reading.contains(&key.module_id);
        level.reading.contains(key) && !can_retry_schema
    }

    #[cfg(test)]
    pub(crate) fn test_effective_user_setting(
        data: &mut Data,
        key: DraftKey,
        effective: serde_json::Value,
    ) {
        use serde_json::json;

        let epoch = data
            .sign_ins_transport_epoch
            .expect("a Settings connection");
        let generation = data
            .settings
            .show_pairs
            .get(&key)
            .map_or(1, |pair| pair.shown.base_generation + 1);
        let inbox = &mut *data.settings_reads;
        inbox.transport = Transport::Restored(epoch);
        let level = &mut inbox.levels;
        level.shown.insert(key.clone(), None);
        level.due.remove(&key);
        level.schemas_requested.insert(key.module_id.clone());
        data.settings.schemas.insert(
            key.module_id.clone(),
            Ok(Schema {
                module_id: key.module_id.clone(),
                schema_digest: "test-schema".into(),
                raw: json!({}),
                fields: Vec::new(),
                dependencies: Vec::new(),
            }),
        );
        let read = level.reads.begin(key.clone(), None, &[], 0).unwrap();
        for (half, through, values) in [
            (levels::Half::Shown, None, effective),
            (levels::Half::Above, Some("fleet"), json!({})),
        ] {
            let show = serde_json::from_value(json!({
                "module_id": key.module_id, "through": through, "project_id": null,
                "base_generation": generation, "effective": values, "sources": {},
                "layers": [], "stamped": true,
            }))
            .unwrap();
            assert!(
                level
                    .reads
                    .receive(&mut data.settings, &read, half, Some(show))
            );
        }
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
        if affected_module {
            Self::remote_builds_proof_for_press(s);
        }
        Self::review_visibility(&s.data, key)
    }

    /// What a review can act on, not what the Settings pane can display.
    /// A check from a different account cannot make an old draft writable.
    pub(crate) fn review_visibility(data: &Data, key: &DraftKey) -> Visibility {
        if Self::remote_builds_draft_replaced(data, key) {
            Visibility::default()
        } else {
            eligibility::strict_visibility(data)
        }
    }

    pub(crate) fn remote_builds_draft_replaced(data: &Data, key: &DraftKey) -> bool {
        let account = data.remote_builds.account_revision();
        data.settings.drafts.get(key).is_some_and(|draft| {
            draft.edits_remote_builds(key)
                && (account.is_none() || draft.remote_builds_account() != account)
        })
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

    /// Settings changes don't announce a newly registered project. Keep the
    /// current choices visible, but request one new list per opening, even
    /// when a second window already has its picker open.
    pub(crate) fn scope_picker_opened(s: &mut App) {
        let registry = &mut Shown::quiet(&mut s.data.settings_reads).levels.registry;
        registry.due = true;
        registry.failed &= registry.list.is_some();
        s.wake_for_poll();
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
        let visibility = Self::review_visibility(data, key);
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
        let account = data.remote_builds.account_revision();
        let visibility = Visibility::new(account.is_some());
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
        let changed = fold.press(
            feature,
            &mut data.settings,
            &data.settings_reads.levels.reads,
            key,
            on,
        );
        if changed && let Some(draft) = data.settings.drafts.get_mut(key) {
            draft.bind_remote_builds(key, account);
        }
        changed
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
        // Discard changes only the draft; an account-bound edit can be
        // discarded even when no current check permits a review.
        if !crate::panes::settings::visibility(s).draft_page_allowed(&s.data.settings, key) {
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
        let visibility = Self::review_visibility(&s.data, key);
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

    pub(crate) fn start_listing(
        data: &mut Data,
        saved: Option<&crate::state::saved_files::SettingsList>,
    ) {
        let entries = saved
            .into_iter()
            .flat_map(|list| &list.modules)
            .map(|row| settings::ModuleEntry {
                module_id: row.id.clone(),
                title: row.title.clone(),
                icon: row.icon.clone(),
                gated: false,
            })
            .collect();
        settings::start_module_entries(&mut data.settings, entries);
        data.remote_builds
            .restore_display(saved.and_then(|list| list.remote_builds.clone()));
        data.settings_reads.opening_list = Some(OpeningList {
            saved: saved.cloned(),
            released: false,
        });
    }

    pub(crate) fn with_list_file(
        saved_list: Option<crate::state::saved_files::SettingsListFile>,
    ) -> Self {
        Self {
            saved_list,
            ..Self::default()
        }
    }

    pub(crate) fn listing_in_file(data: &Data) -> Option<&crate::state::saved_files::SettingsList> {
        data.settings_reads.opening_list.as_ref()?.saved.as_ref()
    }

    pub(crate) fn manages_listing(data: &Data) -> bool {
        data.settings_reads.opening_list.is_some()
    }

    pub(crate) fn listing_warming(data: &Data) -> bool {
        data.settings_reads
            .opening_list
            .as_ref()
            .is_some_and(|opening| !opening.released && opening.saved.is_none())
    }

    pub(crate) fn save_listing(s: &mut App, window: impl Which) {
        if s.settings_reads.saved_list.is_none()
            || s.windows.get(window).gate.looks_only()
            || !s.data.link.is_connected()
            || !s
                .data
                .settings_reads
                .opening_list
                .as_ref()
                .is_some_and(|opening| opening.released)
            || !matches!(s.data.settings.modules, Some(Ok(_)))
        {
            return;
        }
        let own = crate::panes::settings::own_pages(s);
        let import = crate::panes::settings::import_listed(s);
        let inputs = (
            [
                Shown::version(&s.data.settings),
                Shown::version(&s.data.module_names),
                Shown::version(&s.data.remote_builds),
            ],
            own,
            import,
        );
        if s.settings_reads.saved_list_inputs != Some(inputs) {
            let list = crate::panes::settings::list_picture(s, own, import);
            s.settings_reads.saved_list.as_mut().unwrap().keep(list);
            s.settings_reads.saved_list_inputs = Some(inputs);
        }
    }

    fn poll_listing(
        &mut self,
        data: &mut Data,
        linked: bool,
        now: Instant,
    ) -> (bool, Option<Duration>) {
        let Some(opening) = Shown::peek(&data.settings_reads).opening_list.as_ref() else {
            return (false, None);
        };
        let admitted = |state: &SettingsState, names: &wire::health::ModuleNames, module: &str| {
            state
                .schemas
                .get(module)
                .is_some_and(|answer| answer.is_ok() || names.runs(module) != Some(false))
        };
        let state = Shown::peek(&data.settings);
        let names = Shown::peek(&data.module_names);
        let mut release = opening.released;
        let mut due = None;
        if !release && linked {
            let deadline = *self
                .opening_list_at
                .get_or_insert(now + Duration::from_secs(1));
            let cold_answered = opening.saved.is_none()
                && state.modules.as_ref().is_some_and(|answer| match answer {
                    Ok(list) => list
                        .modules
                        .iter()
                        .all(|row| admitted(state, names, &row.module_id)),
                    Err(why) => why != rules::NO_LINK,
                });
            release = deadline <= now || cold_answered;
            if !release {
                due = Some(deadline - now);
            }
        }
        let released = release && !opening.released;
        let mut changed = false;
        if released {
            Shown::apply(&mut data.settings_reads, |inbox| {
                inbox.opening_list.as_mut().unwrap().released = true;
                true
            });
        }
        let inputs = (
            release,
            Shown::version(&data.settings),
            Shown::version(&data.module_names),
        );
        if self.list_inputs != Some(inputs) {
            Shown::apply(&mut data.settings, |state| {
                let ready = state
                    .schemas
                    .iter()
                    .filter(|(module, _)| admitted(state, names, module))
                    .map(|(module, _)| module.clone())
                    .collect::<BTreeSet<_>>();
                changed = settings::publish_module_entries(state, names, release, |entry| {
                    ready.contains(&entry.module_id)
                });
                changed
            });
            self.list_inputs = Some((release, Shown::version(&data.settings), inputs.2));
        }
        (changed || released, due)
    }

    pub(crate) fn poll(
        &mut self,
        live: Option<&Live>,
        data: &mut Data,
        demand: Demand,
    ) -> (bool, Option<Duration>) {
        // The daemon's health roster can confirm an uninstall without another settings list.
        let inputs = (
            Shown::version(&data.health),
            Shown::version(&data.module_names),
        );
        let mut changed = false;
        if self.module_entry_inputs != Some(inputs) {
            self.module_entry_inputs = Some(inputs);
            let (health, names) = (Shown::peek(&data.health), Shown::peek(&data.module_names));
            Shown::apply(&mut data.settings, |state| {
                changed = update_module_entries(state, health, names);
                changed
            });
        }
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
            self.poll_levels(live, data, shown || demand.spend_sign_ins);
            due
        } else {
            None
        };
        let mut close_due = None;
        // Sign-ins & keys and the command list hold the watch open too, and
        // ask for no level, model or schema.
        // The Fonso details and Catalog reviews that follow a setting hold
        // the watch open and read the levels they show.
        let wanted = shown
            || demand.watch_alone
            || demand.level_keys().next().is_some()
            || super::speech_models::wants_watch(data);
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
                changed |= data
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
        let (listing_changed, listing_due) =
            self.poll_listing(data, linked && data.link.is_connected(), now);
        (
            changed || listing_changed,
            close_due
                .into_iter()
                .chain(warm_due)
                .chain(offers_due)
                .chain(schemas_due)
                .chain(listing_due)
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
            let previous =
                std::mem::replace(&mut level.review_levels, demand.review_levels.clone());
            // If all the reviews have closed, don't start a queued read
            // unless another page or draft still needs it.
            for key in previous.into_iter().filter(|key| {
                !keys.contains_key(key)
                    && !state.drafts.contains_key(key)
                    && !level.searched.contains(key)
            }) {
                level.due.remove(&key);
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
            // A failed read leaves the list absent. Still ask only when the
            // need comes into sight, not at every poll while it stays there.
            if demand.spend_sign_ins && !level.spend_sign_ins && cold && !level.vault_reading {
                level.vault_due = true;
            }
            level.spend_sign_ins = demand.spend_sign_ins;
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

    fn poll_levels(&mut self, live: Option<&Live>, data: &mut Data, vault_shown: bool) {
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
        if vault_shown && level.vault_due && !level.vault_reading {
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
                                        d.plan_level_all,
                                        d.drain_now,
                                    )
                                })
                        } else {
                            rules::describe_typed(&consumer).await.map(|d| {
                                (
                                    d.disk,
                                    d.operator_prompt,
                                    d.operator_prompt_setup,
                                    d.plan_level_all,
                                    d.drain_now,
                                )
                            })
                        };
                        if consumer.current_epoch() != epoch {
                            return;
                        }
                        match answer {
                            Ok((
                                disk,
                                prompt,
                                operator_prompt_setup,
                                plan_level_all,
                                drain_now,
                            )) => {
                                if !out.change(move |data| {
                                    if data.settings_reads.transport == transport {
                                        take_news(data, rules::News::Disk(disk));
                                        take_operator_prompt_offer(
                                            data,
                                            prompt,
                                            operator_prompt_setup,
                                        );
                                        super::settings_safety::describe(
                                            data,
                                            Some(plan_level_all),
                                        );
                                        super::update::describe_drain(data, drain_now);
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
                                            super::update::describe_drain(data, false);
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
            Request::TaskModels { attempt, query } => {
                let task = live.runtime.spawn(async move {
                    let result = query
                        .read(&consumer, Op::RoutingLadderChoices.module())
                        .await;
                    if let Err(failure) = &result {
                        alfonso_core::log_line!("settings: reading a task’s models: {failure:?}");
                    }
                    out.change(move |data| take_task_models(data, attempt, result.ok()));
                });
                self.offers.running(attempt, task.abort_handle());
            }
            Request::SpeechModels { attempt } => {
                let task = live.runtime.spawn(async move {
                    let result = wire::voice::engines::read(&consumer).await;
                    out.change(move |data| take_speech_models(data, attempt, result));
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
    super::speech_models::settings_watch_lost(data);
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

fn update_module_entries(
    state: &mut SettingsState,
    health: &wire::health::Health,
    names: &wire::health::ModuleNames,
) -> bool {
    let roster = health.held_roster();
    remember_modules(state, names, |id| {
        roster.is_none_or(|rows| rows.iter().any(|row| row.module_id == id))
    })
}

pub(crate) fn take_modules(data: &mut Data, list: Modules) {
    if !data.settings_reads.watch_resynced {
        Shown::apply(&mut data.settings, |state| {
            alfonso_core::panes::settings::state::take_watch(state, WatchEvent::Resync(list))
                | update_module_entries(
                    state,
                    Shown::peek(&data.health),
                    Shown::peek(&data.module_names),
                )
        });
    }
}

pub(crate) fn take_watch(data: &mut Data, event: WatchEvent) {
    super::speech_models::settings_watch(data, &event);
    super::settings_waiting::project_watch(data, &event);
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
        let changed = alfonso_core::panes::settings::state::take_watch(state, event);
        if changed {
            inbox.levels.reads.personal_watch_changed(state);
        }
        changed
            | (snapshot
                && update_module_entries(
                    state,
                    Shown::peek(&data.health),
                    Shown::peek(&data.module_names),
                ))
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

#[cfg(test)]
tests_in! { settings_reads: mod tests; }
