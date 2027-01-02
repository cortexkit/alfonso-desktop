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
#[cfg(any(test, feature = "test-support"))]
use std::sync::OnceLock;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

use alfonso_chat::refusals::Refusals;
use alfonso_core::artifacts_list::SeenReviews;
use alfonso_core::live_context::Runners;
use alfonso_core::model::{Closing, ThreadEntry};
use alfonso_core::step_log::ExactReads;
use alfonso_core::wire::artifacts::Artifacts;
use alfonso_core::wire::ask_calls::AskCalls;
use alfonso_core::wire::asks::{self, Asks, PhotoSend, Refused};
use alfonso_core::wire::avatars::Genomes;
use alfonso_core::wire::bindings::{Bindings, ComputerBindings};
use alfonso_core::wire::board::Boards;
use alfonso_core::wire::conn::{Conn, Write};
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
use alfonso_core::wire::transcript::{self, Key, Readable, StopFailed};
use alfonso_core::wire::updates;
use alfonso_core::wire::user_notices::{self, Action as NoticeAction, Notices};
use alfonso_core::wire::vault_answer::{Stopped, VaultAnswer};
use alfonso_core::wire::{Link, Op, connect_daemon, no_daemon};
use alfonso_core::wire::{REOPEN_AFTER, snapshot};
use rune::Waker;
use subc_client_rs::{CallError, CatalogList, ConsumerError, SubcConsumer};
use tokio::sync::{mpsc, oneshot};

use crate::shown::{Shown, ShownBy};
use crate::snapshot_writer::{BEFORE_A_SEND, Queued, before_a_send};

pub(crate) use built_model::{Built, model};

pub(crate) mod account_login;
pub(crate) mod account_reads;
pub(crate) mod agent_dialogs;
pub(crate) mod agent_reads;
pub(crate) mod analytics_reads;
pub(crate) mod answer_history;
pub(crate) mod app_update;
pub(crate) mod approval_key;
pub(crate) mod approvers;
pub(crate) mod archive;
pub(crate) mod archive_fleet;
pub(crate) mod artifact_reads;
pub mod backup;
mod built_model;
pub(crate) mod cache_history;
pub(crate) mod cache_reads;
pub(crate) mod call_dialog;
pub(crate) mod call_words;
pub(crate) mod catalog_reads;
pub(crate) mod chat_files;
mod chat_limits;
#[allow(
    dead_code,
    reason = "No pane draws from a chat’s one list yet, so nothing outside the tests shows one"
)]
pub(crate) mod chat_list;
pub(crate) mod chat_messages;
pub(crate) mod chat_outbox;
pub(crate) mod chat_stands;
#[cfg_attr(test, allow(dead_code))]
pub(crate) mod ck;
pub(crate) mod closed_questions;
pub(crate) mod command_reads;
pub(crate) mod computer_actions;
pub(crate) mod computer_add;
pub(crate) mod computer_ids;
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
pub(crate) mod first_reads;
pub(crate) mod flow_reads;
mod gate_names;
pub(crate) mod harness_programs;
pub(crate) mod hire_follows;
pub(crate) mod import049;
pub(crate) mod link_origin;
pub(crate) mod links;
pub(crate) mod machine;
pub(crate) mod magic_context;
pub mod mail;
pub(crate) mod main_computer;
mod map_reads;
pub(crate) mod media_approvals;
pub(crate) mod model_lists;
pub(crate) mod model_name_reads;
mod module_catalog;
pub(crate) mod moved_away;
mod notice_read_all;
pub(crate) mod one_step;
pub(crate) mod own_bot;
mod owner_lookups;
pub(crate) mod paired_plans;
pub(crate) mod permission_reads;
pub(crate) mod permission_setup;
pub(crate) mod persona_list;
pub(crate) mod phone_code;
pub(crate) mod place;
pub(crate) mod place_writes;
pub(crate) mod profile_reads;
pub(crate) mod programs;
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
mod runtime;
pub(crate) mod screen_reader;
pub(crate) mod settings_approval;
pub(crate) mod settings_browser;
pub(crate) mod settings_check;
pub(crate) mod settings_reads;
pub(crate) mod settings_safety;
pub(crate) mod settings_waiting;
pub(crate) mod setup;
pub(crate) mod shared_permissions;
pub(crate) mod shells;
pub(crate) mod site_icons;
pub(crate) mod software_updates;
pub(crate) mod speech_models;
pub(crate) mod spending_reads;
pub(crate) mod stack;
pub(crate) mod start;
pub(crate) mod start_anew;
pub(crate) mod stats_reads;
pub(crate) mod status_page;
mod step_feed;
mod subjects;
pub(crate) mod verification_words;
#[cfg(test)]
tests_in! { source: mod tests; }
pub(crate) mod unfinished;
pub(crate) mod update;
pub(crate) mod vault_access;
pub(crate) mod voice;
pub(crate) mod waited_out;
pub(crate) mod work_reads;
pub(crate) mod work_row_reads;
pub(crate) mod worker_control;

/// What the data layer has said so far, as its own state types keep it.
pub struct Data {
    pub link: Shown<Link>,
    pub(crate) first_reads: first_reads::FirstReads,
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
    /// The startup check is still unfinished and no module has answered.
    pub(crate) copy_still_checking: Shown<bool>,
    pub fleet: Shown<Fleet>,
    pub residences: ShownBy<String, Residences>,
    pub(crate) dnd_refused: ShownBy<String, HashMap<String, Vec<alfonso_core::dnd::Refused>>>,
    #[cfg(test)]
    pub(crate) dnd_calls: Option<agent_dialogs::Calls>,
    #[cfg(test)]
    pub(crate) dnd_wake_calls: Option<dnd_writes::WakeCalls>,
    pub places: ShownBy<String, Places>,
    pub this_computer: Shown<Option<String>>,
    pub steps: Shown<Steps>,
    step_feed: step_feed::Local,
    pub stored_steps: Shown<history::History>,
    /// The step feeds of the paired computers that hold an Alfonso whose
    /// Cache pane is in sight.
    pub(crate) remote_steps: Shown<cache_history::Feeds>,
    cache_notices: ShownBy<String, HashMap<String, String>>,
    cache_forms: ShownBy<String, HashMap<String, cache_history::Form>>,
    cache_history_answers: Vec<cache_history::Answer>,
    /// The Alfonsos whose newest stored steps couldn't be read, and when each
    /// goes again.
    cache_history_again: alfonso_core::wire::ask_again::AskAgain<String, std::time::Instant>,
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
    /// The inventory watch refused before giving its first snapshot.
    pub(crate) computer_inventory_failed: Shown<bool>,
    pub(crate) approvers: Shown<alfonso_core::panes::computers::approvers::List>,
    /// What each computer was called at the last look, in a cell of its own:
    /// nearly every pane names a computer, and only a name that changes may
    /// have them all drawn again, not each read of the list. Read
    /// [`Data::computer_names`] instead.
    computer_names: Shown<alfonso_core::computer_labels::Names>,
    computer_id_reads: computer_ids::Driver,
    /// The Fonsos that live on another computer whose chat can't be reached
    /// from here, as the last poll found them ([`moved_away`]).
    moved_away: ShownBy<String, HashMap<String, moved_away::MovedAway>>,
    /// Since when each Fonso's computer looks as if it were off, for those
    /// that nothing in sight says it of yet.
    moved_away_waits: HashMap<String, std::time::Instant>,
    /// The chat each Fonso on screen had here, so that it stays there once the
    /// Fonso lives elsewhere and no list names its session any more.
    chats_here: HashMap<String, Key>,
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
    /// The requests that ask it to let routing see withheld keys again.
    pub(crate) vault_access: Shown<vault_access::Held>,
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
    pub backup: Shown<backup::Held>,
    /// How the programs some sign-ins and chats need, such as Claude Code,
    /// stand on this computer.
    pub(crate) harness_programs: Shown<harness_programs::Held>,
    /// The models that turn speech into text on this computer, and their
    /// downloads.
    pub(crate) speech_models: Shown<speech_models::Held>,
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
    pub(crate) computer_add: Shown<computer_add::Held>,
    companion_offer: Option<desktop_account::companion::Offer>,
    companion_watch_change: u64,
    pub(crate) computer_add_news: Shown<computer_add::news::Driver>,
    /// The overview and picked details last read from Basal, with the shared pick.
    pub flows: Shown<alfonso_core::wire::flows::Flows>,
    /// What each paired computer gave of its own flows, by the fingerprint
    /// of its pairing.
    pub(crate) flows_there: ShownBy<String, flow_reads::Stores>,
    /// What the Flows place calls the computers whose flows it lists.
    pub(crate) flow_computers: Shown<flow_reads::Roster>,
    /// What each computer asks about its automations after a restore.
    pub(crate) flow_restore: Shown<flow_reads::restore::Held>,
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
    pub(crate) verification_words: Shown<verification_words::Setting>,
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
    /// Making another computer the main one after the old one was removed
    /// from the account: the one move this app started, until its end is put
    /// away.
    pub(crate) hub_move: Shown<alfonso_core::panes::computers::hub_move::Held>,
    pub(crate) start_anew: Shown<alfonso_core::panes::computers::start_anew::Held>,
    pub(crate) shared_permissions: Shown<alfonso_core::panes::computers::shared_permissions::Held>,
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
    /// What Prefrontal has said of each run whose chart a window has open,
    /// and its watch.
    pub(crate) run_charts: Shown<run_chart_reads::Charts>,
    pub seen_reviews: Shown<SeenReviews>,
    pub rooms: Shown<alfonso_core::wire::rooms::Rooms>,
    room_feeds: ShownBy<String, room_reads::RoomFeeds>,
    room_hub_changes: ShownBy<String, ()>,
    pub room_writes: Shown<alfonso_core::wire::rooms::RoomWrites>,
    pub room_pending_creates: Shown<rooms::Creations>,
    pub(crate) room_list_hub: Shown<Option<rooms::shared::HubState>>,
    room_list_refresh: Shown<rooms::ListRefresh>,
    pub room_dismissals: Shown<rooms::Dismissals>,
    /// The read positions sent, whichever window the rooms were read in.
    pub(crate) room_marks: rooms::MarkedRead,
    pub(crate) repairing_room: Shown<Option<rooms::Room>>,
    pub seen_rooms: Shown<alfonso_core::panes::rooms::SeenRooms>,
    pub(crate) room_rows_version: Shown<u64>,
    /// Replies to Create, named by their send id, for the dialog that sent them.
    pub room_creations: Shown<Vec<room_writes::CreationReply>>,
    pub asks: Shown<Asks>,
    pub(crate) proposal_operations: Shown<crate::panes::ask_dialog::proposal::Operations>,
    /// The whole reads of closed asks that arrived, by id, until the poll
    /// hands each to the dialog that asked for it.
    pub closed_ask_reads: Shown<Vec<(String, ClosedRead)>>,
    /// What came back from the sends about asks (an answer, a question to
    /// the agent, a dismissal), waiting for the ask dialog to take them.
    pub ask_replies: Shown<Vec<AskReply>>,
    /// What came back from keeping a question for later, or from stopping,
    /// waiting for the ask dialog to take it.
    pub keep_replies: Shown<Vec<KeepReply>>,
    pub(crate) closed_changes: Shown<Vec<closed_questions::Reply>>,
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
    /// What the Permissions page draws of the other computers. Written when
    /// anything it shows of them changes, their lists included.
    pub(crate) elsewhere: Shown<permission_reads::elsewhere::Elsewhere>,
    #[cfg(test)]
    pub(crate) permission_calls: Option<permission_reads::ListCalls>,
    pub details: ShownBy<String, AgentDetails>,
    pub mail: mail::Data,
    pub(crate) agent_dialogs: Shown<agent_dialogs::Inbox>,
    /// What the runners of the chats in sight offer, and which of those chats
    /// are set to a model that can't be used.
    pub(crate) model_lists: Shown<model_lists::Held>,
    pub(crate) programs: Shown<programs::Lists>,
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
    /// Connection and exact process that can answer a local ability read.
    pub(super) ability_choices_process: Option<(u64, subc_client_rs::RouteTargetPin)>,
    /// Only that process rejected an option to read without asking macOS.
    pub(super) ability_choices_legacy: bool,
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
    pub notice_failures: Shown<Vec<(crate::state::WindowId, u64, String)>>,
    pub notices_reading_all: Shown<bool>,
    pub genomes: Shown<Genomes>,
    pub(crate) rendered_avatars: Vec<crate::creatures::Finished>,
    pub health: Shown<Health>,
    pub(crate) status_page: status_page::Driver,
    pub(crate) module_names: Shown<ModuleNames>,
    pub(crate) device_removal: Shown<computer_removal::Store>,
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
    pub(crate) machine: Shown<machine::Switch>,
    /// What a setup left undone on this computer, as `ck` last listed it.
    /// Empty before it said anything too, so a page never takes that for
    /// everything being done.
    pub(crate) unfinished: Shown<Vec<alfonso_core::stack::Unfinished>>,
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
    pub(crate) worker_controls: Shown<worker_control::Controls>,
    #[cfg(test)]
    pub(crate) work_calls: Option<Vec<work_reads::Read>>,
    #[cfg(test)]
    pub(crate) context_part_calls: Option<Vec<crate::dialog::context_part::Recorded>>,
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
    /// The chats that no app may read, as a read beside their list, or the list,
    /// heard it.
    pub refusals: ShownBy<Key, Refusals>,
    /// The chats as Chat Views serves them, one list of finished entries each.
    pub(crate) chat_lists: ShownBy<Key, chat_list::Lists>,
    /// What every pane draws of them. A pane's rows are its own, so nothing
    /// that is drawn reads this.
    pub(crate) chat_drawn: alfonso_chat::list::screens::Screens,
    /// The person's messages that their chats' lists have, and that a pane
    /// still draws as unsent, because it doesn't show the entry yet.
    pub(crate) chat_arrived: Vec<alfonso_core::wire::outbox::Sent>,
    /// What reads by name said of messages, until the window takes it in.
    chat_told: Vec<(Key, outbox::Settled, chat_outbox::Named)>,
    chat_pauses: chat_outbox::Pauses,
    #[cfg(test)]
    pub(crate) told_chats: crate::chat::served::told::Chats,
    /// Why a message that the person deleted is still in its chat, by its name.
    pub(crate) chat_not_deleted: HashMap<String, String>,
    /// The refused messages of other devices whose words went once more from here.
    /// Each stays in its chat until the list says that it was taken back, and
    /// another press in that moment must not send them twice.
    pub(crate) chat_words_went: std::collections::HashSet<String>,
    /// The same chats told as messages, for whoever draws no rows of them.
    pub(crate) chat_messages: ShownBy<Key, chat_messages::Told>,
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
    pub catalog: Shown<alfonso_core::wire::catalog::Limits>,
    pub(crate) cache_why: Shown<alfonso_core::wire::cache_why::CacheWhy>,
    #[cfg(test)]
    pub(crate) cache_why_calls: Option<Vec<(SessionRef, Vec<u64>)>>,
    pub chat_thumbs: Shown<alfonso_core::wire::media::Thumbs>,
    /// The exact messages read for steps the person opened in a step log,
    /// where the page's copy of a call was shortened.
    pub exact_steps: Shown<ExactReads>,
    pub(crate) call_cache: alfonso_core::panes::call_dialog::cache::Cache,
    pub(crate) call_ahead: alfonso_core::panes::call_dialog::cache::ReadAhead,
    /// Which link the reads of the open calls' pages belong to.
    pub(crate) call_link: call_dialog::CallLink,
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
    chat_limits: Shown<chat_limits::Limits>,
    /// Messages that are about to leave a second time, under an id the drafts
    /// file has to hold first. Each is told what to wait for once a window has
    /// saved ([`crate::state::App::say_goes_again_kept`]).
    pub(crate) goes_again: Vec<tokio::sync::oneshot::Sender<Option<Queued>>>,
    /// The stop the person last asked for in each chat, and how far it got.
    pub stops: Shown<HashMap<Key, Stop>>,
    /// Which computer each Alfonso is read from: this one, a paired one, or
    /// one whose link has not answered yet.
    pub(crate) bindings: ShownBy<String, Bindings>,
    /// Those whose computer's link was lost only a moment ago.
    pub(crate) just_lost: Shown<waited_out::JustLost>,
    /// The links the paired computers' own lists are read through, such as
    /// the asks waiting on the person there, each with its number.
    pub(crate) computer_bindings: Shown<ComputerBindings>,
    /// How many links to a service have opened since the app started, to this
    /// computer's or a paired one's: a failed read noted before the last one
    /// goes again at once.
    pub(crate) links_opened: u64,
    computer_lists: computer_lists::ComputerLists,
    paired_follows: paired_plans::Follows,
    /// The new Fonsos whose hire failed at a step that Prefrontal may still
    /// carry on by itself.
    pub(crate) hire_follows: hire_follows::Follows,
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
            copy_still_checking,
            fleet,
            residences,
            dnd_refused,
            places,
            this_computer,
            steps,
            stored_steps,
            remote_steps,
            cache_notices,
            cache_forms,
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
            computer_inventory_failed,
            approvers,
            computer_names,
            moved_away,
            device_access,
            projects,
            project_computers,
            project_files,
            project_folders,
            github_connection,
            cloud_catalog,
            local_vault,
            vault_access,
            site_icons,
            persona_list,
            connections,
            connection_tools,
            connection_rules,
            backup,
            harness_programs,
            speech_models,
            import049,
            start,
            remote_pairing,
            computer_watch,
            computer_pairing,
            one_step,
            one_step_watch,
            adds_phones,
            phone_code,
            computer_add,
            computer_add_news,
            flows,
            flows_there,
            flow_computers,
            flow_restore,
            settings,
            settings_reads,
            remote_builds,
            budget_shared,
            settings_waiting,
            settings_approval,
            settings_safety,
            verification_words,
            routing_page,
            settings_check,
            settings_browser,
            permission_setup,
            updates,
            software,
            disk,
            hub_commands,
            main_computer,
            hub_move,
            start_anew,
            shared_permissions,
            runs_tab,
            spending,
            media_check,
            run_charts,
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
            closed_ask_reads,
            ask_replies,
            keep_replies,
            closed_changes,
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
            elsewhere,
            details,
            agent_dialogs,
            model_lists,
            programs,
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
            notices_reading_all,
            genomes,
            health,
            module_names,
            device_removal,
            doctor,
            doctor_talk,
            setup,
            update,
            update_outside,
            stack,
            machine,
            unfinished,
            stack_hint,
            app_installed,
            open_installed,
            runners,
            breakdowns,
            work_breakdowns,
            work_facts,
            worker_controls,
            metas,
            summarizers,
            map_states,
            map_overlays,
            map_sessions,
            sessions,
            context_watch,
            magic_context,
            refusals,
            chat_lists,
            chat_messages,
            model_names,
            stats,
            stats_details,
            chat_speeds,
            catalog,
            cache_why,
            chat_thumbs,
            exact_steps,
            call_context,
            shells,
            ask_calls,
            asks_read,
            outbox,
            chat_limits,
            stops,
            bindings,
            just_lost,
            computer_bindings,
            quick_session_rails,
        )
    }
}

impl Data {
    /// A module's plain name, as the catalog of modules gives it.
    pub fn module_name(&self, id: &str) -> Option<&str> {
        self.module_names.display_name(id)
    }

    /// The display name from the latest list read from this computer's Credential Vault.
    pub(crate) fn sign_in_name(&self, id: &str) -> Option<String> {
        let (_, every) =
            alfonso_core::panes::spending::sign_ins(self.settings.credential_keys.list()?);
        every
            .into_iter()
            .find(|row| row.id == id)
            .map(|row| row.name)
    }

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
            copy_still_checking: false.into(),
            fleet: Fleet::default().into(),
            residences: Residences::default().into(),
            dnd_refused: ShownBy::default(),
            #[cfg(test)]
            dnd_calls: None,
            #[cfg(test)]
            dnd_wake_calls: None,
            places: Places::default().into(),
            this_computer: None.into(),
            steps: Steps::default().into(),
            step_feed: step_feed::Local::default(),
            stored_steps: history::History::default().into(),
            remote_steps: Default::default(),
            cache_notices: Default::default(),
            cache_forms: Default::default(),
            cache_history_answers: Vec::new(),
            cache_history_again: Default::default(),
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
            computer_inventory_failed: Default::default(),
            approvers: Default::default(),
            computer_names: Default::default(),
            computer_id_reads: Default::default(),
            moved_away: Default::default(),
            moved_away_waits: HashMap::new(),
            chats_here: HashMap::new(),
            device_access: Default::default(),
            projects: Default::default(),
            project_computers: Default::default(),
            project_files: Default::default(),
            project_folders: Default::default(),
            github_connection: Default::default(),
            cloud_catalog: Default::default(),
            local_vault: Default::default(),
            vault_access: Default::default(),
            site_icons: Default::default(),
            persona_list: Default::default(),
            connections: Default::default(),
            connection_tools: Default::default(),
            connection_rules: Default::default(),
            backup: Default::default(),
            harness_programs: Default::default(),
            speech_models: Default::default(),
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
            computer_add: Default::default(),
            companion_offer: None,
            companion_watch_change: 0,
            computer_add_news: Default::default(),
            flows: Default::default(),
            flows_there: Default::default(),
            flow_computers: Default::default(),
            flow_restore: Default::default(),
            settings: Default::default(),
            settings_reads: Default::default(),
            remote_builds: Default::default(),
            budget_shared: Default::default(),
            settings_waiting: Default::default(),
            settings_approval: Default::default(),
            settings_safety: Default::default(),
            verification_words: Default::default(),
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
            hub_move: Default::default(),
            start_anew: Default::default(),
            shared_permissions: Default::default(),
            runs_tab: Default::default(),
            spending: Default::default(),
            media_check: Default::default(),
            run_charts: Default::default(),
            seen_reviews: SeenReviews::default().into(),
            rooms: Default::default(),
            room_feeds: Default::default(),
            room_hub_changes: Default::default(),
            room_writes: Default::default(),
            room_pending_creates: Default::default(),
            room_list_hub: Default::default(),
            room_list_refresh: Default::default(),
            room_dismissals: Default::default(),
            room_marks: Default::default(),
            repairing_room: Default::default(),
            seen_rooms: Default::default(),
            room_rows_version: 0.into(),
            room_creations: Vec::new().into(),
            asks: Asks::default().into(),
            proposal_operations: Default::default(),
            closed_ask_reads: Vec::new().into(),
            ask_replies: Vec::new().into(),
            keep_replies: Vec::new().into(),
            closed_changes: Vec::new().into(),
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
            first_reads: Default::default(),
            elsewhere: Default::default(),
            #[cfg(test)]
            permission_calls: None,
            details: AgentDetails::default().into(),
            mail: Default::default(),
            agent_dialogs: agent_dialogs::Inbox::default().into(),
            model_lists: Default::default(),
            programs: Default::default(),
            plan_submissions: Default::default(),
            paired_plans: Default::default(),
            details_actions: Default::default(),
            dismiss_offers: Default::default(),
            moves: Default::default(),
            configurations: Default::default(),
            ability_choices_process: None,
            ability_choices_legacy: false,
            own_bots: Default::default(),
            archives: archive::Archives::default().into(),
            archive_fleet: archive_fleet::FleetArchives::default().into(),
            commands: command_reads::Inbox::default().into(),
            detail_pages: Default::default(),
            notices: Notices::default().into(),
            notice_failures: Vec::new().into(),
            notices_reading_all: false.into(),
            genomes: Genomes::default().into(),
            rendered_avatars: Vec::new(),
            health: Health::default().into(),
            status_page: status_page::Driver::default(),
            module_names: Default::default(),
            device_removal: Default::default(),
            doctor: Default::default(),
            doctor_talk: Default::default(),
            setup: Default::default(),
            update: Default::default(),
            update_outside: Default::default(),
            stack: Default::default(),
            machine: Default::default(),
            unfinished: Default::default(),
            stack_hint: Default::default(),
            app_installed: Default::default(),
            open_installed: Default::default(),
            stack_started: None,
            runners: Runners::default().into(),
            context_moves: WindowMoves::default(),
            breakdowns: Breakdowns::default().into(),
            work_breakdowns: Breakdowns::default().into(),
            work_facts: Default::default(),
            worker_controls: Default::default(),
            #[cfg(test)]
            work_calls: None,
            #[cfg(test)]
            context_part_calls: None,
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
            refusals: Refusals::default().into(),
            chat_lists: Default::default(),
            chat_drawn: Default::default(),
            chat_arrived: Vec::new(),
            chat_told: Vec::new(),
            chat_pauses: Default::default(),
            #[cfg(test)]
            told_chats: Default::default(),
            chat_not_deleted: HashMap::new(),
            chat_words_went: Default::default(),
            chat_messages: Default::default(),
            model_names: Default::default(),
            model_name_reads: Default::default(),
            stats: Default::default(),
            stats_details: Default::default(),
            stats_reads: Default::default(),
            chat_speeds: Default::default(),
            catalog: Default::default(),
            cache_why: Default::default(),
            #[cfg(test)]
            cache_why_calls: None,
            chat_thumbs: Default::default(),
            exact_steps: ExactReads::default().into(),
            call_context: None.into(),
            shells: Default::default(),
            call_cache: Default::default(),
            call_ahead: Default::default(),
            call_link: Default::default(),
            call_words: Default::default(),
            #[cfg(test)]
            call_dialog_calls: None,
            ask_calls: AskCalls::default().into(),
            asks_read: 0.into(),
            outbox: Outbox::default().into(),
            chat_limits: Shown::default(),
            goes_again: Vec::new(),
            stops: HashMap::new().into(),
            bindings: Bindings::default().into(),
            just_lost: Default::default(),
            computer_bindings: Default::default(),
            links_opened: 0,
            computer_lists: Default::default(),
            paired_follows: Default::default(),
            hire_follows: Default::default(),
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
    /// the chat's run was old. The chat's list brings the new one by itself.
    pub(crate) fn stopped(
        &mut self,
        key: &Key,
        request: &str,
        result: Result<transcript::Stopped, StopFailed>,
    ) {
        if let Some(stop) = self.stops.get_mut(key) {
            stop.answer(request, result);
        }
    }

    /// Whether the Fonso `agent` has a chat that a runner hosts, as far as
    /// Entorhinal said. One whose runner isn't known yet may have one.
    pub(crate) fn may_be_on_a_runner(&self, agent: &str) -> bool {
        let Some(key) = self.chat_of(agent) else {
            return false;
        };
        ShownBy::of(&self.sessions, agent).runner(agent, &key.0, &key.1) != Some(None)
    }

    /// The host already named by the session watch, when it has answered.
    pub(crate) fn chat_runner(&self, agent: &str, key: &Key) -> Option<String> {
        self.runner_now(agent, key).flatten()
    }

    /// The same, with none only while the session watch hasn't answered, as
    /// over a link that was just opened. A chat that no runner hosts gives
    /// `Some(None)`.
    pub(crate) fn runner_now(&self, agent: &str, key: &Key) -> Option<Option<String>> {
        ShownBy::of(&self.sessions, agent).runner(agent, &key.0, &key.1)
    }

    /// Puts the session watch of `agent` back to before its first answer
    /// over a new link.
    #[cfg(test)]
    pub(crate) fn sessions_unanswered(&mut self, agent: &str) {
        ShownBy::quiet(&mut self.sessions).read_over(agent);
    }

    /// Whether another runner, the program that hosts a chat, has the chat of
    /// `sent` now than when it went there. None where that can't be told: the
    /// list of sessions hasn't answered now, or hadn't then.
    ///
    /// Only the runner that a message went to knows whether it has it already,
    /// so one that may have arrived goes again only on `Some(false)`.
    pub(crate) fn runner_changed(&self, sent: &outbox::Sent) -> Option<bool> {
        let sessions = ShownBy::of(&self.sessions, &sent.agent);
        let now = sessions.runner(&sent.agent, &sent.harness, &sent.session);
        let is_known = now.is_some() && sent.runner().is_some();
        let changed = now.flatten().as_deref() != sent.runner();
        (is_known || !changed).then_some(changed)
    }

    /// The session `agent` lives in, as the key its chat is read by, once
    /// it is known. For an Alfonso read from this computer, Prefrontal's
    /// fleet row says which it is. Entorhinal's list is not asked: it can
    /// hold a worker's chat with no role, newer than the head. For one read
    /// from a paired computer,
    /// that computer's Entorhinal does (`Sessions::head_of`): this
    /// computer's row may name a session left behind when it moved. Before
    /// its computer's link has first answered, it has none. A Fonso that left
    /// for a computer the app can't read keeps the chat it had here.
    pub fn chat_of(&self, agent: &str) -> Option<Key> {
        match self.away(agent) {
            Some(reach::Away::Paired | reach::Away::Waiting) => self.sessions.head_of(agent),
            None => (self.residence_chat(agent)).or_else(|| self.chat_left_here(agent)),
        }
    }

    /// The session Prefrontal's fleet row here names as the Fonso's.
    fn residence_chat(&self, agent: &str) -> Option<Key> {
        let session = self.residence(agent)?.residence.as_ref()?;
        Some((session.harness.clone(), session.session.clone()?))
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
        destination && !readers.switching && self.fonso_readable(agent, &key) == Readable::Ready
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
                let ready = self.fonso_readable(agent, &key) == Readable::Ready;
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

/// What a closed ask's whole read (`ask.get`) answered: the ask with how it
/// ended, `None` once prefrontal no longer keeps it, or why it couldn't be
/// read.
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
    pub(crate) from: reach::WritePlace,
    /// Includes the previous Park mark, which can change on another device
    /// without changing the question's revision.
    pub edition: Option<u64>,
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
    Status {
        serial: u64,
        body: Option<Vec<u8>>,
        connected: bool,
    },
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
    pub read_all: Vec<i64>,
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
    runtime: runtime::Runtime,
    out: Out,
    /// Whether this run asks for complete requests to confirm.
    readiness: approval_key::operator_local::Readiness,
    connection: connection::Driver,
    /// The connection, once Subconscious has answered.
    consumer: Arc<connection::Slot>,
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
    #[cfg(any(test, feature = "test-support"))]
    here_for_test: OnceLock<alfonso_core::wire::conn::Conn>,
    #[cfg(any(test, feature = "test-support"))]
    ask_deadline_for_test: OnceLock<std::time::Duration>,
}

#[cfg(any(test, feature = "test-support"))]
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
    pub fn stand_in_here(&self, conn: alfonso_core::wire::conn::Conn) {
        assert!(self.here_for_test.set(conn).is_ok(), "one stand-in");
    }

    pub(crate) fn ask_deadline_for_test(&self, timeout: std::time::Duration) {
        assert!(
            self.ask_deadline_for_test.set(timeout).is_ok(),
            "one deadline"
        );
    }
}

impl Data {
    pub(crate) fn apply_residences(&mut self, update: residence::Update) {
        let before = ShownBy::version(&self.residences);
        let mut said = residence::Changes::default();
        ShownBy::apply(&mut self.residences, |held| {
            said = held.apply(update);
            if said.fleet {
                crate::shown::Change::All
            } else {
                crate::shown::Change::Keys(std::mem::take(&mut said.agents))
            }
        });
        self.tell_hires_here(&said);
        for home in said.homes {
            // A paired chat follows the holder's session list instead.
            if self.away(&home.agent).is_none() {
                self.home_changed(&home.agent, home.previous.as_ref(), home.current.as_ref());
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
        self.update_health(|held| held.apply_entries(read));
    }

    pub(crate) fn apply_health_reports(
        &mut self,
        read: Result<Vec<health::SupervisorHealthReport>, String>,
    ) {
        self.update_health(|held| held.apply_reports(read));
    }

    fn update_health(&mut self, apply: impl FnOnce(&mut health::Health) -> bool) {
        Shown::apply(&mut self.health, |held| {
            let changed = apply(held);
            held.settle(crate::state::now_ms()) || changed
        });
    }

    pub(crate) fn apply_module_names(&mut self, names: ModuleNames) {
        if *self.module_names != names {
            let identity = Op::AgentFleetIdentity.module();
            if self.module_names.runs(identity) == Some(false) && names.runs(identity) == Some(true)
            {
                self.owners.service_ready();
            }
            let restarted = names.tracker_returned_since(&self.module_names);
            // While the Tracker restarts, keep the page's capabilities and figures.
            let ready = names.runs(Op::SpendReport.module()) == Some(true);
            Shown::apply(&mut self.analytics, |held| {
                let credit_changed =
                    ready && held.set_shared_credit_history(names.shared_credit_history());
                let origin_changed = ready && held.set_separates_usage(names.analytics_origin());
                let folders_changed =
                    ready && held.set_worker_folders(names.report_worker_folders());
                if restarted {
                    held.reports.tracker_restarted();
                }
                credit_changed || origin_changed || folders_changed
            });
            *self.module_names = names;
        }
        self.settings_cards_declared();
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

    /// Ask for one poll, without a daemon request or a queued data change.
    pub(crate) fn wake_for_approval_deadline(&self, wait: Duration) -> tokio::task::JoinHandle<()> {
        let wake = self.poll_waker();
        self.runtime.spawn(async move {
            tokio::time::sleep(wait).await;
            wake();
        })
    }

    /// Starts connecting to Subconscious, and following it once it answers.
    /// `waker` draws the window again whenever there is a change to take.
    pub(crate) fn start(waker: Waker, readiness: approval_key::operator_local::Readiness) -> Live {
        Self::start_with(waker, readiness, move |out, slot| {
            let machine_job = machine::jobs();
            connection::Calls::new(
                move || {
                    let out = out.clone();
                    let slot = Arc::clone(&slot);
                    let machine_job = machine_job.clone();
                    async move {
                        connect(
                            out,
                            slot,
                            connect_daemon(),
                            Platform::here(),
                            readiness,
                            machine_job,
                        )
                        .await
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
            runtime: runtime::Runtime::new(runtime),
            out,
            readiness,
            connection,
            consumer,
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
            #[cfg(any(test, feature = "test-support"))]
            here_for_test: OnceLock::new(),
            #[cfg(any(test, feature = "test-support"))]
            ask_deadline_for_test: OnceLock::new(),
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

    /// Reads how each of the asks `ended` that `key`'s chat filed did.
    fn read_endings(
        &self,
        data: &mut Data,
        key: &Key,
        reached: &reach::Reached,
        ended: Vec<String>,
    ) {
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
                    if let Ok(Some((ask, closing))) = &read {
                        let computer = guard.conn.paired_fingerprint();
                        data.ask_calls.read_from(ask, computer);
                        // A dialog can show the ask as it was while another Fonso
                        // had it. It has no read of its own for how that ended.
                        if *closing != Closing::WithFonso
                            && data.ask_calls.with_fonso(&id).is_some()
                        {
                            let read = Ok(Some((ask.clone(), closing.clone())));
                            data.closed_ask_reads.push((id.clone(), read));
                        }
                    }
                    let _ = again.send(data.ask_calls.apply_ending(&id, read, Instant::now()));
                });
                out.wake_after(wait).await;
            });
        }
    }

    /// Reads how the asks ended that the rows of `chats` name, which are drawn
    /// from their lists. An entry names its ask, so no other read is needed for
    /// one.
    pub(crate) fn read_listed_asks<'a>(
        &self,
        data: &mut Data,
        chats: impl IntoIterator<Item = (&'a Key, Vec<&'a str>)>,
    ) {
        if self.here_conn().is_none() {
            return;
        }
        let now = Instant::now();
        for (chat, asks) in chats {
            let due = asks.into_iter();
            let due: Vec<String> = due
                .filter(|ask| data.ask_calls.ending_due(ask, now))
                .map(str::to_owned)
                .collect();
            if due.is_empty() {
                continue;
            }
            let Some(reached) = self.reach_chat(data, chat) else {
                continue;
            };
            // Only the chat's own computer can say which asks have ended. An
            // unread waiting list would make every ask appear to have ended.
            if data.asks.read_on(reached.conn.paired_fingerprint()) {
                self.read_endings(data, chat, &reached, due);
            }
        }
    }

    /// Reads closed ask `id` of Alfonso `agent` whole (prefrontal's
    /// `ask.get`), into [`Data::closed_ask_reads`], from the computer the Alfonso
    /// is read from, which keeps its closed asks. False when there is no
    /// link to read it through yet, and nothing is asked.
    pub fn read_closed_ask(&self, data: &mut Data, id: &str, agent: &str) -> bool {
        let Some(reached) = self.reach(data, agent) else {
            return false;
        };
        let (guard, out, id) = (reached.clone(), self.out.clone(), id.to_string());
        self.spawn_reached(data, &reached, async move {
            let read = asks::get(&guard.conn, &id).await;
            out.change(move |data| {
                if guard.current(data) {
                    if let Ok(Some((ask, _))) = &read
                        && ask.reopening.checks_parking()
                    {
                        Shown::apply(&mut data.asks, |asks| {
                            asks.note_parking_revisions(guard.conn.paired_fingerprint())
                        });
                    }
                    if let Ok(Some((ask, _))) = &read
                        && (ask.recipient.is_some() || data.ask_is_apart(&id))
                    {
                        let computer = guard.conn.paired_fingerprint();
                        data.ask_calls.read_from(ask, computer);
                    }
                    data.closed_ask_reads.push((id, read));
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
    /// sends it again. It leaves once what is `kept` of it is on disk.
    pub(crate) fn send_ask(
        &self,
        data: &mut Data,
        id: &str,
        sent: AskSend,
        send: PhotoSend,
        kept: Option<Queued>,
    ) -> bool {
        let Some(write) = self.write_for_ask(data, id) else {
            return false;
        };
        if send.op == Op::CoreAskClarify
            && write.conn().paired_fingerprint().is_none()
            && self.consumer.asking()
        {
            return false;
        }
        if !data.begin_question_write(id) {
            return false;
        }
        let write = write.with_move_retry();
        let options = alfonso_core::wire::call_options();
        #[cfg(test)]
        let options = subc_client_rs::CallOptions {
            timeout: self
                .ask_deadline_for_test
                .get()
                .copied()
                .unwrap_or(options.timeout),
            ..options
        };
        let out = self.out.clone();
        self.runtime.spawn(async move {
            before_a_send(kept).await;
            // The send is held outside the call's own task, so a call that
            // stops short still leaves its uploads and whether it left.
            let held = Arc::new(tokio::sync::Mutex::new(send));
            let call = tokio::spawn({
                let held = held.clone();
                async move { held.lock().await.deliver_with_options(write, options).await }
            });
            let result = call.await;
            let send = held.lock().await.clone();
            let result = result.unwrap_or_else(|error| {
                let mut refused = Refused::new(format!("The send stopped: {error}"));
                refused.maybe_sent = send.call_started;
                Err(refused)
            });
            out.change(move |data| {
                data.finish_question_write(&sent.ask);
                data.ask_replies.push(AskReply { sent, send, result });
            });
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
        revision: Option<u64>,
    ) -> bool {
        let from = data.ask_place(&ask);
        let Some(write) = self.write_for_ask(data, &ask) else {
            return false;
        };
        if !data.begin_question_write(&ask) {
            return false;
        }
        let write = write.with_move_retry();
        let edition = data.asks.edition_of(&ask);
        let out = self.out.clone();
        self.runtime.spawn(async move {
            let result = alfonso_core::wire::ask_keep::send(&write, &ask, &keep, revision).await;
            out.change(move |data| {
                data.finish_question_write(&ask);
                data.keep_replies.push(KeepReply {
                    ask,
                    from,
                    edition,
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
            // It is read again after REREAD while its notes show; nothing
            // else draws a frame then.
            self.wake_in(reviews::REREAD);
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
        if origin.place.fingerprint().is_none()
            && request.is_lasting()
            && !data.signs_shared_permissions()
        {
            return false;
        }
        let Some(write) = self.write_for_ask(data, request.id()) else {
            return false;
        };
        let out = self.out.clone();
        let features = data.approval_declarations();
        self.runtime.spawn(async move {
            let sent = request.clone();
            let result = tokio::spawn(async move {
                alfonso_core::wire::consent::send_answer_classified(&write, &sent, features).await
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
        let features = data.approval_keys.settings.features();
        let out = self.out.clone();
        self.runtime.spawn(async move {
            let result =
                alfonso_core::wire::consent::recheck_answer(write.conn(), &id, features).await;
            let at = write.conn().paired_fingerprint().map(str::to_owned);
            out.change_at(move |data, now| {
                let result = if at.is_none()
                    && data.approval_keys.settings.features().revision != features.revision
                {
                    Err(no_notice_link())
                } else {
                    result
                };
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

    pub(crate) fn vault_status_epoch(&self, data: &Data) -> Option<u64> {
        let epoch = self.consumer.get()?.current_epoch();
        (epoch != 0 && data.sign_ins_transport_epoch == Some(epoch)).then_some(epoch)
    }

    /// Reads only the card, over the local connection that claimed the read.
    /// A reply over a superseding connection isn't evidence for that read.
    pub(crate) fn read_vault_status(
        &self,
        epoch: u64,
        serial: u64,
        params: serde_json::Value,
    ) -> bool {
        let Some(consumer) = self.consumer.get().cloned() else {
            return false;
        };
        let out = self.out.clone();
        self.runtime.spawn(async move {
            let body = if consumer.current_epoch() == epoch {
                let (target, identity, body) =
                    alfonso_core::wire::request(alfonso_core::wire::Op::ConsentGet, &params);
                consumer
                    .call(target, identity, body, alfonso_core::wire::call_options())
                    .await
                    .ok()
            } else {
                None
            };
            let connected = consumer.current_epoch() == epoch;
            out.change(move |data| {
                data.vault_replies.push(VaultReply::Status {
                    serial,
                    body,
                    connected,
                });
            });
        });
        true
    }

    /// Hands a fleet card's `commit`, the one the filing `key` has
    /// on its way, to this computer's vault, exactly once: never again on
    /// a busy or lost reply. The raw result lands for the ask dialog. False
    /// when there is no connection to hand it to, and nothing left.
    pub(crate) fn send_fleet_commit(
        &self,
        key: alfonso_core::fleet_secret_card::local::AttemptKey,
        commit: alfonso_core::fleet_secret_card::local::Commit,
    ) -> bool {
        let Some(consumer) = self.consumer.get().cloned() else {
            return false;
        };
        let out = self.out.clone();
        self.runtime.spawn(async move {
            let call = tokio::spawn(commit.send(|op, params, options| async move {
                let (target, identity, body) = alfonso_core::wire::request(op, &params);
                consumer.call(target, identity, body, options).await
            }));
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
    /// exactly once, after its vault grant and once that is `granted` on
    /// disk. The raw result lands for the ask dialog. False when there is no
    /// connection to hand it to; the choice then never left this app.
    pub(crate) fn send_fleet_choice(
        &self,
        data: &mut Data,
        key: alfonso_core::fleet_secret_card::local::AttemptKey,
        request: alfonso_core::wire::consent::AnswerRequest,
        granted: alfonso_core::approvals_under_way::Written,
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
                granted.await;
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
        mut params: serde_json::Value,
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
        data.approval_declarations()
            .add_recovery(write.conn(), &mut params);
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
    pub fn send_notice(
        &self,
        window: crate::state::WindowId,
        showing: u64,
        action: NoticeAction,
    ) -> Result<(), String> {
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
                Err(CallError::Module(refused)) => data.notice_failures.push((
                    window,
                    showing,
                    user_notices::action_refusal(action.op(), &refused),
                )),
                Err(error) => data.notice_failures.push((
                    window,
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
        let read = notices.reading_more();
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
            out.change(move |data| data.notices.more(read, page));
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
    /// refusal is logged, the counts stay as they were, and it goes again
    /// after a pause ([`rooms::MarkedRead`]).
    pub fn mark_read(&self, room: &str, through: u64) -> bool {
        let Some(consumer) = self.consumer.get() else {
            return false;
        };
        let (consumer, out, room) = (consumer.clone(), self.out.clone(), room.to_string());
        self.runtime.spawn(async move {
            let result = rooms::mark_room_read(&consumer, &room, through).await;
            if let Err(reason) = &result {
                alfonso_core::log_line!("rooms: marking {room} read did not go through: {reason}");
            }
            out.change(move |data| {
                data.room_marks
                    .answered(&room, through, result.is_err(), Instant::now());
                if let Ok(Some((unread, mentions))) = result {
                    data.apply_room_counts(&room, unread, mentions);
                }
            });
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
    pub(crate) fn dispatch(
        &self,
        data: &mut Data,
        id: &str,
        kept: Option<Queued>,
        clock: crate::scene_clock::Clock,
    ) {
        let Some(mut sent) = data.outbox.get(id) else {
            return;
        };
        let chat = (sent.harness.clone(), sent.session.clone());
        let readable = data.fonso_readable(&sent.agent, &chat);
        if !sent.sending_after_move() || readable == Readable::Ready {
            sent.readable = readable;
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
        self.dispatch_outgoing(data, write, sent, kept, clock, |data| &mut data.outbox);
    }

    /// Delivers an outbox message over the route its caller already checked.
    /// A quick session's outbox keeps the listed key, but the outgoing copy
    /// names the session as its computer knows it.
    pub(crate) fn dispatch_outgoing(
        &self,
        data: &mut Data,
        write: Write,
        sent: outbox::Sent,
        kept: Option<Queued>,
        clock: crate::scene_clock::Clock,
        outbox: fn(&mut Data) -> &mut Outbox,
    ) {
        let limit = data.chat_limit_for_send(write.conn());
        let (out, id) = (self.out.clone(), sent.id.clone());
        self.runtime.spawn(async move {
            // A send that stops short may still have left this computer, so
            // it is recorded as one that may have arrived.
            let (window, first) = (out.clone(), id.clone());
            let goes_again = move |new, uploads| async move {
                // The window keeps the new id, then says what to wait for.
                let (keeps, queued) = tokio::sync::oneshot::channel();
                window.change(move |data| {
                    outbox(data).goes_again_as(&first, new, uploads);
                    data.goes_again.push(keeps);
                });
                match tokio::time::timeout(BEFORE_A_SEND, queued).await {
                    Ok(Ok(queued)) => before_a_send(queued).await,
                    _ => alfonso_core::log_line!("a message goes again before its new id was kept"),
                }
            };
            let delivery = tokio::spawn(async move {
                if sent.replacing().is_some() {
                    // A retry can withdraw the original on every other device.
                    // Require both ids on disk before asking Chat Views to retry.
                    let saved = match kept {
                        Some(write) => write.saved_before_request().await,
                        None => false,
                    };
                    if !saved {
                        return sent.unsaved_replacement();
                    }
                } else {
                    before_a_send(kept).await;
                }
                outbox::deliver_with_limit(write, sent, &limit, || clock.now(), goes_again).await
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
            out.change(move |data| {
                data.publish_chat_limits();
                outbox(data).apply_delivery(&id, delivery);
            });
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
            start_anew::observe(data);
            shared_permissions::observe(data);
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
            self.tick_chat_lists(data);
            // After the lists, and after every answer to a send: both orders
            // come in which a send's reply and its message's entry arrive.
            self.settle_listed(data, files);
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
    machine_job: tokio::sync::watch::Sender<machine::Job>,
) -> Link {
    slot.check_starts().await;
    match link(dial, platform, &slot).await {
        Ok(Linked {
            opened,
            mut catalog,
            checked,
            machine,
        }) => {
            if let Some(report) = checked.unrecognised {
                alfonso_core::log_line!(
                    "Subconscious did not confirm this copy of Alfonso: {report}"
                );
            }
            let connection::Opened {
                consumer,
                mut states,
                epoch,
            } = opened;
            let consumer = Arc::new(consumer);
            let job = *machine_job.borrow();
            if machine::held(machine.status.as_ref(), job) {
                if !machine::wait(&consumer, epoch, &mut states, machine, &out, &machine_job).await
                {
                    return Link::Unavailable("The connection to CortexKit ended.".into());
                }
                catalog = consumer.catalog_list().await;
                if consumer.current_epoch() != epoch || !states.is_empty() {
                    return Link::Unavailable("The connection to CortexKit ended.".into());
                }
            }
            let catalog = match catalog {
                Ok(catalog) => catalog,
                Err(error) => {
                    return Link::Unavailable(format!(
                        "CortexKit did not list its modules: {error}."
                    ));
                }
            };
            let modules = catalog.modules.len();
            let ready = catalog.modules.iter().filter(|m| m.ready).count();
            // Watch what modules answer before any of the readers start.
            let again = connection::Again::of(&checked, platform, &slot, &consumer);
            if platform == Platform::MacOs {
                connection::watch_refusals(&consumer, &out);
            }
            // Pane reads borrow this same connection once their Alfonso is in view.
            let _ = slot.set(consumer.clone());
            out.change(machine::released);
            if checked.recognised {
                out.change(|data| data.recognised = true);
            }
            tokio::spawn(module_catalog::follow(
                consumer.clone(),
                out.clone(),
                states,
                epoch,
                catalog,
                readiness,
                again,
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
    catalog: Result<CatalogList, CallError>,
    checked: connection::Checked,
    machine: machine::Initial,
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
    let (catalog, machine) = tokio::join!(opened.consumer.catalog_list(), async {
        if checked.recognised {
            machine::initial(&opened.consumer, opened.epoch).await
        } else {
            machine::Initial::default()
        }
    });
    if checked.answered {
        opened.still_the_same(&catalog)?;
    }
    Ok(Linked {
        opened,
        catalog,
        checked,
        machine,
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
            if !to.change(move |data| data.apply_health_reports(read)) {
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
