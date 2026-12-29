//! What the person fills in for a new program, and what stops Continue.
//!
//! The form waits for three reads: the sandboxes this computer offers
//! ([`Offered`]), the adapter's settings and Service Connections' overview.
//! The last two say which names are taken: a server's slug must be new in
//! the settings, and the package Service Connections would give it
//! ([`local::plugin`]) must be no other server's. Until all three have
//! answered, nothing can be reviewed.
//!
//! [`Form::check`] is the one judge of whether the form may be reviewed, and
//! of whether it may still be saved from the review. What it returns holds
//! everything the save names, so a press can be compared with the form as it
//! stands later.
//!
//! The form only ever makes a new entry. A name whose slug is taken is
//! refused, so an entry already in the settings is never changed here.
//!
//! # Joining it to the window
//!
//! - Opening the dialog sends all three reads: [`Form::ask_choices`],
//!   [`Form::ask_settings`] and an overview read, whose stamp from the
//!   overviews' shared clock goes to [`Form::overview_sent`]. Try again sends
//!   the ones that failed.
//! - Each event of the adapter's watch sends a fresh [`Form::ask_choices`].
//! - Every overview answered from then on, whoever asked for it, goes to
//!   [`Form::overview_answered`] with its stamp.
//! - When the daemon link changes, [`Form::link_changed`] is called before
//!   any read is sent on the new link, and all three are sent again.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{Map, Value};

use super::super::local;
use super::advanced::{self, Advanced, Defaults};
use super::choices::{self, Offered, Sandbox};
use super::container::Container;
use super::entry::{self, Entry};
use super::{Asked, Latest, Reading};
use crate::panes::connections::tools::shared::Stamp;
use crate::wire::connections::Overview;
use crate::wire::connections::add_mcp;
use crate::wire::mcp_adapter::{List, MODULE_ID};
use crate::wire::settings::Show;

/// What the form says when a name breaks the rules a server's name follows.
pub use super::super::NAME_RULE;
/// What it says of a name with nothing a slug can be made of.
pub const NAME_NEEDS_LETTER: &str =
    "Choose another name. It needs at least one letter from A to Z or one digit.";
/// What it says while the names in use are being read, and once they can't
/// be.
pub const CHECKING_NAMES: &str = "Checking which names are in use\u{2026}";
pub const NAMES_UNCHECKED: &str = "Couldn\u{2019}t check which names are in use.";
/// What it says of a program that is neither a name nor an absolute path.
pub const PROGRAM_RULE: &str =
    "Enter a program name or its full path. Arguments go in their own fields.";
/// What it says of a folder, selected or working, that may not be one
/// ([`entry::folder_ok`]).
pub const FOLDER_RULE: &str = "Enter the folder\u{2019}s full path. Parts named \u{201c}.\u{201d} or \u{201c}..\u{201d} aren\u{2019}t allowed.";
/// What it says of a working folder outside the selected folders. The
/// adapter would refuse to start such a program.
pub const OUTSIDE: &str = "The working folder is outside the folders the program can write to.";
/// What the Catalog says once the adapter did refuse to start it.
pub const DIDNT_START_OUTSIDE: &str =
    "The server didn\u{2019}t start. Its working folder is outside the folders it can write to.";

/// Why the form can't be reviewed or saved now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Blocked {
    /// No name yet.
    NameEmpty,
    /// The name breaks the rules ([`add_mcp::name_ok`]).
    Name,
    /// The name holds no letter or digit a slug can be made of.
    NameWithoutSlug,
    /// Another server has the name's slug.
    NameInUse,
    /// The settings or the overview haven't answered yet.
    NamesUnread,
    /// One of the two couldn't be read. Try again reads it once more.
    NamesUnchecked,
    /// No program yet.
    ProgramEmpty,
    /// The program is neither a name nor an absolute path.
    Program,
    /// The working folder may not be one.
    WorkingFolder,
    /// The working folder is outside the selected folders.
    WorkingFolderOutside,
    /// A limit under Advanced is no number it can be, as these words say.
    Limit(advanced::Field, &'static str),
    /// The sandboxes haven't been read yet.
    SandboxesUnread,
    /// They couldn't be read. Try again reads them once more.
    SandboxesUnchecked,
    /// The person has yet to pick a sandbox.
    NoSandbox,
    /// This computer doesn't offer the picked sandbox now, for the reason
    /// these words give.
    SandboxUnavailable(&'static str),
}

impl Blocked {
    /// What the form says of it. A read still out says nothing here: the page
    /// says what it waits for where it concerns.
    pub fn words(self) -> Option<&'static str> {
        match self {
            Self::NamesUnread | Self::SandboxesUnread => None,
            Self::NameEmpty | Self::Name => Some(NAME_RULE),
            Self::NameWithoutSlug => Some(NAME_NEEDS_LETTER),
            Self::NameInUse => Some(local::NAME_IN_USE),
            Self::NamesUnchecked => Some(NAMES_UNCHECKED),
            Self::ProgramEmpty | Self::Program => Some(PROGRAM_RULE),
            Self::WorkingFolder => Some(FOLDER_RULE),
            Self::WorkingFolderOutside => Some(OUTSIDE),
            Self::Limit(_, words) => Some(words),
            Self::SandboxesUnchecked => Some(choices::UNCHECKED),
            Self::NoSandbox => Some(choices::PICK_ONE),
            Self::SandboxUnavailable(words) => Some(words),
        }
    }
}

/// The adapter's settings as one read answered them.
#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    generation: u64,
    servers: Map<String, Value>,
    /// Every slug in the effective settings or in any one layer of them.
    slugs: BTreeSet<String>,
}

impl Settings {
    /// Reads `show`, or none when it isn't the adapter's own settings for
    /// this person or its servers can't be read. Settings with no servers
    /// have none.
    fn read(show: &Show) -> Option<Self> {
        fn servers(document: &Value) -> Option<Map<String, Value>> {
            match document.get("servers") {
                None => Some(Map::new()),
                Some(servers) => servers.as_object().cloned(),
            }
        }
        if show.module_id != MODULE_ID || show.project_id.is_some() || show.through.is_some() {
            return None;
        }
        let effective = servers(&show.effective)?;
        let mut slugs: BTreeSet<String> = effective.keys().cloned().collect();
        for layer in &show.layers {
            slugs.extend(servers(&layer.document)?.keys().cloned());
        }
        Some(Self {
            generation: show.base_generation,
            servers: effective,
            slugs,
        })
    }

    /// The generation a plan against these settings names.
    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// The servers in effect, each entry by its slug.
    pub fn servers(&self) -> &Map<String, Value> {
        &self.servers
    }
}

/// What the overview says of names in use: the servers' slugs and their
/// packages.
#[derive(Debug, Default, PartialEq, Eq)]
struct Listed {
    servers: BTreeSet<String>,
    plugins: BTreeSet<String>,
}

impl Listed {
    fn read(overview: &Overview) -> Self {
        let rows = &overview.connections;
        Self {
            servers: rows
                .iter()
                .filter_map(|row| row.server.clone())
                .chain(overview.not_added.iter().map(|row| row.server.clone()))
                .collect(),
            plugins: rows.iter().filter_map(|row| row.plugin.clone()).collect(),
        }
    }

    fn holds(&self, slug: &str) -> bool {
        self.servers.contains(slug) || self.plugins.contains(&local::plugin(slug))
    }
}

/// The overview, which other parts of the window read too. Any answer to a
/// read sent since the form's first one counts, and one sent before the last
/// one judged is passed over.
#[derive(Debug, Default)]
struct Names {
    after: Option<Stamp>,
    judged: Option<Stamp>,
    reading: Reading,
    listed: Option<Listed>,
}

/// What the form comes to when nothing stops it: everything a save names.
/// Two equal ones show the person the same program.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Checked {
    /// The server's name, exactly as typed.
    pub name: String,
    pub slug: String,
    /// The generation of the settings the slug was found free in.
    pub generation: u64,
    /// The entry without environment variables, which the caller adds
    /// ([`Entry::env`]).
    pub entry: Entry,
}

/// The form of one opening of the dialog.
#[derive(Debug, Default)]
pub struct Form {
    name: String,
    program: String,
    args: Vec<String>,
    working_folder: String,
    sandbox: Sandbox,
    advanced: Advanced,
    /// What the sandbox was first picked for, once the first readable choices
    /// have come: whether the program was Docker or Podman.
    picked_for: Option<bool>,
    /// The sandbox is the person's own pick, which nothing changes for them.
    chosen: bool,
    offered: Offered,
    settings: Latest<Settings>,
    names: Names,
}

impl Form {
    /// A form whose limits start at `defaults`, what the adapter does by
    /// itself.
    pub fn new(defaults: Defaults) -> Self {
        Self {
            advanced: Advanced::new(defaults),
            ..Self::default()
        }
    }

    /// The dialog moved to another window, or opened again in place of this
    /// one: what the person typed and picked, with every read to be sent
    /// again.
    pub fn moved(&self) -> Self {
        Self {
            name: self.name.clone(),
            program: self.program.clone(),
            args: self.args.clone(),
            working_folder: self.working_folder.clone(),
            sandbox: self.sandbox.clone(),
            advanced: self.advanced.clone(),
            picked_for: self.picked_for,
            chosen: self.chosen,
            ..Self::default()
        }
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn program(&self) -> &str {
        &self.program
    }

    /// The arguments, one for each of their fields. A field left empty is an
    /// empty argument: only removing the field takes it away.
    pub fn args(&self) -> &[String] {
        &self.args
    }

    pub fn working_folder(&self) -> &str {
        &self.working_folder
    }

    pub fn sandbox(&self) -> &Sandbox {
        &self.sandbox
    }

    pub fn advanced(&self) -> &Advanced {
        &self.advanced
    }

    pub fn advanced_mut(&mut self) -> &mut Advanced {
        &mut self.advanced
    }

    pub fn offered(&self) -> &Offered {
        &self.offered
    }

    /// Each edit is true when it changed the form.
    pub fn edit_name(&mut self, name: &str) -> bool {
        edit(&mut self.name, name)
    }

    pub fn edit_program(&mut self, program: &str) -> bool {
        let changed = edit(&mut self.program, program);
        self.pick_first();
        changed
    }

    /// What the command comes to when its program is Docker or Podman, with
    /// the arguments as they are typed now.
    pub fn container(&self) -> Option<Container> {
        Container::of(&self.program, &self.args)
    }

    /// Picks the sandbox the program starts with, unless the person has picked
    /// one. It is picked once, and again only when the program changes between
    /// Docker or Podman and any other, because each needs another sandbox. So a
    /// program typed in Docker's place doesn't keep running without one.
    fn pick_first(&mut self) {
        let container = self.container();
        if self.chosen
            || self.offered.reading() != Reading::Read
            || self.picked_for == Some(container.is_some())
        {
            return;
        }
        self.picked_for = Some(container.is_some());
        self.sandbox.start_with(self.offered.first_pick(container));
    }

    pub fn edit_working_folder(&mut self, folder: &str) -> bool {
        edit(&mut self.working_folder, folder)
    }

    /// + Add argument: one more field, empty.
    pub fn add_arg(&mut self) {
        self.args.push(String::new());
    }

    pub fn edit_arg(&mut self, index: usize, arg: &str) -> bool {
        self.args.get_mut(index).is_some_and(|held| edit(held, arg))
    }

    pub fn remove_arg(&mut self, index: usize) -> bool {
        if index >= self.args.len() {
            return false;
        }
        self.args.remove(index);
        true
    }

    /// Done on the sandbox page: `sandbox`, a copy of the form's that the
    /// person changed there, takes its place. What is picked then is the
    /// person's own, also where they left it as it was.
    pub fn set_sandbox(&mut self, sandbox: Sandbox) -> bool {
        let changed = self.sandbox != sandbox;
        self.chosen |= sandbox.picked().is_some();
        self.sandbox = sandbox;
        changed
    }

    /// Fills the form from an imported program. Its sandbox and its limits are
    /// never the file's to say, so they stay as they are, apart from the first
    /// pick for a container ([`Form::pick_first`]).
    pub fn fill(&mut self, name: &str, program: &str, args: &[String], working_folder: &str) {
        name.clone_into(&mut self.name);
        program.clone_into(&mut self.program);
        args.clone_into(&mut self.args);
        working_folder.clone_into(&mut self.working_folder);
        self.pick_first();
    }

    /// A read of the adapter's list is being sent for the sandboxes.
    pub fn ask_choices(&mut self) -> Asked {
        self.offered.ask()
    }

    /// The adapter's list read as `asked` answered, or failed (none). The
    /// first readable choices pick the sandbox a new program starts with;
    /// after that no answer changes the pick of the same program. True when
    /// anything shown changed.
    pub fn choices_answered(&mut self, asked: Asked, list: Option<&List>) -> bool {
        let changed = self.offered.answered(asked, list);
        self.pick_first();
        changed
    }

    /// A read of the adapter's settings is being sent: its whole effective
    /// settings for this person, in no project.
    pub fn ask_settings(&mut self) -> Asked {
        self.settings.ask()
    }

    /// The settings read as `asked` answered, or failed (none). True when
    /// anything shown changed.
    pub fn settings_answered(&mut self, asked: Asked, show: Option<&Show>) -> bool {
        self.settings.answer(asked, show.and_then(Settings::read))
    }

    pub fn settings_reading(&self) -> Reading {
        self.settings.reading()
    }

    /// The settings the form last read.
    pub fn settings(&self) -> Option<&Settings> {
        self.settings.value()
    }

    /// An overview read was sent for the form, as `sent`: when the dialog
    /// opened, after the daemon link changed, or on Try again.
    pub fn overview_sent(&mut self, sent: Stamp) {
        self.names.after.get_or_insert(sent);
        if self.names.reading == Reading::Failed {
            self.names.reading = Reading::Waiting;
        }
    }

    /// An overview read sent as `sent` answered, or failed (none). True when
    /// anything shown changed.
    pub fn overview_answered(&mut self, sent: Stamp, overview: Option<&Overview>) -> bool {
        let names = &mut self.names;
        if names.after.is_none_or(|after| sent < after)
            || names.judged.is_some_and(|judged| sent <= judged)
        {
            return false;
        }
        names.judged = Some(sent);
        let listed = overview.map(Listed::read);
        let reading = if listed.is_some() {
            Reading::Read
        } else {
            Reading::Failed
        };
        let changed = (names.reading, &names.listed) != (reading, &listed);
        names.reading = reading;
        names.listed = listed;
        changed
    }

    pub fn overview_reading(&self) -> Reading {
        self.names.reading
    }

    /// The daemon link changed or went: nothing read on the old one counts
    /// any more, nor does an answer still to come. What the person typed and
    /// picked stays.
    pub fn link_changed(&mut self) {
        self.offered.link_changed();
        self.settings.retire();
        self.names = Names::default();
    }

    /// What is wrong with the name itself, or that another server has it as
    /// far as either read says so.
    pub fn name_problem(&self) -> Option<Blocked> {
        if self.name.is_empty() {
            return Some(Blocked::NameEmpty);
        }
        if !add_mcp::name_ok(&self.name) {
            return Some(Blocked::Name);
        }
        let slug = entry::slug(&self.name);
        if slug.is_empty() {
            return Some(Blocked::NameWithoutSlug);
        }
        let taken = self
            .settings
            .value()
            .is_some_and(|settings| settings.slugs.contains(&slug))
            || self
                .names
                .listed
                .as_ref()
                .is_some_and(|listed| listed.holds(&slug));
        taken.then_some(Blocked::NameInUse)
    }

    /// Why it can't be said which names are in use.
    pub fn names_problem(&self) -> Option<Blocked> {
        match (self.settings.reading(), self.names.reading) {
            (Reading::Read, Reading::Read) => None,
            (Reading::Failed, _) | (_, Reading::Failed) => Some(Blocked::NamesUnchecked),
            _ => Some(Blocked::NamesUnread),
        }
    }

    pub fn program_problem(&self) -> Option<Blocked> {
        if self.program.is_empty() {
            Some(Blocked::ProgramEmpty)
        } else if entry::program_ok(&self.program) {
            None
        } else {
            Some(Blocked::Program)
        }
    }

    /// What is wrong with the working folder. With a limited sandbox and no
    /// folder the program starts in its temporary folder, so the one typed is
    /// outside nothing.
    pub fn working_folder_problem(&self) -> Option<Blocked> {
        let typed = self.working_folder.as_str();
        if typed.is_empty() {
            return None;
        }
        if !entry::folder_ok(typed) {
            return Some(Blocked::WorkingFolder);
        }
        let folders = self.sandbox.folders();
        let outside = self.sandbox.picked().is_some_and(|access| access.limited())
            && !folders.is_empty()
            && !folders.iter().any(|folder| entry::inside(typed, folder));
        outside.then_some(Blocked::WorkingFolderOutside)
    }

    /// Why no program can be given its sandbox now.
    pub fn sandbox_problem(&self) -> Option<Blocked> {
        match self.offered.reading() {
            Reading::Waiting => return Some(Blocked::SandboxesUnread),
            Reading::Failed => return Some(Blocked::SandboxesUnchecked),
            Reading::Read => {}
        }
        let Some(picked) = self.sandbox.picked() else {
            return Some(Blocked::NoSandbox);
        };
        self.offered
            .why_not(picked)
            .map(Blocked::SandboxUnavailable)
    }

    /// What is wrong with a limit under Advanced.
    pub fn limit_problem(&self, field: advanced::Field) -> Option<Blocked> {
        self.advanced
            .problem(field)
            .map(|words| Blocked::Limit(field, words))
    }

    /// Whether a read the form can't go without hasn't answered, or failed.
    pub fn waits(&self) -> bool {
        self.names_problem().is_some() || self.offered.reading() != Reading::Read
    }

    /// What the form comes to, or the first thing that stops Continue and,
    /// once on the review, Save program.
    pub fn check(&self) -> Result<Checked, Blocked> {
        let problem = self
            .name_problem()
            .or_else(|| self.names_problem())
            .or_else(|| self.program_problem())
            .or_else(|| self.working_folder_problem())
            .or_else(|| self.sandbox_problem())
            .or_else(|| {
                advanced::Field::ALL
                    .into_iter()
                    .find_map(|field| self.limit_problem(field))
            });
        if let Some(problem) = problem {
            return Err(problem);
        }
        let settings = self.settings.value().ok_or(Blocked::NamesUnread)?;
        let access = self.sandbox.picked().ok_or(Blocked::NoSandbox)?;
        let used = !self.working_folder.is_empty() && !self.sandbox.starts_in_temporary_folder();
        Ok(Checked {
            name: self.name.clone(),
            slug: entry::slug(&self.name),
            generation: settings.generation,
            entry: Entry {
                command: self.program.clone(),
                args: self.args.clone(),
                env: BTreeMap::new(),
                access,
                folders: if access.limited() {
                    self.sandbox.folders().to_vec()
                } else {
                    Vec::new()
                },
                cwd: used.then(|| self.working_folder.clone()),
                limits: self.advanced.limits(),
            },
        })
    }
}

/// Writes `new` over `held`. True when they differed.
fn edit(held: &mut String, new: &str) -> bool {
    if held == new {
        return false;
    }
    new.clone_into(held);
    true
}
