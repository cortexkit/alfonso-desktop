//! What the Catalog shows beside an installed program on this computer: the
//! sandbox saved for it, how it stands or why it didn't start, and the
//! dialog that changes its sandbox. Its removal is in [`removal`], and the
//! acceptance of one whose program changed in [`change`]; both keep what they
//! hold in [`Sides`], too.
//!
//! The sandbox, its folders and the status come from the adapter's own row
//! for the server ([`crate::wire::mcp_adapter`]), found by the server's slug,
//! never by its name. Without a readable row the side says so. It never
//! falls back on what a form, the settings or an earlier list said.
//!
//! Changing the sandbox edits two members of the server's settings entry,
//! `access` and `folders`, and leaves every other one as it is. One press
//! authorises one `config.plan` of exactly those edits, and one
//! `config.apply` of that plan if it makes the reviewed entry and nothing
//! else. No plan is made before the press. Nothing is sent again by itself,
//! and finding out what became of a change only ever reads.
//!
//! [`Sides`] holds all of it for this computer: the reads, the one dialog
//! that may be open, and the presses whose requests are still out. A closed
//! dialog leaves its press there until the request ends, so no other opening
//! changes the same server meanwhile. It is kept in memory only: after a
//! restart the app says nothing of a change it made before.
//!
//! # Joining it to the window
//!
//! - While a local server is in sight, [`Sides::ask_list`] and
//!   [`Sides::ask_settings`] are each sent once, and again after each event
//!   of the adapter's watch and of the settings' watch, and on Try again.
//! - [`Sides::out_of_sight`] is called when no window shows a local server
//!   and no dialog is open any more.
//! - [`Sides::link_changed`] is called when the daemon link changes or goes,
//!   before any read is sent on the new link. Both reads are then sent
//!   again.
//! - Every [`Request`] returned is sent once, in order, and its answer goes
//!   to the function the request names, a lost one included.
//! - The dialog closes when [`Sides::progress`] is [`Progress::Saved`].

use std::collections::{BTreeMap, BTreeSet};

use occipital_registry::canon::canonicalize;
use serde_json::{Map, Value, json};
use subc_client_rs::CallError;

use super::advanced::Limits;
use super::choices::{self, Offered, Sandbox};
use super::container::Container;
use super::entry::{self, Entry};
use super::{Asked, Latest, Reading, form};
use crate::gate::Operation;
use crate::panes::connections::tools::shared::{CHECKING_TOOLS, Stamp, View as ToolView};
use crate::panes::settings::safety::{self, Answer, Planned, plan_asks};
use crate::panes::settings::words;
use crate::wire::Request as Call;
use crate::wire::connections::{Connection, Overview, tools};
use crate::wire::mcp_adapter::{Access, List, MODULE_ID, Row, Status};
use crate::wire::settings::{
    ChangedField, DraftKey, Edit, EditAction, Level, PlanView, Show, refusal_sentence,
};

pub mod change;
pub mod removal;

/// The heading over the sandbox.
pub const HEADING: &str = "Sandbox on this computer";
/// The button that opens the sandbox page.
pub const CHANGE: &str = "Change sandbox\u{2026}";
/// The same button beside a server that didn't start.
pub const REVIEW: &str = "Review sandbox\u{2026}";
/// The button that asks a server that didn't start for its tools again.
pub const RETRY: &str = "Retry";
/// The titles of the dialog's two pages, and the button that applies.
pub const CHOOSE_TITLE: &str = "Server sandbox";
pub const REVIEW_TITLE: &str = "Review sandbox changes";
pub const APPLY: &str = "Apply and restart";

/// While the adapter or the settings haven't answered yet.
pub const READING: &str = "Reading\u{2026}";
/// Said in the sandbox's place when the adapter's row can't be read.
pub const UNREAD: &str = "Couldn\u{2019}t read this server\u{2019}s sandbox.";
/// Why the sandbox can't be changed while the settings hold another one than
/// the adapter runs the server in.
pub const NOT_LOADED: &str = "This server hasn\u{2019}t loaded its latest sandbox yet.";
/// When the settings no longer hold the server that is installed.
pub const MISSING: &str = "Its entry is missing in this computer\u{2019}s MCP server settings.";
/// While a change to the adapter's settings waits for the person's approval.
pub const PENDING: &str = "A change to the local servers\u{2019} settings is waiting for approval.";
/// Why the sandbox can't be changed while the server's entry can't be read.
pub const SETTINGS_UNREAD: &str = "Couldn\u{2019}t read this server\u{2019}s settings.";
/// While Service Connections holds the server's tools after its program
/// changed.
pub const TOOLS_WAIT: &str =
    "This server\u{2019}s tools wait for your review because its settings changed.";
/// The same while the changed program's own list of tools can't be read, so
/// that there is nothing to review yet.
pub const TOOLS_UNREAD: &str =
    "This server\u{2019}s settings changed, and its tools can\u{2019}t be read yet.";
/// A failed start for any reason without words of its own.
pub const DIDNT_START: &str = "The server didn\u{2019}t start.";
/// A saved key the server needs and couldn't read, when nothing names it.
pub const KEY_UNREAD: &str = "This server couldn\u{2019}t read a saved key.";
/// A press that ended with the sandbox as it was, without the person or the
/// settings having refused it.
pub const NOT_CHANGED: &str = "The sandbox wasn\u{2019}t changed. You can try again.";
/// While the app finds out what became of a change whose answer was lost.
pub const CHECKING: &str = "Checking whether the sandbox was changed\u{2026}";
/// When it couldn't find out. Check again reads once more.
pub const CANT_TELL: &str = "Couldn\u{2019}t tell whether the sandbox was changed.";
/// Why the change waits while Settings changes this computer's safety level:
/// the two never change settings at the same time.
pub const LEVEL_CHANGING: &str = "The safety level is being changed. Apply and restart waits.";
/// The button that leads from [`TOOLS_WAIT`] to the review of those tools.
pub const REVIEW_TOOLS: &str = "Review tools\u{2026}";
/// The button beside [`CANT_TELL`], and beside [`PENDING`] in the dialog.
pub const CHECK_AGAIN: &str = "Check again";

/// The input gate's kind of the press: planning the edits and applying that
/// plan.
pub const CHANGE_KIND: &str = "config.plan";

/// The overview's codes for a failed start that are shown before the
/// adapter's own.
const SERVER_CHANGED: &str = "server_changed";
/// The overview's code for a server the settings no longer hold.
const NOT_CONFIGURED: &str = "server_not_configured";
const CREDENTIAL_UNAVAILABLE: &str = "credential_unavailable";
/// The adapter's reason for the second of them.
const CREDENTIAL_RESOLUTION: &str = "credential_resolution";

/// How a server stands, unless it didn't start ([`failure`]). A state this
/// app doesn't know says nothing.
fn status_line(state: &str, awaiting_tools: bool) -> Option<&'static str> {
    match state {
        "disabled" => Some("Off"),
        "ready" if awaiting_tools => Some(CHECKING_TOOLS),
        "ready" => Some("Starts when a Fonso uses it"),
        "starting" => Some("Starting\u{2026}"),
        "running" => Some("Running"),
        _ => None,
    }
}

/// Why a server didn't start, when that is how it stands. A reason this app
/// doesn't know, or none, gets the general sentence.
fn failure(status: &Status) -> Option<&'static str> {
    if !matches!(status.state.as_str(), "failed" | "refused") {
        return None;
    }
    Some(match status.reason.as_deref() {
        Some("cwd_outside_folders") => form::DIDNT_START_OUTSIDE,
        Some("launcher_missing") => choices::unavailable(status.reason.as_deref()),
        Some("access_unavailable" | "sandbox_failed") => {
            "This computer can\u{2019}t use this server\u{2019}s sandbox right now, so the server didn\u{2019}t start."
        }
        Some("exec") => "The program wasn\u{2019}t found, or this computer can\u{2019}t run it.",
        Some("initialize_timeout") => "The program started but didn\u{2019}t answer in time.",
        Some(CREDENTIAL_RESOLUTION) => KEY_UNREAD,
        Some("early_exit") => "The program stopped right after it started.",
        _ => DIDNT_START,
    })
}

/// Retry: the read of the server's tool list, sent once more. Asking for its
/// tools is what makes the adapter try to start the server again.
pub fn retry(row: &Connection) -> Call {
    tools::list(&row.connection_id)
}

/// A sandbox and its folders, as the settings, the adapter or the person's
/// pick has them. Without a sandbox the folders say nothing, so there are
/// none.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Scope<'a> {
    access: Access,
    folders: &'a [String],
}

impl<'a> Scope<'a> {
    fn new(access: Access, folders: &'a [String]) -> Self {
        Self {
            access,
            folders: if access.limited() { folders } else { &[] },
        }
    }

    /// Whether both are the same sandbox with the same folders, in whatever
    /// order and spelling.
    fn same(self, other: Self) -> bool {
        fn all_in(folders: &[String], of: &[String]) -> bool {
            folders.iter().all(|folder| {
                of.iter()
                    .any(|held| held == folder || entry::same_folder(held, folder))
            })
        }
        self.access == other.access
            && all_in(self.folders, other.folders)
            && all_in(other.folders, self.folders)
    }

    /// Whether this sandbox allows nothing that `old` didn't.
    fn within(self, old: Self) -> bool {
        if old.access == Access::Full {
            return true;
        }
        self.access.limited()
            && (self.access != Access::FoldersInternet || old.access == Access::FoldersInternet)
            && self
                .folders
                .iter()
                .all(|folder| old.folders.iter().any(|held| entry::inside(folder, held)))
    }

    /// Whether the program could start in `cwd`. The adapter refuses to
    /// start a program whose working folder isn't in a limited sandbox's
    /// folders, one without any folder included.
    fn holds(self, cwd: Option<&str>) -> bool {
        !self.access.limited()
            || cwd.is_none_or(|cwd| self.folders.iter().any(|held| entry::inside(cwd, held)))
    }
}

/// What a change of the sandbox comes to, which decides the review's words.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    /// The new sandbox allows nothing the old one didn't.
    Narrow,
    /// It allows something the old one didn't, whatever else it takes away.
    Change,
}

/// Why something the side needs of a server can't be told.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Gap {
    /// Its read hasn't answered yet.
    Reading,
    /// The read failed, or its answer can't be used.
    Unread,
    /// The settings hold no entry for the server.
    Missing,
}

/// One server's entry in one settings read.
#[derive(Clone, Debug, PartialEq)]
struct Saved {
    /// The entry in the person's own settings, which the change edits.
    own: Map<String, Value>,
    /// The entry in effect.
    effective: Map<String, Value>,
    access: Access,
    /// The entry's folders, also while it has no sandbox to use them.
    folders: Vec<String>,
    cwd: Option<String>,
    /// The program and its arguments on one line.
    program: String,
}

impl Saved {
    /// Reads the entry, or none when it holds something this app can't show
    /// on the pages: a change must never drop what the person wasn't shown.
    fn read(own: &Map<String, Value>, effective: &Map<String, Value>) -> Option<Self> {
        let (access, folders) = sandbox_of(own)?;
        let (in_effect, folders_in_effect) = sandbox_of(effective)?;
        let scope = Scope::new(access, &folders);
        if !scope.same(Scope::new(in_effect, &folders_in_effect))
            || !scope.folders.iter().all(|folder| entry::folder_ok(folder))
        {
            return None;
        }
        let program = Entry {
            command: own.get("command")?.as_str()?.to_owned(),
            args: texts(own.get("args"))?,
            env: BTreeMap::new(),
            access,
            folders: Vec::new(),
            cwd: None,
            limits: Limits::default(),
        }
        .program_line();
        let cwd = match own.get("cwd") {
            None => None,
            Some(cwd) => Some(cwd.as_str()?.to_owned()),
        };
        Some(Self {
            own: own.clone(),
            effective: effective.clone(),
            access,
            folders,
            cwd,
            program,
        })
    }

    fn scope(&self) -> Scope<'_> {
        Scope::new(self.access, &self.folders)
    }

    /// What its command comes to when the program is Docker or Podman.
    fn container(&self) -> Option<Container> {
        let args = texts(self.own.get("args"))?;
        Container::of(self.own.get("command")?.as_str()?, &args)
    }
}

/// The sandbox a settings entry names, with its folders. An entry that names
/// none runs without one, as the adapter reads it. None when the entry names
/// a sandbox this app doesn't know, or folders that aren't a list of text.
fn sandbox_of(entry: &Map<String, Value>) -> Option<(Access, Vec<String>)> {
    let access = match entry.get("access") {
        None => Access::Full,
        Some(word) => Access::of(word.as_str()?)?,
    };
    Some((access, texts(entry.get("folders"))?))
}

/// A list of text, empty when it is left out, or none when it is anything
/// else.
fn texts(value: Option<&Value>) -> Option<Vec<String>> {
    let Some(value) = value else {
        return Some(Vec::new());
    };
    value
        .as_array()?
        .iter()
        .map(|text| text.as_str().map(str::to_owned))
        .collect()
}

/// The adapter's settings as one read answered them.
#[derive(Clone, Debug, PartialEq)]
struct Settings {
    generation: u64,
    /// Whether settings changes need the person's approval here.
    approval: bool,
    /// Whether a change made outside this app waits for that approval.
    pending: bool,
    own: Map<String, Value>,
    effective: Map<String, Value>,
}

impl Settings {
    /// Reads `show`, or none when it isn't the adapter's own settings for
    /// this person or its servers can't be read.
    fn read(show: &Show) -> Option<Self> {
        fn servers(document: Option<&Value>) -> Option<Map<String, Value>> {
            match document.and_then(|document| document.get("servers")) {
                None => Some(Map::new()),
                Some(servers) => servers.as_object().cloned(),
            }
        }
        if show.module_id != MODULE_ID || show.project_id.is_some() || show.through.is_some() {
            return None;
        }
        Some(Self {
            generation: show.base_generation,
            approval: show.stamped,
            pending: show.pending_plan.is_some(),
            own: servers(Level::User.document(show))?,
            effective: servers(Some(&show.effective))?,
        })
    }

    /// The entries of the server `server`: the person's own and the one in
    /// effect.
    fn entries(&self, server: &str) -> [Option<&Map<String, Value>>; 2] {
        [&self.own, &self.effective].map(|servers| servers.get(server).and_then(Value::as_object))
    }

    fn server(&self, server: &str) -> Result<Saved, Gap> {
        if !self.own.contains_key(server) && !self.effective.contains_key(server) {
            return Err(Gap::Missing);
        }
        match self.entries(server) {
            [Some(own), Some(effective)] => Saved::read(own, effective).ok_or(Gap::Unread),
            _ => Err(Gap::Unread),
        }
    }
}

/// What the side shows in the sandbox's place.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Shown<'a> {
    /// The adapter hasn't answered yet.
    Reading,
    /// It has no readable row for this server ([`UNREAD`]). Try again reads
    /// its list once more.
    Unread,
    /// The settings no longer hold the server, and the adapter has none.
    Missing,
    Current(Current<'a>),
}

/// The sandbox the adapter has for a server. Its other words are those of
/// [`choices::can_read`] and [`choices::can_write`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Current<'a> {
    pub access: Access,
    /// What it is called ([`choices::title_for`]).
    pub title: &'static str,
    pub folders: &'a [String],
    pub working_folder: Option<&'a str>,
    /// Whether the server runs in it. False for one the adapter refuses to
    /// start, whose sandbox is only what the settings ask for.
    pub in_force: bool,
    /// The warning beside a program that runs without a sandbox, or that its
    /// container keeps the server apart.
    pub notice: Option<&'static str>,
}

/// One reason a server didn't start.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Problem {
    pub words: String,
    /// Whether it leads to the review of the server's tools, which wait for
    /// the person. Nothing is approved on the way there.
    pub review_tools: bool,
}

/// What the side says under the sandbox.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Note {
    /// The settings no longer hold the server ([`MISSING`]).
    Missing,
    /// The settings hold another sandbox than the adapter has.
    NotLoaded,
    /// A change made outside this app waits for approval.
    Pending,
    /// The server's settings can't be read. Try again reads them once more.
    SettingsUnread,
}

impl Note {
    pub fn words(self) -> &'static str {
        match self {
            Self::Missing => MISSING,
            Self::NotLoaded => NOT_LOADED,
            Self::Pending => PENDING,
            Self::SettingsUnread => SETTINGS_UNREAD,
        }
    }
}

/// The button that opens the sandbox page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Button {
    pub label: &'static str,
    pub enabled: bool,
}

/// What the Catalog's side shows of one local server.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Side<'a> {
    pub sandbox: Shown<'a>,
    /// How the server stands. None when it didn't start, which
    /// [`Side::problems`] says, and for a state this app doesn't know.
    pub status: Option<&'static str>,
    /// Why it didn't start, in the order they are shown.
    pub problems: Vec<Problem>,
    pub notes: Vec<Note>,
    /// None on a computer without any sandbox, where there is nothing to
    /// change.
    pub change: Option<Button>,
    /// Whether Retry stands beside it ([`retry`]).
    pub retry: bool,
    /// The program changed and waits to be accepted: what changed, in place
    /// of the sentence that the tools wait.
    pub card: Option<change::Card>,
    /// The change was accepted, and its tools are read
    /// ([`change::READING_TOOLS`]).
    pub accepted: bool,
    /// The last press found the program accepted already
    /// ([`change::UNCHANGED`]).
    pub unchanged: bool,
}

/// Why the change can't be applied now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Blocked {
    /// No dialog is open, or a read it needs hasn't answered yet.
    Reading,
    /// The server's settings can't be read, or no longer hold it.
    SettingsUnread,
    /// The adapter has no readable row for the server.
    SandboxUnread,
    /// The settings hold another sandbox than the adapter has.
    NotLoaded,
    /// The server's working folder is in none of the selected folders.
    WorkingFolderOutside,
    /// The sandboxes this computer offers couldn't be read.
    SandboxesUnchecked,
    /// This computer doesn't offer the picked sandbox now, for the reason
    /// these words give.
    SandboxUnavailable(&'static str),
    /// The pick is what the server already has.
    Unchanged,
    /// A change of this server is on its way, from this opening or another.
    Busy,
    /// Settings is changing this computer's safety level. The window says so,
    /// since [`Sides`] knows only its own presses.
    LevelChanging,
    /// There is no daemon link to send it on.
    NoLink,
}

impl Blocked {
    /// What the page says of it. The button just waits for the rest.
    pub fn words(self) -> Option<&'static str> {
        match self {
            Self::Reading | Self::Unchanged | Self::Busy | Self::NoLink => None,
            Self::SettingsUnread => Some(SETTINGS_UNREAD),
            Self::SandboxUnread => Some(UNREAD),
            Self::NotLoaded => Some(NOT_LOADED),
            Self::WorkingFolderOutside => Some(form::OUTSIDE),
            Self::SandboxesUnchecked => Some(choices::UNCHECKED),
            Self::SandboxUnavailable(words) => Some(words),
            Self::LevelChanging => Some(LEVEL_CHANGING),
        }
    }
}

/// The change as the review shows it.
#[derive(Clone, Debug, PartialEq)]
pub struct Review {
    server: String,
    /// The settings read the entry is from.
    generation: u64,
    saved: Saved,
    /// Whether settings changes need the person's approval here.
    approval: bool,
    direction: Direction,
    proposed: Access,
    folders: Vec<String>,
    /// The edits, and the entries they come to.
    edits: Vec<Edit>,
    own_after: Map<String, Value>,
    effective_after: Map<String, Value>,
}

impl Review {
    pub fn direction(&self) -> Direction {
        self.direction
    }

    /// The program and its arguments on one line.
    pub fn program(&self) -> &str {
        &self.saved.program
    }

    /// The folder the program starts in, which this dialog can't change.
    pub fn working_folder(&self) -> Option<&str> {
        self.saved.cwd.as_deref()
    }

    pub fn current(&self) -> Access {
        self.saved.access
    }

    /// What its command comes to when the program is Docker or Podman.
    pub fn container(&self) -> Option<Container> {
        self.saved.container()
    }

    pub fn proposed(&self) -> Access {
        self.proposed
    }

    /// The folders of the proposed sandbox, none without one.
    pub fn folders(&self) -> &[String] {
        &self.folders
    }

    /// The review's last line: what pressing does, on the computer named
    /// `computer`. It says this computer will ask only for a change that
    /// allows more, and only where changes need approval. Of one that allows
    /// less nobody knows before the plan is made, so it promises nothing.
    pub fn note(&self, computer: &str) -> String {
        let old = self.saved.scope();
        let new = Scope::new(self.proposed, &self.folders);
        // Only the internet differs.
        let internet = old.access.limited()
            && new.access.limited()
            && old.access != new.access
            && Scope::new(old.access, new.folders).same(old);
        match self.direction {
            Direction::Narrow if internet => {
                format!("This turns off internet access and restarts the server on {computer}.")
            }
            Direction::Narrow => format!(
                "This limits what the program can do and restarts the server on {computer}."
            ),
            Direction::Change => {
                let restart = if internet {
                    "restart with internet access on"
                } else if new.access.limited() {
                    "restart with the new sandbox"
                } else if self.container().is_some_and(Container::apart) {
                    // The review calls this one isolated, so it isn't
                    // "without a sandbox" here.
                    "restart"
                } else {
                    "restart without a sandbox"
                };
                if self.approval {
                    format!(
                        "This computer asks you to verify it\u{2019}s you. The server will then {restart}."
                    )
                } else {
                    format!("The server will {restart}.")
                }
            }
        }
    }

    fn path(&self) -> String {
        entry::path(&self.server)
    }

    /// What one press authorises: exactly these edits, to exactly this entry
    /// in this generation of the settings.
    fn operation(&self) -> Operation {
        let entry = Value::Object(self.saved.own.clone());
        let mut choice = String::new();
        super::super::field(&mut choice, &self.generation.to_string());
        super::super::field(&mut choice, &canonical(&entry));
        for edit in &self.edits {
            super::super::field(&mut choice, &edit.path);
            match &edit.action {
                EditAction::Set(value) => {
                    super::super::field(&mut choice, "set");
                    super::super::field(&mut choice, &canonical(value));
                }
                EditAction::Remove => super::super::field(&mut choice, "remove"),
            }
        }
        Operation {
            kind: CHANGE_KIND,
            target: format!("{MODULE_ID}{}", self.path()),
            choice,
        }
    }

    /// Whether `plan` may be applied: nothing in it is refused, and its
    /// changes, all to this server's entry in the person's own settings,
    /// together make exactly the reviewed entry. A change it doesn't show
    /// whole, or one that can't be placed, fails it. So does a plan that
    /// calls a change that allows more a mere tightening, since this
    /// computer would then apply it without asking.
    fn admits(&self, plan: &PlanView) -> bool {
        if !plan.can_apply()
            || plan.nothing_to_approve
            || !plan.waiting_modules.is_empty()
            || (self.direction == Direction::Change && !plan.unstamped && plan.tightening_only)
        {
            return false;
        }
        let mut made = self.saved.effective.clone();
        let mut seen = BTreeSet::new();
        plan.fields.iter().all(|field| {
            field.module_id == MODULE_ID
                && field.project_id.is_none()
                && seen.insert(field.path.as_str())
                && self.take(&mut made, field)
        }) && says_same(&made, &self.effective_after)
    }

    /// Makes one of a plan's changes to `made`. False for one that isn't to
    /// this entry or to a whole member of it, that hides a value, or that
    /// starts from another value than the reviewed entry has.
    fn take(&self, made: &mut Map<String, Value>, field: &ChangedField) -> bool {
        let before = &self.saved.effective;
        let (Some(old), Some(new)) = (&field.old, &field.new) else {
            return false;
        };
        let Some(member) = field.path.strip_prefix(&self.path()) else {
            return false;
        };
        if member.is_empty() {
            let (Some(old), Some(new)) = (old.as_object(), new.as_object()) else {
                return false;
            };
            made.clone_from(new);
            return says_same(old, before);
        }
        let Some(member) = member
            .strip_prefix('/')
            .filter(|member| !member.is_empty() && !member.contains(['/', '~']))
        else {
            return false;
        };
        // A member an entry leaves out reads as null, or as what it means
        // when it is left out.
        let starts_there = match before.get(member) {
            Some(held) => held == old,
            None => {
                old.is_null()
                    || match member {
                        "access" => *old == json!(Access::Full.word()),
                        "folders" => *old == json!([]),
                        _ => false,
                    }
            }
        };
        if new.is_null() {
            made.remove(member);
        } else {
            made.insert(member.to_owned(), new.clone());
        }
        starts_there
    }

    /// Whether `settings` hold the entry this change makes, both as the
    /// person's own and in effect.
    fn made_in(&self, settings: &Settings) -> bool {
        self.held(settings, &self.own_after, &self.effective_after)
    }

    /// Whether they still hold the entry it was made to change.
    fn unmade_in(&self, settings: &Settings) -> bool {
        self.held(settings, &self.saved.own, &self.saved.effective)
    }

    fn held(
        &self,
        settings: &Settings,
        own: &Map<String, Value>,
        effective: &Map<String, Value>,
    ) -> bool {
        matches!(settings.entries(&self.server), [Some(held), Some(in_effect)]
            if held == own && says_same(in_effect, effective))
    }
}

/// Whether two entries in effect say the same. The settings in effect may
/// write out an empty list of folders where the person's own have none.
fn says_same(one: &Map<String, Value>, other: &Map<String, Value>) -> bool {
    fn said(entry: &Map<String, Value>) -> impl Iterator<Item = (&String, &Value)> {
        entry
            .iter()
            .filter(|(member, value)| *member != "folders" || **value != json!([]))
    }
    said(one).count() == said(other).count()
        && said(one).all(|(member, value)| other.get(member) == Some(value))
}

/// `value` as text that doesn't depend on the order its members came in.
fn canonical(value: &Value) -> String {
    let text = value.to_string();
    canonicalize(text.as_bytes())
        .ok()
        .and_then(|bytes| String::from_utf8(bytes).ok())
        .unwrap_or(text)
}

/// The edits that give the entry `saved` of `server` the sandbox `to`.
fn edits(server: &str, saved: &Saved, to: Scope<'_>) -> Vec<Edit> {
    let own = DraftKey::new(MODULE_ID, Level::User);
    let path = entry::path(server);
    let mut edits = Vec::new();
    if to.access != saved.access {
        edits.push(own.edit(
            format!("{path}/access"),
            EditAction::Set(json!(to.access.word())),
        ));
    }
    let folders = format!("{path}/folders");
    if !to.folders.is_empty() {
        edits.push(own.edit(folders, EditAction::Set(json!(to.folders))));
    } else if saved.own.contains_key("folders") {
        edits.push(own.edit(folders, EditAction::Remove));
    }
    edits
}

/// `entry` once `edits` are made to it.
fn edited(entry: &Map<String, Value>, edits: &[Edit]) -> Map<String, Value> {
    let mut entry = entry.clone();
    for edit in edits {
        let member = edit.path.rsplit('/').next().unwrap_or_default();
        match &edit.action {
            EditAction::Set(value) => {
                entry.insert(member.to_owned(), value.clone());
            }
            EditAction::Remove => {
                entry.remove(member);
            }
        }
    }
    entry
}

/// One press's approval of a change: the opening and the daemon link it was
/// made in, and the change exactly as reviewed.
#[derive(Clone, Debug, PartialEq)]
pub struct Approval {
    opening: u64,
    link: u64,
    /// What the input gate is asked for.
    pub operation: Operation,
    review: Review,
}

/// What the app sends. Each is sent once.
#[derive(Clone, Debug, PartialEq)]
pub enum Request {
    /// The adapter's whole settings for this person. The answer goes to
    /// [`Sides::settings_answered`].
    ReadSettings(Asked),
    /// `config.plan` of these edits. The answer goes to [`Sides::planned`].
    Plan {
        press: u64,
        bases: BTreeMap<String, u64>,
        edits: Vec<Edit>,
    },
    /// `config.apply` of that plan. The answer goes to [`Sides::applied`].
    Apply { press: u64, digest: String },
    /// `config.plan_discard` of a plan that won't be applied.
    Discard(String),
    /// `config.plan_get`: whether the plan still waits. The answer goes to
    /// [`Sides::plan_found`].
    FindPlan { check: u64, digest: String },
    /// The settings read that says what became of a change whose answer was
    /// lost, or that finds the entry of a removed server. The answer goes to
    /// [`Sides::removal_settled`], and to [`Sides::settled`] when it was for
    /// no removal.
    Settle { check: u64 },
    /// `plugin_access.list` of one Fonso, for the question whether to remove a
    /// server. The answer goes to [`Sides::uses_answered`].
    ReadUses { question: u64, agent: String },
    /// `connections.remove_mcp`. The answer goes to [`Sides::removed`].
    Remove { press: u64, connection: String },
    /// `connections.accept_mcp_change`. The answer goes to
    /// [`Sides::acceptance_answered`].
    Accept {
        press: u64,
        connection: String,
        digest: String,
    },
    /// `policies.list` of one connection. The answer goes to
    /// [`Sides::rules_answered`].
    ReadRules { number: u64, connection: String },
    /// One read of the overview. That it went goes to
    /// [`Sides::overview_sent`], and its answer, like every other overview's,
    /// to [`Sides::overview_answered`].
    ReadOverview(u64),
}

/// What `config.plan_get` says of the app's own plan.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Found {
    /// It still waits, so it isn't applied.
    Waits,
    /// It was applied, discarded or replaced: only the settings tell which.
    Gone,
    /// The read failed.
    Failed,
}

/// What the reply to [`Request::FindPlan`] says.
pub fn found(reply: Result<(), &CallError>) -> Found {
    match reply {
        Ok(()) => Found::Waits,
        Err(CallError::Module(refusal))
            if matches!(refusal.code.as_str(), "unknown_plan" | "plan_unknown") =>
        {
            Found::Gone
        }
        Err(_) => Found::Failed,
    }
}

/// What the dialog says once a press ended without the sandbox changed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Said {
    /// The person didn't confirm on this computer.
    Declined,
    /// The settings changed since the review.
    SettingsChanged,
    /// The plan makes something other than the reviewed change.
    Mismatch,
    /// Part of the change was refused.
    PlanRefused,
    /// Subconscious refused, in words for the person.
    Refused(String),
    /// The answer was lost and nothing changed.
    NotChanged,
}

impl Said {
    pub fn words(&self) -> String {
        match self {
            Self::Declined => safety::DECLINED.into(),
            Self::SettingsChanged => words::PLAN_BASE_CHANGED.into(),
            Self::Mismatch => words::PLAN_MISMATCH.into(),
            Self::PlanRefused => refusal_sentence("plan_refused")
                .unwrap_or(NOT_CHANGED)
                .into(),
            Self::Refused(why) => why.clone(),
            Self::NotChanged => NOT_CHANGED.into(),
        }
    }
}

/// How far the press of the open dialog is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Progress {
    /// Nothing is on its way.
    Idle,
    /// The change is being planned or applied. `asks` is whether this
    /// computer asks the person to confirm it now, which only its plan
    /// tells.
    Applying { asks: bool },
    /// Finding out what became of it.
    Checking,
    /// The answer was lost or the daemon link changed, and the plan still
    /// waits for approval.
    /// Check again asks once more.
    Waiting,
    /// It couldn't be found out. Check again reads once more.
    Unknown,
    /// The settings hold the change: the dialog closes.
    Saved,
}

impl Progress {
    /// What the dialog says meanwhile.
    pub fn words(self) -> Option<&'static str> {
        match self {
            Self::Idle | Self::Saved => None,
            Self::Applying { asks: true } => Some(safety::waiting()),
            Self::Applying { asks: false } => Some(crate::panes::settings::words::APPLYING),
            Self::Checking => Some(CHECKING),
            Self::Waiting => Some(PENDING),
            Self::Unknown => Some(CANT_TELL),
        }
    }
}

/// What to read to find out what became of a change.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Check {
    /// Whether the plan still waits, after its answer was lost or the daemon
    /// link changed.
    Plan,
    /// What the settings hold.
    Settings,
}

#[derive(Clone, Debug, PartialEq)]
enum Step {
    Idle,
    Planning,
    Applying {
        digest: String,
        asks: bool,
    },
    Checking {
        digest: String,
        check: Check,
        /// The read's number, none until there is a link to send it on.
        sent: Option<u64>,
    },
    Waiting {
        digest: String,
    },
    Unknown {
        digest: String,
        check: Check,
    },
    Saved,
}

/// The open dialog.
#[derive(Clone, Debug, PartialEq)]
struct Dialog {
    opening: u64,
    server: String,
    /// The pick and its folders, none until the settings read this opening
    /// sent has answered with an entry it can show.
    sandbox: Option<Sandbox>,
    step: Step,
    /// The change of the last press, to judge its answers by.
    pressed: Option<Review>,
    said: Option<Said>,
}

impl Dialog {
    fn end(&mut self, said: Option<Said>) {
        self.step = Step::Idle;
        self.said = said;
    }
}

/// A press with a request out, whether or not its dialog is still open.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Out {
    press: u64,
    opening: u64,
    server: String,
    /// The plan being applied, none while it is being made.
    applying: Option<String>,
    /// Sent on a daemon link that has changed since. It keeps the server
    /// until its call ends, and its answer counts for nothing.
    retired: bool,
}

/// What the Catalog knows of the local servers on this computer beside the
/// overview, and the change of a sandbox under way.
#[derive(Debug, Default)]
pub struct Sides {
    link: Option<u64>,
    list: Latest<List>,
    /// The sandboxes this computer offers, from the same reads as `list`.
    offered: Offered,
    offered_asked: Option<Asked>,
    settings: Latest<Settings>,
    /// The last number given to an opening, a press or a check.
    last: u64,
    dialog: Option<Dialog>,
    out: Vec<Out>,
    /// The removals asked for and what became of them, by connection.
    removals: BTreeMap<String, removal::Removal>,
    /// The acceptances of a changed program, by connection.
    accepts: BTreeMap<String, change::Accepting>,
    /// What the rules of a server that waits to be accepted say, by
    /// connection.
    rules: BTreeMap<String, change::Rules>,
}

impl Sides {
    fn number(&mut self) -> u64 {
        self.last += 1;
        self.last
    }

    // The reads.

    /// A read of the adapter's list is being sent.
    pub fn ask_list(&mut self) -> Asked {
        self.offered_asked = Some(self.offered.ask());
        self.list.ask()
    }

    /// The list read as `asked` answered, or failed (none). True when
    /// anything shown changed.
    pub fn list_answered(&mut self, asked: Asked, list: Option<&List>) -> bool {
        if self.list.asked != Some(asked) {
            return false;
        }
        let offered = self
            .offered_asked
            .take()
            .is_some_and(|asked| self.offered.answered(asked, list));
        self.list.answer(asked, list.cloned()) || offered
    }

    /// A read of the adapter's settings is being sent: its whole effective
    /// settings for this person, in no project.
    pub fn ask_settings(&mut self) -> Asked {
        self.settings.ask()
    }

    /// The settings read as `asked` answered, or failed (none). The first
    /// readable answer after the dialog opened fills its page. No later one
    /// changes the pick. True when anything shown changed.
    pub fn settings_answered(&mut self, asked: Asked, show: Option<&Show>) -> bool {
        // An answer to a read sent before the dialog opened is an older
        // one's by now, because opening it sends one.
        if self.settings.asked != Some(asked) {
            return false;
        }
        let changed = self.settings.answer(asked, show.and_then(Settings::read));
        self.fill() || changed
    }

    fn fill(&mut self) -> bool {
        let Some(server) = self
            .dialog
            .as_ref()
            .filter(|dialog| dialog.sandbox.is_none())
            .map(|dialog| dialog.server.clone())
        else {
            return false;
        };
        let Ok(saved) = self.saved(&server) else {
            return false;
        };
        let mut sandbox = Sandbox::default();
        sandbox.start_with(Some(saved.access));
        for folder in &saved.folders {
            sandbox.add_folder(folder);
        }
        if let Some(dialog) = &mut self.dialog {
            dialog.sandbox = Some(sandbox);
        }
        true
    }

    /// The daemon link is now the one numbered `link`, or gone. Nothing read
    /// on another one counts any more, nor does an answer still to come. A
    /// change still being planned was never applied. What became of one being
    /// applied must be found out, first by asking for its plan.
    pub fn link_changed(&mut self, link: Option<u64>) -> Option<Request> {
        if self.link == link {
            return None;
        }
        self.link = link;
        self.list.retire();
        self.offered.link_changed();
        self.offered_asked = None;
        self.settings.retire();
        self.forget_rules();
        for out in &mut self.out {
            out.retired = true;
        }
        if let Some(dialog) = &mut self.dialog {
            match &dialog.step {
                Step::Idle | Step::Saved => {}
                Step::Planning => dialog.end(Some(Said::NotChanged)),
                Step::Applying { digest, .. }
                | Step::Checking { digest, .. }
                | Step::Waiting { digest }
                | Step::Unknown { digest, .. } => {
                    dialog.step = Step::Checking {
                        digest: digest.clone(),
                        check: Check::Plan,
                        sent: None,
                    };
                }
            }
        }
        self.send_check()
    }

    /// No window shows a local server any more, so the watches that say when
    /// to read again are no longer followed. What was read may be out of date
    /// by the time a window shows one, so nothing of it counts then. A press
    /// that is out keeps its server.
    pub fn out_of_sight(&mut self) {
        self.list.retire();
        self.offered.link_changed();
        self.offered_asked = None;
        self.settings.retire();
        self.forget_kept();
        self.forget_said();
        self.forget_rules();
    }

    pub fn list_reading(&self) -> Reading {
        self.list.reading()
    }

    pub fn settings_reading(&self) -> Reading {
        self.settings.reading()
    }

    /// The sandboxes this computer offers, for the dialog's sandbox page.
    pub fn offered(&self) -> &Offered {
        &self.offered
    }

    /// The adapter's row of `server`, with the sandbox it names.
    fn row(&self, server: &str) -> Result<(&Row, Access), Gap> {
        match self.list.value() {
            Some(list) => list
                .server(server)
                .ok()
                .and_then(|row| Some((row, row.access()?)))
                .ok_or(Gap::Unread),
            None if self.list.reading() == Reading::Failed => Err(Gap::Unread),
            None => Err(Gap::Reading),
        }
    }

    /// The entry of `server` in the last settings read.
    fn saved(&self, server: &str) -> Result<Saved, Gap> {
        match self.settings.value() {
            Some(settings) => settings.server(server),
            None if self.settings.reading() == Reading::Failed => Err(Gap::Unread),
            None => Err(Gap::Reading),
        }
    }

    /// Whether the settings and the adapter's row have the same sandbox for
    /// `server`, or why that can't be told.
    fn loaded(&self, server: &str) -> Result<bool, Gap> {
        let (row, access) = self.row(server)?;
        let saved = self.saved(server)?;
        Ok(saved.scope().same(Scope::new(access, &row.folders)))
    }

    // The side.

    /// What the side shows of the overview's row `row`, or none for a server
    /// that isn't a program on this computer. `this_computer` is false while
    /// the Catalog shows a paired computer, whose sandboxes aren't read.
    /// `tools` is the server's tool list, when it has been read.
    pub fn side(
        &self,
        row: &Connection,
        this_computer: bool,
        tools: Option<&tools::List>,
    ) -> Option<Side<'_>> {
        self.side_with_tools(row, this_computer, tools, false)
    }

    /// The same for a page that may still be waiting for the server's first
    /// list of tools.
    pub fn side_in_view(
        &self,
        row: &Connection,
        this_computer: bool,
        view: Option<ToolView<'_>>,
    ) -> Option<Side<'_>> {
        self.side_with_tools(
            row,
            this_computer,
            view.and_then(|view| view.list()),
            view.is_some_and(|view| view.awaiting_first_list()),
        )
    }

    fn side_with_tools(
        &self,
        row: &Connection,
        this_computer: bool,
        tools: Option<&tools::List>,
        awaiting_tools: bool,
    ) -> Option<Side<'_>> {
        if !this_computer || !row.local() {
            return None;
        }
        let server = row.server.as_deref()?;
        let read = self.row(server);
        let status = read.ok().map(|(row, _)| &row.status);
        let accepted = self.accepted(row);
        let unchanged = self.unchanged(row);
        let card = self.card(row).filter(|_| !accepted && !unchanged);
        let waits = card.is_some() || accepted;
        let problems = problems(row, status, tools, waits || unchanged);
        let missing = self.entry_missing(row);
        let program = row.command.as_deref();
        let container = program.and_then(|program| Container::of(program, &row.args));
        let sandbox = match read {
            Err(_) if missing => Shown::Missing,
            Err(Gap::Reading) => Shown::Reading,
            Err(_) => Shown::Unread,
            Ok((row, access)) => Shown::Current(Current {
                access,
                title: choices::title_for(access, container),
                folders: &row.folders,
                working_folder: row.working_folder.as_deref(),
                in_force: row.in_force().is_some(),
                notice: choices::kept_apart(access, container)
                    .or_else(|| self.offered.notice(access, container)),
            }),
        };
        let mut notes = Vec::new();
        match self.loaded(server) {
            _ if missing => notes.push(Note::Missing),
            Ok(false) => notes.push(Note::NotLoaded),
            _ if self.saved(server) == Err(Gap::Unread) => notes.push(Note::SettingsUnread),
            _ => {}
        }
        if self
            .settings
            .value()
            .is_some_and(|settings| settings.pending)
        {
            notes.push(Note::Pending);
        }
        let changeable = self.offered.changeable(read.ok().map(|(_, access)| access));
        Some(Side {
            status: if card.is_some() {
                Some(change::WAITS)
            } else {
                status
                    .filter(|_| !accepted)
                    .and_then(|status| status_line(&status.state, awaiting_tools))
            },
            notes,
            // Without an entry there is no sandbox to change, and none shows.
            change: (changeable && sandbox != Shown::Missing).then(|| Button {
                // The sandbox is no way out of a change that waits.
                label: if problems.is_empty() || waits {
                    CHANGE
                } else {
                    REVIEW
                },
                enabled: self.can_open(server),
            }),
            // Asking a changed program for its tools again can't help.
            retry: !problems.is_empty() && !waits,
            problems,
            card,
            accepted,
            unchanged,
            sandbox,
        })
    }

    fn can_open(&self, server: &str) -> bool {
        self.link.is_some()
            && !self.removing(server)
            && self.loaded(server) == Ok(true)
            && self
                .row(server)
                .is_ok_and(|(_, access)| self.offered.changeable(Some(access)))
    }

    // The dialog.

    /// Change sandbox… (or Review sandbox…) was pressed for `server`: opens
    /// the dialog, in place of any other opening, and gives the settings
    /// read its page waits for. None while the button is disabled.
    pub fn open(&mut self, server: &str) -> Option<Request> {
        if !self.can_open(server) {
            return None;
        }
        self.dialog = Some(Dialog {
            opening: self.number(),
            server: server.to_owned(),
            sandbox: None,
            step: Step::Idle,
            pressed: None,
            said: None,
        });
        Some(Request::ReadSettings(self.ask_settings()))
    }

    /// The dialog moved to another window. The person's pick stays. A press
    /// made in the old window belongs to it, so nothing more is sent for it
    /// and its answer isn't shown here.
    pub fn moved(&mut self) {
        let opening = self.number();
        if let Some(dialog) = &mut self.dialog {
            dialog.opening = opening;
            if matches!(dialog.step, Step::Planning | Step::Applying { .. }) {
                dialog.end(None);
            }
        }
    }

    /// The dialog closed. A request of its press that is out keeps the
    /// server until it ends, and nothing is sent after it.
    pub fn close(&mut self) {
        self.dialog = None;
    }

    /// The slug of the server whose dialog is open.
    pub fn server(&self) -> Option<&str> {
        Some(&self.dialog.as_ref()?.server)
    }

    /// What that server's command comes to when its program is Docker or
    /// Podman.
    pub fn container(&self) -> Option<Container> {
        self.saved(self.server()?).ok()?.container()
    }

    /// The pick and its folders, none until the page has its settings.
    pub fn sandbox(&self) -> Option<&Sandbox> {
        self.dialog.as_ref()?.sandbox.as_ref()
    }

    /// Done on the sandbox page: `sandbox`, a copy of the dialog's that the
    /// person changed there, takes its place. True when it changed. Nothing
    /// changes while a press is on its way.
    pub fn set_sandbox(&mut self, sandbox: Sandbox) -> bool {
        let Some(dialog) = &mut self.dialog else {
            return false;
        };
        if dialog.step != Step::Idle || dialog.sandbox.as_ref().is_none_or(|held| *held == sandbox)
        {
            return false;
        }
        dialog.sandbox = Some(sandbox);
        dialog.said = None;
        true
    }

    /// The change to review, or the first thing that stops it.
    pub fn review(&self) -> Result<Review, Blocked> {
        fn why(gap: Gap, unread: Blocked) -> Blocked {
            match gap {
                Gap::Reading => Blocked::Reading,
                Gap::Unread | Gap::Missing => unread,
            }
        }
        let dialog = self.dialog.as_ref().ok_or(Blocked::Reading)?;
        let server = dialog.server.as_str();
        // Read before the pick is looked at, so a page that still waits for
        // its settings says why once they can't be read.
        let settings = match self.settings.value() {
            Some(settings) => Ok(settings),
            None if self.settings.reading() == Reading::Failed => Err(Blocked::SettingsUnread),
            None => Err(Blocked::Reading),
        }?;
        let saved = settings
            .server(server)
            .map_err(|gap| why(gap, Blocked::SettingsUnread))?;
        let sandbox = dialog.sandbox.as_ref().ok_or(Blocked::Reading)?;
        let picked = sandbox.picked().ok_or(Blocked::Reading)?;
        let to = Scope::new(picked, sandbox.folders());
        if !self
            .loaded(server)
            .map_err(|gap| why(gap, Blocked::SandboxUnread))?
        {
            return Err(Blocked::NotLoaded);
        }
        if !to.holds(saved.cwd.as_deref()) {
            return Err(Blocked::WorkingFolderOutside);
        }
        match self.offered.reading() {
            Reading::Waiting => return Err(Blocked::Reading),
            Reading::Failed => return Err(Blocked::SandboxesUnchecked),
            Reading::Read => {}
        }
        if let Some(words) = self.offered.why_not(picked) {
            return Err(Blocked::SandboxUnavailable(words));
        }
        let from = saved.scope();
        if to.same(from) {
            return Err(Blocked::Unchanged);
        }
        let edits = edits(server, &saved, to);
        Ok(Review {
            server: server.to_owned(),
            generation: settings.generation,
            approval: settings.approval,
            direction: if to.within(from) {
                Direction::Narrow
            } else {
                Direction::Change
            },
            proposed: picked,
            folders: to.folders.to_vec(),
            own_after: edited(&saved.own, &edits),
            effective_after: edited(&saved.effective, &edits),
            edits,
            saved,
        })
    }

    /// What Apply and restart approves now, or why it can't be pressed.
    pub fn approval(&self) -> Result<Approval, Blocked> {
        let review = self.review()?;
        let dialog = self.dialog.as_ref().ok_or(Blocked::Reading)?;
        if dialog.step != Step::Idle || self.held(&dialog.server) {
            return Err(Blocked::Busy);
        }
        Ok(Approval {
            opening: dialog.opening,
            link: self.link.ok_or(Blocked::NoLink)?,
            operation: review.operation(),
            review,
        })
    }

    /// Whether a press from any opening has a request out for `server`, or
    /// the server is being removed.
    pub fn held(&self, server: &str) -> bool {
        self.out.iter().any(|out| out.server == server) || self.removing(server)
    }

    /// Whether a press from any opening has a request out that may change the
    /// settings.
    pub fn busy(&self) -> bool {
        !self.out.is_empty() || self.removes()
    }

    /// The press the input gate let through for `approval`: gives the one
    /// plan to ask for. None when anything it names has changed since.
    pub fn press(&mut self, approval: &Approval) -> Option<Request> {
        if self.approval().as_ref() != Ok(approval) {
            return None;
        }
        let press = self.number();
        let review = &approval.review;
        self.out.push(Out {
            press,
            opening: approval.opening,
            server: review.server.clone(),
            applying: None,
            retired: false,
        });
        let dialog = self.dialog.as_mut()?;
        dialog.step = Step::Planning;
        dialog.said = None;
        dialog.pressed = Some(review.clone());
        Some(Request::Plan {
            press,
            bases: BTreeMap::from([(MODULE_ID.to_owned(), review.generation)]),
            edits: review.edits.clone(),
        })
    }

    /// The open dialog, when the press of `opening` is its own.
    fn dialog_of(&mut self, opening: u64) -> Option<&mut Dialog> {
        self.dialog
            .as_mut()
            .filter(|dialog| dialog.opening == opening)
    }

    /// Whether the settings are still the ones `review` was made from, as
    /// far as the last read says.
    fn stands(&self, review: &Review) -> bool {
        self.settings.value().is_none_or(|settings| {
            settings.generation == review.generation
                && settings.server(&review.server).as_ref() == Ok(&review.saved)
        })
    }

    /// The plan `press` asked for is back. It is applied only while its
    /// dialog is still open, the settings and the sandboxes on offer are
    /// still those reviewed, and it makes exactly the reviewed change.
    /// Otherwise it is discarded.
    pub fn planned(&mut self, press: u64, answer: Planned) -> Vec<Request> {
        if self.removal_plans(press) {
            return self.removal_planned(press, answer);
        }
        let Some(at) = self
            .out
            .iter()
            .position(|out| out.press == press && out.applying.is_none())
        else {
            return Vec::new();
        };
        let opening = self.out[at].opening;
        if self.out[at].retired {
            self.out.remove(at);
            return Vec::new();
        }
        let plans = match answer {
            Planned::Plans(plans) => plans,
            Planned::Changed => {
                self.out.remove(at);
                return match self.dialog_of(opening) {
                    Some(dialog) => {
                        dialog.end(Some(Said::SettingsChanged));
                        vec![Request::ReadSettings(self.ask_settings())]
                    }
                    None => Vec::new(),
                };
            }
            Planned::Failed(_) | Planned::Lost => {
                self.out.remove(at);
                if let Some(dialog) = self.dialog_of(opening) {
                    dialog.end(Some(match answer {
                        Planned::Failed(why) => Said::Refused(why),
                        _ => Said::NotChanged,
                    }));
                }
                return Vec::new();
            }
        };
        let review = self
            .dialog_of(opening)
            .and_then(|dialog| dialog.pressed.clone());
        let stopped = match (&review, plans.as_slice()) {
            // The dialog closed.
            (None, _) => Some(None),
            (Some(review), _) if !self.stands(review) => Some(Some(Said::SettingsChanged)),
            // The page says why by itself.
            (Some(review), _) if self.offered.why_not(review.proposed).is_some() => Some(None),
            (Some(review), [plan]) if review.admits(plan) => None,
            (Some(_), plans) if plans.iter().any(|plan| !plan.can_apply()) => {
                Some(Some(Said::PlanRefused))
            }
            (Some(_), _) => Some(Some(Said::Mismatch)),
        };
        if let Some(said) = stopped {
            self.out.remove(at);
            if let Some(dialog) = self.dialog_of(opening) {
                dialog.end(said);
            }
            return plans
                .into_iter()
                .map(|plan| Request::Discard(plan.digest))
                .collect();
        }
        let digest = plans[0].digest.clone();
        self.out[at].applying = Some(digest.clone());
        if let Some(dialog) = self.dialog_of(opening) {
            dialog.step = Step::Applying {
                digest: digest.clone(),
                asks: plan_asks(&plans[0]),
            };
        }
        vec![Request::Apply { press, digest }]
    }

    /// The apply of `press` answered. Only a lost answer leaves it open what
    /// the settings hold. Reads then tell: whether the plan still waits, and
    /// once it doesn't, what the settings hold.
    pub fn applied(&mut self, press: u64, answer: Answer) -> Vec<Request> {
        if self.removal_plans(press) {
            return self.removal_applied(press, answer);
        }
        let Some(at) = self
            .out
            .iter()
            .position(|out| out.press == press && out.applying.is_some())
        else {
            return Vec::new();
        };
        let out = self.out.remove(at);
        if out.retired {
            return Vec::new();
        }
        let digest = out.applying.unwrap_or_default();
        let dialog = self.dialog_of(out.opening);
        let said = match answer {
            Answer::Applied(_) => {
                if let Some(dialog) = dialog {
                    dialog.step = Step::Saved;
                }
                return vec![Request::ReadSettings(self.ask_settings())];
            }
            // The plan may have been applied, so it is left alone. It may
            // also still wait for the person's confirmation, and could then
            // be applied after the settings were read, so it is asked for
            // first.
            Answer::Lost => {
                let dialog = dialog.map(|dialog| {
                    dialog.step = Step::Checking {
                        digest,
                        check: Check::Plan,
                        sent: None,
                    };
                });
                return dialog
                    .and_then(|()| self.send_check())
                    .into_iter()
                    .collect();
            }
            Answer::Declined => Said::Declined,
            Answer::Changed => Said::SettingsChanged,
            Answer::Failed(why) => Said::Refused(why),
        };
        let mut requests = vec![Request::Discard(digest)];
        let changed = said == Said::SettingsChanged;
        if let Some(dialog) = dialog {
            dialog.end(Some(said));
        }
        if changed {
            requests.push(Request::ReadSettings(self.ask_settings()));
        }
        requests
    }

    /// Sends the read the open dialog's check waits for, once there is a
    /// link to send it on.
    fn send_check(&mut self) -> Option<Request> {
        self.link?;
        let number = self.last + 1;
        let Step::Checking {
            digest,
            check,
            sent: sent @ None,
        } = &mut self.dialog.as_mut()?.step
        else {
            return None;
        };
        *sent = Some(number);
        self.last = number;
        Some(match check {
            Check::Plan => Request::FindPlan {
                check: number,
                digest: digest.clone(),
            },
            Check::Settings => Request::Settle { check: number },
        })
    }

    /// Turns the open dialog to `check`, the read numbered `number` having
    /// been for `was`. None when that read isn't the one it waits for.
    fn checked(&mut self, number: u64, was: Check) -> Option<(&mut Dialog, String)> {
        let dialog = self.dialog.as_mut()?;
        let Step::Checking {
            digest,
            check,
            sent,
        } = &dialog.step
        else {
            return None;
        };
        if *check != was || *sent != Some(number) {
            return None;
        }
        let digest = digest.clone();
        Some((dialog, digest))
    }

    /// Whether the plan still waits, as the read `check` answered. A plan
    /// that is gone was applied or dropped, which one settings read tells.
    pub fn plan_found(&mut self, check: u64, found: Found) -> Option<Request> {
        let (dialog, digest) = self.checked(check, Check::Plan)?;
        dialog.step = match found {
            Found::Waits => Step::Waiting { digest },
            Found::Gone => Step::Checking {
                digest,
                check: Check::Settings,
                sent: None,
            },
            Found::Failed => Step::Unknown {
                digest,
                check: Check::Plan,
            },
        };
        self.send_check()
    }

    /// What the settings hold after a lost answer, as the read `check`
    /// answered, or none when it failed. Only the whole reviewed entry says
    /// the change was made, and only the whole entry from before that it
    /// wasn't. True when the dialog changed.
    pub fn settled(&mut self, check: u64, show: Option<&Show>) -> bool {
        let settings = show.and_then(Settings::read);
        let Some((dialog, digest)) = self.checked(check, Check::Settings) else {
            return false;
        };
        let review = dialog.pressed.as_ref();
        match settings.as_ref().zip(review) {
            Some((settings, review)) if review.made_in(settings) => dialog.step = Step::Saved,
            Some((settings, review)) if review.unmade_in(settings) => {
                dialog.end(Some(Said::NotChanged));
            }
            _ => {
                dialog.step = Step::Unknown {
                    digest,
                    check: Check::Settings,
                };
            }
        }
        // The side shows this read too, unless a newer one is on its way.
        if settings.is_some() && self.settings.asked.is_none() {
            let asked = self.settings.ask();
            self.settings.answer(asked, settings);
        }
        true
    }

    /// The read that [`Request::ReadOverview`] asked for went out at `at`. It
    /// couldn't go when `went` is false.
    pub fn overview_sent(&mut self, number: u64, at: Stamp, went: bool) {
        self.removal_overview_sent(number, at, went);
        self.acceptance_overview_sent(number, at, went);
    }

    /// An overview read sent at `sent` answered, or failed (none). Gives
    /// whether a page shows something new, and what to send next.
    pub fn overview_answered(
        &mut self,
        sent: Stamp,
        overview: Option<&Overview>,
    ) -> (bool, Vec<Request>) {
        let accepted = self.acceptance_overview(sent, overview);
        let (removed, requests) = self.removal_overview(sent, overview);
        (accepted || removed, requests)
    }

    /// Check again: one more read, never a write.
    pub fn check_again(&mut self) -> Option<Request> {
        let dialog = self.dialog.as_mut()?;
        let (digest, check) = match &dialog.step {
            Step::Waiting { digest } => (digest.clone(), Check::Plan),
            Step::Unknown { digest, check } => (digest.clone(), *check),
            _ => return None,
        };
        dialog.step = Step::Checking {
            digest,
            check,
            sent: None,
        };
        self.send_check()
    }

    /// How far the open dialog's press is.
    pub fn progress(&self) -> Progress {
        match self.dialog.as_ref().map(|dialog| &dialog.step) {
            None | Some(Step::Idle) => Progress::Idle,
            Some(Step::Planning) => Progress::Applying { asks: false },
            Some(Step::Applying { asks, .. }) => Progress::Applying { asks: *asks },
            Some(Step::Checking { .. }) => Progress::Checking,
            Some(Step::Waiting { .. }) => Progress::Waiting,
            Some(Step::Unknown { .. }) => Progress::Unknown,
            Some(Step::Saved) => Progress::Saved,
        }
    }

    /// What the last press came to, once it ended without a change.
    pub fn said(&self) -> Option<&Said> {
        self.dialog.as_ref()?.said.as_ref()
    }
}

/// Why the server of the overview's row `row` didn't start. What Service
/// Connections says comes first. The adapter's reason for a key it couldn't
/// read adds nothing when Service Connections names the same failure. That the
/// program changed isn't one while a card says it (`waits`).
fn problems(
    row: &Connection,
    status: Option<&Status>,
    tools: Option<&tools::List>,
    waits: bool,
) -> Vec<Problem> {
    let mut problems = Vec::new();
    let mut key_named = false;
    match row.start_error.as_deref() {
        Some(CREDENTIAL_UNAVAILABLE) => {
            key_named = true;
            problems.push(Problem {
                words: match &row.env_var {
                    Some(variable) => {
                        format!("This server couldn\u{2019}t read the saved key for {variable}.")
                    }
                    None => KEY_UNREAD.into(),
                },
                review_tools: false,
            });
        }
        Some(SERVER_CHANGED) if !waits => {
            let held = |reason| {
                tools.is_some_and(|list| {
                    let mut tools = list.tools.iter();
                    tools.any(|tool| {
                        tool.status == tools::Status::Held && tool.held_reason == Some(reason)
                    })
                })
            };
            let review_tools = tools.is_some_and(|list| {
                let mut tools = list.tools.iter();
                tools.any(|tool| crate::panes::connections::tools::face(tool).offer.review)
            });
            let unread = !review_tools && held(tools::HeldReason::ListFailed);
            problems.push(Problem {
                words: if unread { TOOLS_UNREAD } else { TOOLS_WAIT }.into(),
                review_tools,
            });
        }
        _ => {}
    }
    if let Some(status) = status
        && let Some(words) = failure(status)
        && !(key_named && status.reason.as_deref() == Some(CREDENTIAL_RESOLUTION))
    {
        problems.push(Problem {
            words: words.into(),
            review_tools: false,
        });
    }
    problems
}

#[cfg(test)]
mod tests;
