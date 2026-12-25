//! Where the window's data comes from when it is live: Subconscious on this
//! computer through the shared wire readers (`alfonso_core::wire`).
//!
//! The data layer's calls and watches run on tokio. Each sends what it reads
//! through a channel; this module passes every such message on to the
//! window's thread as a change to [`Data`], and wakes the window. The window
//! applies the changes at the start of its next frame ([`Live::take`]) and
//! builds its model from them ([`model`]).
//!
//! The feeds only read. The writes this app makes (sending a message,
//! stopping a turn, answering an ask) are asked for by the window, and only after its input
//! gate ([`crate::gate`]) found that the person really pressed the control.

use std::collections::{HashMap, HashSet};
#[cfg(any(feature = "tooling", test))]
use std::panic::Location;
use std::sync::Arc;
#[cfg(test)]
use std::sync::OnceLock;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

use alfonso_core::artifacts_list::SeenReviews;
use alfonso_core::live::{self, Sources};
use alfonso_core::live_context::Runners;
use alfonso_core::model::Model;
use alfonso_core::model::ThreadEntry;
use alfonso_core::step_log::ExactReads;
use alfonso_core::wire::artifacts::Artifacts;
use alfonso_core::wire::ask_calls::{self, AskCalls, Filed};
use alfonso_core::wire::asks::{self, Asks, PhotoSend, Refused};
use alfonso_core::wire::avatars::Genomes;
use alfonso_core::wire::bindings::{Bindings, ComputerBindings};
use alfonso_core::wire::board::Boards;
use alfonso_core::wire::conn::Conn;
use alfonso_core::wire::consent::Answered;
use alfonso_core::wire::consent::Approvals;
use alfonso_core::wire::context::{Breakdowns, Metas, Overlays, SessionRef, WindowMoves};
use alfonso_core::wire::details::AgentDetails;
use alfonso_core::wire::device_approvals::{self, Answer, Card, Decision};
use alfonso_core::wire::fleet::{self, Fleet, Owners};
use alfonso_core::wire::health::{self, Health, ModuleNames};
use alfonso_core::wire::map_states::MapStates;
use alfonso_core::wire::notes::Round as NotesRound;
use alfonso_core::wire::outbox::{self, Delivery, Outbox, PromoteFailed, SendState};
use alfonso_core::wire::places::Places;
use alfonso_core::wire::quota::Quotas;
use alfonso_core::wire::recognition::Platform;
use alfonso_core::wire::residence::{self, Residences};
use alfonso_core::wire::reviews::{self, NotSent, Sent, Subject};
use alfonso_core::wire::rooms;
use alfonso_core::wire::sessions::Sessions;
use alfonso_core::wire::steps::{Steps, history};
use alfonso_core::wire::stop::Stop;
use alfonso_core::wire::summarizer::Summarizers;
use alfonso_core::wire::transcript::{self, Key, Readable, StopFailed, Transcripts};
use alfonso_core::wire::updates;
use alfonso_core::wire::user_notices::{self, Action as NoticeAction, Notices};
use alfonso_core::wire::vault_answer::{Stopped, VaultAnswer};
use alfonso_core::wire::{Link, Op, connect_daemon, learn_prefrontal, no_daemon};
use alfonso_core::wire::{REOPEN_AFTER, snapshot};
use alfonso_core::wire::{notices, wake};
use rune::Waker;
use subc_client_rs::{CallError, CatalogList, ConsumerError, SubcConsumer};
use tokio::runtime::Runtime;
use tokio::sync::{mpsc, oneshot};

use crate::shown::{Shown, ShownBy};
use crate::snapshot_writer::{Queued, before_a_send};

pub(crate) mod account_login;
pub(crate) mod account_reads;
pub(crate) mod agent_dialogs;
pub(crate) mod agent_reads;
pub(crate) mod analytics_reads;
pub(crate) mod answer_history;
pub(crate) mod app_update;
pub(crate) mod approval_key;
pub(crate) mod archive;
pub(crate) mod archive_fleet;
pub(crate) mod artifact_reads;
pub(crate) mod backup;
pub(crate) mod cache_history;
pub(crate) mod cache_reads;
pub(crate) mod call_dialog;
pub(crate) mod call_words;
pub(crate) mod catalog_reads;
pub(crate) mod chat_files;
#[cfg_attr(test, allow(dead_code))]
mod ck;
pub(crate) mod command_reads;
pub(crate) mod computer_actions;
pub(crate) mod computer_lists;
pub(crate) mod computer_pairing;
pub(crate) mod computer_reads;
pub(crate) mod computer_removal;
pub(crate) mod connect_github;
pub(crate) mod connection;
pub(crate) mod connection_rules;
pub(crate) mod connection_tools;
pub(crate) mod connections;
mod context_reads;
pub(crate) mod conversation_reads;
pub(crate) mod desktop_account;
pub(crate) mod device_access;
pub(crate) mod dismiss_offers;
pub(crate) mod dnd_writes;
pub(crate) mod doctor;
pub(crate) mod exact_reads;
mod fed_link;
mod feeds;
pub(crate) mod flow_reads;
mod gate_names;
pub(crate) mod harness_programs;
pub(crate) mod import049;
pub(crate) mod links;
pub(crate) mod magic_context;
pub(crate) mod main_computer;
mod map_reads;
pub(crate) mod media_approvals;
pub(crate) mod model_name_reads;
mod module_catalog;
pub(crate) mod one_step;
mod owner_lookups;
pub(crate) mod paired_plans;
pub(crate) mod permission_reads;
pub(crate) mod permission_setup;
pub(crate) mod persona_list;
pub(crate) mod phone_code;
pub(crate) mod place;
pub(crate) mod place_writes;
pub(crate) mod profile_reads;
pub(crate) mod project_computers;
pub(crate) mod project_files;
pub(crate) mod project_folders;
pub(crate) mod projects;
pub(crate) mod quick_sessions;
mod quota_reads;
pub(crate) mod reach;
pub(crate) mod reader_reads;
mod review_moves;
mod room_reads;
mod room_writes;
pub(crate) mod routing_page;
pub(crate) mod run_chart_reads;
pub(crate) mod runs_tab;
pub(crate) mod screen_reader;
pub(crate) mod settings_approval;
pub(crate) mod settings_browser;
pub(crate) mod settings_check;
pub(crate) mod settings_reads;
pub(crate) mod settings_safety;
pub(crate) mod settings_waiting;
pub(crate) mod setup;
pub(crate) mod shells;
pub(crate) mod site_icons;
pub(crate) mod software_updates;
pub(crate) mod spending_reads;
pub(crate) mod stack;
pub(crate) mod start;
pub(crate) mod stats_reads;
pub(crate) mod status_page;
mod subjects;
#[cfg(all(test, tests_in = "source"))]
mod tests;
pub(crate) mod update;
pub(crate) mod voice;
pub(crate) mod work_reads;
pub(crate) mod work_row_reads;

/// What the data layer has said so far, as its own state types keep it.
pub struct Data {
    pub link: Shown<Link>,
    /// The number of the try whose answer `link` is, counted from 1; none
    /// before the first answer. It tells apart two answers that are equal.
    pub(crate) link_try: Shown<Option<u64>>,
    /// Subconscious recognised this process as Alfonso when it first
    /// connected. It never becomes false: a service that restarts forgets it.
    pub(crate) recognised: bool,
    pub(crate) profile: Shown<alfonso_core::wire::profile::Profile>,
    profile_pending: bool,
    profile_restored: bool,
    /// Whether this computer's daemon offers `app.confirm`, the Touch ID
    /// step account deletion needs, as its catalog lists it; None until read.
    pub(crate) app_confirm_advertised: Shown<Option<bool>>,
    /// Answering paired computers' approvals from this computer: setting
    /// up, the presence requests, and the keys' state.
    pub(crate) approval_keys: approval_key::ApprovalKeys,
    pub trying_link: Shown<bool>,
    /// The attempt to have this development build trusted, and how the last
    /// one ended, for every window's page.
    pub(crate) trust: Shown<alfonso_core::wire::recognition::trust::Approval>,
    /// The service refuses this copy of Alfonso on every route, with what it
    /// said. None again once a route opens.
    pub(crate) copy_refused: Shown<Option<alfonso_core::wire::copy_refused::Refusal>>,
    pub fleet: Shown<Fleet>,
    pub residences: ShownBy<String, Residences>,
    /// Lets sample screenshots show chat start notices before the app offers them.
    pub(crate) sample_chat_start: Shown<bool>,
    pub(crate) dnd_refused: ShownBy<String, HashMap<String, Vec<alfonso_core::dnd::Refused>>>,
    #[cfg(test)]
    pub(crate) dnd_calls: Option<agent_dialogs::Calls>,
    #[cfg(test)]
    pub(crate) dnd_wake_calls: Option<dnd_writes::WakeCalls>,
    pub places: ShownBy<String, Places>,
    pub this_computer: Shown<Option<String>>,
    pub steps: Shown<Steps>,
    pub stored_steps: Shown<history::History>,
    /// The step feeds of the paired computers that hold an Alfonso whose
    /// Cache pane is in sight.
    pub(crate) remote_steps: Shown<cache_history::Feeds>,
    cache_notices: ShownBy<String, HashMap<String, String>>,
    cache_history_answers: Vec<cache_history::Answer>,
    #[cfg(test)]
    pub(crate) cache_history_calls: Option<cache_history::Calls>,
    pub quotas: Shown<Quotas>,
    pub(crate) saved_resets: Shown<alfonso_core::wire::saved_reset::SavedResets>,
    /// The pane's choices and last answers from the spending ledger.
    pub analytics: Shown<alfonso_core::analytics::Analytics>,
    pub owners: Shown<Owners>,
    pub boards: ShownBy<String, Boards>,
    pub artifacts: Shown<Artifacts>,
    /// What each paired computer lists of the artifacts and reviews.
    pub(crate) remote_artifacts: Shown<computer_lists::RemoteArtifacts>,
    /// The reviews the artifacts reader has shown, as last read, with a
    /// code change's files.
    pub reviews: Shown<alfonso_core::wire::reviews::Reviews>,
    pub(crate) review_moves: Shown<review_moves::ReviewMoves>,
    /// The account list and the inventory of this computer's paired devices.
    pub computers: Shown<alfonso_core::wire::computers::Computers>,
    pub(crate) device_access:
        Shown<HashMap<String, alfonso_core::panes::computers::device_access::Editor>>,
    pub(crate) projects: Shown<projects::Held>,
    /// Which computers hold each project's folders: this computer's
    /// directory of computers and the listings of the paired computers a
    /// Projects page needs.
    pub(crate) project_computers: Shown<project_computers::Held>,
    /// All windows share the source and destination folders of past copies,
    /// the records of writes and which folders paired computers stopped
    /// sharing. The app keeps this information in memory only.
    pub(crate) project_files: Shown<project_files::Held>,
    /// What came back for the Projects form's new project folders: the
    /// GitHub reads of this computer's vault and the folder jobs' calls.
    pub(crate) project_folders: Shown<project_folders::Held>,
    pub(crate) github_connection: Shown<connect_github::Held>,
    /// The CortexKit catalog's list and open directory, read over HTTPS,
    /// and what Entorhinal says is installed here.
    pub(crate) cloud_catalog: Shown<catalog_reads::Held>,
    /// What this computer's own vault can do, as the module catalog last
    /// read on the current connection says.
    pub(crate) local_vault: Shown<alfonso_core::approval_registration::LocalVault>,
    /// The websites' own icons the Secrets page's rows show, read from the
    /// app's cache folder or downloaded from each website.
    pub(crate) site_icons: Shown<site_icons::Held>,
    /// This computer's private personas, as `persona.list` last gave them
    /// over the current connection, for the Catalog.
    pub(crate) persona_list: Shown<persona_list::Held>,
    /// What Service Connections said of the services outside this computer
    /// (connections' health, bots, search providers), for the Catalog and
    /// Sign-ins & keys.
    pub(crate) connections: Shown<connections::Held>,
    /// The tools plugin servers list through their connections, for the
    /// Catalog's side, apart from the overview so that a search count's
    /// refresh doesn't draw the tool area again.
    pub(crate) connection_tools: Shown<connection_tools::Held>,
    /// The answers the dialog for one of Service Connections' connections
    /// waits for: its settings and rules, its history, and its writes.
    pub(crate) connection_rules: Shown<connection_rules::Held>,
    /// What Backup and Restore (engram) said about the account's backups,
    /// for the Backup & Restore place, and the restore or export it follows.
    pub(crate) backup: Shown<backup::Held>,
    /// How the programs some sign-ins and chats need, such as Claude Code,
    /// stand on this computer.
    pub(crate) harness_programs: Shown<harness_programs::Held>,
    /// What Magic Context's scan found of its 0.49 plugin's chats, and the
    /// import of them Prefrontal runs, for the import sheet.
    pub(crate) import049: Shown<import049::Held>,
    /// What the page for a person without an active Fonso reads, and a Fonso
    /// just hired that the list doesn't hold yet.
    pub(crate) start: Shown<start::Held>,
    pub remote_pairing: Shown<alfonso_core::wire::remote_pairing::RemotePairing>,
    pub(crate) computer_watch: Shown<computer_actions::Watch>,
    /// Pairing this computer with another computer of the account: the one
    /// under way, or the last one's outcome until the person presses Done.
    pub(crate) computer_pairing: Shown<alfonso_core::wire::pairing::Pairing>,
    /// A batch pairing a phone or app, or this app, with several of this
    /// computer's computers at once, and the watch that follows it.
    pub one_step: Shown<alfonso_core::wire::remote_pairing_batch::Batch>,
    pub(crate) one_step_watch: Shown<one_step::Watch>,
    /// Whether this computer's Connected Devices offers what Add a phone
    /// asks for. An older one doesn't, and then no page speaks of it.
    pub(crate) adds_phones: Shown<bool>,
    /// The attempt at adding a phone that its dialog shows.
    pub(crate) phone_code: Shown<phone_code::Held>,
    /// The overview and picked details last read from Basal, with the shared pick.
    pub flows: Shown<alfonso_core::wire::flows::Flows>,
    pub settings: Shown<alfonso_core::panes::settings::state::SettingsState>,
    settings_reads: Shown<settings_reads::Inbox>,
    pub(crate) remote_builds: Shown<settings_reads::eligibility::Read>,
    pub(crate) budget_shared: Shown<crate::panes::analytics::budget_shared::Drafts>,
    /// A change made in a module's settings file outside this app, which
    /// waits for approval, and the module rows that say when to read it.
    pub(crate) settings_waiting: Shown<settings_waiting::Inbox>,
    /// Settings' Settings protection page: how approval stands on this
    /// computer, and the review that turns it on or off.
    pub(crate) settings_approval: Shown<settings_approval::Inbox>,
    /// Settings' Safety level page: its reads, the level picked, and the
    /// Apply or Undo under way.
    pub(crate) settings_safety: Shown<settings_safety::Inbox>,
    /// AI Model Routing's own settings page: its draft, a save of it, and
    /// what each window asked about on it.
    pub(crate) routing_page: Shown<routing_page::Inbox>,
    /// Check a task's answers on their way to the windows that asked, and
    /// the numbers that tell one visit or request from another. Only the
    /// poll reads it; each window draws from its own state.
    pub(crate) settings_check: Shown<settings_check::Inbox>,
    /// The answers to Browser and Computer Use's check for Google Chrome on
    /// their way to the windows that asked. Only the poll reads it; each
    /// window draws from its own state.
    pub(crate) settings_browser: Shown<settings_browser::Inbox>,
    /// What Settings' Computer permissions page and the hint that leads
    /// there show, and the poll's record of what it reads for them.
    pub(crate) permission_setup: Shown<permission_setup::Held>,
    pub(crate) permission_setup_reads: permission_setup::Reads,
    /// Where Settings' Updates page and the title bar's Updates entry read
    /// updates from, and what carries out a press on them. None while the
    /// app has nowhere to read them from: then neither is shown.
    pub(crate) updates: Shown<Option<crate::panes::settings::UpdatesSource>>,
    pub(crate) software: Shown<(updates::Report, updates::Check)>,
    pub(crate) sign_ins_transport_epoch: Option<u64>,
    disk: Shown<Option<alfonso_core::wire::disk::DiskStatus>>,
    /// Whether the daemon's `server.describe` lists the capability that says
    /// `ck hub join` is installed with it; none until that read answers.
    /// The Computers place names the command only when it is listed.
    pub(crate) hub_commands: Shown<Option<bool>>,
    /// Settling which of the person's computers is the main one: what the
    /// Computers place shows of it, and the one run that does it.
    pub(crate) main_computer: Shown<alfonso_core::panes::computers::main_computer::Held>,
    /// Each window's Runs tab in Analytics, as the Spending Tracker last
    /// read it, and the watch those windows share.
    pub(crate) runs_tab: ShownBy<crate::state::WindowId, runs_tab::Held>,
    /// What the Spending Tracker said of its limits for the Spending page,
    /// and its watch.
    pub(crate) spending: Shown<alfonso_core::wire::spend_limits::Held>,
    /// Check an Alfonso's answers on their way to the dialogs that asked,
    /// and the numbers that tell one dialog, request or connection from
    /// another. Only the poll reads it.
    pub(crate) media_check: Shown<spending_reads::media_check::Inbox>,
    /// What Prefrontal has said of the chart the window has open, and its watch.
    pub(crate) run_chart: Shown<Option<run_chart_reads::Read>>,
    pub seen_reviews: Shown<SeenReviews>,
    pub rooms: Shown<alfonso_core::wire::rooms::Rooms>,
    room_feeds: ShownBy<String, room_reads::RoomFeeds>,
    room_hub_changes: ShownBy<String, ()>,
    pub room_writes: Shown<alfonso_core::wire::rooms::RoomWrites>,
    pub room_pending_creates: Shown<rooms::Creations>,
    pub(crate) room_list_hub: Shown<Option<rooms::shared::HubState>>,
    room_list_refresh: Shown<rooms::ListRefresh>,
    pub room_dismissals: Shown<rooms::Dismissals>,
    pub(crate) repairing_room: Shown<Option<rooms::Room>>,
    pub seen_rooms: Shown<alfonso_core::panes::rooms::SeenRooms>,
    pub(crate) room_rows_version: Shown<u64>,
    /// Replies to Create, named by their send id, for the dialog that sent them.
    pub room_creations: Shown<Vec<room_writes::CreationReply>>,
    pub asks: Shown<Asks>,
    pub(crate) proposal_operations: Shown<crate::panes::ask_dialog::proposal::Operations>,
    /// The whole read of the closed ask open in the dialog, by its id, once
    /// it lands: the ask with how it ended, `None` once prefrontal no longer
    /// keeps it, or why it couldn't be read.
    pub closed_ask: Shown<Option<(String, ClosedRead)>>,
    /// What came back from the sends about asks (an answer, a question to
    /// the agent, a dismissal), waiting for the ask dialog to take them.
    pub ask_replies: Shown<Vec<AskReply>>,
    /// What came back from keeping a question for later, or from stopping,
    /// waiting for the ask dialog to take it.
    pub keep_replies: Shown<Vec<KeepReply>>,
    pub(crate) document_notes: Shown<Vec<DocumentNotesReply>>,
    /// What came back from Cingulate, waiting for the open dialog to take it.
    pub approval_replies: Shown<Vec<ApprovalReply>>,
    pub approval_rechecks: Shown<Vec<ApprovalRecheck>>,
    pub(crate) vault_home_replies: Shown<Vec<VaultHomeReply>>,
    /// What came back for the temporary previews approval cards opened,
    /// waiting for the poll to give each to the card that asked.
    pub(crate) preview_replies: Shown<Vec<crate::panes::ask_dialog::preview::OpenReply>>,
    /// How many times this computer's connection to the daemon dropped or
    /// came back: a temporary preview opened over another connection is
    /// let go.
    pub(crate) preview_link: Shown<u64>,
    /// The vault's grant and card answer, back from the connection.
    pub vault_replies: Shown<Vec<VaultReply>>,
    pub approvals: Shown<Approvals>,
    media_approvals: Shown<media_approvals::Held>,
    pub device_approvals: Shown<alfonso_core::wire::device_approvals::DeviceApprovals>,
    pub permissions: Shown<alfonso_core::wire::permissions::Permissions>,
    /// The answers given on each computer, for the History tab of
    /// Permissions.
    pub(crate) answer_history: Shown<answer_history::Held>,
    pub(crate) answer_history_reads: answer_history::Reads,
    /// The removals of permissions shared across computers that this app
    /// sent or saw, for every window: closing a window drops none of them.
    pub(crate) permission_removals: Shown<alfonso_core::panes::permissions::Removals>,
    /// The list reads: the one on its way, the one owed after a revoke, and
    /// the connection they go out on.
    pub(crate) permission_reads: permission_reads::Reads,
    #[cfg(test)]
    pub(crate) permission_calls: Option<permission_reads::ListCalls>,
    pub details: ShownBy<String, AgentDetails>,
    pub(crate) agent_dialogs: Shown<agent_dialogs::Inbox>,
    /// Apply now is shared by all windows showing the same Alfonso.
    pub(crate) plan_submissions: ShownBy<String, HashMap<String, agent_dialogs::plan_change::Held>>,
    /// The plans waiting for the Alfonsos the paired computers hold, as
    /// each computer's fleet watch reports them.
    pub(crate) paired_plans: ShownBy<String, paired_plans::PairedPlans>,
    /// What every window shares of the paired details actions: the changes
    /// in flight and the operations each paired computer shares.
    pub(crate) details_actions: Shown<agent_dialogs::details::change::Actions>,
    /// Whether each paired computer that lists a question offers the
    /// checked Dismiss.
    pub(crate) dismiss_offers: Shown<dismiss_offers::DismissOffers>,
    /// The moves to another harness the window follows.
    pub(crate) moves: Shown<agent_dialogs::switch::Moves>,
    /// How many notices Entorhinal's location watch has sent. A details
    /// dialog following a move to another computer reads the move again at
    /// each one, since the notices carry no move. Never drawn.
    pub(crate) where_notices: u64,
    /// What the Alfonsos whose details or configuration page a window holds
    /// are made of, as Prefrontal last said.
    pub(crate) configurations: Shown<agent_dialogs::persona_config::Held>,
    /// The Fonsos' own GitHub bots and the accounts one can be made for.
    /// The app doesn't ask any service for them yet, so only sample scenes
    /// and tests fill this in.
    pub(crate) own_bots: Shown<alfonso_core::panes::own_bot::Held>,
    pub(crate) archives: Shown<archive::Archives>,
    pub(crate) archive_fleet: Shown<archive_fleet::FleetArchives>,
    pub(crate) commands: Shown<command_reads::Inbox>,
    pub(crate) detail_pages: Shown<agent_reads::Pages>,
    pub notices: Shown<Notices>,
    /// Refused notice actions and the showing of the panel they belong to.
    pub notice_failures: Shown<Vec<(u64, String)>>,
    pub genomes: Shown<Genomes>,
    pub(crate) rendered_avatars: Vec<crate::creatures::Finished>,
    pub health: Shown<Health>,
    pub(crate) status_page: status_page::Driver,
    pub(crate) module_names: Shown<ModuleNames>,
    pub(crate) doctor: Shown<Option<doctor::Read>>,
    pub(crate) doctor_talk: Shown<Option<alfonso_core::panes::doctor::talk::Column>>,
    /// The setup run the setup sheet shows, started from Settings.
    pub(crate) setup: Shown<Option<setup::Read>>,
    /// The update of this computer that the update dialog shows, and what
    /// the window says of it elsewhere.
    pub(crate) update: Shown<update::Read>,
    pub(crate) update_outside: Shown<update::Outside>,
    /// Whether CortexKit runs on this computer while the window has no link
    /// to it, and a start the person asked for.
    pub(crate) stack: Shown<stack::Read>,
    /// What two file checks said of CortexKit on this computer, at startup
    /// and before each status read: whether `ck` and the daemon's service
    /// definition are there ([`alfonso_core::stack::hint`]). Only a hint:
    /// a link that connects and the status read's answer both win over it.
    pub(crate) stack_hint: Shown<alfonso_core::stack::Here>,
    /// Whether the regular app is installed, read only by the setup program.
    pub(crate) app_installed: Shown<bool>,
    /// How far opening Alfonso is on the setup program's page for a computer
    /// that has CortexKit already. After a setup, its last page has its own.
    pub(crate) open_installed: Shown<alfonso_core::panes::setup::open_app::Page>,
    /// How the last start of the service ended, until the poll hands it to
    /// the stack driver. Never drawn.
    pub(crate) stack_started: Option<alfonso_core::stack::Started>,
    pub runners: Shown<Runners>,
    pub(crate) context_moves: WindowMoves,
    pub breakdowns: ShownBy<SessionRef, Breakdowns>,
    pub work_breakdowns: Shown<Breakdowns>,
    pub work_facts: Shown<alfonso_core::wire::session_facts::SessionFactsReads>,
    #[cfg(test)]
    pub(crate) work_calls: Option<Vec<work_reads::Read>>,
    #[cfg(test)]
    pub(crate) context_part_calls: Option<Vec<crate::dialog::context_part::Recorded>>,
    #[cfg(test)]
    pub(crate) step_pages: Option<Vec<Key>>,
    pub metas: ShownBy<SessionRef, Metas>,
    /// What Magic Context's summarizer does for each session a pane shows.
    pub summarizers: ShownBy<SessionRef, Summarizers>,
    pub map_states: ShownBy<SessionRef, MapStates>,
    map_overlays: Shown<Overlays>,
    map_sessions: Shown<HashSet<SessionRef>>,
    /// The last change to each visible session's message states, for chat projections.
    map_revisions: HashMap<SessionRef, u64>,
    map_revision: u64,
    sessions: ShownBy<String, Sessions>,
    context_watch: Shown<context_reads::ContextWatches>,
    pub(crate) magic_context: Shown<crate::state::magic_context::Place>,
    magic_context_driver: magic_context::Driver,
    /// The chats being followed, and those kept from before.
    pub transcripts: ShownBy<Key, Transcripts>,
    pub(crate) model_names: Shown<alfonso_core::wire::model_names::Names>,
    model_name_reads: model_name_reads::Reads,
    /// The words of the Stats for nerds pane: its three averages, and what
    /// each of the three windows is made of.
    pub(crate) stats: Shown<alfonso_core::panes::stats::View>,
    pub(crate) stats_details: ShownBy<stats_reads::Span, stats_reads::BySpan>,
    pub(crate) stats_reads: stats_reads::Held,
    /// The speed beside the model in a chat's message box, by the computer
    /// the chat runs on and the model.
    pub(crate) chat_speeds: ShownBy<stats_reads::ChatModel, stats_reads::ChatSpeeds>,
    pub attachment_details: Shown<alfonso_core::wire::transcript::AttachmentDetails>,
    pub catalog: Shown<alfonso_core::wire::catalog::Limits>,
    pub(crate) cache_why: Shown<alfonso_core::wire::cache_why::CacheWhy>,
    #[cfg(test)]
    pub(crate) cache_why_calls: Option<Vec<(SessionRef, Vec<u64>)>>,
    pub chat_thumbs: Shown<alfonso_core::wire::media::Thumbs>,
    chat_file_sessions: Shown<HashSet<Key>>,
    /// The exact messages read for steps the person opened in a step log,
    /// where the page's copy of a call was shortened.
    pub exact_steps: Shown<ExactReads>,
    pub(crate) call_cache: alfonso_core::panes::call_dialog::cache::Cache,
    pub(crate) call_ahead: alfonso_core::panes::call_dialog::cache::ReadAhead,
    /// The live watches the open calls' pages share, and the link
    /// generation their reads belong to.
    pub(crate) call_live: call_dialog::live::Watches,
    /// What the chats' stretch lines in sight read of their calls' views
    /// and records ([`call_words`]).
    pub(crate) call_words: call_words::CallWords,
    /// The last tool definitions read in the delegated-work context reader.
    pub(crate) call_context: Shown<Option<(Key, Arc<alfonso_core::context_parts::Part>)>>,
    /// Each Alfonso's commands, as AFT's shell watch lists them, while a
    /// Shells pane shows that Alfonso or an open call follows one of them.
    pub(crate) shells: Shown<shells::Held>,
    #[cfg(test)]
    pub(crate) call_dialog_calls: Option<Vec<call_dialog::Recorded>>,
    /// Which ask each `ask` call in those chats filed, and how it ended.
    pub ask_calls: Shown<AskCalls>,
    /// Counts the reads of `ask_calls` that came back, so a chat can tell
    /// that what it drew its ask cards from has changed.
    pub asks_read: Shown<u64>,
    /// The messages the person sent from this window that their chats
    /// don't hold yet, and how far each got.
    pub outbox: Shown<Outbox>,
    /// The stop the person last asked for in each chat, and how far it got.
    pub stops: Shown<HashMap<Key, Stop>>,
    /// The chats whose facts must be read again: a stop named a run that
    /// was no longer the one running, so what this app holds of the chat's
    /// run is old.
    facts_due: Shown<Vec<Key>>,
    /// Which computer each Alfonso is read from: this one, a paired one, or
    /// one whose link has not answered yet.
    pub(crate) bindings: ShownBy<String, Bindings>,
    /// The links the paired computers' own lists are read through, such as
    /// the asks waiting on the person there, each with its number.
    pub(crate) computer_bindings: Shown<ComputerBindings>,
    computer_lists: computer_lists::ComputerLists,
    paired_follows: paired_plans::Follows,
    /// What the account says of the paired computers and their links.
    pub(crate) links: links::Links,
    reach: reach::Reach,
    /// The quick-session engine and driver every window's Sessions list
    /// shares, with the links the rail may read over.
    pub(crate) quick_sessions: quick_sessions::Host,
    /// What each window's Sessions list holds, by window number.
    pub(crate) quick_session_rails: ShownBy<u64, quick_sessions::Rails>,
}

#[cfg(test)]
impl Data {
    pub(crate) fn cell_versions(
        &self,
        touch: bool,
    ) -> impl IntoIterator<Item = crate::shown_fields::CellVersion> {
        crate::shown_fields::snapshot!(
            Data,
            self,
            touch,
            link,
            link_try,
            profile,
            app_confirm_advertised,
            trying_link,
            trust,
            copy_refused,
            fleet,
            residences,
            sample_chat_start,
            dnd_refused,
            places,
            this_computer,
            steps,
            stored_steps,
            remote_steps,
            cache_notices,
            quotas,
            saved_resets,
            analytics,
            owners,
            boards,
            artifacts,
            remote_artifacts,
            reviews,
            review_moves,
            computers,
            device_access,
            projects,
            project_computers,
            project_files,
            project_folders,
            github_connection,
            cloud_catalog,
            local_vault,
            site_icons,
            persona_list,
            connections,
            connection_tools,
            connection_rules,
            backup,
            harness_programs,
            import049,
            start,
            remote_pairing,
            computer_watch,
            computer_pairing,
            one_step,
            one_step_watch,
            adds_phones,
            phone_code,
            flows,
            settings,
            settings_reads,
            remote_builds,
            budget_shared,
            settings_waiting,
            settings_approval,
            settings_safety,
            routing_page,
            settings_check,
            settings_browser,
            permission_setup,
            updates,
            software,
            disk,
            hub_commands,
            main_computer,
            runs_tab,
            spending,
            media_check,
            run_chart,
            seen_reviews,
            rooms,
            room_feeds,
            room_hub_changes,
            room_writes,
            room_pending_creates,
            room_list_hub,
            room_list_refresh,
            room_dismissals,
            repairing_room,
            seen_rooms,
            room_rows_version,
            room_creations,
            asks,
            proposal_operations,
            closed_ask,
            ask_replies,
            keep_replies,
            document_notes,
            approval_replies,
            approval_rechecks,
            vault_home_replies,
            preview_replies,
            preview_link,
            vault_replies,
            approvals,
            media_approvals,
            device_approvals,
            permissions,
            answer_history,
            permission_removals,
            details,
            agent_dialogs,
            plan_submissions,
            paired_plans,
            details_actions,
            dismiss_offers,
            moves,
            configurations,
            own_bots,
            archives,
            archive_fleet,
            commands,
            detail_pages,
            notices,
            notice_failures,
            genomes,
            health,
            module_names,
            doctor,
            doctor_talk,
            setup,
            update,
            update_outside,
            stack,
            stack_hint,
            app_installed,
            open_installed,
            runners,
            breakdowns,
            work_breakdowns,
            work_facts,
            metas,
            summarizers,
            map_states,
            map_overlays,
            map_sessions,
            sessions,
            context_watch,
            magic_context,
            transcripts,
            model_names,
            stats,
            stats_details,
            chat_speeds,
            attachment_details,
            catalog,
            cache_why,
            chat_thumbs,
            chat_file_sessions,
            exact_steps,
            call_context,
            shells,
            ask_calls,
            asks_read,
            outbox,
            stops,
            facts_due,
            bindings,
            computer_bindings,
            quick_session_rails,
        )
    }
}

impl Data {
    /// The latest measurement reported by Subconscious, if it had one.
    pub(crate) fn disk_reading(&self) -> Option<&alfonso_core::wire::disk::DiskStatus> {
        self.disk.as_ref()
    }

    /// With nothing read yet, and `link` as the link's state.
    pub fn new(link: Link) -> Data {
        Data {
            link: link.into(),
            link_try: None.into(),
            recognised: false,
            profile: Default::default(),
            profile_pending: false,
            profile_restored: false,
            app_confirm_advertised: None.into(),
            approval_keys: approval_key::ApprovalKeys::default(),
            trying_link: false.into(),
            trust: Default::default(),
            copy_refused: None.into(),
            fleet: Fleet::default().into(),
            residences: Residences::default().into(),
            sample_chat_start: false.into(),
            dnd_refused: ShownBy::default(),
            #[cfg(test)]
            dnd_calls: None,
            #[cfg(test)]
            dnd_wake_calls: None,
            places: Places::default().into(),
            this_computer: None.into(),
            steps: Steps::default().into(),
            stored_steps: history::History::default().into(),
            remote_steps: Default::default(),
            cache_notices: Default::default(),
            cache_history_answers: Vec::new(),
            #[cfg(test)]
            cache_history_calls: None,
            quotas: Quotas::default().into(),
            saved_resets: Default::default(),
            analytics: Default::default(),
            owners: Owners::default().into(),
            boards: Boards::default().into(),
            artifacts: Artifacts::default().into(),
            remote_artifacts: Default::default(),
            reviews: Default::default(),
            review_moves: Default::default(),
            computers: Default::default(),
            device_access: Default::default(),
            projects: Default::default(),
            project_computers: Default::default(),
            project_files: Default::default(),
            project_folders: Default::default(),
            github_connection: Default::default(),
            cloud_catalog: Default::default(),
            local_vault: Default::default(),
            site_icons: Default::default(),
            persona_list: Default::default(),
            connections: Default::default(),
            connection_tools: Default::default(),
            connection_rules: Default::default(),
            backup: Default::default(),
            harness_programs: Default::default(),
            import049: Default::default(),
            start: Default::default(),
            magic_context: Default::default(),
            magic_context_driver: Default::default(),
            remote_pairing: Default::default(),
            computer_watch: Default::default(),
            computer_pairing: Default::default(),
            one_step: Default::default(),
            one_step_watch: Default::default(),
            adds_phones: Default::default(),
            phone_code: Default::default(),
            flows: Default::default(),
            settings: Default::default(),
            settings_reads: Default::default(),
            remote_builds: Default::default(),
            budget_shared: Default::default(),
            settings_waiting: Default::default(),
            settings_approval: Default::default(),
            settings_safety: Default::default(),
            routing_page: Default::default(),
            settings_check: Default::default(),
            settings_browser: Default::default(),
            permission_setup: Default::default(),
            permission_setup_reads: Default::default(),
            updates: Default::default(),
            software: Default::default(),
            sign_ins_transport_epoch: None,
            disk: Default::default(),
            hub_commands: Default::default(),
            main_computer: Default::default(),
            runs_tab: Default::default(),
            spending: Default::default(),
            media_check: Default::default(),
            run_chart: None.into(),
            seen_reviews: SeenReviews::default().into(),
            rooms: Default::default(),
            room_feeds: Default::default(),
            room_hub_changes: Default::default(),
            room_writes: Default::default(),
            room_pending_creates: Default::default(),
            room_list_hub: Default::default(),
            room_list_refresh: Default::default(),
            room_dismissals: Default::default(),
            repairing_room: Default::default(),
            seen_rooms: Default::default(),
            room_rows_version: 0.into(),
            room_creations: Vec::new().into(),
            asks: Asks::default().into(),
            proposal_operations: Default::default(),
            closed_ask: None.into(),
            ask_replies: Vec::new().into(),
            keep_replies: Vec::new().into(),
            document_notes: Vec::new().into(),
            approvals: Approvals::default().into(),
            media_approvals: Default::default(),
            approval_replies: Vec::new().into(),
            approval_rechecks: Vec::new().into(),
            vault_home_replies: Vec::new().into(),
            preview_replies: Vec::new().into(),
            preview_link: 0.into(),
            vault_replies: Vec::new().into(),
            device_approvals: Default::default(),
            permissions: Default::default(),
            answer_history: Default::default(),
            answer_history_reads: Default::default(),
            permission_removals: Default::default(),
            permission_reads: Default::default(),
            #[cfg(test)]
            permission_calls: None,
            details: AgentDetails::default().into(),
            agent_dialogs: agent_dialogs::Inbox::default().into(),
            plan_submissions: Default::default(),
            paired_plans: Default::default(),
            details_actions: Default::default(),
            dismiss_offers: Default::default(),
            moves: Default::default(),
            configurations: Default::default(),
            own_bots: Default::default(),
            archives: archive::Archives::default().into(),
            archive_fleet: archive_fleet::FleetArchives::default().into(),
            commands: command_reads::Inbox::default().into(),
            detail_pages: Default::default(),
            notices: Notices::default().into(),
            notice_failures: Vec::new().into(),
            genomes: Genomes::default().into(),
            rendered_avatars: Vec::new(),
            health: Health::default().into(),
            status_page: status_page::Driver::default(),
            module_names: Default::default(),
            doctor: Default::default(),
            doctor_talk: Default::default(),
            setup: Default::default(),
            update: Default::default(),
            update_outside: Default::default(),
            stack: Default::default(),
            stack_hint: Default::default(),
            app_installed: Default::default(),
            open_installed: Default::default(),
            stack_started: None,
            runners: Runners::default().into(),
            context_moves: WindowMoves::default(),
            breakdowns: Breakdowns::default().into(),
            work_breakdowns: Breakdowns::default().into(),
            work_facts: Default::default(),
            #[cfg(test)]
            work_calls: None,
            #[cfg(test)]
            context_part_calls: None,
            #[cfg(test)]
            step_pages: None,
            metas: Metas::default().into(),
            summarizers: Summarizers::default().into(),
            map_states: MapStates::default().into(),
            map_overlays: Overlays::default().into(),
            map_sessions: HashSet::new().into(),
            map_revisions: HashMap::new(),
            map_revision: 0,
            where_notices: 0,
            sessions: Sessions::default().into(),
            context_watch: Default::default(),
            // A module's notice may come with a record of its own, which
            // the chat draws as an arrival.
            transcripts: Transcripts::with_notice_records(true).into(),
            model_names: Default::default(),
            model_name_reads: Default::default(),
            stats: Default::default(),
            stats_details: Default::default(),
            stats_reads: Default::default(),
            chat_speeds: Default::default(),
            attachment_details: Default::default(),
            catalog: Default::default(),
            cache_why: Default::default(),
            #[cfg(test)]
            cache_why_calls: None,
            chat_thumbs: Default::default(),
            chat_file_sessions: Default::default(),
            exact_steps: ExactReads::default().into(),
            call_context: None.into(),
            shells: Default::default(),
            call_cache: Default::default(),
            call_ahead: Default::default(),
            call_live: Default::default(),
            call_words: Default::default(),
            #[cfg(test)]
            call_dialog_calls: None,
            ask_calls: AskCalls::default().into(),
            asks_read: 0.into(),
            outbox: Outbox::default().into(),
            stops: HashMap::new().into(),
            facts_due: Vec::new().into(),
            bindings: Bindings::default().into(),
            computer_bindings: Default::default(),
            computer_lists: Default::default(),
            paired_follows: Default::default(),
            links: Default::default(),
            reach: Default::default(),
            quick_sessions: Default::default(),
            quick_session_rails: Default::default(),
        }
    }

    /// Records a stop of run `run` of chat `key` that could not be sent,
    /// because there is no link to Subconscious. Nothing left this
    /// computer, so the next stop of that run is a new request.
    pub fn stop_unsent(&mut self, key: &Key, run: &str) {
        let request = self.stops.entry(key.clone()).or_default().begin(run);
        let failed = StopFailed {
            reason: alfonso_core::wire::reconnect::NO_LINK_REASON.into(),
            maybe_sent: false,
        };
        self.stopped(key, &request, Err(failed));
    }

    /// Takes Occipital's answer to the stop of chat `key` sent under
    /// `request`. A run it no longer had active means this app's idea of
    /// the chat's run was old, so the chat's facts are read again and Stop
    /// shows for the run that is running.
    pub(crate) fn stopped(
        &mut self,
        key: &Key,
        request: &str,
        result: Result<transcript::Stopped, StopFailed>,
    ) {
        let Some(stop) = self.stops.get_mut(key) else {
            return;
        };
        if stop.answer(request, result) == Some(true) {
            self.facts_due.push(key.clone());
        }
    }

    /// The host already named by the session watch, when it has answered.
    pub(crate) fn chat_runner(&self, agent: &str, key: &Key) -> Option<String> {
        ShownBy::of(&self.sessions, agent)
            .runner(agent, &key.0, &key.1)
            .flatten()
    }

    /// The session `agent` lives in, as the key its chat is read by, once
    /// it is known. For an Alfonso read from this computer, Prefrontal's
    /// fleet row says which it is. Entorhinal's list is not asked: it can
    /// hold a worker's chat with no role, newer than the head. For one read
    /// from a paired computer,
    /// that computer's Entorhinal does (`Sessions::head_of`): this
    /// computer's row may name a session left behind when it moved. While
    /// its computer's link has not answered, it has none.
    pub fn chat_of(&self, agent: &str) -> Option<Key> {
        match self.away(agent) {
            Some(reach::Away::Paired) => self.sessions.head_of(agent),
            Some(reach::Away::Waiting) => None,
            None => {
                let session = self.residence(agent)?.residence.as_ref()?;
                Some((session.harness.clone(), session.session.clone()?))
            }
        }
    }

    /// Whether the chat `sent` went to is still the one its Alfonso's
    /// messages go to now, so Send again may pick up a placement Occipital
    /// refused there: the same computer (this one, or a paired one by its
    /// fingerprint, on a link that answered), the same session on the same
    /// known runner, readable, and no move under way or about to start.
    /// Anything unknown counts as changed.
    pub(crate) fn placement_destination(&self, sent: &outbox::Sent) -> bool {
        use outbox::MoveDestination;
        let agent = sent.agent.as_str();
        let place = self.write_place(agent);
        let key: Key = (sent.harness.clone(), sent.session.clone());
        if matches!(place, reach::WritePlace::Waiting(_))
            || place.fingerprint() != sent.computer.as_deref()
            || self.chat_of(agent).as_ref() != Some(&key)
            || self.outbox.has_move_queue(agent)
            || sent.waits_on_move()
        {
            return false;
        }
        let runner = self.chat_runner(agent, &key);
        if runner.is_none() || runner.as_deref() != sent.runner() {
            return false;
        }
        let readers = self.moving_readers(agent);
        let destination = match (&readers.destination, &place) {
            (MoveDestination::Local { key: here, .. }, reach::WritePlace::Here) => *here == key,
            (MoveDestination::Paired, reach::WritePlace::Paired { .. }) => true,
            _ => false,
        };
        destination
            && !readers.switching
            && self.transcripts.readable_of(&key) == Some(Readable::Ready)
    }

    pub(crate) fn moving_readers(&self, agent: &str) -> outbox::MoveReaders {
        use outbox::MoveDestination;
        let residence = self.residence(agent).and_then(|row| row.residence.clone());
        let place = self.place_of(agent).cloned();
        let destination = if place.as_ref().is_some_and(|p| p.is_archived()) {
            MoveDestination::Archived
        } else if self.away(agent) == Some(reach::Away::Paired) {
            MoveDestination::Paired
        } else if self.elsewhere(agent)
            || place
                .as_ref()
                .is_some_and(|p| !p.stale && p.status == "held_elsewhere")
        {
            MoveDestination::Elsewhere
        } else {
            self.chat_of(agent).map_or(MoveDestination::Unknown, |key| {
                let runner = self.chat_runner(agent, &key);
                let readable = self.transcript_readable(&key);
                let ready = matches!(readable, Some(Readable::Ready))
                    || (matches!(readable, None | Some(Readable::Unrecorded))
                        && runner.as_deref().is_some_and(transcript::hosted_by_runner));
                MoveDestination::Local { key, runner, ready }
            })
        };
        outbox::MoveReaders {
            residence,
            sessions: self.sessions.observed(agent),
            place,
            destination,
            switching: self
                .residence(agent)
                .and_then(|row| row.switch.as_ref())
                .is_some_and(|summary| summary.open()),
        }
    }

    /// How many of the person's notices are unread, once Prefrontal has sent
    /// them: its own count for the whole fleet when it gives one, since the
    /// app holds only the first page.
    pub fn notices_unread(&self) -> Option<u64> {
        let held = self.notices.unread().len() as u64;
        self.notices.read().then(|| {
            self.residences
                .unread_notices
                .map_or(held, |fleet| fleet.max(held))
        })
    }
}

/// What a closed ask's whole read (`ask.get`) answered.
pub type ClosedRead =
    Result<Option<(alfonso_core::model::Ask, alfonso_core::model::Closing)>, String>;

/// A send about an ask, as the ask dialog started it.
#[derive(Clone, Debug)]
pub struct AskSend {
    /// The ask's id.
    pub ask: String,
    /// What was listed when the request left. A follow-up can have the
    /// same id before the reply to the first round reaches the window.
    pub edition: Option<u64>,
    /// The dialog's field a send that gets no answer is kept under, for the
    /// person's next press to send again; none for one that isn't kept.
    pub field: Option<&'static str>,
    /// A question to the agent, which leaves the ask open.
    pub question: bool,
    /// An answer or a dismissal, which closes the dialog once taken.
    pub closes: bool,
}

/// What came back from a send about an ask: the request as it finally
/// went (its uploads and whether the call left), and Prefrontal's answer,
/// or why there is none.
pub struct AskReply {
    pub sent: AskSend,
    pub send: PhotoSend,
    pub result: Result<Option<Vec<ThreadEntry>>, Refused>,
}

/// What came back from keeping question `ask` for later, or from stopping:
/// the mark as Prefrontal now holds it, or why it didn't take it.
pub struct KeepReply {
    pub ask: String,
    /// Includes the previous Park mark, which can change on another device
    /// without changing the question's revision.
    pub edition: Option<u64>,
    pub keep: alfonso_core::wire::ask_keep::Keep,
    pub result: Result<Option<alfonso_core::model::KeptForLater>, Refused>,
}

/// What the connection heard back about a document's notes.
pub(crate) enum DocumentNotesReply {
    Found {
        key: String,
        /// A lookup that Send started returns the destination the person
        /// authorized. An ordinary lookup to display notes has none.
        for_send: Option<reach::WritePlace>,
        result: Result<Option<String>, String>,
    },
    Sent {
        key: String,
        result: Result<Sent, NotSent>,
    },
}

/// What came back from answering an approval, and the exact request sent.
pub struct ApprovalReply {
    /// The answer for the card, round and choice the person saw.
    pub request: Arc<alfonso_core::wire::consent::AnswerRequest>,
    /// Cingulate's answer, or why there is no reply.
    pub result: alfonso_core::wire::consent::AnswerDelivery,
}

pub struct ApprovalRecheck {
    pub serial: u64,
    pub result: Result<Option<alfonso_core::wire::consent::Card>, String>,
}

pub(crate) struct VaultHomeReply {
    pub serial: u64,
    pub home: Option<alfonso_core::wire::vault_cards::home::Home>,
}

/// How far the press got, with the frozen requests it can continue from.
pub enum VaultReply {
    Returned(Box<VaultAnswer>, Result<Answered, Stopped>),
    Interrupted {
        id: String,
        round: u64,
    },
    /// What came back for a fleet card's Allow on this computer's list.
    Fleet(FleetReply),
    /// What came back for a fleet card's signed Allow on a paired
    /// computer's list.
    PairedFleet(PairedFleetReply),
}

/// What came back for a fleet card's signed Allow on a paired computer's
/// list, kept whole for the ask dialog, which alone decides what it means.
pub enum PairedFleetReply {
    /// This computer's check of the person ended for the Allow `key` that
    /// window `window` issued: the signature over its envelope, or why
    /// none came.
    Signed {
        key: alfonso_core::fleet_secret_card::paired::AttemptKey,
        window: crate::state::WindowId,
        signature: Result<Vec<u8>, alfonso_core::fleet_secret_card::paired::SignError>,
    },
    /// Approvals' reply to the one signed answer `sent` describes, pressed
    /// in window `window`, in its dialog opening `opening`, with the mark
    /// of when it arrived in the order the paired watches' deliveries are
    /// marked in ([`alfonso_core::wire::consent::Received`]).
    Answered {
        sent: Box<alfonso_core::fleet_secret_card::paired::Sent>,
        window: crate::state::WindowId,
        opening: u64,
        received: u64,
        reply: Result<Vec<u8>, CallError>,
    },
}

/// The transport's own result for one step of a fleet card's answer, kept
/// raw so nothing it says is lost before it is read
/// (`alfonso_core::fleet_secret_card::local::replies`,
/// `alfonso_core::fleet_secret_card::decline`).
pub enum FleetReply {
    /// The vault's reply to the commit the filing `key` had on its way.
    Commit {
        key: alfonso_core::fleet_secret_card::local::AttemptKey,
        reply: Result<Vec<u8>, CallError>,
    },
    /// Approvals' reply to the filing's one choice.
    Choice {
        key: alfonso_core::fleet_secret_card::local::AttemptKey,
        reply: Result<Vec<u8>, CallError>,
    },
    /// Approvals' reply to the one Decline `handoff` sent, on either route.
    Decline {
        handoff: Box<alfonso_core::fleet_secret_card::decline::Handoff>,
        reply: Result<Vec<u8>, CallError>,
    },
    /// One page of the pending list read `serial` asked for, read again
    /// after a fleet answer whose reply proved nothing.
    Page {
        serial: u64,
        reply: Result<Vec<u8>, CallError>,
    },
}

type ApplyChange = dyn FnOnce(&mut Data, i64) + Send;

/// One thing the data layer said, as the change it makes to [`Data`].
struct Change {
    apply: Box<ApplyChange>,
    #[cfg(any(feature = "tooling", test))]
    producer: &'static Location<'static>,
}

/// What the panel says when its action has no connection to send on.
pub fn no_notice_link() -> String {
    alfonso_core::wire::reconnect::THERE_IS_NO_LINK.into()
}

/// Notice calls a test window would send, without a connection or a runtime.
#[cfg(test)]
#[derive(Default)]
pub struct NoticeCalls {
    pub actions: Vec<(alfonso_core::wire::Op, serde_json::Value)>,
    pub older: Vec<String>,
    pub refuse: Option<String>,
}

#[cfg(test)]
impl NoticeCalls {
    pub fn send(&mut self, action: &NoticeAction, notices: &mut Notices) -> Result<(), String> {
        self.actions.push((action.op(), action.params()));
        if let Some(reason) = self.refuse.take() {
            return Err(reason);
        }
        notices.took(action);
        Ok(())
    }

    pub fn read(&mut self, notices: &mut Notices) {
        if let Some(cursor) = notices.more_cursor().filter(|cursor| !cursor.is_empty()) {
            notices.reading_more();
            self.older.push(cursor);
        }
    }
}

/// The running connection: the runtime its calls run on and the changes
/// waiting for the window.
pub struct Live {
    changes: Receiver<Change>,
    /// The calls run here for as long as the window does.
    runtime: Runtime,
    out: Out,
    /// Whether this run asks for complete requests to confirm.
    readiness: approval_key::operator_local::Readiness,
    connection: connection::Driver,
    /// The connection, once Subconscious has answered.
    consumer: Arc<connection::Slot>,
    /// The chats this window follows now.
    followed: HashSet<Key>,
    renew_sessions_at: Option<Instant>,
    account_reads: account_reads::Driver,
    permission_reads: permission_reads::Driver,
    computer_reads: computer_reads::Driver,
    device_access: device_access::Driver,
    flow_reads: flow_reads::Driver,
    artifact_reads: artifact_reads::Driver,
    profile_reads: profile_reads::Driver,
    software: Option<updates::Feed>,
    room_list_watch: Option<tokio::task::JoinHandle<()>>,
    /// The order in which paired computers' approvals watches delivered
    /// and the replies to a paired fleet card's signed Allow arrived, so a
    /// delivery can be told apart as newer than a reply, or not.
    received: alfonso_core::wire::consent::Received,
    /// Stands in for this computer's connection in a test.
    #[cfg(test)]
    here_for_test: OnceLock<alfonso_core::wire::conn::Conn>,
}

#[cfg(test)]
impl Live {
    /// Runs the window's threads and inbox without a daemon in timing tests.
    pub(crate) fn for_avatar_benchmark(wake: Waker) -> Self {
        let readiness = approval_key::operator_local::Readiness::for_run(true);
        Self::start_with(wake, readiness, |_, _| {
            connection::Calls::new(std::future::pending, |_, _| {})
        })
    }

    #[track_caller]
    pub(crate) fn queue_for_test(&self, change: impl FnOnce(&mut Data) + Send + 'static) {
        assert!(self.out.change(change));
    }

    /// Reads made through this computer's connection go to `conn`.
    pub(crate) fn stand_in_here(&self, conn: alfonso_core::wire::conn::Conn) {
        assert!(self.here_for_test.set(conn).is_ok(), "one stand-in");
    }
}

impl Data {
    pub(crate) fn apply_residences(&mut self, update: residence::Update) {
        let before = ShownBy::version(&self.residences);
        let mut departed = Vec::new();
        ShownBy::apply(&mut self.residences, |held| {
            let changed = held.apply(update);
            departed = changed.departed;
            if changed.fleet {
                crate::shown::Change::All
            } else {
                crate::shown::Change::Keys(changed.agents)
            }
        });
        for agent in departed {
            // A paired chat follows the holder's session list instead.
            if self.away(&agent).is_none() {
                self.leave_chat(&agent);
            }
        }
        if ShownBy::version(&self.residences) != before {
            self.reconcile_dnd_writes();
            self.reconcile_plan_submissions();
        }
        self.want_places();
    }

    pub(crate) fn apply_health(
        &mut self,
        read: Result<Vec<health::SupervisorHealthEntry>, String>,
    ) {
        Shown::apply(&mut self.health, |held| {
            let changed = held.apply_entries(read);
            held.settle(crate::state::now_ms()) || changed
        });
    }

    pub(crate) fn apply_module_names(&mut self, names: ModuleNames) {
        if *self.module_names != names {
            *self.module_names = names;
        }
        self.settings_cards_declared();
    }
}

impl Data {
    /// Reserves the chats in `kept`, which covered pages go back to, before
    /// [`Live::show_chats`] lets go of those no window shows.
    pub(crate) fn reserve_chats(&mut self, kept: &HashSet<Key>) {
        for key in kept {
            ShownBy::quiet(&mut self.transcripts).reserve(key);
        }
    }

    /// Ends the reservation of every chat not in `kept`, once the chats in
    /// sight are followed again: one a page went back to is then cut only as
    /// any chat on screen is. Returns the chats whose oldest messages went.
    pub(crate) fn end_reservations(&mut self, kept: &HashSet<Key>) -> Vec<Key> {
        let ended: Vec<Key> = ShownBy::peek(&self.transcripts)
            .reserved()
            .filter(|key| !kept.contains(*key))
            .cloned()
            .collect();
        let mut cuts = Vec::new();
        for key in ended {
            if self.update_transcript(&key, |held| held.unreserve(&key)) {
                self.prune_chat_rows(&key);
                cuts.push(key);
            }
        }
        cuts
    }
}

impl Live {
    pub(crate) fn launch(&self, future: impl std::future::Future<Output = ()> + Send + 'static) {
        self.runtime.spawn(future);
    }

    pub(crate) fn render_avatar(&self, job: crate::creatures::Job) {
        use crate::creatures::{Failure, Finished};

        let out = self.out.clone();
        self.launch(async move {
            let agent = job.agent.clone();
            let target = job.target.clone();
            let finished = tokio::task::spawn_blocking(move || job.draw())
                .await
                .unwrap_or_else(|error| Finished {
                    agent,
                    target,
                    result: Err(Failure::Decode(error.to_string())),
                });
            out.change(move |data| data.rendered_avatars.push(finished));
        });
    }

    pub(crate) fn follow_delivery(
        &self,
        kind: alfonso_core::wire::delivery::Kind,
        ids: Vec<String>,
    ) -> Option<mpsc::UnboundedReceiver<alfonso_core::wire::delivery::Watched>> {
        let consumer = self.consumer.get()?.clone();
        let wake = self.out.waker.clone();
        let (updates, mut reported) = mpsc::unbounded_channel();
        let (send, receive) = mpsc::unbounded_channel();
        self.launch(async move {
            let watch = alfonso_core::wire::delivery::watch(consumer, kind, ids, updates);
            let forward = async move {
                loop {
                    tokio::select! {
                        () = send.closed() => break,
                        report = reported.recv() => {
                            let Some(report) = report else { break };
                            if send.send(report).is_err() { break; }
                            wake();
                        }
                    }
                }
            };
            tokio::select! { () = watch => {}, () = forward => {} }
        });
        Some(receive)
    }

    pub(crate) fn report_presence(
        &self,
        report: alfonso_core::wire::presence::Report,
    ) -> Option<Receiver<Result<(), alfonso_core::wire::presence::Failure>>> {
        let consumer = self.consumer.get()?.clone();
        Some(self.document_task(async move {
            alfonso_core::wire::presence::send(&consumer, &report).await
        }))
    }

    /// Whether any try since the app started has opened the workspace, also
    /// when the window shows something else by now: the connection that try
    /// made is kept for as long as the app runs.
    pub(crate) fn has_opened(&self) -> bool {
        self.consumer.made()
    }

    pub(crate) fn document_consumer(&self) -> Option<Arc<SubcConsumer>> {
        self.consumer.get().cloned()
    }

    pub(crate) fn document_task<T: Send + 'static>(
        &self,
        task: impl std::future::Future<Output = T> + Send + 'static,
    ) -> std::sync::mpsc::Receiver<T> {
        let (send, receive) = std::sync::mpsc::channel();
        let wake = self.out.waker.clone();
        self.runtime.spawn(async move {
            if send.send(task.await).is_ok() {
                wake();
            }
        });
        receive
    }

    pub(crate) fn poll_waker(&self) -> Waker {
        self.out.waker.clone()
    }

    /// Starts connecting to Subconscious, and following it once it answers.
    /// `waker` draws the window again whenever there is a change to take.
    pub(crate) fn start(waker: Waker, readiness: approval_key::operator_local::Readiness) -> Live {
        Self::start_with(waker, readiness, move |out, slot| {
            connection::Calls::new(
                move || {
                    let out = out.clone();
                    let slot = Arc::clone(&slot);
                    async move {
                        connect(out, slot, connect_daemon(), Platform::here(), readiness).await
                    }
                },
                |wait, retry| {
                    tokio::spawn(async move {
                        tokio::time::sleep(wait).await;
                        retry();
                    });
                },
            )
        })
    }

    /// The runtime `ck setup` runs on in the setup program, with a link
    /// whose first try never starts: that program never connects to
    /// Subconscious, so its link stays as it is before any answer.
    pub(crate) fn without_link(waker: Waker) -> Live {
        Self::start_with(
            waker,
            approval_key::operator_local::Readiness::for_run(true),
            |_, _| connection::Calls::new(std::future::pending, |_, _| {}),
        )
    }

    fn start_with(
        waker: Waker,
        readiness: approval_key::operator_local::Readiness,
        calls: impl FnOnce(Out, Arc<connection::Slot>) -> connection::Calls,
    ) -> Live {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .thread_name("alfonso-wire")
            .enable_all()
            .build()
            .expect("start the runtime for Subconscious's calls");
        let (send, changes) = channel();
        let out = Out { send, waker };
        let consumer = Arc::new(connection::Slot::default());
        let connection = connection::Driver::new(
            runtime.handle().clone(),
            out.clone(),
            calls(out.clone(), consumer.clone()),
        );
        connection.start(None);
        Live {
            changes,
            runtime,
            out,
            readiness,
            connection,
            consumer,
            followed: HashSet::new(),
            renew_sessions_at: None,
            account_reads: Default::default(),
            permission_reads: Default::default(),
            computer_reads: Default::default(),
            device_access: Default::default(),
            flow_reads: Default::default(),
            artifact_reads: Default::default(),
            profile_reads: Default::default(),
            software: None,
            room_list_watch: None,
            received: Default::default(),
            #[cfg(test)]
            here_for_test: OnceLock::new(),
        }
    }

    pub(crate) fn connect_now(&self) -> bool {
        self.connection.start(None)
    }

    /// Connects anew where there is a connection already: Subconscious decides
    /// once per connection whether it accepts this copy of Alfonso. Everything
    /// that reads goes on over the new one, as after any drop. False when there
    /// is no connection yet.
    pub(crate) fn connect_anew(&self) -> bool {
        let Some(consumer) = self.consumer.get().cloned() else {
            return false;
        };
        let out = self.out.clone();
        self.launch(async move {
            connection::anew(&consumer).await;
            out.change(|data| data.set_trying_link(false));
        });
        true
    }

    /// Keeps any new try from starting until the returned hold is dropped.
    /// None unless the try numbered `shown`, whose answer the window shows
    /// ([`Data::link_try`]), is still the newest and none is out.
    pub(crate) fn hold_tries(&self, shown: u64) -> Option<connection::Hold> {
        self.connection.hold(shown)
    }

    /// Follows the chats in `wanted`, and stops following any other. A
    /// chat let go is kept with its messages, so going back to it shows it
    /// at once and reads only what changed since.
    ///
    /// `wanted` is every chat to follow; `chats` is the part of it a chat
    /// pane shows. A message that woke the Alfonso (a notice, a worker's
    /// result) is held back until the record of that wake is read, so that
    /// read is made for every followed chat. Call notices are drawn in
    /// `chats`; ask cards are drawn only in `ask_chats`, the Alfonso chats.
    /// `waiting` holds the asks that wait on the person now, by id.
    /// `modal` holds the transcripts the windows' dialogs show.
    pub fn show_chats(
        &mut self,
        data: &mut Data,
        wanted: &HashSet<Key>,
        chats: &HashSet<Key>,
        ask_chats: &HashSet<Key>,
        waiting: &HashSet<String>,
        modal: &HashSet<Key>,
    ) -> Vec<Key> {
        // Nothing can be read before there is a link; this is called again
        // on every frame, so the chats are followed as soon as there is.
        if self.here_conn().is_none() {
            return Vec::new();
        }
        let mut cuts = Vec::new();
        for key in self.followed.clone().difference(wanted) {
            // A dialog can still read the session after its pane has gone.
            // It never starts a follow that wasn't already reading.
            if modal.contains(key) {
                continue;
            }
            self.followed.remove(key);
            let (at, cut) = data.update_transcript(key, |held| {
                let before = held.of(key).map(transcript::Transcript::content_revision);
                let at = held.release(key);
                let after = held.of(key).map(transcript::Transcript::content_revision);
                (at, before != after)
            });
            // It goes on being read for a while, so that coming back shows it
            // as it stands and not as it stood.
            if let Some(at) = at {
                let (out, key) = (self.out.clone(), key.clone());
                self.runtime.spawn(async move {
                    tokio::time::sleep(transcript::KEEP_FOLLOWING).await;
                    out.change(move |data| {
                        data.update_transcript(&key, |held| held.stop_if_still_let_go(&key, at));
                    });
                });
            }
            if cut {
                data.prune_chat_rows(key);
                cuts.push(key.clone());
            }
        }
        for key in wanted {
            if data.transcripts.is_not_readable(key)
                || (self.followed.contains(key) && data.transcripts.of(key).is_some())
            {
                continue;
            }
            // An Alfonso whose computer's link has not answered is read
            // nowhere yet; its chats are followed once it has.
            let Some(reached) = self.reach_chat(data, key) else {
                continue;
            };
            self.followed.insert(key.clone());
            let Some(resume) = data.update_transcript(key, |held| held.acquire(key, true)) else {
                continue;
            };
            let (tx, mut rx) = mpsc::unbounded_channel();
            let (shown, shown_rx) = tokio::sync::watch::channel(true);
            // The chat's session is read by its known key, with no watch
            // of Entorhinal's record of which runner holds it.
            let (attach, bindings) = transcript::bindings(None);
            let task = self.spawn_reached(
                data,
                &reached,
                transcript::follow_session(
                    reached.conn.clone(),
                    key.clone(),
                    resume,
                    shown_rx,
                    bindings,
                    tx,
                ),
            );
            let generation = data.update_transcript(key, |held| {
                held.begin_follow(key, transcript::Reading::new(task, shown, attach))
            });
            let (out, key, guard) = (self.out.clone(), key.clone(), reached.clone());
            self.spawn_reached(data, &reached, async move {
                while let Some(update) = rx.recv().await {
                    let (key, guard) = (key.clone(), guard.clone());
                    let sent = out.change_at(move |data, received| {
                        if !guard.current(data) {
                            return;
                        }
                        data.update_transcript(&key, |held| {
                            held.apply_update_at(&key, generation, update, received)
                        });
                    });
                    if !sent {
                        return;
                    }
                }
            });
        }
        self.read_beside(data, chats, ask_chats, waiting);
        cuts
    }

    /// Reads which ask each `ask` call in `key`'s chat filed, and how each
    /// of those asks ended once it no longer waits on the person. An ask's
    /// id and its ending never change, so each is read once. The same read
    /// of the calls' records says whom each of the chat's replies that name
    /// no recipient went to.
    fn read_asks(
        &self,
        data: &mut Data,
        key: &Key,
        reached: &reach::Reached,
        waiting: &HashSet<String>,
    ) {
        let now = Instant::now();
        let Some(chat) = data.transcripts.of(key) else {
            return;
        };
        // Ask and reply records share one batch. Only copy the keys due for
        // a read, not the whole chat's keys on each poll.
        let mut calls = Vec::new();
        let mut replies = Vec::new();
        for part in chat.messages.iter().flat_map(|message| &message.parts) {
            if let Some(call) = ask_calls::filing(part) {
                calls.push(call);
            } else if let Some(call) = ask_calls::unaddressed_reply(part) {
                replies.push(call);
            }
        }
        // Only the chat's own computer can say which asks have ended. An
        // unread waiting list would make every ask appear to have ended.
        let ended: Vec<String> = if data.asks.read_on(reached.conn.paired_fingerprint()) {
            calls
                .iter()
                .filter_map(|call| match data.ask_calls.filed(key, call) {
                    Some(Filed::Ask(id)) => Some(id),
                    _ => None,
                })
                .filter(|id| !waiting.contains(*id) && data.ask_calls.ending_due(id, now))
                .cloned()
                .collect()
        } else {
            Vec::new()
        };
        if let Some(mut asked) = data
            .ask_calls
            .request_with_replies(key, &calls, &replies, now)
        {
            data.ask_calls.begin(&asked);
            let (guard, out) = (reached.clone(), self.out.clone());
            self.spawn_reached(data, reached, async move {
                let read = ask_calls::fetch(&guard.conn, &asked).await;
                let (again, wait) = tokio::sync::oneshot::channel();
                out.change(move |data| {
                    if !guard.current(data) {
                        return;
                    }
                    *data.asks_read += 1;
                    let wait = data
                        .ask_calls
                        .drop_stale(&mut asked)
                        .then(|| data.ask_calls.apply(&asked, read, Instant::now()))
                        .flatten();
                    let _ = again.send(wait);
                });
                out.wake_after(wait).await;
            });
        }
        for id in ended {
            data.ask_calls.begin_ending(key, &id);
            let (guard, out) = (reached.clone(), self.out.clone());
            self.spawn_reached(data, reached, async move {
                let read = alfonso_core::wire::asks::get(&guard.conn, &id).await;
                let (again, wait) = tokio::sync::oneshot::channel();
                out.change(move |data| {
                    if !guard.current(data) {
                        return;
                    }
                    *data.asks_read += 1;
                    let _ = again.send(data.ask_calls.apply_ending(&id, read, Instant::now()));
                });
                out.wake_after(wait).await;
            });
        }
    }

    /// Reads what stands beside the followed chats' messages, where a read
    /// is due: the record of what woke the Alfonso, what came with a
    /// call's result, which ask each `ask` call filed, and how an ask that
    /// no longer waits ended. The data layer says what is due, and allows
    /// one read of each kind for a chat at a time. Only `ask_chats`, the
    /// chats that draw ask cards, get the reads that say which ask a call
    /// filed and how it ended. A chat the person left is read for as well
    /// while it is kept as if it were shown, because a message that woke the
    /// Alfonso, and all that follows it, waits for the first of these reads.
    fn read_beside(
        &self,
        data: &mut Data,
        chats: &HashSet<Key>,
        ask_chats: &HashSet<Key>,
        waiting: &HashSet<String>,
    ) {
        let accept = data.transcripts.accepts_notice_records();
        let kept = data.transcripts.kept_whole();
        for key in self.followed.iter().chain(&kept) {
            if data.transcripts.is_not_readable(key) {
                continue;
            }
            let Some(reached) = self.reach_chat(data, key) else {
                continue;
            };
            if let Some(asked) =
                data.update_transcript(key, |held| held.begin_wakes(key, Instant::now()))
            {
                let (guard, out, key) = (reached.clone(), self.out.clone(), key.clone());
                self.spawn_reached(data, &reached, async move {
                    let read = wake::read(&guard.conn, &key, &asked.message_ids, accept).await;
                    out.change(move |data| {
                        if !guard.current(data) {
                            return;
                        }
                        data.update_transcript(&key, |held| {
                            held.apply_wakes(&key, &asked, read, Instant::now())
                        });
                    });
                });
            }
            if !chats.contains(key) && !kept.contains(key) {
                continue;
            }
            if let Some(calls) = data.transcripts.notices_request(key) {
                ShownBy::quiet(&mut data.transcripts).begin_notices(key, &calls);
                let (guard, out, key) = (reached.clone(), self.out.clone(), key.clone());
                self.spawn_reached(data, &reached, async move {
                    let read = notices::read(&guard.conn, &key, &calls, accept).await;
                    out.change(move |data| {
                        if guard.current(data) {
                            data.update_transcript(&key, |held| {
                                held.apply_notices(&key, &calls, read)
                            });
                        }
                    });
                });
            }
            if ask_chats.contains(key) && self.consumer.get().is_some() {
                self.read_asks(data, key, &reached, waiting);
            }
        }
    }

    /// Reads history from before what `key`'s chat holds, unless a read of
    /// it is under way or there is nothing older. With `conversation` the
    /// read is of Occipital's Simple view, which holds the person's and the
    /// Alfonso's words to each other and none of the work between them.
    /// Returns whether a read went out. What it brings arrives as a change,
    /// which draws the window again.
    pub fn read_older(&self, data: &mut Data, key: &Key, conversation: bool) -> bool {
        if conversation {
            return data
                .transcripts
                .simple_request(key)
                .is_some_and(|asked| self.read_simple(data, key, asked));
        }
        if data.transcripts.is_not_readable(key) {
            return false;
        }
        let Some(reached) = self.reach_chat(data, key) else {
            return false;
        };
        let (guard, out, key) = (reached.clone(), self.out.clone(), key.clone());
        let Some(asked) = data.transcripts.older_request(&key) else {
            return false;
        };
        data.update_transcript(&key, |held| held.begin_older(&key));
        self.spawn_reached(data, &reached, async move {
            let read = transcript::fetch_older(&guard.conn, &key, &asked).await;
            out.change(move |data| {
                if guard.current(data) {
                    data.apply_chat_read(&key, read, |data, read| {
                        data.update_transcript(&key, |held| held.apply_older(&key, &asked, read));
                    });
                }
            });
        });
        true
    }

    /// Starts a read of the Simple view without changing the full follow.
    pub fn read_simple(
        &self,
        data: &mut Data,
        key: &Key,
        asked: transcript::SimpleRequest,
    ) -> bool {
        if data.transcripts.is_not_readable(key) {
            return false;
        }
        let Some(reached) = self.reach_chat(data, key) else {
            return false;
        };
        data.update_transcript(key, |held| held.begin_simple(key));
        let (guard, out, key) = (reached.clone(), self.out.clone(), key.clone());
        self.spawn_reached(data, &reached, async move {
            let read = transcript::fetch_simple(&guard.conn, &key, &asked).await;
            out.change(move |data| {
                if guard.current(data) {
                    data.apply_chat_read(&key, read, |data, read| {
                        data.update_transcript(&key, |held| held.apply_simple(&key, &asked, read));
                    });
                }
            });
        });
        true
    }

    /// Reads closed ask `id` of Alfonso `agent` whole (prefrontal's
    /// `ask.get`), into [`Data::closed_ask`], from the computer the Alfonso
    /// is read from, which keeps its closed asks. False when there is no
    /// link to read it through yet, and nothing is asked.
    pub fn read_closed_ask(&self, data: &mut Data, id: &str, agent: &str) -> bool {
        let Some(reached) = self.reach(data, agent) else {
            return false;
        };
        *data.closed_ask = None;
        let (guard, out, id) = (reached.clone(), self.out.clone(), id.to_string());
        self.spawn_reached(data, &reached, async move {
            let read = asks::get(&guard.conn, &id).await;
            out.change(move |data| {
                if guard.current(data) {
                    *data.closed_ask = Some((id, read));
                }
            });
        });
        true
    }

    /// Sends `send` about ask `id` to the computer that listed it, uploading
    /// its photos first, and lands what came back in [`Data::ask_replies`].
    /// False when there is no link yet, and nothing leaves.
    ///
    /// Nothing here asks whether the person meant it: the caller has taken
    /// the press through the input gate. Nothing here sends again either:
    /// a send with no answer back is kept, and only the person's next press
    /// sends it again.
    pub fn send_ask(&self, data: &mut Data, id: &str, sent: AskSend, send: PhotoSend) -> bool {
        let Some(write) = self.write_for_ask(data, id) else {
            return false;
        };
        let out = self.out.clone();
        self.runtime.spawn(async move {
            // The send is held outside the call's own task, so a call that
            // stops short still leaves its uploads and whether it left.
            let held = Arc::new(tokio::sync::Mutex::new(send));
            let call = tokio::spawn({
                let held = held.clone();
                async move { held.lock().await.deliver(write).await }
            });
            let result = call.await;
            let send = held.lock().await.clone();
            let result = result.unwrap_or_else(|error| {
                let mut refused = Refused::new(format!("The send stopped: {error}"));
                refused.maybe_sent = send.call_started;
                Err(refused)
            });
            out.change(move |data| data.ask_replies.push(AskReply { sent, send, result }));
        });
        true
    }

    /// Keeps question `ask` for later, or stops keeping it, on the computer
    /// that listed it, and lands what came back in [`Data::keep_replies`].
    /// False when there is no link yet, and nothing leaves. The caller has
    /// taken the press through the input gate; nothing here sends it again.
    pub fn keep_for_later(
        &self,
        data: &mut Data,
        ask: String,
        keep: alfonso_core::wire::ask_keep::Keep,
    ) -> bool {
        let Some(write) = self.write_for_ask(data, &ask) else {
            return false;
        };
        let edition = data.asks.edition_of(&ask);
        let out = self.out.clone();
        self.runtime.spawn(async move {
            let result = alfonso_core::wire::ask_keep::send(&write, &ask, &keep).await;
            out.change(move |data| {
                data.keep_replies.push(KeepReply {
                    ask,
                    edition,
                    keep,
                    result,
                })
            });
        });
        true
    }

    pub(crate) fn can_read_document_notes(&self) -> bool {
        self.consumer.get().is_some()
    }

    /// Finds the newest review of `subject`, the document whose notes are
    /// kept under `key`, on the computer its notes go to: `for_send`, or
    /// where its Fonso lives.
    pub(crate) fn find_document_review(
        &self,
        data: &Data,
        key: String,
        subject: Subject,
        for_send: Option<reach::WritePlace>,
    ) -> bool {
        let computer = match &for_send {
            Some(reach::WritePlace::Waiting(_)) => return false,
            Some(place) => place.fingerprint().map(str::to_owned),
            None => data.reviews_computer(&subject),
        };
        let Some(conn) = self.files_conn(data, computer.as_deref()) else {
            return false;
        };
        let agent = data.notes_agent(&subject).map(str::to_owned);
        let out = self.out.clone();
        self.runtime.spawn(async move {
            let result = tokio::spawn(async move { reviews::find_review(&conn, &subject).await })
                .await
                .unwrap_or_else(|error| Err(format!("The read stopped: {error}")));
            out.change(move |data| {
                if let Ok(Some(id)) = &result {
                    data.review_found(id, computer.as_deref(), agent.as_deref());
                }
                data.document_notes.push(DocumentNotesReply::Found {
                    key,
                    for_send,
                    result,
                });
            });
        });
        true
    }

    pub(crate) fn read_document_review(&self, data: &mut Data, id: String, now: bool) {
        if self.consumer.get().is_none() {
            return;
        }
        let computer = data.review_computer(&id).map(str::to_owned);
        let Some(conn) = self.files_conn(data, computer.as_deref()) else {
            return;
        };
        let due = if now {
            !data
                .reviews
                .by_id
                .get(&id)
                .is_some_and(reviews::Held::is_reading)
        } else {
            data.reviews.due(&id)
        };
        if due {
            data.reviews.begin_read(&id);
            self.read_review(conn, computer, id);
        }
    }

    /// Sends the round the person authorized, exactly as saved before it
    /// goes out, to `place` ([`Data::draft_round_place`]), once what is
    /// `kept` of it is on disk.
    pub(crate) fn send_document_notes(
        &self,
        data: &mut Data,
        (key, round): (String, NotesRound),
        place: &reach::WritePlace,
        kept: Option<Queued>,
    ) -> bool {
        if self.consumer.get().is_none() {
            return false;
        }
        if matches!(place, reach::WritePlace::Waiting(_)) {
            return false;
        }
        let Some(write) = self.files_write(data, place.fingerprint()) else {
            return false;
        };
        let out = self.out.clone();
        self.runtime.spawn(async move {
            let result = tokio::spawn(async move {
                before_a_send(kept).await;
                reviews::send_round(&write, round.op(), round.params).await
            })
            .await
            .unwrap_or_else(|error| Err(NotSent::Unknown(format!("The send stopped: {error}"))));
            out.change(move |data| {
                data.document_notes
                    .push(DocumentNotesReply::Sent { key, result })
            });
        });
        true
    }

    /// Sends a person's gated decision to Cingulate on the computer whose
    /// list holds the card, once, as core prepared it. False when there is
    /// no connection to that computer, and nothing left.
    pub fn send_approval(
        &self,
        data: &mut Data,
        request: Arc<alfonso_core::wire::consent::AnswerRequest>,
    ) -> bool {
        let origin = data.ask_at(request.id());
        if origin.place.fingerprint() != data.approvals.computer_of(request.id()) {
            return false;
        }
        let Some(write) = self.write_for_ask(data, request.id()) else {
            return false;
        };
        let out = self.out.clone();
        self.runtime.spawn(async move {
            let sent = request.clone();
            let result = tokio::spawn(async move {
                alfonso_core::wire::consent::send_answer_classified(&write, &sent).await
            })
            .await
            .unwrap_or_else(|error| {
                alfonso_core::wire::consent::AnswerDelivery::Uncertain(format!(
                    "The answer stopped: {error}"
                ))
            });
            out.change(move |data| {
                // A card id can be reused by a different computer. A late
                // refresh cannot supply the review for its new occupant.
                let result = if matches!(
                    result,
                    alfonso_core::wire::consent::AnswerDelivery::CommandChanged(_)
                ) && !data.ask_ready(request.id(), &origin)
                {
                    alfonso_core::wire::consent::AnswerDelivery::NotTaken(no_notice_link())
                } else {
                    result
                };
                data.approval_replies
                    .push(ApprovalReply { request, result })
            });
        });
        true
    }

    /// Reads Cingulate's list of the cards that still wait, on the computer
    /// whose list holds card `id`, once, after an answer that may have
    /// reached it: a card still in that list was not answered, and a card
    /// gone from it no longer waits (it was answered, or it ended).
    pub fn recheck_approval(&self, data: &mut Data, id: String, serial: u64) -> bool {
        let Some(write) = self.write_for_ask(data, &id) else {
            return false;
        };
        let settings =
            data.approvals.computer_of(&id).is_none() && data.approval_keys.settings.asked();
        let out = self.out.clone();
        self.runtime.spawn(async move {
            let result =
                alfonso_core::wire::consent::recheck_answer(write.conn(), &id, settings).await;
            let at = write.conn().paired_fingerprint().map(str::to_owned);
            out.change_at(move |data, now| {
                let result = result.map(|(card, clock)| {
                    Shown::apply(&mut data.approvals, |held| {
                        held.learn_clock(at.as_deref(), clock, now)
                    });
                    card
                });
                data.approval_rechecks
                    .push(ApprovalRecheck { serial, result })
            });
        });
        true
    }

    /// Opens the temporary preview of the card `call` names, once, on the
    /// computer whose list holds it, over the link at `place`: the one the
    /// open was asked on. Its reply waits for the poll, which shows it only
    /// if the card still waits on that open from the same place. False
    /// when that link isn't there now, and nothing left.
    pub(crate) fn open_preview(
        &self,
        data: &mut Data,
        call: crate::panes::ask_dialog::preview::Call,
        place: &reach::WritePlace,
    ) -> bool {
        let Some(write) = self.write_at(data, place) else {
            return false;
        };
        let out = self.out.clone();
        self.runtime.spawn(async move {
            let result =
                alfonso_core::wire::consent::transient_preview::open(write.conn(), &call.card)
                    .await;
            out.change(move |data| {
                data.preview_replies
                    .push(crate::panes::ask_dialog::preview::OpenReply { call, result })
            });
        });
        true
    }

    pub(crate) fn read_vault_home(&self, serial: u64) -> bool {
        let Some(consumer) = self.consumer.get().cloned() else {
            return false;
        };
        let out = self.out.clone();
        self.runtime.spawn(async move {
            let home = alfonso_core::wire::vault_cards::home::read(&consumer).await;
            out.change(move |data| {
                data.vault_home_replies
                    .push(VaultHomeReply { serial, home })
            });
        });
        true
    }

    /// Once the first connection is made the client survives disconnects.
    /// Each source tracks whether its current connection is still usable.
    pub(crate) fn has_consumer(&self) -> bool {
        self.consumer.get().is_some()
    }

    /// Runs the gated grant, then lands the result for the ask dialog.
    pub fn send_vault(&self, mut answer: VaultAnswer) {
        // The caller checked the link; it is set once and cannot be unset.
        let consumer = self.consumer.get().expect("checked the vault link").clone();
        let out = self.out.clone();
        self.runtime.spawn(async move {
            let id = answer.card().to_string();
            let round = answer.round();
            let reply = tokio::spawn(async move {
                let result = answer.send_to(&consumer).await;
                VaultReply::Returned(Box::new(answer), result)
            })
            .await
            .unwrap_or(VaultReply::Interrupted { id, round });
            out.change(move |data| data.vault_replies.push(reply));
        });
    }

    /// Hands a fleet card's commit `request`, the one the filing `key` has
    /// on its way, to this computer's vault, exactly once: never again on
    /// a busy or lost reply. The raw result lands for the ask dialog. False
    /// when there is no connection to hand it to, and nothing left.
    pub(crate) fn send_fleet_commit(
        &self,
        key: alfonso_core::fleet_secret_card::local::AttemptKey,
        request: &alfonso_core::wire::vault_cards::ApprovalRequest,
    ) -> bool {
        let Some(consumer) = self.consumer.get().cloned() else {
            return false;
        };
        let (target, identity, body) = alfonso_core::wire::request(request.op, &request.params);
        let out = self.out.clone();
        self.runtime.spawn(async move {
            // The vault asks the person to confirm before it answers.
            let call = tokio::spawn(async move {
                consumer
                    .call(
                        target,
                        identity,
                        body,
                        alfonso_core::wire::full_read_options(),
                    )
                    .await
            });
            let reply = call
                .await
                .unwrap_or_else(|error| Err(CallError::OutcomeUnknown(error.to_string().into())));
            out.change(move |data| {
                data.vault_replies
                    .push(VaultReply::Fleet(FleetReply::Commit { key, reply }))
            });
        });
        true
    }

    /// Hands a fleet card's one choice to Approvals on this computer,
    /// exactly once, after its vault grant. The raw result lands for the
    /// ask dialog. False when there is no connection to hand it to, and
    /// nothing left.
    pub(crate) fn send_fleet_choice(
        &self,
        data: &mut Data,
        key: alfonso_core::fleet_secret_card::local::AttemptKey,
        request: alfonso_core::wire::consent::AnswerRequest,
    ) -> bool {
        let origin = data.ask_at(request.id());
        if origin.place.fingerprint().is_some()
            || data.approvals.computer_of(request.id()).is_some()
        {
            return false;
        }
        let Some(write) = self.write_for_ask(data, request.id()) else {
            return false;
        };
        let out = self.out.clone();
        self.runtime.spawn(async move {
            let reply = tokio::spawn(async move {
                alfonso_core::wire::consent::send_fleet_choice(&write, &request).await
            })
            .await
            .unwrap_or_else(|error| Err(CallError::OutcomeUnknown(error.to_string().into())));
            out.change(move |data| {
                data.vault_replies
                    .push(VaultReply::Fleet(FleetReply::Choice { key, reply }))
            });
        });
        true
    }

    /// Hands a fleet card's one Decline to Approvals on the computer whose
    /// list served the card, exactly once: this one, or a paired one over
    /// its current link. The raw result lands for the ask dialog. Gives the
    /// Decline back, never sent, when the card's list is no longer that
    /// computer's or there is no connection to hand it to.
    pub(crate) fn send_fleet_decline(
        &self,
        data: &mut Data,
        handoff: Box<alfonso_core::fleet_secret_card::decline::Handoff>,
    ) -> Result<(), Box<alfonso_core::fleet_secret_card::decline::Handoff>> {
        use alfonso_core::fleet_secret_card::decline::Feed;
        let id = handoff.review().card();
        let serving = match handoff.review().feed() {
            Feed::Local { .. } => None,
            Feed::Paired { computer, .. } => Some(computer.as_str()),
        };
        let origin = data.ask_at(id);
        if origin.place.fingerprint() != serving || data.approvals.computer_of(id) != serving {
            return Err(handoff);
        }
        let Some(write) = self.write_for_ask(data, id) else {
            return Err(handoff);
        };
        let out = self.out.clone();
        self.runtime.spawn(async move {
            let request = handoff.request().clone();
            let reply = tokio::spawn(async move {
                alfonso_core::wire::consent::send_fleet_choice(&write, &request).await
            })
            .await
            .unwrap_or_else(|error| Err(CallError::OutcomeUnknown(error.to_string().into())));
            out.change(move |data| {
                data.vault_replies
                    .push(VaultReply::Fleet(FleetReply::Decline { handoff, reply }))
            });
        });
        Ok(())
    }

    /// Asks for one page of the pending list of the computer whose list
    /// served a fleet card, with `params`, for read `serial`: over this
    /// computer's connection (`computer` none), or over paired computer
    /// `computer`'s link while its binding is still `binding`. It reads
    /// and sends nothing else. The raw result lands for the ask dialog.
    /// False when that connection or link is gone, and nothing was asked.
    pub(crate) fn read_fleet_page(
        &self,
        data: &mut Data,
        computer: Option<&str>,
        binding: u64,
        params: serde_json::Value,
        serial: u64,
    ) -> bool {
        let write = match computer {
            None => self
                .here_conn()
                .map(|conn| alfonso_core::wire::conn::Write::new(conn, Arc::default())),
            Some(computer) => self.write_to_computer(data, computer, binding, &Arc::default()),
        };
        let Some(write) = write else {
            return false;
        };
        let out = self.out.clone();
        self.runtime.spawn(async move {
            let reply = tokio::spawn(async move {
                write
                    .read(
                        alfonso_core::wire::Op::ConsentList,
                        &params,
                        alfonso_core::wire::call_options(),
                    )
                    .await
            })
            .await
            .unwrap_or_else(|error| Err(CallError::OutcomeUnknown(error.to_string().into())));
            out.change(move |data| {
                data.vault_replies
                    .push(VaultReply::Fleet(FleetReply::Page { serial, reply }))
            });
        });
        true
    }

    /// Sends one notice action after a press authorizes it. A successful
    /// reply acknowledges the action; its body isn't needed.
    pub fn send_notice(&self, showing: u64, action: NoticeAction) -> Result<(), String> {
        let consumer = self.consumer.get().ok_or_else(no_notice_link)?.clone();
        let out = self.out.clone();
        self.runtime.spawn(async move {
            let (target, identity, body) =
                alfonso_core::wire::request(action.op(), &action.params());
            // The shared read helper can resend on a busy store. A press on
            // this panel goes out once, even when Prefrontal doesn't take it.
            let call = tokio::spawn(async move {
                consumer
                    .call(target, identity, body, alfonso_core::wire::call_options())
                    .await
            });
            let result = call
                .await
                .unwrap_or_else(|error| Err(CallError::OutcomeUnknown(error.to_string().into())));
            out.change(move |data| match result {
                Ok(_) => data.notices.took(&action),
                Err(CallError::Module(refused)) => data
                    .notice_failures
                    .push((showing, user_notices::action_refusal(action.op(), &refused))),
                Err(error) => data.notice_failures.push((
                    showing,
                    format!(
                        "{} Try again.",
                        alfonso_core::wire::out_of_reach("prefrontal", &error)
                    ),
                )),
            });
        });
        Ok(())
    }

    /// Reads one older page if the connection and a cursor are available.
    pub fn older_notices(&self, notices: &mut Notices) {
        let Some(cursor) = notices.more_cursor().filter(|cursor| !cursor.is_empty()) else {
            return;
        };
        let Some(consumer) = self.consumer.get().cloned() else {
            return;
        };
        let out = self.out.clone();
        notices.reading_more();
        self.runtime.spawn(async move {
            use alfonso_core::wire::{call, describe_core, full_read_options, request};
            let (target, identity, body) = request(
                Op::CoreNoticeList,
                &user_notices::list_params(Some(&cursor)),
            );
            let page = match call(&consumer, target, identity, body, full_read_options()).await {
                Ok(bytes) => user_notices::page(&bytes),
                Err(error) => Err(describe_core(&error, "the next page of notices", false)),
            };
            out.change(move |data| data.notices.more(page));
        });
    }

    /// Sends one answer and records how it went. The reply belongs to the
    /// dialog that sent it, even if the person has closed that dialog.
    /// Returns none when there is no connection and nothing was sent.
    pub(crate) fn answer_device(
        &self,
        data: &mut Data,
        card: Card,
        decision: Decision,
        code: Option<String>,
    ) -> Option<oneshot::Receiver<Answer>> {
        let consumer = self.consumer.get()?.clone();
        let out = self.out.clone();
        let (send, receive) = oneshot::channel();
        data.device_approvals.sending(&card);
        self.runtime.spawn(async move {
            let sent_card = card.clone();
            let call = tokio::spawn(async move {
                device_approvals::send_answer(&consumer, &sent_card, decision, code).await
            });
            let answer = call.await.unwrap_or_else(device_approvals::lost_answer);
            out.change(move |data| {
                data.device_approvals.answered(card, answer.clone());
                let _ = send.send(answer);
            });
        });
        Some(receive)
    }

    /// Moves the person's read position in `room` through event `through`,
    /// and shows the counts Prefrontal answers with. Returns whether it was
    /// asked: with no connection it isn't, and the next frame asks again. A
    /// refusal is logged and the counts stay as they were.
    pub fn mark_read(&self, room: &str, through: u64) -> bool {
        let Some(consumer) = self.consumer.get() else {
            return false;
        };
        let (consumer, out, room) = (consumer.clone(), self.out.clone(), room.to_string());
        self.runtime.spawn(async move {
            match rooms::mark_room_read(&consumer, &room, through).await {
                Ok(Some((unread, mentions))) => {
                    out.change(move |data| data.apply_room_counts(&room, unread, mentions));
                }
                Ok(None) => {}
                Err(reason) => alfonso_core::log_line!(
                    "rooms: marking {room} read did not go through: {reason}"
                ),
            }
        });
        true
    }

    /// "Send now": moves message `id`, which waits for its chat's running
    /// turn to end, into that turn. A press after a lost answer goes under
    /// the first press's id, so the runner gives its first answer again.
    pub fn send_now(&self, data: &mut Data, sent: outbox::Sent, press: String) {
        let place = data.write_place(&sent.agent);
        let write = (place.fingerprint() == sent.computer.as_deref()
            && place.number() == sent.binding)
            .then(|| self.write_to(data, &sent.agent))
            .flatten();
        let Some(write) = write else {
            let failed = PromoteFailed {
                reason: alfonso_core::wire::reconnect::NO_LINK_REASON.into(),
                maybe_sent: false,
                again: true,
            };
            data.outbox.promoted(&sent.id, Err(failed));
            return;
        };
        let (out, id) = (self.out.clone(), sent.id);
        let key: Key = (sent.harness, sent.session);
        self.runtime.spawn(async move {
            // Run as a task of its own, so that a call that stops short is
            // an answer too: the press may have reached the runner.
            let call = tokio::spawn({
                let id = id.clone();
                async move { outbox::send_promote(&write, &key, &id, &press).await }
            });
            let result = call.await.unwrap_or_else(|error| {
                Err(PromoteFailed {
                    reason: format!("the press stopped: {error}"),
                    maybe_sent: true,
                    again: true,
                })
            });
            out.change(move |data| data.outbox.promoted(&id, result));
        });
    }

    /// Hands one authorized attempt to the chat's host and records its result.
    /// The shared outbox uploads the files first and keeps an uncertain
    /// message for Try again. The attempt leaves once what is `kept` of the
    /// message is on disk.
    pub fn dispatch(&self, data: &mut Data, id: &str, kept: Option<Queued>) {
        let Some(mut sent) = data.outbox.get(id) else {
            return;
        };
        let readable = data
            .transcripts
            .readable_of(&(sent.harness.clone(), sent.session.clone()));
        if !sent.sending_after_move() || readable == Some(Readable::Ready) {
            sent.readable = readable.unwrap_or(Readable::Unrecorded);
        }
        let place = data.write_place(&sent.agent);
        let write = (place.fingerprint() == sent.computer.as_deref()
            && place.number() == sent.binding)
            .then(|| self.write_to(data, &sent.agent))
            .flatten()
            .filter(|_| place.fingerprint().is_some() || !self.consumer.asking());
        let Some(write) = write else {
            // Nothing left: the message waits for the link and goes again
            // by itself under its id.
            data.outbox
                .unreached(id, alfonso_core::wire::reconnect::NO_LINK_REASON.into());
            return;
        };
        let (out, id) = (self.out.clone(), id.to_string());
        self.runtime.spawn(async move {
            // A send that stops short may still have left this computer, so
            // it is recorded as one that may have arrived.
            let delivery = tokio::spawn(async move {
                before_a_send(kept).await;
                outbox::deliver(write, sent).await
            });
            let delivery = match delivery.await {
                Ok(done) => done,
                Err(error) => Delivery {
                    refusal: None,
                    state: SendState::Unknown(format!("the send stopped: {error}")),
                    uploads: Vec::new(),
                    id: id.clone(),
                    wait: None,
                    renew: false,
                    holder_changed: false,
                    unreachable: false,
                    for_now: None,
                },
            };
            let wait = delivery.wait;
            out.change(move |data| data.outbox.apply_delivery(&id, delivery));
            // Try again comes back when the wait the runner named is over,
            // so the window draws again then.
            if let Some(wait) = wait {
                tokio::time::sleep(wait).await;
                out.change(|_| {});
            }
        });
    }

    /// Asks Occipital to stop run `run` of chat `key`, once the person has
    /// held Stop for its whole length and the input gate let that through.
    /// The data layer picks the request it goes under: the one kept from a
    /// stop of this run that may have arrived, so that Occipital answers
    /// that one and takes no second. Nothing stops a run again by itself.
    pub fn stop(&self, data: &mut Data, agent: Option<&str>, key: &Key, run: &str) {
        let write = match agent {
            Some(agent) => self.write_to(data, agent),
            None => self
                .here_conn()
                .map(|conn| alfonso_core::wire::conn::Write::new(conn, Default::default())),
        };
        let Some(write) = write else {
            data.stop_unsent(key, run);
            return;
        };
        let request = data.stops.entry(key.clone()).or_default().begin(run);
        let out = self.out.clone();
        let binding = agent.map(|agent| (agent.to_owned(), data.write_place(agent)));
        let (key, run) = (key.clone(), run.to_string());
        self.runtime.spawn(async move {
            // Run as a task of its own, so that a call that stops short is
            // an answer too: the request may have reached Occipital.
            let call = tokio::spawn({
                let (key, request) = (key.clone(), request.clone());
                async move { transcript::send_stop(&write, &key, &run, &request).await }
            });
            let result = call.await.unwrap_or_else(|error| {
                Err(StopFailed {
                    reason: format!("the stop stopped: {error}"),
                    maybe_sent: true,
                })
            });
            out.change(move |data| {
                if binding
                    .as_ref()
                    .is_none_or(|(agent, place)| data.write_place(agent) == *place)
                {
                    data.stopped(&key, &request, result);
                }
            });
        });
    }

    /// Reads again the facts of each chat that is due for it
    /// ([`Data::stopped`]): its newest page for its last run alone.
    fn read_facts(&self, data: &mut Data) {
        if data.facts_due.is_empty() || self.here_conn().is_none() {
            return;
        }
        for key in std::mem::take(&mut *data.facts_due) {
            if data.transcripts.readable_of(&key) != Some(Readable::Ready) {
                continue;
            }
            let Some(reached) = self.reach_chat(data, &key) else {
                continue;
            };
            // The page's fallback round is taken only if no newer facts
            // arrive while it is read.
            let Some(mark) = data.transcripts.facts_mark(&key) else {
                continue;
            };
            let (guard, out) = (reached.clone(), self.out.clone());
            self.spawn_reached(data, &reached, async move {
                let result = transcript::fetch_facts(&guard.conn, &key).await;
                out.change_at(move |data, received| {
                    if guard.current(data) {
                        data.apply_chat_read(&key, result, |data, result| match result {
                            Ok(page) => data.update_transcript(&key, |held| {
                                let round = page.fallback.clone();
                                held.apply_facts_at(&key, page, received);
                                held.apply_fallback_read(&mark, round);
                            }),
                            Err(reason) => alfonso_core::log_line!(
                                "transcript: {}: its facts couldn't be read: {reason}",
                                key.1
                            ),
                        });
                    }
                });
            });
        }
    }

    /// Stops showing the messages their chats now hold, and brings the
    /// others to where their chat's list of waiting messages puts them: held
    /// while the agent's runner restarts, taken by the runner, or ended
    /// without being delivered, which never reaches the chat. Called
    /// whenever the data changed, which covers both orders a send's reply
    /// and its chat's list can arrive in.
    fn settle_sent(&self, data: &mut Data, files: &mut Shown<crate::chat::files::Files>) {
        crate::chat::files::Files::settle_arrived(files, data);
        for (id, entry) in data
            .outbox
            .queue_updates_matching(&data.transcripts, |sent| data.sent_computer(sent))
        {
            let now = chrono::Utc::now().timestamp_millis();
            // Try again comes back when the wait the runner named is over,
            // so the window draws again then.
            if let Some(wait) = data.outbox.apply_queue_entry(&id, &entry, now) {
                self.wake_in(wait);
            }
        }
    }

    /// Draws the window again after `wait`.
    pub fn wake_in(&self, wait: Duration) {
        self.wake_when(move || tokio::time::sleep(wait));
    }

    /// Schedules a poll for a deadline the caller may replace or cancel.
    fn wake_at(&self, at: Instant) -> tokio::task::AbortHandle {
        self.wake_when(move || tokio::time::sleep_until(at.into()))
    }

    fn wake_when(
        &self,
        sleep: impl FnOnce() -> tokio::time::Sleep + Send + 'static,
    ) -> tokio::task::AbortHandle {
        let waker = self.out.waker.clone();
        self.runtime
            .spawn(async move {
                sleep().await;
                waker();
            })
            .abort_handle()
    }

    /// Applies every arrival and runs its follow-up work. `arrived` sees
    /// the data after each change is applied, before the next. Returns
    /// whether any of that work wrote a tracked cell.
    pub fn take_at(
        &self,
        data: &mut Data,
        files: &mut Shown<crate::chat::files::Files>,
        received: i64,
        arrived: &mut dyn FnMut(&Data),
    ) -> bool {
        let before = crate::shown::write_stamp();
        let mut any = false;
        while let Ok(change) = self.changes.try_recv() {
            #[cfg(any(feature = "tooling", test))]
            crate::poll_log::arrival(change.producer, || (change.apply)(data, received));
            #[cfg(not(any(feature = "tooling", test)))]
            (change.apply)(data, received);
            arrived(data);
            any = true;
        }
        if any {
            data.publish_steps();
            // Whatever changed, the fleet may now name a creature whose
            // genome isn't held; asking again for one already asked for
            // does nothing.
            // Neither creature drawing nor colour selection reads the
            // pending requests; both use only the genomes already held.
            Shown::quiet(&mut data.genomes).want_missing(&data.fleet);
            self.settle_sent(data, files);
            self.read_facts(data);
        }
        crate::shown::write_stamp() != before
    }

    /// For a test that checks what arrives, with no computer check waiting
    /// to see each change.
    #[cfg(test)]
    pub fn take(&self, data: &mut Data, files: &mut Shown<crate::chat::files::Files>) -> bool {
        self.take_at(data, files, 0, &mut |_| {})
    }
}

/// The way from the data layer's threads to the window's.
#[derive(Clone)]
struct Out {
    send: Sender<Change>,
    waker: Waker,
}

impl Out {
    /// Hands the window a change. False once the window is gone.
    #[cfg_attr(any(feature = "tooling", test), track_caller)]
    fn change(&self, change: impl FnOnce(&mut Data) + Send + 'static) -> bool {
        self.change_at(move |data, _| change(data))
    }

    /// Also gives the change the app's time when the window takes it.
    #[cfg_attr(any(feature = "tooling", test), track_caller)]
    fn change_at(&self, change: impl FnOnce(&mut Data, i64) + Send + 'static) -> bool {
        self.send_change(
            #[cfg(any(feature = "tooling", test))]
            Location::caller(),
            change,
        )
    }

    fn send_change(
        &self,
        #[cfg(any(feature = "tooling", test))] producer: &'static Location<'static>,
        apply: impl FnOnce(&mut Data, i64) + Send + 'static,
    ) -> bool {
        let sent = self
            .send
            .send(Change {
                apply: Box::new(apply),
                #[cfg(any(feature = "tooling", test))]
                producer,
            })
            .is_ok();
        (self.waker)();
        sent
    }

    /// Wakes the window once more after the pause `wait` brings, if it
    /// brings one. A read that must be made again is due after a pause, and
    /// reads go out as the window draws: with nothing else changing, no
    /// frame would be drawn then.
    #[cfg_attr(any(feature = "tooling", test), track_caller)]
    #[allow(
        clippy::manual_async_fn,
        reason = "Tooling needs the caller before entering the future"
    )]
    fn wake_after(
        &self,
        wait: tokio::sync::oneshot::Receiver<Option<Duration>>,
    ) -> impl Future<Output = ()> + '_ {
        #[cfg(any(feature = "tooling", test))]
        let producer = Location::caller();
        async move {
            if let Ok(Some(pause)) = wait.await {
                tokio::time::sleep(pause).await;
                self.send_change(
                    #[cfg(any(feature = "tooling", test))]
                    producer,
                    |_, _| {},
                );
            }
        }
    }

    /// Passes everything `from` receives on to the window as changes.
    #[cfg_attr(any(feature = "tooling", test), track_caller)]
    fn forward<T: Send + 'static>(
        &self,
        mut from: mpsc::UnboundedReceiver<T>,
        apply: fn(&mut Data, T),
    ) {
        let out = self.clone();
        // All updates should name the feed that set up this forwarder.
        #[cfg(any(feature = "tooling", test))]
        let producer = Location::caller();
        tokio::spawn(async move {
            while let Some(update) = from.recv().await {
                if !out.send_change(
                    #[cfg(any(feature = "tooling", test))]
                    producer,
                    move |data, _| apply(data, update),
                ) {
                    return;
                }
            }
        });
    }
}

/// One try over the connection `dial` makes and, if it succeeds, the start of
/// the existing followers.
async fn connect(
    out: Out,
    slot: Arc<connection::Slot>,
    dial: impl Future<Output = Result<SubcConsumer, ConsumerError>>,
    platform: Platform,
    readiness: approval_key::operator_local::Readiness,
) -> Link {
    slot.check_starts().await;
    match link(dial, platform, &slot).await {
        Ok(Linked {
            opened,
            catalog,
            recognised,
            unrecognised,
        }) => {
            if let Some(report) = unrecognised {
                alfonso_core::log_line!(
                    "Subconscious did not confirm this copy of Alfonso: {report}"
                );
            }
            let connection::Opened {
                consumer,
                states,
                epoch,
            } = opened;
            let consumer = Arc::new(consumer);
            let modules = catalog.modules.len();
            let ready = catalog.modules.iter().filter(|m| m.ready).count();
            // Pane reads borrow this same connection once their Alfonso is in view.
            let _ = slot.set(consumer.clone());
            // Before the first request to a module.
            connection::watch_refusals(&consumer, &out);
            if recognised {
                out.change(|data| data.recognised = true);
            }
            tokio::spawn(module_catalog::follow(
                consumer.clone(),
                out.clone(),
                states,
                epoch,
                catalog,
                readiness,
                connection::Again::of(recognised, platform, &slot),
            ));
            follow(consumer, &out);
            Link::Connected { modules, ready }
        }
        Err(ended) => {
            if let Link::Unavailable(reason) = &ended {
                alfonso_core::log_line!("no link to Subconscious: {reason}");
            }
            ended
        }
    }
}

fn apply_app_confirm_advertisement(data: &mut Data, advertised: Option<bool>) {
    if *data.app_confirm_advertised != advertised {
        *data.app_confirm_advertised = advertised;
    }
}

/// What a try that succeeded gives the followers.
struct Linked {
    opened: connection::Opened,
    catalog: CatalogList,
    recognised: bool,
    /// For the log: what Subconscious reported, unless it recognised this
    /// copy of Alfonso.
    unrecognised: Option<&'static str>,
}

/// One try: the connection and its catalog, or the link the try ends with,
/// which says why there is none in words for the person or names the page to
/// show in place of the workspace.
async fn link(
    dial: impl Future<Output = Result<SubcConsumer, ConsumerError>>,
    platform: Platform,
    slot: &connection::Slot,
) -> Result<Linked, Link> {
    let consumer = dial.await.map_err(|error| {
        // A running Subconscious keeps its connection file and its socket,
        // so either one missing is taken to mean none is running.
        if no_daemon(&error) {
            Link::Unavailable("CortexKit isn\u{2019}t running on this computer.".into())
        } else {
            connection::not_accepted(&error)
        }
    })?;
    // Its drops and returns are handed on only if this attempt to connect
    // succeeds.
    let opened = connection::Opened::new(consumer);
    // Before anything else is read or sent: a copy Subconscious doesn't
    // recognise may get no further than this.
    let (opened, checked) = opened.check(platform, slot).await?;
    let catalog = opened.consumer.catalog_list().await;
    if checked.answered {
        opened.still_the_same(&catalog)?;
    }
    let catalog = catalog.map_err(|error| {
        Link::Unavailable(format!("CortexKit did not list its modules: {error}."))
    })?;
    // Before any read goes out, so the first reads reach Prefrontal under
    // whichever id Subconscious runs it.
    learn_prefrontal(&catalog);
    Ok(Linked {
        opened,
        catalog,
        recognised: checked.recognised,
        unrecognised: checked.unrecognised,
    })
}

/// How often the modules' health records are read. Subconscious has no
/// health watch; its read answers from a stored record, so it is cheap.
const HEALTH_EVERY: Duration = Duration::from_secs(10);

/// The longest pause before the spawn events are asked for again after they
/// ended with an error.
const LONGEST_PAUSE: Duration = Duration::from_secs(60);

/// Starts every read and watch the frame draws from. Called on the runtime.
fn follow(consumer: Arc<SubcConsumer>, out: &Out) {
    // Entorhinal's fleet: who the Alfonsos are.
    let (fleet_tx, fleet_rx) = mpsc::unbounded_channel();
    // An owner lookup can name an Alfonso the fleet watch hasn't sent yet.
    let (reread_tx, reread_rx) = mpsc::unbounded_channel();
    tokio::spawn(fleet::follow_identity_with_status(
        consumer.clone(),
        reread_rx,
        fleet_tx,
    ));
    owner_lookups::follow(consumer.clone(), out, reread_tx);
    out.forward(fleet_rx, Data::apply_fleet_identity);

    // Prefrontal's fleet view: each Alfonso's session, activity, board
    // summary and count of asks.
    let (rows_tx, rows_rx) = mpsc::unbounded_channel();
    tokio::spawn(residence::watch(consumer.clone(), rows_tx));
    out.forward(rows_rx, Data::apply_residences);

    // The asks waiting on the person, and their notices. The asks waiting
    // on the person on each paired computer are followed as its link
    // comes (`computer_lists`).
    let (asks_tx, asks_rx) = mpsc::unbounded_channel();
    tokio::spawn(snapshot::follow(
        Conn::Here(consumer.clone()),
        asks::source(),
        asks_tx,
    ));
    out.forward(asks_rx, Data::apply_asks);
    let (notices_tx, notices_rx) = mpsc::unbounded_channel();
    tokio::spawn(snapshot::follow(
        Conn::Here(consumer.clone()),
        user_notices::source(),
        notices_tx,
    ));
    out.forward(notices_rx, Data::apply_notices);
    feeds::follow_approvals(consumer.clone(), out);
    quota_reads::follow(consumer.clone(), out);

    // Each creature's genome, asked for as the fleet names creatures.
    feeds::follow_genomes(consumer.clone(), out);
    feeds::follow_places(consumer.clone(), out);

    // Which modules need attention: every module's health record now and
    // every few seconds, and the roster now and whenever a module starts or
    // exits, which Subconscious's spawn events say.
    let (reader, to) = (consumer.clone(), out.clone());
    tokio::spawn(async move {
        loop {
            let read = health::read(reader.clone()).await;
            if !to.change(move |data| data.apply_health(read)) {
                return;
            }
            tokio::time::sleep(HEALTH_EVERY).await;
        }
    });
    let (reader, to) = (consumer.clone(), out.clone());
    tokio::spawn(async move {
        let mut pause = REOPEN_AFTER;
        loop {
            let mut spawn_event = false;
            match reader.spawn_subscribe(None).await {
                // Subscribing from now and then reading leaves no gap: a
                // module that starts or exits after the read sends an event.
                Ok(mut events) => loop {
                    let roster = health::read_roster(reader.clone()).await;
                    if !to.change(move |data| {
                        Shown::apply(&mut data.health, |held| {
                            let changed = held.apply_roster(roster);
                            held.settle(crate::state::now_ms()) || changed
                        });
                        if spawn_event {
                            data.status_page.spawn_event();
                        }
                    }) {
                        return;
                    }
                    match events.next().await {
                        Ok(Some(_)) => {
                            pause = REOPEN_AFTER;
                            spawn_event = true;
                        }
                        // A clean end: asked for again after the same pause.
                        Ok(None) => break,
                        // An end with an error, as at a restart of
                        // Subconscious: the pause grows while they go on.
                        Err(error) => {
                            alfonso_core::log_line!("spawn events ended: {error:?}");
                            pause = (pause * 2).min(LONGEST_PAUSE);
                            break;
                        }
                    }
                },
                Err(error) => {
                    alfonso_core::log_line!("spawn events refused: {error}");
                    pause = (pause * 2).min(LONGEST_PAUSE);
                }
            }
            tokio::time::sleep(pause).await;
        }
    });
    feeds::follow_steps(consumer, out);
}

/// The model the frame draws, built by the shared data layer.
pub fn model(data: &Data, now: i64) -> Model {
    // The same name the rest of a paired computer's approval cards show it
    // by, for the fleet cards that say which computer's list holds them.
    let approvals = &data.approvals;
    let paired_names = approvals
        .cards
        .values()
        .filter(|card| card.fleet.is_some())
        .filter_map(|card| approvals.computer_of(&card.id))
        .map(|computer| (computer.to_owned(), data.approval_computer_name(computer)))
        .collect();
    live::build(
        &Sources {
            fleet: &data.fleet,
            residences: &data.residences,
            places: &data.places,
            steps: &data.steps,
            stored_steps: &data.stored_steps,
            boards: &data.boards,
            asks: &data.asks,
            approvals: &data.approvals,
            module_names: &data.module_names,
            details: &data.details,
            computers: None,
            this_computer: data.this_computer.as_deref(),
            paired_names: &paired_names,
            holder: &|place| data.links.holder(Some(place)),
            read_elsewhere: &data.read_elsewhere(),
        },
        now,
    )
}

impl Data {
    /// A retry follows the saved request, not the document or any new
    /// drafts beside it. Resolve its computer the same way as for a fresh
    /// round, retaining the particular link as well as the computer.
    pub(crate) fn prepared_round_place(&self, round: &NotesRound) -> reach::WritePlace {
        let subject = &round.params["subject"];
        self.round_place(
            round.params["review"].as_str(),
            subject["ask"].as_str(),
            subject["artifact"].as_str(),
        )
    }

    /// Where Send would take these drafts, before the app freezes them
    /// and prepares a round that joins `review`, or opens one
    /// ([`alfonso_core::wire::notes::Notes::joins`]).
    pub(crate) fn draft_round_place(
        &self,
        notes: &alfonso_core::wire::notes::Notes,
        review: Option<&str>,
    ) -> reach::WritePlace {
        if let Some(round) = &notes.round {
            // The lists can still name the computer the Fonso left.
            if notes.refused_for_a_move()
                && let Some(agent) = self.notes_agent(&notes.subject)
                && let Some(home) = self.home(agent)
            {
                return home;
            }
            return self.prepared_round_place(round);
        }
        match &notes.subject {
            Subject::Artifact { ask, artifact, .. } => {
                self.round_place(review, Some(ask), Some(artifact))
            }
            Subject::Review { review: id, .. } => self.round_place(review.or(Some(id)), None, None),
            Subject::File { .. } => self.round_place(review, None, None),
        }
    }

    /// The computer `agent` lives on now; none until the app knows.
    pub(crate) fn home(&self, agent: &str) -> Option<reach::WritePlace> {
        let known = self.away(agent).is_some() || self.binding_number(agent).is_some();
        known.then(|| self.write_place(agent))
    }

    /// The Fonso the notes on `subject` go to: the file's, or the one that
    /// asked the question an attachment came with.
    pub(crate) fn notes_agent<'a>(&'a self, subject: &'a Subject) -> Option<&'a str> {
        match subject {
            Subject::File { agent, .. } | Subject::Review { agent, .. } => Some(agent),
            Subject::Artifact { ask, .. } => {
                let computer = self.asks.computer_of(ask)?;
                let row = self.asks.listed_on(computer, ask)?;
                Some(&row.ask.agent)
            }
        }
    }

    /// An existing round goes to the computer its review is on.
    /// A new one follows its question, then its artifact. Files are local.
    fn round_place(
        &self,
        review: Option<&str>,
        ask: Option<&str>,
        artifact: Option<&str>,
    ) -> reach::WritePlace {
        let computer = if let Some(id) = review {
            self.review_computer(id)
        } else if let Some(computer) = ask.and_then(|id| self.asks.computer_of(id)) {
            computer
        } else {
            artifact.and_then(|id| self.artifact_computer(id))
        };
        self.listing_place(computer)
    }
}
