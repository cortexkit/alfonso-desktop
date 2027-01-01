//! Which of Subconscious's modules need the person's attention, as the `ck`
//! TUI shows it. Two reads that Subconscious answers itself, not through a
//! module: `supervisor.health`, each module's
//! stored health record, which the supervisor answers without probing, so it
//! is cheap to read again; and `supervisor.list`, the roster, which says a
//! module failed, or that the person turned it off. A module provides a
//! `summary` for the person and may provide `detail` for troubleshooting.
//! Both are shown as written; only `status` and the roster's state are counted.

use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;

use subc_client_rs::{CatalogList, ConnectionState, SubcConsumer, SupervisorEntry};
pub use subc_control::SupervisorHealthEntry;
pub use subc_control::SupervisorHealthReport;
use subc_control::{SupervisorHealthStatus, TerminalExitKind};
use subc_protocol::session::Causes;

use super::analytics::report::WORKER_FOLDERS_CAPABILITY;
use super::setting_status::fleet_computers::{LIST_CAPABILITY, READ_CAPABILITY};
use super::shared_permissions_use;
use super::start_anew::{IdentityError, Report as IdentityReport};
use super::{Link, reconnect};

/// The page about CortexKit's modules on this computer, by its title: their
/// health, the brain they make up, and each one's details. The command list
/// names it the same.
pub const STATUS_PAGE_PLACE: &str = "CortexKit on this computer";
pub const MODULES_COMMAND: &str = STATUS_PAGE_PLACE;

pub const SUPERVISOR_DRAIN_NOW: &str = "supervisor.drain_now";

pub fn offers_drain_now(subc_ops: &[String]) -> bool {
    subc_ops.iter().any(|op| op == SUPERVISOR_DRAIN_NOW)
}

/// Module labels and the live service declarations used by the window.
/// A label or an icon is never evidence that a module supports an operation.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct ModuleNames {
    marks: HashMap<String, ModuleMark>,
    routing: Option<String>,
    /// The provider of routing before the modules were listed again.
    routing_before: Option<String>,
    routing_page: bool,
    analytics_origin: bool,
    shared_credit_history: bool,
    report_worker_folders: bool,
    tracker_spawn: Option<u64>,
    start_anew: bool,
    shared_permissions_use: bool,
    command_card_presence: bool,
    permissions_revoke_all: bool,
    permissions_went_back: bool,
    answer_history: bool,
    worker_control: bool,
    relocate_root: bool,
    local_token_keys: bool,
    vault_signs_lifts: bool,
    rules_prepare: bool,
    settings_approval: Option<bool>,
    backup_enable: Option<bool>,
    setting_lists: bool,
    fleet_computers_read: bool,
    media_providers: Option<BTreeSet<String>>,
    media_providers_before: Option<BTreeSet<String>>,
    /// What Voice and Media last listed, for the notes beside call models.
    call_models: Option<BTreeSet<String>>,
    /// Transcription and live calls can use different models of the same provider.
    speech_models: Option<BTreeSet<String>>,
    reads_engines: bool,
    /// The modules that run and take calls. None before the first list.
    running: Option<BTreeSet<String>>,
    release_install: bool,
    relisting: bool,
}

/// The engines Voice and Media declares in the daemon's catalog. That
/// declaration is, byte for byte, what the module answers `role.describe`
/// with. It lists usable engines, not the reason another engine is missing.
fn media_engines(catalog: &CatalogList) -> Option<&Vec<serde_json::Value>> {
    let service = catalog
        .modules
        .iter()
        .find(|row| row.module_id == super::Op::ColliculusResult.module())?;
    let declaration = service.role_declarations.get("media-provider/v1")?;
    declaration.get("engines")?.as_array()
}

/// The declared engines for one task, as a setting writes one: the
/// provider, a slash, then the model unchanged. An engine that doesn't say
/// both isn't counted.
fn media_models(catalog: &CatalogList, task: &str) -> Option<BTreeSet<String>> {
    let named = |engine: &serde_json::Value| {
        let kind = engine.get("kind")?.as_str()?;
        let provider = engine.get("provider")?.as_str()?;
        let model = engine.get("model")?.as_str()?;
        // The declaration names the provider of the key. The call setting
        // uses the same service name for either OpenAI key type.
        let provider = match provider {
            "openai-platform" => "openai",
            other => other,
        };
        (kind == task).then(|| format!("{provider}/{model}"))
    };
    Some(media_engines(catalog)?.iter().filter_map(named).collect())
}

/// A batch request limit applies to a provider, not one engine. Several
/// engines can use the same provider. Local engines are exempt.
fn media_providers(catalog: &CatalogList) -> Option<BTreeSet<String>> {
    let mut providers = BTreeSet::new();
    for engine in media_engines(catalog)? {
        if !engine.get("local")?.as_bool()? {
            let id = engine.get("provider")?.as_str()?;
            if id.is_empty() || id.trim() != id {
                return None;
            }
            providers.insert(id.to_owned());
        }
    }
    Some(providers)
}

#[derive(Debug, PartialEq, Eq)]
struct ModuleMark {
    display_name: Option<String>,
    module_name: Option<String>,
    icon: Option<String>,
    version: Option<String>,
    declares_routing: bool,
    confirm_operations: Option<Vec<String>>,
}

impl ModuleNames {
    pub fn from_catalog(catalog: &CatalogList) -> Self {
        // A stopped module has no origin. A running one without a confirmed
        // release may be a local build, even if it is not ready for calls yet.
        let mut running = catalog
            .modules
            .iter()
            .filter(|row| row.is_running())
            .peekable();
        let release_install = running.peek().is_some()
            && running.all(|row| row.origin == Some(subc_control::CatalogOrigin::Release));
        Self {
            release_install,
            relocate_root: super::provider_of(catalog, "project-relocate-root/v1")
                .is_ok_and(|id| id == super::Op::ProjectRelocateRoot.module())
                && super::served::serves(catalog, super::Op::ProjectRelocateRoot),
            routing: super::routing_provider(catalog).ok(),
            analytics_origin: super::provider_of(catalog, "analytics-origin/v1")
                .is_ok_and(|id| id == super::Op::SpendReport.module()),
            shared_credit_history: super::provider_of(catalog, "shared-credit-history/v1")
                .is_ok_and(|id| id == super::Op::SpendReport.module()),
            report_worker_folders: super::provider_of(catalog, WORKER_FOLDERS_CAPABILITY)
                .is_ok_and(|id| id == super::Op::SpendReport.module()),
            tracker_spawn: catalog
                .modules
                .iter()
                .find(|row| row.module_id == super::Op::SpendReport.module())
                .and_then(|row| row.spawn),
            start_anew: super::served::serves(catalog, super::Op::CallosumStartAnew),
            shared_permissions_use: super::served::serves(
                catalog,
                super::Op::CallosumSharedPermissionsUse,
            ),
            routing_page: super::provider_of(catalog, super::routing_page::CAPABILITY)
                .is_ok_and(|id| id == super::Op::RoutingSettingsPage.module()),
            local_token_keys: super::provider_of(catalog, "token-key-local-create/v1")
                .is_ok_and(|id| id == super::Op::VaultKeyCreate.module()),
            vault_signs_lifts: super::provider_of(
                catalog,
                super::paired_approval::vault_kept::SIGNS_LIFTS,
            )
            .is_ok_and(|id| id == super::Op::VaultApproverSign.module()),
            rules_prepare: super::served::serves(catalog, super::Op::ConnectionRulePrepare),
            settings_approval: Some(
                super::provider_of(catalog, crate::settings_card_approval::CAPABILITY)
                    .is_ok_and(|id| id == super::Op::ConsentAnswer.module()),
            ),
            backup_enable: Some(super::served::serves(catalog, super::Op::BackupEnable)),
            setting_lists: super::provider_of(catalog, LIST_CAPABILITY)
                .is_ok_and(|id| id == super::Op::FleetSettingPublish.module()),
            fleet_computers_read: super::provider_of(catalog, READ_CAPABILITY)
                .is_ok_and(|id| id == super::Op::CallosumFleetComputersRead.module()),
            media_providers: media_providers(catalog),
            media_providers_before: None,
            call_models: media_models(catalog, "realtime"),
            speech_models: media_models(catalog, "transcribe"),
            reads_engines: super::served::serves(catalog, super::Op::ColliculusEngines),
            command_card_presence: super::provider_of(catalog, "sandbox-escape-card-presence/v1")
                .is_ok_and(|id| id == super::Op::ConsentAnswer.module()),
            permissions_revoke_all: super::provider_of(catalog, "permissions-revoke-all/v1")
                .is_ok_and(|id| id == super::Op::PermissionsList.module()),
            permissions_went_back: super::provider_of(catalog, "permissions-went-back/v1")
                .is_ok_and(|id| id == super::Op::PermissionsWentBackSeen.module()),
            answer_history: super::provider_of(catalog, super::answer_history::CAPABILITY)
                .is_ok_and(|id| id == super::Op::ConsentHistory.module()),
            worker_control: super::provider_of(catalog, "worker-control/v1")
                .is_ok_and(|id| id == super::Op::CoreWorkerControl.module()),
            running: Some(
                catalog
                    .modules
                    .iter()
                    .filter(|row| row.is_running() && row.ready)
                    .map(|row| row.module_id.clone())
                    .collect(),
            ),
            relisting: false,
            routing_before: None,
            marks: catalog
                .modules
                .iter()
                .map(|row| {
                    (
                        row.module_id.clone(),
                        ModuleMark {
                            display_name: row.display_name.clone(),
                            module_name: row.module_name.clone(),
                            icon: row.icon.clone(),
                            version: row.module_version.clone(),
                            confirm_operations: row.confirm_operations.clone(),
                            declares_routing: row.capabilities.as_ref().is_some_and(|caps| {
                                caps.provides
                                    .iter()
                                    .any(|name| name == super::ROUTING_CAPABILITY)
                            }),
                        },
                    )
                })
                .collect(),
        }
    }

    pub fn confirm_operations(&self, module: &str) -> Option<&[String]> {
        if self.relisting {
            return None;
        }
        self.marks.get(module)?.confirm_operations.as_deref()
    }

    /// Settings uses the same provider as routing calls, even if it has no
    /// display name. No provider is selected while the answer is ambiguous.
    pub fn routing(&self) -> Option<&str> {
        self.routing.as_deref()
    }

    /// The module to draw as the provider of routing: the last one known
    /// while the modules are listed again, which happens each time one of
    /// them starts or stops. It permits nothing; [`Self::routing`] does.
    pub fn routing_drawn(&self) -> Option<&str> {
        let before = self.routing_before.as_deref();
        self.routing().or(before.filter(|_| self.relisting))
    }

    /// Whether AI Model Routing's own settings page can be asked for: the
    /// module the page's calls go to is the one running provider both of
    /// the page and of routing. While another module provides routing, that
    /// page would show and change settings no job uses.
    pub fn routing_page(&self) -> bool {
        self.routing_page && self.routing() == Some(super::Op::RoutingSettingsPage.module())
    }

    /// Settings must not offer to set `/accounts/metered_fallback` globally
    /// even when the routing provider stops or two modules claim the role.
    /// Only [`Self::routing`] identifies the active provider.
    pub fn declares_routing(&self, module: &str) -> bool {
        self.marks
            .get(module)
            .is_some_and(|mark| mark.declares_routing)
    }

    /// Older Approvals releases check every local command grant, regardless
    /// of the card. Only the service taking the answer can opt out of that.
    pub fn command_card_presence(&self) -> bool {
        self.command_card_presence
    }

    /// Only the Approvals service taking the removal can declare that scope.
    pub fn permissions_revoke_all(&self) -> bool {
        self.permissions_revoke_all
    }

    /// Whether Spending Tracker can distinguish calls made outside CortexKit.
    pub fn analytics_origin(&self) -> bool {
        self.analytics_origin
    }

    pub fn shared_credit_history(&self) -> bool {
        self.shared_credit_history
    }

    pub fn report_worker_folders(&self) -> bool {
        self.report_worker_folders
    }

    pub fn start_anew(&self) -> bool {
        self.start_anew && !self.relisting
    }

    pub fn shared_permissions_use(&self) -> bool {
        self.shared_permissions_use && !self.relisting
    }

    /// Two lists can straddle a restart without showing the stopped process.
    /// A pause in the catalog watch alone is not a restart.
    pub fn tracker_returned_since(&self, before: &Self) -> bool {
        let tracker = super::Op::SpendReport.module();
        self.runs(tracker) == Some(true)
            && (before.runs(tracker) == Some(false)
                || self
                    .tracker_spawn
                    .zip(before.tracker_spawn)
                    .is_some_and(|(now, old)| now != old))
    }

    pub fn permissions_went_back(&self) -> bool {
        self.permissions_went_back
    }

    /// Whether Approvals on this computer keeps a history of answers. While
    /// the modules are listed again this still says what the last list did,
    /// so that the History tab doesn't come and go with every module that
    /// restarts; [`Self::relisting`] says that nothing can be asked then.
    pub fn answer_history(&self) -> bool {
        self.answer_history
    }

    pub fn worker_control(&self) -> bool {
        self.worker_control
    }

    pub fn relocate_root(&self) -> bool {
        self.relocate_root && self.runs(super::Op::ProjectRelocateRoot.module()) == Some(true)
    }

    /// Whether Approvals on this computer takes an approval of its settings
    /// signed here; none while its declaration isn't known, which says
    /// nothing either way.
    pub fn settings_approval(&self) -> Option<bool> {
        self.settings_approval
    }

    /// What the catalog says about turning on backups; none before it answers.
    pub fn backup_enable(&self) -> Option<bool> {
        self.backup_enable
    }

    /// Only ask about the account's readers if both local services support lists.
    pub fn can_check_setting_list_readers(&self) -> bool {
        self.setting_lists && self.fleet_computers_read
    }

    /// Only the vault that will take the key can promise not to sync it.
    pub fn local_token_keys(&self) -> bool {
        self.local_token_keys
    }

    /// Whether the vault that keeps this computer's approval key can sign the
    /// lifting of a "no".
    pub fn vault_signs_lifts(&self) -> bool {
        self.vault_signs_lifts
    }

    /// Whether Service Connections on this computer says what the person may
    /// sign for a rule that allows. While the modules are listed again this
    /// still says what the last list did, so that what a form shows doesn't
    /// come and go with every module that restarts.
    pub fn rules_prepare(&self) -> bool {
        self.rules_prepare
    }

    /// Service Connections before 0.1.21 can list `rules.prepare`, but it
    /// returns no signing records. Keep the old form's layout on those
    /// versions. A missing version can't tell us whether to expect a record.
    pub fn rules_prepare_reserves_room(&self) -> bool {
        self.rules_prepare()
            && self
                .marks
                .get(super::Op::ConnectionRulePrepare.module())
                .and_then(|module| semver::Version::parse(module.version.as_deref()?).ok())
                .is_none_or(|version| version >= semver::Version::new(0, 1, 21))
    }

    /// `None` means the provider list is unavailable. An empty set means
    /// Voice and Media advertised no remote engines on this computer.
    pub fn media_providers(&self) -> Option<&BTreeSet<String>> {
        self.media_providers.as_ref()
    }

    /// The providers to name in notes on saved limits, never for picking a
    /// new limit. While the list is read again the last answer stands.
    pub fn media_providers_drawn(&self) -> Option<&BTreeSet<String>> {
        self.media_providers()
            .or(self.media_providers_before.as_ref())
    }

    /// Model availability notes use the last catalog of this connection.
    pub fn call_models(&self) -> Option<&BTreeSet<String>> {
        self.call_models.as_ref()
    }

    pub fn speech_models(&self) -> Option<&BTreeSet<String>> {
        self.speech_models.as_ref()
    }

    /// Older versions only list the engines they can use, not why others are missing.
    pub fn reads_engines(&self) -> bool {
        self.reads_engines
    }

    /// Whether `module` runs and takes calls, as the modules were listed last.
    /// They are listed again each time one starts or stops, and until that
    /// list comes the last one stands, so this decides what is said and when
    /// to ask, never what is permitted. None before the first list.
    pub fn runs(&self, module: &str) -> Option<bool> {
        Some(self.running.as_ref()?.contains(module))
    }

    /// The version of a running module, only while the live roster is known.
    pub fn running_version(&self, module: &str) -> Option<&str> {
        if self.relisting || self.runs(module) != Some(true) {
            return None;
        }
        self.marks.get(module)?.version.as_deref()
    }

    /// Keep labels for the last good data, but not live declarations after
    /// the connection or the set of running modules changes.
    pub fn forget_providers(&mut self) -> bool {
        self.suspend_providers(false)
    }

    /// Notes beside media options keep their last values while the catalog
    /// is read again. They permit nothing; the live declarations are cleared.
    pub fn relist_providers(&mut self) -> bool {
        self.suspend_providers(true)
    }

    fn suspend_providers(&mut self, relisting: bool) -> bool {
        let presence = std::mem::take(&mut self.command_card_presence);
        let revoke_all = std::mem::take(&mut self.permissions_revoke_all);
        let went_back = std::mem::take(&mut self.permissions_went_back);
        let workers = std::mem::take(&mut self.worker_control);
        let relocate = std::mem::take(&mut self.relocate_root);
        let local = std::mem::take(&mut self.local_token_keys);
        let lifts = std::mem::take(&mut self.vault_signs_lifts);
        let page = std::mem::take(&mut self.routing_page);
        let origin = std::mem::take(&mut self.analytics_origin);
        let credit = std::mem::take(&mut self.shared_credit_history);
        let start_anew = std::mem::take(&mut self.start_anew);
        let shared_permissions_use = std::mem::take(&mut self.shared_permissions_use);
        let media = self.media_providers.take();
        let media_changed = media.is_some();
        let notes_changed = if relisting {
            if media_changed {
                self.media_providers_before = media;
            }
            false
        } else {
            self.media_providers_before.take().is_some()
                | self.call_models.take().is_some()
                | self.speech_models.take().is_some()
        };
        let engines = std::mem::take(&mut self.reads_engines);
        let settings = self.settings_approval.take().is_some();
        let lists = std::mem::take(&mut self.setting_lists);
        let readers = std::mem::take(&mut self.fleet_computers_read);
        let listed = !std::mem::replace(&mut self.relisting, true);
        let routing = self.routing.take();
        let provided = routing.is_some();
        self.routing_before = routing.or(self.routing_before.take());
        provided
            || presence
            || revoke_all
            || went_back
            || workers
            || relocate
            || media_changed
            || notes_changed
            || engines
            || local
            || lifts
            || settings
            || lists
            || readers
            || page
            || origin
            || credit
            || start_anew
            || shared_permissions_use
            || listed
    }

    /// Whether the providers were forgotten and the modules haven't been
    /// listed again since. What this says of a provider then isn't an
    /// answer yet: the same one is usually listed again a moment later.
    pub fn relisting(&self) -> bool {
        self.relisting
    }

    pub fn release_install(&self) -> bool {
        self.release_install && !self.relisting
    }

    pub fn name<'a>(&'a self, module: &'a str) -> &'a str {
        self.display_name(module).unwrap_or(module)
    }

    pub fn display_name(&self, module: &str) -> Option<&str> {
        self.marks.get(module)?.display_name.as_deref()
    }

    pub fn own_name(&self, module: &str) -> Option<&str> {
        self.marks.get(module)?.module_name.as_deref()
    }

    pub fn icon_name(&self, module: &str) -> Option<&str> {
        self.marks.get(module)?.icon.as_deref()
    }
}

/// Why a module needs attention, in a word, with the lines it supplied.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Trouble {
    pub module: String,
    pub word: &'static str,
    pub summary: Option<String>,
    pub detail: Option<String>,
}

impl Trouble {
    pub fn command(&self) -> Option<&str> {
        reported_command(self.summary.as_deref()?)
    }
}

/// The link's word at the right of the status bar.
pub struct Status<'a> {
    /// The words: connecting, modules still being checked or coming back
    /// after a restart, connected with the modules counted, or no link.
    pub text: String,
    /// "1 needs attention" or "N need attention", shown as a badge beside the
    /// words, when any do.
    pub attention: Option<String>,
    /// Which colour the dot and words take.
    pub tone: Tone,
    /// Why there is no link, shown on hover.
    pub reason: Option<&'a str>,
    /// Whether a press on the words opens the page about the modules: once
    /// a connection has been made, even if its transport is down.
    pub opens_modules: bool,
}

impl Status<'_> {
    /// The same status while an update restarts CortexKit: a link that is
    /// gone is expected then, so the restart's sentence stands in grey, and
    /// a status with a link stays as it is.
    pub fn while_restarting(mut self, no_link: bool) -> Self {
        if no_link {
            self.text = super::update_restart::RESTARTING.into();
            self.tone = Tone::Quiet;
            self.reason = None;
        }
        self
    }

    /// The same status while this copy of Alfonso waits to be opened again,
    /// in `words` when it does: no module answers it any more, which is
    /// expected then.
    pub fn while_reopening(mut self, words: Option<String>) -> Self {
        if let Some(words) = words {
            self.text = words;
            self.tone = Tone::Quiet;
            self.reason = None;
            self.attention = None;
        }
        self
    }

    /// What a screen reader says for the status word and its badge.
    pub fn label(&self) -> String {
        match &self.attention {
            Some(attention) => format!("{}, {attention}", self.text),
            None => self.text.clone(),
        }
    }
}

/// The status word's colour, by what it reports.
#[derive(Debug, PartialEq, Eq)]
pub enum Tone {
    /// Still connecting, or connected while some module hasn’t been checked
    /// yet and none is known to need attention.
    Quiet,
    /// Connected, and no module needs attention.
    Healthy,
    /// Connected, and at least one module needs attention.
    Attention,
    /// No link.
    Danger,
}

/// The modules' health, counted for the status bar and status page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Summary {
    /// The modules that run: those the person turned off aren't counted.
    pub modules: usize,
    pub healthy: usize,
    /// By module id.
    pub attention: Vec<Trouble>,
    /// Modules the supervisor hasn't checked since it started, by id: not
    /// healthy yet, and not a problem either.
    pub unchecked: Vec<String>,
}

impl Summary {
    /// The shared progress line once a health read reports unchecked modules.
    pub fn checking_text(&self, restarted: bool) -> String {
        let total = self.modules;
        let checked = total - self.unchecked.len();
        if restarted {
            format!("Modules restarting · {checked} of {total} back")
        } else {
            format!("Checking modules · {checked} of {total} checked")
        }
    }
}

/// What the app last read of the modules' health. A failed read keeps the
/// last good one and says why beside it.
#[derive(Default)]
pub struct Health {
    entries: Option<Vec<SupervisorHealthEntry>>,
    causes: HashMap<String, Causes>,
    roster: Option<Vec<SupervisorEntry>>,
    /// The transport to Subconscious is down right now: set when it drops,
    /// cleared when it comes back or a health read answers.
    link_dropped: bool,
    /// The transport dropped and came back during this run, which is what a
    /// restart of Subconscious looks like from here, so modules not checked
    /// yet are coming back rather than being checked for the first time.
    /// Kept until a health read answers with every module checked, then
    /// forgotten: modules unchecked later, with no new drop, are only being
    /// checked.
    restarted: bool,
    /// Why the last health read failed, while it did.
    pub failed: Option<String>,
    /// The transport dropped since the roster was read, so what it says of
    /// a module that isn't running may be from before the modules started
    /// again.
    roster_outdated: bool,
    /// Modules that aren't running, or don't answer, and are expected back:
    /// see [`Health::settle`].
    coming_back: BTreeSet<String>,
}

/// How long a module that ended cleanly may take to run again before its
/// absence is a failure.
const COMING_BACK_MS: i64 = 60_000;

/// Whether a module's last end was one it was asked for: a clean exit, or
/// the signal that asks a process to end. A crash is neither.
fn ended_cleanly(row: &SupervisorEntry) -> bool {
    const ASKED_TO_END: i32 = 15;
    matches!(row.last_exit_kind, Some(TerminalExitKind::Clean))
        || row.last_exit_code == Some(0)
        || row.last_exit_signal == Some(ASKED_TO_END)
}

/// Whether two rosters say the same of what counts toward health.
fn same_roster(held: &[SupervisorEntry], read: &[SupervisorEntry]) -> bool {
    held.len() == read.len()
        && held.iter().zip(read).all(|(a, b)| {
            a.module_id == b.module_id
                && a.enabled == b.enabled
                && a.state == b.state
                && (b.state != "failed" || a.last_exit_ms == b.last_exit_ms)
        })
}

fn not_blank(line: Option<&str>) -> Option<&str> {
    line.filter(|line| !line.trim().is_empty())
}

/// A report can end its summary with a backticked `ck` command to copy. The
/// daemon drops any summary that carries another backticked span, so only a
/// trailing `ck …` span counts. Keep the summary intact and don't infer
/// commands from diagnostics or module ids.
pub fn reported_command(summary: &str) -> Option<&str> {
    let summary = summary.trim();
    let summary = summary.strip_suffix('.').unwrap_or(summary);
    let (prose, command) = summary.strip_suffix('`')?.split_once('`')?;
    if prose.trim().is_empty() || command.contains(['`', '\n', '\r']) || !command.starts_with("ck ")
    {
        return None;
    }
    not_blank(Some(command))
}

impl Health {
    /// Whether Subconscious came back and a fresh health read has not yet
    /// reported every module checked.
    pub fn restarted(&self) -> bool {
        self.restarted
    }

    /// Works out again which modules are only coming back at `now_ms`, and
    /// says whether that changed. A restart ends every module for a moment,
    /// and the roster then calls it failed; that is news only when the
    /// module crashed or stays away. So a module that isn't running counts
    /// as coming back while its row is from before the connection dropped,
    /// and for a minute after a clean end; one that doesn't answer its
    /// health check, for a minute after its last end. Called after every
    /// answer and change of the connection.
    pub fn settle(&mut self, now_ms: i64) -> bool {
        let just_ended = |row: &SupervisorEntry| {
            row.last_exit_ms
                .and_then(|at| i64::try_from(at).ok())
                .is_some_and(|at| now_ms.saturating_sub(at) < COMING_BACK_MS)
        };
        let silent = |module: &str| {
            self.entries.iter().flatten().any(|entry| {
                entry.module_id == module
                    && matches!(entry.status, SupervisorHealthStatus::Unresponsive)
            })
        };
        let coming_back = self
            .roster
            .iter()
            .flatten()
            .filter(|row| {
                let gone = row.state == "failed";
                row.enabled
                    && (gone || silent(&row.module_id))
                    && (self.roster_outdated || (just_ended(row) && (!gone || ended_cleanly(row))))
            })
            .map(|row| row.module_id.clone())
            .collect();
        let changed = coming_back != self.coming_back;
        self.coming_back = coming_back;
        changed
    }

    /// Whether `module` isn't running, or doesn't answer, only because it
    /// is starting again.
    pub fn coming_back(&self, module: &str) -> bool {
        self.coming_back.contains(module)
    }

    /// Whether the transport to Subconscious is down right now, although a
    /// connection was made.
    pub fn link_dropped(&self) -> bool {
        self.link_dropped
    }

    /// Whether this computer runs `module`, by Subconscious's roster: one it
    /// lists, turned on and not failed. `None` until the roster has been
    /// read, which says nothing either way.
    pub fn runs(&self, module: &str) -> Option<bool> {
        let roster = self.roster.as_ref()?;
        Some(
            roster
                .iter()
                .any(|row| row.module_id == module && row.enabled && row.state != "failed"),
        )
    }

    /// Missing health information isn't a known outage. A dropped transport,
    /// stopped module or module reported unresponsive is.
    pub fn known_unreachable(&self, link: &Link, module: &str) -> bool {
        link.no_link_reason().is_some()
            || self.link_dropped
            || self
                .roster
                .iter()
                .flatten()
                .any(|row| row.module_id == module && (!row.enabled || row.state == "failed"))
            || self.entries.iter().flatten().any(|row| {
                row.module_id == module
                    && matches!(row.status, SupervisorHealthStatus::Unresponsive)
            })
    }

    /// The status bar's word for `link`, with the modules counted from the
    /// last health report when there is one. Until every module has been
    /// checked, the words say the modules are being checked, or coming back
    /// after a restart, and the dot stays grey unless one needs attention.
    pub fn status<'a>(&'a self, link: &'a Link) -> Status<'a> {
        self.status_with(link, None, 0)
    }

    /// [`Self::status`], also counting what needs the person apart from the
    /// modules: a disk that is nearly full, and each hint that a Fonso
    /// needs a permission on this Mac (`hints`).
    pub fn status_with<'a>(
        &'a self,
        link: &'a Link,
        disk: Option<&super::disk::DiskStatus>,
        hints: usize,
    ) -> Status<'a> {
        let summary = self.summary();
        let count = summary.as_ref().map_or(0, |s| s.attention.len())
            + usize::from(super::disk::low(disk).is_some())
            + hints;
        let (text, tone, reason) = match link {
            Link::Connecting => (reconnect::CONNECTING.into(), Tone::Quiet, None),
            Link::Connected { .. } if self.link_dropped => (
                reconnect::NO_LINK.into(),
                Tone::Danger,
                self.failed.as_deref(),
            ),
            Link::Connected { modules, .. } => {
                let modules = match modules {
                    1 => "1 module".to_owned(),
                    many => format!("{many} modules"),
                };
                let (text, tone) = match summary {
                    Some(summary) if summary.unchecked.is_empty() => (
                        format!(
                            "CortexKit connected · {} of {} modules healthy",
                            summary.healthy, summary.modules
                        ),
                        Tone::Healthy,
                    ),
                    Some(summary) => (summary.checking_text(self.restarted()), Tone::Quiet),
                    // No module is known to be healthy before the first
                    // health read answers.
                    None if self.restarted => {
                        (format!("Modules restarting · {modules}"), Tone::Quiet)
                    }
                    None => (format!("Checking {modules}"), Tone::Quiet),
                };
                // A module not checked yet never hides one known to need
                // attention.
                let tone = if count > 0 { Tone::Attention } else { tone };
                (text, tone, None)
            }
            Link::Unavailable(reason) => (
                reconnect::NO_LINK.into(),
                Tone::Danger,
                Some(reason.as_str()),
            ),
            // The page in place of the window says why.
            Link::Recovery(_) => (reconnect::NO_LINK.into(), Tone::Danger, None),
        };
        Status {
            text,
            attention: match count {
                0 => None,
                1 => Some("1 needs attention".to_owned()),
                n => Some(format!("{n} need attention")),
            },
            tone,
            reason,
            opens_modules: link.is_connected(),
        }
    }

    /// A transport drop changes the bar, not the link that keeps the panes open.
    pub fn connection_changed(&mut self, state: ConnectionState) {
        self.apply_connection_state(state);
    }

    /// Returns whether the transport indication changed. The link coming
    /// back after a drop is remembered as a restart.
    pub fn apply_connection_state(&mut self, state: ConnectionState) -> bool {
        let dropped = matches!(state, ConnectionState::Dropped);
        let was_dropped = std::mem::replace(&mut self.link_dropped, dropped);
        if was_dropped && !dropped {
            self.restarted = true;
        }
        self.roster_outdated |= dropped;
        was_dropped != dropped
    }

    pub fn set_entries(&mut self, read: Result<Vec<SupervisorHealthEntry>, String>) {
        self.apply_entries(read);
    }

    /// Returns whether the reported health, last failure or transport
    /// indication changed. Entry metadata not used in the report is ignored.
    pub fn apply_entries(&mut self, read: Result<Vec<SupervisorHealthEntry>, String>) -> bool {
        self.apply_reports(read.map(|entries| {
            entries
                .into_iter()
                .map(|entry| SupervisorHealthReport::new(entry, None))
                .collect()
        }))
    }

    pub fn apply_reports(&mut self, read: Result<Vec<SupervisorHealthReport>, String>) -> bool {
        match read {
            Ok(reports) => {
                let mut causes = HashMap::new();
                let entries: Vec<_> = reports
                    .into_iter()
                    .map(|report| {
                        if let Some(found) = report.causes() {
                            causes.insert(report.entry().module_id.clone(), found.clone());
                        }
                        report.into_entry()
                    })
                    .collect();
                let changed = self.failed.is_some()
                    || self.link_dropped
                    || self.causes != causes
                    || self.entries.as_ref().is_none_or(|held| {
                        held.len() != entries.len()
                            || held.iter().zip(&entries).any(|(a, b)| {
                                a.module_id != b.module_id
                                    || a.status != b.status
                                    || a.detail != b.detail
                                    || not_blank(a.summary.as_deref())
                                        != not_blank(b.summary.as_deref())
                            })
                    });
                self.entries = Some(entries);
                self.causes = causes;
                self.failed = None;
                // An answer means the link is back, even if word of that
                // hasn't arrived yet.
                if std::mem::take(&mut self.link_dropped) {
                    self.restarted = true;
                    self.roster_outdated = true;
                }
                // The restart ends only on a fresh answer, never on records
                // held from before the link came back.
                if self
                    .summary()
                    .is_some_and(|summary| summary.unchecked.is_empty())
                {
                    self.restarted = false;
                }
                changed
            }
            Err(reason) => {
                let changed = self.failed.as_ref() != Some(&reason);
                self.failed = Some(reason);
                changed
            }
        }
    }

    /// A failed roster read keeps the last one: the roster changes only as
    /// modules start, stop and fail, which the next read catches.
    pub fn set_roster(&mut self, read: Result<Vec<SupervisorEntry>, String>) {
        self.apply_roster(read);
    }

    /// Whether `roster` says something that counts toward health and isn't
    /// held yet, or holds again what was from before a drop.
    pub fn roster_would_change(&self, roster: &[SupervisorEntry]) -> bool {
        self.roster_outdated
            || self
                .roster
                .as_ref()
                .is_none_or(|held| !same_roster(held, roster))
    }

    /// Returns whether the roster facts that count toward health changed.
    pub fn apply_roster(&mut self, read: Result<Vec<SupervisorEntry>, String>) -> bool {
        match read {
            Ok(roster) => {
                let changed = self.roster_would_change(&roster);
                self.roster = Some(roster);
                self.roster_outdated = false;
                changed
            }
            Err(reason) => {
                log_line!("module health: the roster couldn't be read: {reason}");
                false
            }
        }
    }

    pub fn held_entries(&self) -> Option<&[SupervisorHealthEntry]> {
        self.entries.as_deref()
    }

    pub fn held_roster(&self) -> Option<&[SupervisorEntry]> {
        self.roster.as_deref()
    }

    /// The cached health report belongs to the old process until it is probed
    /// again after that process exited. Don't put its old button on a new one.
    fn current_callosum(&self) -> Option<(&SupervisorHealthEntry, Option<u64>)> {
        if self.link_dropped || self.failed.is_some() {
            return None;
        }
        let module = super::Op::CallosumStartAnew.module();
        let row = self
            .held_roster()
            .iter()
            .flat_map(|rows| rows.iter())
            .find(|row| row.module_id == module);
        if row.is_some_and(|row| !row.enabled || row.state == "failed") {
            return None;
        }
        let entry = self
            .held_entries()?
            .iter()
            .find(|row| row.module_id == module)?;
        if matches!(
            entry.status,
            SupervisorHealthStatus::Unknown | SupervisorHealthStatus::Unresponsive
        ) {
            return None;
        }
        let exited = row.and_then(|row| row.last_exit_ms);
        if exited.is_some_and(|exit| entry.last_probe_ms.is_none_or(|probe| probe <= exit)) {
            return None;
        }
        Some((entry, exited))
    }

    pub fn callosum_identity(&self) -> Option<IdentityReport> {
        let (entry, exited) = self.current_callosum()?;
        let metrics = entry.metrics.as_ref();
        Some(IdentityReport {
            issue: metrics.and_then(IdentityError::from_metrics),
            starting_anew: metrics
                .and_then(|m| m.get("startup_stage"))
                .and_then(serde_json::Value::as_str)
                == Some("start_anew"),
            probed: entry.last_probe_ms,
            exited,
        })
    }

    pub fn callosum_shared_permissions(&self) -> Option<shared_permissions_use::Report> {
        let (entry, exited) = self.current_callosum()?;
        let work_not_confirmed = self.causes.get(&entry.module_id).is_some_and(|causes| {
            causes
                .as_slice()
                .iter()
                .any(|cause| cause.code == shared_permissions_use::CAUSE)
        });
        Some(shared_permissions_use::Report {
            work_not_confirmed,
            probed: entry.last_probe_ms,
            exited,
        })
    }

    /// The counts and troubles, once a health read has answered.
    pub fn summary(&self) -> Option<Summary> {
        let entries = self.entries.as_ref()?;
        let roster = |module: &str| {
            self.roster
                .iter()
                .flatten()
                .find(|row| row.module_id == module)
        };
        let mut summary = Summary {
            modules: 0,
            healthy: 0,
            attention: Vec::new(),
            unchecked: Vec::new(),
        };
        for entry in entries {
            let row = roster(&entry.module_id);
            if row.is_some_and(|row| !row.enabled) {
                continue;
            }
            summary.modules += 1;
            if self.coming_back(&entry.module_id) {
                summary.unchecked.push(entry.module_id.clone());
                continue;
            }
            let failed = row.is_some_and(|row| row.state == "failed");
            let word = match (&entry.status, failed) {
                (_, true) => Some("Failed"),
                (SupervisorHealthStatus::Ok, _) => None,
                (SupervisorHealthStatus::Degraded, _) => Some("Degraded"),
                (SupervisorHealthStatus::Failing, _) => Some("Failing"),
                (SupervisorHealthStatus::Unresponsive, _) => Some("Not answering"),
                (SupervisorHealthStatus::Unknown, _) => {
                    summary.unchecked.push(entry.module_id.clone());
                    continue;
                }
            };
            match word {
                None => summary.healthy += 1,
                Some(word) => summary.attention.push(Trouble {
                    module: entry.module_id.clone(),
                    word,
                    summary: not_blank(entry.summary.as_deref()).map(str::to_owned),
                    detail: not_blank(entry.detail.as_deref()).map(str::to_owned),
                }),
            }
        }
        // A module that failed before its first health record has none yet,
        // and only the roster says so.
        for row in self.roster.iter().flatten() {
            if row.enabled
                && row.state == "failed"
                && !entries.iter().any(|entry| entry.module_id == row.module_id)
            {
                summary.modules += 1;
                if self.coming_back(&row.module_id) {
                    summary.unchecked.push(row.module_id.clone());
                    continue;
                }
                summary.attention.push(Trouble {
                    module: row.module_id.clone(),
                    word: "Failed",
                    summary: None,
                    detail: None,
                });
            }
        }
        summary.attention.sort_by(|a, b| a.module.cmp(&b.module));
        summary.unchecked.sort();
        Some(summary)
    }
}

/// Reads every module's stored health record.
pub async fn read(consumer: Arc<SubcConsumer>) -> Result<Vec<SupervisorHealthReport>, String> {
    consumer
        .supervisor_health_reports()
        .await
        .map(subc_control::SupervisorHealthReports::into_modules)
        .map_err(|error| error.to_string())
}

/// Reads the roster: each module's lifecycle state and whether it is on.
pub async fn read_roster(consumer: Arc<SubcConsumer>) -> Result<Vec<SupervisorEntry>, String> {
    consumer
        .supervisor_list()
        .await
        .map(|reply| reply.modules)
        .map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    #[test]
    fn restarting_a_part_early_needs_exactly_the_listed_operation() {
        use super::offers_drain_now;

        assert!(!offers_drain_now(&[]));
        assert!(!offers_drain_now(&[
            "supervisor.restart".into(),
            "supervisor.drain_now_other".into()
        ]));
        assert!(offers_drain_now(&["supervisor.drain_now".into()]));
    }

    #[test]
    fn drain_recordings_agree_about_the_wait_and_do_not_break_the_roster() {
        use crate::setup::waiting::Work;
        use serde_json::Value;

        let report: Value = serde_json::from_str(include_str!(
            "../../../../fixtures/drain-wait-v1/module-report.json"
        ))
        .unwrap();
        let roster = include_str!("../../../../fixtures/drain-wait-v1/supervisor-list.json");
        let subc_control::ClientControlResponse::SupervisorList { modules, .. } =
            serde_json::from_str(roster).unwrap()
        else {
            panic!("expected a bare supervisor.list reply");
        };
        assert_eq!(modules[0].module_id, "example-runner");
        let roster: Value = serde_json::from_str(roster).unwrap();
        assert_eq!(roster["modules"][0]["accepting_drain"], true);
        let observed = &roster["modules"][0]["drain"];
        assert_eq!(observed["ends_in_ms"], 180_000);
        let original: Work = serde_json::from_value(report["waiting"][0].clone()).unwrap();
        let later: Work = serde_json::from_value(observed["waiting"][0].clone()).unwrap();
        assert_eq!(original.kind, "consultation");
        assert_eq!(original.phase.as_deref(), Some("answer"));
        assert_eq!(
            later,
            Work {
                since_ms: original.since_ms + 2_000,
                ..original
            }
        );
    }

    #[test]
    fn release_install_requires_a_live_list_of_known_releases() {
        let names = |modules| {
            let list = serde_json::from_value(json!({"generation":1,"modules":modules})).unwrap();
            ModuleNames::from_catalog(&list)
        };
        let release = json!({"module_id":"example","roles":[],"control_ops":[], "origin":"release", "ready":true});
        assert!(!names(json!([])).release_install());
        let mut known = names(json!([release]));
        assert!(known.release_install());
        known.forget_providers();
        assert!(!known.release_install());
        for origin in [
            json!("other"),
            json!("development"),
            json!("new"),
            json!(null),
        ] {
            let mut other = release.clone();
            other["module_id"] = json!("local");
            other["origin"] = origin;
            assert!(!names(json!([release, other])).release_install());
        }
    }

    fn names_for_engines(module: &str, declaration: serde_json::Value) -> ModuleNames {
        let list = serde_json::from_value(json!({
            "op":"catalog.list", "generation": 3,
            "modules":[{"module_id":module, "roles":[], "control_ops":[],
                "role_declarations":{"media-provider/v1":declaration}}]
        }))
        .unwrap();
        ModuleNames::from_catalog(&list)
    }

    #[test]
    fn speech_models_count_only_declared_transcribers_and_never_a_fallback_order() {
        for raw in [
            include_str!("../../../../fixtures/voice-message-model-v1/declaration-automatic.json"),
            include_str!("../../../../fixtures/voice-message-model-v1/declaration-gemini.json"),
        ] {
            let roles: serde_json::Value = serde_json::from_str(raw).unwrap();
            let mut media = roles["media-provider/v1"].clone();
            let mut names = names_for_engines("colliculus", media.clone());
            assert_eq!(
                names.speech_models(),
                Some(&BTreeSet::from(["local/qwen3-asr-1.7b".into()]))
            );
            assert!(names.call_models().unwrap().is_empty());
            assert!(names.forget_providers());
            assert!(names.speech_models().is_none());
            media["engines"] = json!([
                {"provider":"openai-platform","model":"gpt-transcribe","kind":"transcribe","local":false},
                {"provider":"openai","model":"live","kind":"realtime","local":false}
            ]);
            let names = names_for_engines("colliculus", media);
            assert_eq!(
                names.speech_models(),
                Some(&BTreeSet::from(["openai/gpt-transcribe".into()]))
            );
            assert_eq!(
                names.call_models(),
                Some(&BTreeSet::from(["openai/live".into()]))
            );
        }
    }

    #[test]
    fn provider_caps_use_each_declared_remote_provider_once_until_disconnected() {
        let mut declaration: serde_json::Value = serde_json::from_slice(include_bytes!(
            "../../../../fixtures/desktop-media-provider-v1/media-provider-v1-declaration.json"
        ))
        .unwrap();
        let mut names = names_for_engines("colliculus", declaration.clone());
        assert_eq!(
            names.media_providers(),
            Some(&BTreeSet::from([
                "google".to_owned(),
                "openai".to_owned(),
                "elevenlabs".to_owned()
            ]))
        );
        assert!(names.forget_providers());
        assert!(names.media_providers().is_none());
        assert!(!names.forget_providers());
        assert!(
            names_for_engines("other", declaration.clone())
                .media_providers()
                .is_none()
        );
        declaration["engines"] = json!([{"provider":"system", "local":true}]);
        assert_eq!(
            names_for_engines("colliculus", declaration.clone()).media_providers(),
            Some(&BTreeSet::new())
        );
        declaration["engines"] =
            json!([{"provider":"other", "local":false},{"provider":"unmarked"}]);
        assert!(
            names_for_engines("colliculus", declaration)
                .media_providers()
                .is_none()
        );
    }

    /// Which models Voice and Media can hold a call with, from its own
    /// declaration: only its realtime engines, each by its provider and
    /// model, and nothing once the connection or the modules changed.
    #[test]
    fn call_models_are_the_declared_realtime_engines_until_disconnected() {
        let mut declaration: serde_json::Value = serde_json::from_slice(include_bytes!(
            "../../../../fixtures/desktop-media-provider-v1/media-provider-v1-declaration.json"
        ))
        .unwrap();
        let mut names = names_for_engines("colliculus", declaration.clone());
        assert_eq!(
            names.call_models(),
            Some(&BTreeSet::from([
                "openai/gpt-live-transcribe".to_owned(),
                "openai/gpt-realtime-2.1".to_owned(),
            ]))
        );
        assert!(names.forget_providers());
        assert_eq!(names.call_models(), None);
        assert_eq!(
            names_for_engines("other", declaration.clone()).call_models(),
            None
        );
        // A realtime engine that names no model is no model to call with,
        // and says nothing against the others.
        declaration["engines"] = json!([
            {"kind": "realtime", "provider": "google"},
            {"kind": "realtime", "provider": "google", "model": "org/live:1"},
            {"kind": "realtime", "provider": "openai-platform", "model": "gpt-live-1.2"},
            {"kind": "image", "provider": "google", "model": "paint"},
        ]);
        assert_eq!(
            names_for_engines("colliculus", declaration.clone()).call_models(),
            Some(&BTreeSet::from([
                "google/org/live:1".to_owned(),
                "openai/gpt-live-1.2".to_owned()
            ]))
        );
        declaration["engines"] = json!([]);
        assert_eq!(
            names_for_engines("colliculus", declaration).call_models(),
            Some(&BTreeSet::new()),
            "it answered, and can hold no call"
        );
    }

    /// AI Model Routing's page stands only while its module alone provides
    /// both the page and routing, runs, and was launched by Subconscious;
    /// and it is forgotten with every other live declaration.
    #[test]
    fn the_routing_page_needs_one_running_provider_of_the_page_and_of_routing() {
        use crate::wire::{ROUTING_CAPABILITY as ROUTING, routing_page::CAPABILITY as PAGE};

        assert_eq!(PAGE, "route-settings-page/v1");
        let module = |id: &str, state: &str, verified: bool, provides: &[&str]| {
            json!({
                "module_id": id, "roles": [], "control_ops": [], "state": state,
                "ready": state == "running", "nonce_verified": verified,
                "capabilities": {"provides": provides, "requires": [], "must_never_reach": []},
            })
        };
        let names = |modules: Vec<serde_json::Value>| {
            let list = serde_json::from_value(json!({
                "op": "catalog.list", "generation": 3, "modules": modules,
            }))
            .unwrap();
            ModuleNames::from_catalog(&list)
        };
        let both = || module("striatum", "running", true, &[ROUTING, PAGE]);

        for (case, modules) in [
            ("nothing provides it", vec![]),
            (
                "routing without the page",
                vec![module("striatum", "running", true, &[ROUTING])],
            ),
            (
                "the page without routing",
                vec![module("striatum", "running", true, &[PAGE])],
            ),
            (
                "stopped",
                vec![module("striatum", "stopped", true, &[ROUTING, PAGE])],
            ),
            (
                "not launched by Subconscious",
                vec![module("striatum", "running", false, &[ROUTING, PAGE])],
            ),
            (
                "another module",
                vec![module("other", "running", true, &[ROUTING, PAGE])],
            ),
            (
                "a second provider of the page",
                vec![both(), module("other", "running", true, &[PAGE])],
            ),
            (
                "a second provider of routing",
                vec![both(), module("other", "running", true, &[ROUTING])],
            ),
            (
                "routing from another module",
                vec![
                    module("striatum", "running", true, &[PAGE]),
                    module("other", "running", true, &[ROUTING]),
                ],
            ),
        ] {
            assert!(!names(modules).routing_page(), "{case}");
        }

        let mut names = names(vec![
            both(),
            module("other", "stopped", true, &[ROUTING, PAGE]),
        ]);
        assert!(names.routing_page());
        let runs = |names: &ModuleNames| ["striatum", "other", "none"].map(|id| names.runs(id));
        let listed = [Some(true), Some(false), Some(false)];
        assert_eq!(runs(&names), listed);
        assert!(names.forget_providers());
        assert_eq!(runs(&names), listed, "the last list stands meanwhile");
        assert_eq!(runs(&ModuleNames::default()), [None; 3]);
        assert!(!names.routing_page());
        assert!(!names.forget_providers());
        // The page's declaration alone is also one to forget.
        names.routing_page = true;
        assert!(names.forget_providers());
        assert!(!names.forget_providers());
    }

    const BLUEBIRD_SUMMARY: &str =
        "Replies are slow while the queue drains. Run `ck health bluebird`.";
    const BLUEBIRD_DETAIL: &str = "queue_depth 12; workers 2";

    #[test]
    fn catalog_icon_samples_decode_as_the_lists_read_on_connect() {
        use subc_control::{ClientControlRequest, ClientControlResponse};

        let request: ClientControlRequest = serde_json::from_slice(include_bytes!(
            "../../../../fixtures/catalog-icon-v1/catalog-list-request.json"
        ))
        .unwrap();
        assert!(matches!(
            request,
            ClientControlRequest::CatalogList { module_id: None }
        ));

        let response: ClientControlResponse = serde_json::from_slice(include_bytes!(
            "../../../../fixtures/catalog-icon-v1/catalog-list.reply.json"
        ))
        .unwrap();
        let ClientControlResponse::CatalogList {
            generation,
            modules,
            subc_ops,
        } = response
        else {
            panic!("expected a bare catalog.list response");
        };
        let modules = ModuleNames::from_catalog(&CatalogList {
            generation,
            modules,
            subc_ops,
        });
        assert_eq!(modules.display_name("sample-notes"), Some("Sample Notes"));
        assert_eq!(modules.icon_name("sample-notes"), Some("file-text"));
        assert_eq!(modules.display_name("sample-plain"), Some("Sample Plain"));
        assert_eq!(modules.icon_name("sample-plain"), None);
    }

    #[test]
    fn catalog_icon_does_not_require_a_display_name() {
        let catalog: CatalogList = serde_json::from_value(serde_json::json!({
            "op": "catalog.list", "generation": 2,
            "modules": [
                {"module_id": "example", "roles": [], "control_ops": [], "icon": "heart"}
            ]
        }))
        .unwrap();
        let modules = ModuleNames::from_catalog(&catalog);
        assert_eq!(modules.name("example"), "example");
        assert_eq!(modules.icon_name("example"), Some("heart"));
        assert_eq!(modules.icon_name("unlisted"), None);
    }

    #[test]
    fn catalog_module_name_sample_decodes_in_a_catalog_list() {
        let entry: serde_json::Value = serde_json::from_slice(include_bytes!(
            "../../../../fixtures/catalog-module-name-v1/catalog_entry_with_operation_metadata.json"
        ))
        .unwrap();
        let catalog: CatalogList = serde_json::from_value(serde_json::json!({
            "op": "catalog.list", "generation": 1, "modules": [entry]
        }))
        .unwrap();
        let [entry] = catalog.modules.as_slice() else {
            panic!("expected one catalog entry");
        };
        assert_eq!(entry.module_id, "records-provider");
        assert_eq!(entry.icon.as_deref(), Some("file-text"));
        assert_eq!(entry.module_name.as_deref(), Some("Records Toolkit"));
    }

    #[test]
    fn a_dropped_connection_changes_only_the_bar() {
        let mut health = Health::default();
        let link = Link::Connected {
            modules: 1,
            ready: 1,
        };
        let good = || vec![entry("example", "ok", None)];
        let connected = "CortexKit connected · 1 of 1 modules healthy";
        health.set_entries(Ok(good()));
        for reason in ["read refused", "read timed out"] {
            health.set_entries(Err(reason.into()));
            assert_eq!(health.status(&link).text, connected);
        }
        health.connection_changed(ConnectionState::Dropped);
        let status = health.status(&link);
        assert_eq!(status.text, reconnect::NO_LINK);
        assert_eq!(status.tone, Tone::Danger);
        assert_eq!(status.reason, Some("read timed out"));
        assert!(status.opens_modules);

        health.connection_changed(ConnectionState::Restored { epoch: 2 });
        assert_eq!(health.status(&link).text, connected);
        assert_eq!(health.status(&link).reason, None);
        health.connection_changed(ConnectionState::Dropped);
        health.set_entries(Ok(good()));
        assert_eq!(health.status(&link).text, connected);

        health.connection_changed(ConnectionState::Dropped);
        assert_eq!(health.status(&Link::Connecting).text, reconnect::CONNECTING);
        let unavailable = Link::Unavailable("no daemon yet".into());
        let status = health.status(&unavailable);
        assert_eq!(status.text, reconnect::NO_LINK);
        assert_eq!(status.reason, Some("no daemon yet"));
        assert!(!status.opens_modules);
    }
    use super::*;
    use crate::wire::recognition::Recovery;
    use serde_json::json;

    fn entry(module: &str, status: &str, detail: Option<&str>) -> SupervisorHealthEntry {
        serde_json::from_value(json!({
            "module_id": module,
            "status": status,
            "detail": detail,
            "consecutive_failures": 0,
        }))
        .unwrap()
    }

    fn row(module: &str, state: &str, enabled: bool) -> SupervisorEntry {
        SupervisorEntry::new(
            module,
            state,
            enabled,
            true,
            SupervisorHealthStatus::Unknown,
        )
    }

    /// A module's row once its process ended at `at`.
    fn ended(module: &str, at: i64, kind: TerminalExitKind) -> SupervisorEntry {
        let mut row = row(module, "failed", true);
        row.last_exit_ms = Some(at.try_into().unwrap());
        row.last_exit_kind = Some(kind);
        row
    }

    fn troubled(health: &Health) -> Vec<(String, &'static str)> {
        let summary = health.summary().expect("a health read answered");
        summary
            .attention
            .into_iter()
            .map(|trouble| (trouble.module, trouble.word))
            .collect()
    }

    /// An update of CortexKit ends every module for some seconds, and the
    /// roster calls each one failed in the meantime. That needs nobody's
    /// attention until a minute has passed.
    #[test]
    fn a_module_that_ended_cleanly_has_a_minute_to_come_back() {
        const ENDED: i64 = 1_798_110_335_000;
        let mut health = Health::default();
        health.set_entries(Ok(vec![
            entry("synapse", "ok", None),
            entry("aft", "ok", None),
        ]));
        health.set_roster(Ok(vec![
            ended("synapse", ENDED, TerminalExitKind::Clean),
            row("aft", "running", true),
        ]));
        assert!(health.settle(ENDED + 1_000));
        assert_eq!(troubled(&health), []);
        assert!(health.coming_back("synapse"));
        let summary = health.summary().unwrap();
        assert_eq!((summary.healthy, summary.modules), (1, 2));
        assert_eq!(summary.unchecked, ["synapse"]);

        assert!(!health.settle(ENDED + COMING_BACK_MS - 1));
        assert!(health.settle(ENDED + COMING_BACK_MS));
        assert_eq!(troubled(&health), [("synapse".to_owned(), "Failed")]);

        health.set_roster(Ok(vec![
            row("synapse", "running", true),
            row("aft", "running", true),
        ]));
        health.settle(ENDED + COMING_BACK_MS + 1);
        assert_eq!(troubled(&health), []);
        assert_eq!(health.summary().unwrap().healthy, 2);
    }

    #[test]
    fn a_crash_needs_attention_at_once_and_a_requested_end_does_not() {
        const ENDED: i64 = 1_798_110_335_000;
        let mut health = Health::default();
        health.set_entries(Ok(vec![entry("synapse", "ok", None)]));
        let mut crashed = row("synapse", "failed", true);
        crashed.last_exit_ms = Some(ENDED.try_into().unwrap());
        for (code, signal, needs_attention) in [
            (Some(101), None, true),
            (None, Some(9), true),
            (None, Some(11), true),
            (None, None, true),
            (Some(0), None, false),
            (None, Some(15), false),
        ] {
            crashed.last_exit_code = code;
            crashed.last_exit_signal = signal;
            health.set_roster(Ok(vec![crashed.clone()]));
            health.settle(ENDED + 1_000);
            assert_eq!(
                !troubled(&health).is_empty(),
                needs_attention,
                "{code:?} {signal:?}"
            );
        }
    }

    /// The last roster before a drop says how the modules were ending. Once
    /// the link is back it is old, however long the drop took, until the
    /// next roster answers.
    #[test]
    fn a_roster_from_before_a_drop_accuses_no_module() {
        const ENDED: i64 = 1_798_110_335_000;
        const LATER: i64 = ENDED + 10 * COMING_BACK_MS;
        let mut health = Health::default();
        health.set_entries(Ok(vec![entry("synapse", "ok", None)]));
        let roster = vec![ended("synapse", ENDED, TerminalExitKind::Clean)];
        health.set_roster(Ok(roster.clone()));
        health.apply_connection_state(ConnectionState::Dropped);
        health.settle(LATER);
        assert_eq!(troubled(&health), []);
        health.apply_connection_state(ConnectionState::Restored { epoch: 2 });
        health.set_entries(Ok(vec![entry("synapse", "ok", None)]));
        health.settle(LATER);
        assert_eq!(troubled(&health), []);

        // The same rows again, but now from after the drop.
        assert!(health.roster_would_change(&roster));
        assert!(health.apply_roster(Ok(roster)));
        health.settle(LATER);
        assert_eq!(troubled(&health), [("synapse".to_owned(), "Failed")]);
    }

    /// A module that has just started may miss its first health check.
    #[test]
    fn a_silent_module_has_a_minute_after_its_last_end() {
        const ENDED: i64 = 1_798_110_335_000;
        let mut health = Health::default();
        health.set_entries(Ok(vec![entry("synapse", "unresponsive", None)]));
        let mut started = row("synapse", "running", true);
        started.last_exit_ms = Some(ENDED.try_into().unwrap());
        health.set_roster(Ok(vec![started]));
        health.settle(ENDED + 5_000);
        assert_eq!(troubled(&health), []);
        health.settle(ENDED + COMING_BACK_MS);
        assert_eq!(troubled(&health), [("synapse".to_owned(), "Not answering")]);
        // One that has run for long and falls silent is news at once.
        health.set_roster(Ok(vec![row("synapse", "running", true)]));
        health.settle(ENDED);
        assert_eq!(troubled(&health), [("synapse".to_owned(), "Not answering")]);
    }

    /// With nothing read of any module, only the link itself can say that
    /// one can't be reached.
    #[test]
    fn a_module_is_out_of_reach_once_a_try_failed_or_did_not_recognise_this_copy() {
        let health = Health::default();
        for (link, unreachable) in [
            (Link::Connecting, false),
            (LINKED, false),
            (Link::Unavailable("Not running".into()), true),
            (Link::Recovery(Recovery::Installed), true),
        ] {
            assert_eq!(
                health.known_unreachable(&link, "aft"),
                unreachable,
                "{link:?}"
            );
        }
    }

    /// The status bar counts by status and the roster's state, never by a
    /// module's own words: a degraded module needs attention with its reason
    /// line as written, one the person turned off isn't counted, one not
    /// checked yet is neither healthy nor a problem, and one that failed
    /// before its first record still shows.
    #[test]
    fn modules_needing_attention_are_counted_by_status_and_state() {
        let mut health = Health::default();
        assert_eq!(health.summary(), None, "nothing read yet");
        health.set_entries(Ok(vec![
            entry("aft", "ok", None),
            entry(
                "broca",
                "degraded",
                Some("provider-held tool.withdraw failures need attention"),
            ),
            entry("claustrum", "failing", Some("  ")),
            entry("insula", "ok", Some("everything is fine, really")),
            entry("synapse", "unknown", None),
            entry("wernicke", "unresponsive", None),
            entry("plexus", "degraded", None),
            entry("engram", "ok", None),
        ]));
        health.set_roster(Ok(vec![
            row("aft", "running", true),
            row("plexus", "stopped", false),
            row("engram", "failed", true),
            row("motor", "failed", true),
        ]));
        let summary = health.summary().unwrap();
        assert_eq!(
            summary.modules, 8,
            "plexus is off; motor counts from the roster"
        );
        assert_eq!(summary.healthy, 2);
        assert_eq!(summary.unchecked, ["synapse"]);
        let words: Vec<_> = summary
            .attention
            .iter()
            .map(|t| (t.module.as_str(), t.word, t.detail.as_deref()))
            .collect();
        assert_eq!(
            words,
            [
                (
                    "broca",
                    "Degraded",
                    Some("provider-held tool.withdraw failures need attention")
                ),
                ("claustrum", "Failing", None),
                ("engram", "Failed", None),
                ("motor", "Failed", None),
                ("wernicke", "Not answering", None),
            ]
        );
    }

    fn reply(file: &str) -> subc_control::ClientControlResponse {
        let path = format!(
            "{}/../../fixtures/supervisor-health-v1/{file}.jsonl",
            env!("CARGO_MANIFEST_DIR")
        );
        let text = std::fs::read_to_string(path).unwrap();
        let line = text.lines().nth(1).expect("a reply line");
        serde_json::from_str(line).unwrap()
    }

    fn apply_entries(health: &mut Health, name: &str) -> bool {
        match reply(&format!("health-{name}")) {
            subc_control::ClientControlResponse::SupervisorHealth { modules, .. } => {
                health.apply_entries(Ok(modules))
            }
            other => panic!("not a health reply: {other:?}"),
        }
    }

    fn apply_roster(health: &mut Health, name: &str) -> bool {
        match reply(&format!("list-{name}")) {
            subc_control::ClientControlResponse::SupervisorList { modules, .. } => {
                health.apply_roster(Ok(modules))
            }
            other => panic!("not a roster reply: {other:?}"),
        }
    }

    /// The daemon's own replies in `supervisor-health-v1`, decoded as the
    /// client decodes them, and counted.
    fn served(name: &str) -> Health {
        let mut health = Health::default();
        apply_entries(&mut health, name);
        apply_roster(&mut health, name);
        health
    }

    #[test]
    fn attention_carries_the_command_only_when_the_health_summary_gives_one() {
        use subc_control::ClientControlResponse;

        let line = include_str!("../../../../fixtures/supervisor-reads-v1/samples.jsonl")
            .lines()
            .map(|line| serde_json::from_str::<serde_json::Value>(line).unwrap())
            .find(|sample| sample["tag"] == "health_command_summary")
            .expect("the stored health sample");
        let ClientControlResponse::SupervisorHealth { modules, .. } =
            serde_json::from_value(line["body"].clone()).unwrap()
        else {
            panic!("expected a stored health reply");
        };
        let mut health = Health::default();
        health.set_entries(Ok(modules));
        let report = health.summary().unwrap();
        let vault = &report.attention[0];
        assert_eq!(vault.module, "reed-vault");
        assert_eq!(vault.command(), Some("ck auth login"));
        assert_eq!(vault.detail.as_deref(), Some("signin_pending"));

        let report = served("ok-degraded").summary().unwrap();
        let bluebird = &report.attention[0];
        assert_eq!(bluebird.module, "bluebird");
        assert_eq!(bluebird.detail.as_deref(), Some("Queue is growing"));
        assert_eq!(bluebird.command(), None);

        apply_entries(&mut health, "summary");
        let report = health.summary().unwrap();
        assert_eq!(report.attention[0].command(), Some("ck health bluebird"));
    }

    #[test]
    fn only_a_trailing_ck_span_is_a_command() {
        assert_eq!(
            reported_command("Sign in to use the vault. `ck auth login`"),
            Some("ck auth login")
        );
        assert_eq!(
            reported_command("Restart it: `ck module restart mc`."),
            Some("ck module restart mc")
        );
        assert_eq!(reported_command("Check the file `config.jsonc`"), None);
        assert_eq!(reported_command("`ck auth login`"), None);
    }

    #[test]
    fn a_health_detail_is_not_a_source_of_commands() {
        let mut trouble = Trouble {
            module: "reed-vault".into(),
            word: "Degraded",
            summary: Some("Sign in to use the vault.".into()),
            detail: Some("Try `ck auth login`".into()),
        };
        assert_eq!(trouble.command(), None);
        trouble.summary = Some("Sign in to use the vault. `  `".into());
        assert_eq!(trouble.command(), None);
    }

    #[test]
    fn repeated_health_replies_keep_the_same_report() {
        let mut health = served("ok-degraded");
        let link = Link::Connected {
            modules: 2,
            ready: 2,
        };
        let summary = health.summary();
        let status = health.status(&link).label();
        assert!(!apply_entries(&mut health, "ok-degraded"));
        assert!(!apply_roster(&mut health, "ok-degraded"));
        assert!(!health.apply_connection_state(ConnectionState::Restored { epoch: 2 }));
        assert_eq!(health.summary(), summary);
        assert_eq!(health.status(&link).label(), status);

        assert!(apply_entries(&mut health, "failing-unknown"));
        assert!(apply_roster(&mut health, "failing-unknown"));
        assert_ne!(health.summary(), summary);
        assert!(health.apply_connection_state(ConnectionState::Dropped));
        assert!(!health.apply_connection_state(ConnectionState::Dropped));
        assert!(health.apply_entries(Err("Health read failed".into())));
        assert!(!health.apply_entries(Err("Health read failed".into())));
        assert!(apply_entries(&mut health, "failing-unknown"));
        assert!(!apply_entries(&mut health, "failing-unknown"));
    }

    /// Subconscious's samples count as the status bar should: a degraded
    /// module with its own reason, a failing one, one never checked (neither
    /// healthy nor a problem), and one turned off, which isn't counted.
    #[test]
    fn the_daemons_samples_are_counted() {
        let summary = served("ok-degraded").summary().unwrap();
        assert_eq!((summary.modules, summary.healthy), (2, 1));
        assert_eq!(
            summary.attention,
            [Trouble {
                module: "bluebird".into(),
                word: "Degraded",
                summary: None,
                detail: Some("Queue is growing".into()),
            }]
        );
        let summary = served("failing-unknown").summary().unwrap();
        assert_eq!((summary.modules, summary.healthy), (2, 0));
        assert_eq!(summary.unchecked, ["raincloud"]);
        assert_eq!(
            summary.attention,
            [Trouble {
                module: "sundial".into(),
                word: "Failing",
                summary: None,
                detail: Some("Storage unavailable".into()),
            }]
        );
        let summary = served("disabled").summary().unwrap();
        assert_eq!(
            (
                summary.modules,
                summary.attention.len(),
                summary.unchecked.len()
            ),
            (0, 0, 0),
            "a module turned off is not counted"
        );
    }

    #[test]
    fn a_health_summary_is_carried_beside_detail() {
        let mut health = Health::default();
        assert!(apply_entries(&mut health, "summary"));
        let summary = health.summary().unwrap();
        assert_eq!((summary.modules, summary.healthy), (2, 1));
        let [trouble] = summary.attention.as_slice() else {
            panic!("expected one module needing attention");
        };
        assert_eq!(trouble.module, "bluebird");
        assert_eq!(
            trouble.summary.as_deref(),
            Some(BLUEBIRD_SUMMARY),
            "the typed health summary reaches the dialog"
        );
        assert_eq!(trouble.detail.as_deref(), Some(BLUEBIRD_DETAIL));
        let entries = health.entries.unwrap();
        assert_eq!(entries[1].module_id, "northstar");
        assert_eq!(entries[1].summary, None);
    }

    #[test]
    fn changing_only_the_visible_summary_changes_the_report() {
        let mut health = Health::default();
        assert!(apply_entries(&mut health, "summary"));
        assert!(!apply_entries(&mut health, "summary"));

        let mut rows = health.entries.clone().unwrap();
        rows[0].summary = Some(" \t".into());
        assert!(
            health.apply_entries(Ok(rows.clone())),
            "the summary went away"
        );
        assert_eq!(health.summary().unwrap().attention[0].summary, None);
        rows[0].summary = None;
        assert!(
            !health.apply_entries(Ok(rows)),
            "blank and absent look alike"
        );
    }

    #[test]
    fn the_live_probe_reply_decodes_with_and_without_a_summary() {
        for (sample, expected) in [
            ("probe-summary", Some(BLUEBIRD_SUMMARY)),
            ("probe-no-summary", None),
        ] {
            let subc_control::ClientControlResponse::SupervisorHealthProbe {
                module_id,
                status,
                detail,
                summary,
                ..
            } = reply(sample)
            else {
                panic!("{sample} is not a live probe reply");
            };
            assert_eq!(module_id, "bluebird");
            assert_eq!(status, subc_protocol::session::HealthStatus::Degraded);
            assert_eq!(detail.as_deref(), Some(BLUEBIRD_DETAIL));
            assert_eq!(summary.as_deref(), expected, "{sample}");
        }
    }

    /// A failed read keeps what was read before and says why.
    #[test]
    fn a_failed_read_keeps_the_last_counts() {
        let mut health = Health::default();
        health.set_entries(Ok(vec![entry("aft", "ok", None)]));
        health.set_entries(Err("Subconscious didn't answer".into()));
        assert_eq!(health.summary().unwrap().healthy, 1);
        assert_eq!(health.failed.as_deref(), Some("Subconscious didn't answer"));
        health.set_entries(Ok(vec![entry("aft", "degraded", None)]));
        assert_eq!(health.failed, None);
        assert_eq!(health.summary().unwrap().attention.len(), 1);
    }

    #[test]
    fn health_status_words_and_tones_follow_the_link_and_last_read() {
        let health = Health::default();
        let status = health.status(&Link::Connecting);
        assert_eq!(
            (status.text.as_str(), status.tone),
            ("Connecting to CortexKit", Tone::Quiet)
        );
        assert!(!status.opens_modules);
        let unavailable = Link::Unavailable("Not running".into());
        let status = health.status(&unavailable);
        assert_eq!(
            (status.text.as_str(), status.tone),
            ("No link to CortexKit", Tone::Danger)
        );
        assert_eq!(status.reason, Some("Not running"));
        assert!(!status.opens_modules);

        // Subconscious answered but doesn't recognise this copy. A health
        // read that failed earlier isn't the reason.
        let mut failed = Health::default();
        failed.set_entries(Err("Health read failed".into()));
        let unrecognised = Link::Recovery(Recovery::Installed);
        let status = failed.status(&unrecognised);
        assert_eq!(
            (status.text.as_str(), status.tone, status.reason),
            ("No link to CortexKit", Tone::Danger, None)
        );
        assert_eq!(status.attention, None);
        assert!(!status.opens_modules);

        let linked = Link::Connected {
            modules: 3,
            ready: 2,
        };
        let status = health.status(&linked);
        assert_eq!(status.text, "Checking 3 modules");
        assert_eq!(
            status.tone,
            Tone::Quiet,
            "no module is known healthy before a health read answers"
        );
        assert!(status.opens_modules);
        let health = served("ok-degraded");
        let status = health.status(&linked);
        assert_eq!(status.tone, Tone::Attention);
        assert_eq!(
            status.label(),
            "CortexKit connected · 1 of 2 modules healthy, 1 needs attention"
        );
    }

    const LINKED: Link = Link::Connected {
        modules: 3,
        ready: 3,
    };

    /// The transport drops and comes back, as a restart of Subconscious
    /// looks from the app.
    fn restart(health: &mut Health) {
        health.connection_changed(ConnectionState::Dropped);
        health.connection_changed(ConnectionState::Restored { epoch: 2 });
    }

    /// Three modules, each with the status given.
    fn three(statuses: [&str; 3]) -> Vec<SupervisorHealthEntry> {
        ["aft", "broca", "insula"]
            .into_iter()
            .zip(statuses)
            .map(|(module, status)| entry(module, status, None))
            .collect()
    }

    fn bar(health: &Health) -> (String, Tone, Option<String>) {
        let status = health.status(&LINKED);
        (status.text, status.tone, status.attention)
    }

    fn says(text: &str, tone: Tone, attention: Option<&str>) -> (String, Tone, Option<String>) {
        (text.into(), tone, attention.map(str::to_owned))
    }

    /// Once every module has been checked, a restart changes nothing: the bar
    /// counts healthy modules as before, green, or with the attention badge.
    #[test]
    fn once_every_module_is_checked_the_bar_counts_healthy_modules() {
        let mut health = Health::default();
        restart(&mut health);
        health.set_entries(Ok(three(["ok", "ok", "ok"])));
        assert_eq!(
            bar(&health),
            says(
                "CortexKit connected · 3 of 3 modules healthy",
                Tone::Healthy,
                None
            )
        );
        health.set_entries(Ok(three(["ok", "degraded", "ok"])));
        assert_eq!(
            bar(&health),
            says(
                "CortexKit connected · 2 of 3 modules healthy",
                Tone::Attention,
                Some("1 needs attention")
            )
        );
    }

    /// After the link drops and comes back, modules not checked yet are
    /// coming back, until a read has every module checked; modules unchecked
    /// after that, with no new drop, are only being checked.
    #[test]
    fn after_the_link_comes_back_unchecked_modules_read_as_restarting() {
        let mut health = Health::default();
        restart(&mut health);
        assert_eq!(
            bar(&health),
            says("Modules restarting · 3 modules", Tone::Quiet, None),
            "before the first health read"
        );

        let mut health = Health::default();
        health.set_entries(Ok(three(["ok", "ok", "ok"])));
        restart(&mut health);
        // The roster read and the records held from before the drop have
        // every module checked, and still don't end the restart.
        health.set_roster(Ok(vec![row("aft", "running", true)]));
        health.set_entries(Ok(three(["unknown", "unknown", "unknown"])));
        assert_eq!(
            bar(&health),
            says("Modules restarting · 0 of 3 back", Tone::Quiet, None)
        );
        health.set_entries(Ok(three(["ok", "unknown", "unknown"])));
        assert_eq!(
            bar(&health),
            says("Modules restarting · 1 of 3 back", Tone::Quiet, None)
        );
        health.set_entries(Ok(three(["ok", "ok", "ok"])));
        health.set_entries(Ok(three(["ok", "ok", "unknown"])));
        assert_eq!(
            bar(&health),
            says("Checking modules · 2 of 3 checked", Tone::Quiet, None),
            "every module was checked once, so the restart is over"
        );

        // A health read that answers before word of the link coming back
        // ends the drop just the same.
        health.connection_changed(ConnectionState::Dropped);
        health.set_entries(Ok(three(["ok", "ok", "unknown"])));
        assert_eq!(
            bar(&health),
            says("Modules restarting · 2 of 3 back", Tone::Quiet, None)
        );
    }

    /// With no drop seen, as right after the app starts, modules not checked
    /// yet are being checked, and a failed read doesn't change that.
    #[test]
    fn unchecked_modules_with_no_restart_read_as_checking() {
        let mut health = Health::default();
        assert_eq!(bar(&health), says("Checking 3 modules", Tone::Quiet, None));
        health.set_entries(Ok(three(["ok", "unknown", "unknown"])));
        assert_eq!(
            bar(&health),
            says("Checking modules · 1 of 3 checked", Tone::Quiet, None)
        );
        health.set_entries(Err("read timed out".into()));
        assert_eq!(
            bar(&health),
            says("Checking modules · 1 of 3 checked", Tone::Quiet, None)
        );
    }

    /// A module not checked yet never hides one known to need attention.
    #[test]
    fn a_module_needing_attention_keeps_its_tone_while_others_are_unchecked() {
        let mut health = Health::default();
        health.set_entries(Ok(three(["ok", "failing", "unknown"])));
        assert_eq!(
            bar(&health),
            says(
                "Checking modules · 2 of 3 checked",
                Tone::Attention,
                Some("1 needs attention")
            )
        );
        restart(&mut health);
        health.set_entries(Ok(three(["degraded", "failing", "unknown"])));
        assert_eq!(
            bar(&health),
            says(
                "Modules restarting · 2 of 3 back",
                Tone::Attention,
                Some("2 need attention")
            )
        );
    }
}
