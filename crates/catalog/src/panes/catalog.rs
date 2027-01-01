//! The Catalog place: the list of the catalog's packages for the kind chip
//! picked and the words typed, each row's words, and what the side says of
//! the package or directory entry picked. The catalog's own words
//! (summaries, names) are plain text, drawn as given.

use crate::panes::empty::Empty;
use crate::phrases::{and_list, or_list};
use crate::wire::cloud_catalog::browse::{AbilityFacts, Kind, Package, Plugin};
use crate::wire::cloud_catalog::directory::Entry;
use crate::wire::profile::Savviness;
use crate::wire::projects::kinds::{Answer, Installed, Kind as ProjectKind, Local, Readiness};
use crate::wire::projects::review::PendingError;

pub mod add_server;
pub mod ask_for_access;
pub mod in_use;
pub mod install;
pub mod local_only;
pub mod mcp;
pub mod personas;
mod readiness;
pub use readiness::{Selection, flow_hint, parents, removable, selection, version_line};
pub mod remove;
pub mod review;
pub mod update;
pub mod update_failed;
pub mod update_schedule;
pub mod used_by;

pub const TITLE: &str = "Catalog";
pub const SIDE_TITLE: &str = "Package";

pub const SEARCH: &str = "Search the catalog";
pub const READING: &str = "Reading the catalog\u{2026}";
pub const OFFLINE: &str =
    "The catalog can\u{2019}t be reached right now. Everything installed keeps working.";
/// In place of the person's own personas while they have never been read.
pub const PERSONAS_UNREAD: &str = "Your own personas couldn\u{2019}t be read.";
/// In place of the MCP servers, and under a server's Sign in again that can't
/// be pressed, while the module that keeps them doesn't answer.
pub const CONNECTIONS_OFFLINE: &str = concat!(
    crate::module_name!(PLEXUS),
    " can\u{2019}t be reached right now."
);
pub const TRY_AGAIN: &str = "Try again";
pub const PICK: &str = "Pick a package to see it in full.";
pub const MORE: &str = "More: the open MCP directory";
/// When a tool of a service nobody at CortexKit reviewed asks the person.
/// The service itself says which of its tools only read, and Service
/// Connections runs those at once, so nothing here may promise that every
/// action asks. At the safety level Open most changes run at once, too.
macro_rules! unreviewed_asks {
    () => {
        "Tools that the server marks as read-only run without asking. Your settings decide whether the others ask you first."
    };
}
pub const MORE_NOTE: &str =
    "CortexKit hasn’t reviewed these. Some of their tools run without asking.";
pub const MORE_DETAILS: [&str; 2] = [
    "The server itself marks tools as read-only, and those run without asking.",
    "For the others, your settings decide whether you’re asked first.",
];
pub const DIRECTORY: &str = "Open directory";
pub const DIRECTORY_OFFLINE: &str = "The open directory can\u{2019}t be reached right now.";
/// On each row of the directory. The note above the list ([`MORE_NOTE`]) and
/// the page of the entry picked ([`DIRECTORY_WARNING`]) say when a tool asks.
pub const NOT_REVIEWED: &str = "Not reviewed.";
pub const DIRECTORY_WARNING: &str = concat!(
    "Not reviewed by CortexKit. Its listing comes from the open MCP directory. ",
    unreviewed_asks!()
);
pub const ABOUT: &str = "About";
pub const NOT_YET: &str = "This computer doesn\u{2019}t report what\u{2019}s installed yet. That comes with the next CortexKit update.";
/// What an ability says when it doesn't run on the system this app runs
/// on.
pub const NOT_HERE: &str = "Not for this computer";

/// The chips over the list, in their order.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Chip {
    #[default]
    All,
    Plugins,
    /// Every MCP server on this computer, installed or not.
    McpServers,
    Skills,
    Flows,
    Personas,
    MemoryPacks,
    Abilities,
}

impl Chip {
    pub const ALL: [Chip; 8] = [
        Chip::All,
        Chip::Plugins,
        Chip::McpServers,
        Chip::Skills,
        Chip::Flows,
        Chip::Personas,
        Chip::MemoryPacks,
        Chip::Abilities,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Chip::All => "All",
            Chip::Plugins => "Plugins",
            Chip::McpServers => "MCP servers",
            Chip::Skills => "Skills",
            Chip::Flows => "Automations",
            Chip::Personas => "Personas",
            Chip::MemoryPacks => "Memory packs",
            Chip::Abilities => "Abilities",
        }
    }

    fn holds(self, kind: Kind) -> bool {
        match self {
            Chip::All => true,
            Chip::Plugins => kind == Kind::Plugin,
            // MCP servers are on this computer, never catalog packages.
            Chip::McpServers => false,
            Chip::Skills => kind == Kind::Skill,
            Chip::Flows => kind == Kind::Flow,
            Chip::Personas => kind == Kind::Persona,
            Chip::MemoryPacks => kind == Kind::MemoryProfile,
            Chip::Abilities => kind == Kind::Ability,
        }
    }

    /// The chip `by` places along, stopping at either end.
    pub fn step(self, by: isize) -> Chip {
        let at = Self::ALL.iter().position(|chip| *chip == self).unwrap_or(0);
        let last = Self::ALL.len() - 1;
        Self::ALL[at.saturating_add_signed(by).min(last)]
    }
}

/// The word for a package's kind.
pub fn kind_word(kind: Kind) -> &'static str {
    match kind {
        Kind::Plugin => "Plugin",
        Kind::Skill => "Skill",
        Kind::Flow => "Automation",
        Kind::Persona => "Persona",
        Kind::MemoryProfile => "Memory pack",
        Kind::Ability => "Ability",
        Kind::Other => "",
    }
}

/// A display label, not a package identifier. A distinct title stands alone
/// only for the `@cortexkit` scope. Other scopes stay visible. The label uses
/// the name and title, regardless of whether the publisher is certified as
/// CortexKit. An unscoped name stays whole.
pub fn package_label(name: &str, title: Option<&str>) -> String {
    let Some(title) = title.filter(|title| *title != name) else {
        return name.to_owned();
    };
    match name.split_once('/') {
        Some(("@cortexkit", package)) if !package.is_empty() => title.to_owned(),
        Some((scope, package))
            if scope.starts_with('@') && scope.len() > 1 && !package.is_empty() =>
        {
            format!("{title} · {scope}")
        }
        _ => name.to_owned(),
    }
}

/// The packages the list shows for `chip` and the words typed, in the
/// catalog's order. A package of a kind newer than this app is left out:
/// the app has no word for it.
pub fn shown<'a>(packages: &'a [Package], chip: Chip, query: &str) -> Vec<&'a Package> {
    let query = query.trim().to_lowercase();
    packages
        .iter()
        .filter(|package| package.kind != Kind::Other && chip.holds(package.kind))
        .filter(|package| {
            query.is_empty()
                || package.name.to_lowercase().contains(&query)
                || package.summary.to_lowercase().contains(&query)
                || package
                    .title
                    .as_ref()
                    .is_some_and(|title| title.to_lowercase().contains(&query))
        })
        .collect()
}

/// The sentence in place of an empty list: what was typed matched nothing,
/// or the chip's kind has no package yet.
pub fn nothing(chip: Chip, query: &str) -> String {
    let query = query.trim();
    if !query.is_empty() {
        return format!("Nothing in the catalog matches \u{201c}{query}\u{201d}.");
    }
    let one = match chip {
        Chip::All => return "The catalog is empty.".into(),
        Chip::McpServers => {
            return "No MCP server is installed or set up on this computer.".into();
        }
        Chip::Plugins => "a plugin",
        Chip::Skills => "a skill",
        Chip::Flows => "an automation",
        Chip::Personas => "a persona",
        Chip::MemoryPacks => "a memory pack",
        Chip::Abilities => "an ability",
    };
    format!("Nothing in the catalog is {one} yet.")
}

/// What the list says when the whole catalog holds nothing: every kind
/// shown and nothing typed. A chip or words that find nothing keep
/// [`nothing`]'s one line.
pub fn empty(chip: Chip, query: &str) -> Option<Empty> {
    (chip == Chip::All && query.trim().is_empty()).then(|| {
        Empty::new(
            "The catalog is empty",
            "Packages published to the CortexKit catalog show here.",
            nothing(chip, query),
        )
    })
}

/// Whether the person's technical level shows the open directory's switch:
/// "comfortable" or "technical", as they gave it.
pub fn directory_offered(savviness: Option<Savviness>) -> bool {
    matches!(
        savviness,
        Some(Savviness::Comfortable | Savviness::Technical)
    )
}

/// The directory's entries the list shows: those not already in the list
/// as a reviewed CortexKit plugin, which the entry names.
pub fn directory_shown<'a>(entries: Vec<&'a Entry>, packages: &[Package]) -> Vec<&'a Entry> {
    entries
        .into_iter()
        .filter(|entry| {
            !entry.plugin.as_ref().is_some_and(|plugin| {
                packages
                    .iter()
                    .any(|package| package.kind == Kind::Plugin && &package.name == plugin)
            })
        })
        .collect()
}

/// What the app knows of whether a package is installed here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Here<'a> {
    /// The read of what's installed hasn't answered, or failed.
    Unknown,
    /// Entorhinal on this computer doesn't report it yet.
    NotYet,
    Installed(&'a Installed),
    /// Installed, but the version selected for the fleet is still waiting
    /// here, and this computer's last attempt to build its packages failed.
    Failing(&'a Installed, &'a PendingError),
    Removing(&'a Installed),
    Unclear,
    NotInstalled,
    /// A memory pack for projects that projects use, set or by default.
    InUse(&'a in_use::Uses),
}

/// Whether `package` is installed, from the read of what's installed, or
/// in use: `uses` counts the projects that use a memory pack for projects,
/// once every project's read has answered. Without a local readiness report
/// the usage still matters: a kind's default pack can be used without being
/// installed.
pub fn here<'a>(
    package: &Package,
    installed: Option<&'a Answer<Vec<Installed>>>,
    uses: Option<&'a in_use::Uses>,
) -> Here<'a> {
    let selected = selection(&package.name, installed);
    match selected {
        Selection::Removing(row) => return Here::Removing(row),
        Selection::Unclear => return Here::Unclear,
        Selection::Selected(row) if row.local != Local::Recorded => return Here::Installed(row),
        _ => {}
    }
    if let Some(uses) = uses.filter(|uses| uses.projects > 0) {
        return Here::InUse(uses);
    }
    match selected {
        Selection::Selected(row) => Here::Installed(row),
        Selection::Absent => Here::NotInstalled,
        _ if matches!(installed, Some(Answer::NotYet)) => Here::NotYet,
        _ => Here::Unknown,
    }
}

impl<'a> Here<'a> {
    /// `self`, given this computer's last build failure (`error`, from the
    /// same installed answer). A version still waiting here can't become
    /// ready until a build succeeds, so it reads as failing; one already
    /// ready, or still needing approval, reads as before.
    pub fn failing(self, error: Option<&'a PendingError>) -> Self {
        match (self, error) {
            (Self::Installed(row), Some(error))
                if row.local == Local::Selected(Readiness::Waiting)
                    && row.selection.approval_here.is_none() =>
            {
                Self::Failing(row, error)
            }
            _ => self,
        }
    }
}

fn count(n: usize, one: &str, many: &str) -> String {
    if n == 1 {
        format!("1 {one}")
    } else {
        format!("{n} {many}")
    }
}

/// What uses an installed package (its Alfonsos, projects and the computers
/// that use it as a whole), or "Installed" when nothing does.
pub fn used(installed: &Installed) -> String {
    let used_by = &installed.used_by;
    let users: Vec<String> = [
        (used_by.agents.len(), "Fonso", "Fonsos"),
        (used_by.projects.len(), "project", "projects"),
        (used_by.computer.len(), "computer", "computers"),
    ]
    .into_iter()
    .filter(|(n, ..)| *n > 0)
    .map(|(n, one, many)| count(n, one, many))
    .collect();
    if users.is_empty() {
        return "Installed".into();
    }
    let users: Vec<&str> = users.iter().map(String::as_str).collect();
    format!("Used by {}", and_list(&users))
}

/// The last line of a package's row: its kind, then whether it is
/// installed and what uses it. The version shows for a package not in use
/// here, and for a memory pack projects use.
pub fn row_line(package: &Package, here: Here<'_>) -> String {
    let kind = kind_word(package.kind);
    match here {
        Here::Installed(installed) => format!("{kind} · {}", readiness::status(installed)),
        Here::Failing(..) => format!("{kind} · {}", update_failed::COULDNT_UPDATE),
        Here::Removing(_) => format!("{kind} · Removal pending"),
        Here::Unclear => format!("{kind} · Status unknown"),
        Here::InUse(uses) => format!(
            "{kind} \u{00b7} {} \u{00b7} {}",
            package.version,
            uses.count()
        ),
        Here::NotInstalled => format!("{kind} \u{00b7} {} \u{00b7} Not installed", package.version),
        Here::Unknown | Here::NotYet => format!("{kind} \u{00b7} {}", package.version),
    }
}

/// The side's "Here" fact; none while the read of what's installed hasn't
/// answered.
pub fn here_fact(here: Here<'_>) -> Option<String> {
    match here {
        Here::Installed(installed) => Some(readiness::status(installed)),
        Here::Failing(_, error) => Some(format!(
            "{}. {}",
            update_failed::COULDNT_UPDATE,
            update_failed::line(error)
        )),
        Here::Removing(row) => Some(format!("Removal pending. {} is still active.", row.version)),
        Here::Unclear => Some("Status unknown".into()),
        Here::InUse(uses) => Some(uses.fact()),
        Here::NotInstalled => Some("Not installed".into()),
        Here::NotYet => Some(NOT_YET.into()),
        Here::Unknown => None,
    }
}

/// The publisher, as the row's mark and the side's fact name it.
pub fn publisher(package: &Package) -> String {
    if package.first_party {
        "CortexKit".into()
    } else {
        format!("@{}", package.scope())
    }
}

/// The amber box over a package that isn't CortexKit's.
pub fn not_ours(package: &Package) -> Option<String> {
    (!package.first_party).then(|| {
        format!(
            "Not from CortexKit. @{} published this package and wrote what it says about itself. CortexKit hasn\u{2019}t reviewed it.",
            package.scope()
        )
    })
}

const AFTER_CONNECT: &str = "Tools are listed after you connect";

/// What the list knows about a plugin's tools before connecting.
pub fn plugin_line(plugin: Plugin) -> String {
    match plugin {
        Plugin::Counts { reads, writes } => format!("Reads {reads} \u{00b7} Changes {writes}"),
        Plugin::Discovery { .. } => AFTER_CONNECT.into(),
    }
}

/// The heading over what a plugin can do.
pub fn can_do(plugin: Plugin) -> String {
    match plugin {
        Plugin::Counts { reads, writes } => {
            format!("What it can do \u{00b7} reads {reads} \u{00b7} changes {writes}")
        }
        Plugin::Discovery { .. } => AFTER_CONNECT.into(),
    }
}

/// The system this app was built for, as the catalog names systems. Empty
/// on any other system, so no ability reads as running there.
pub const THIS_SYSTEM: &str = if cfg!(target_os = "macos") {
    "macos"
} else if cfg!(target_os = "windows") {
    "windows"
} else if cfg!(target_os = "linux") {
    "linux"
} else {
    ""
};

/// The systems the catalog names, each with the word the person reads, in
/// the order the app says them.
const SYSTEMS: [(&str, &str); 3] = [
    ("macos", "macOS"),
    ("windows", "Windows"),
    ("linux", "Linux"),
];

/// What an ability says of itself; none for another kind of package, or
/// for an ability whose row left its facts out.
pub fn ability_facts(package: &Package) -> Option<&AbilityFacts> {
    package
        .ability
        .as_ref()
        .filter(|_| package.kind == Kind::Ability)
}

/// The words for the systems among `platforms` that the app knows, in
/// [`SYSTEMS`]' order whatever order the catalog sent them in. A name the
/// app doesn't know is passed over: it can't say it, and this app never
/// runs there.
fn system_words(platforms: &[String]) -> Vec<&'static str> {
    SYSTEMS
        .iter()
        .filter(|(name, _)| platforms.iter().any(|platform| platform == name))
        .map(|(_, word)| *word)
        .collect()
}

/// The systems an ability works on, in the reader's words: "macOS only",
/// "macOS and Linux", "macOS, Windows and Linux". Empty when it names none
/// the app knows.
pub fn systems(platforms: &[String]) -> String {
    let words = system_words(platforms);
    match words.as_slice() {
        [one] => format!("{one} only"),
        _ => and_list(&words),
    }
}

/// Whether an ability runs on `system`, named as the catalog names systems.
fn works_on(facts: &AbilityFacts, system: &str) -> bool {
    !system.is_empty() && facts.platforms.iter().any(|platform| platform == system)
}

/// Whether an ability works on the system this app runs on.
pub fn for_this_computer(facts: &AbilityFacts) -> bool {
    works_on(facts, THIS_SYSTEM)
}

/// An ability's row line: what it can do and where it works, or that it
/// doesn't work on this computer and where it does.
pub fn ability_line(facts: &AbilityFacts) -> String {
    ability_line_on(facts, THIS_SYSTEM)
}

/// [`ability_line`] as it reads on `system`.
fn ability_line_on(facts: &AbilityFacts, system: &str) -> String {
    let can = if facts.acts > 0 {
        "Reads and acts"
    } else {
        "Reads only"
    };
    let systems = systems(&facts.platforms);
    if works_on(facts, system) {
        format!("{can} \u{00b7} {systems}")
    } else if systems.is_empty() {
        format!("{can} \u{00b7} {NOT_HERE}")
    } else {
        format!("{can} \u{00b7} {NOT_HERE} ({systems})")
    }
}

/// What an ability can do, in the words its turn-on card uses: "Read (2
/// tools); press, fill and type (1 tool)".
pub fn ability_can(facts: &AbilityFacts) -> String {
    let tools = |n: u64| {
        if n == 1 {
            "1 tool".to_owned()
        } else {
            format!("{n} tools")
        }
    };
    if facts.acts > 0 {
        format!(
            "Read ({}); press, fill and type ({})",
            tools(facts.reads),
            tools(facts.acts)
        )
    } else {
        format!("Read only ({})", tools(facts.reads))
    }
}

/// The side's facts for an ability, each a label and its words: what it
/// can do, then the systems it works on when it names one the app knows.
pub fn ability_rows(facts: &AbilityFacts) -> Vec<(&'static str, String)> {
    let systems = systems(&facts.platforms);
    std::iter::once(("Can", ability_can(facts)))
        .chain((!systems.is_empty()).then_some(("Works on", systems)))
        .collect()
}

/// The side's "Here" fact for `package`. An ability this computer can't
/// run says so whatever the read of what's installed says: installed on
/// the person's other computers, it still does nothing on this one.
pub fn side_here(package: &Package, here: Here<'_>) -> Option<String> {
    side_here_on(package, here, THIS_SYSTEM)
}

/// [`side_here`] as it reads on `system`.
fn side_here_on(package: &Package, here: Here<'_>, system: &str) -> Option<String> {
    match ability_facts(package) {
        Some(facts) if !works_on(facts, system) => Some(NOT_HERE.into()),
        _ => here_fact(here),
    }
}

/// The line the side shows instead of an Install button for an ability
/// this computer can't run: "It works only on macOS. Install it from a
/// computer that runs macOS." None for an ability it can run, and for one
/// that names no system the app knows, since there is no system to name.
pub fn elsewhere(facts: &AbilityFacts) -> Option<String> {
    elsewhere_on(facts, THIS_SYSTEM)
}

/// [`elsewhere`] as it reads on `system`.
fn elsewhere_on(facts: &AbilityFacts, system: &str) -> Option<String> {
    let words = system_words(&facts.platforms);
    (!works_on(facts, system) && !words.is_empty()).then(|| {
        format!(
            "It works only on {}. Install it from a computer that runs {}.",
            and_list(&words),
            or_list(&words)
        )
    })
}

/// The version selected for the fleet, not the one being retired here.
pub fn installed_row<'a>(
    package: &Package,
    installed: Option<&'a Answer<Vec<Installed>>>,
) -> Option<&'a Installed> {
    selection(&package.name, installed).selected()
}

/// The side's version fact: [`version`], or for a package installed at
/// another version than the catalog's, the one installed: "1.0.0
/// installed". The catalog's newer one is the update's to say.
pub fn version_fact(package: &Package, installed: Option<&Installed>, this_year: i32) -> String {
    match installed {
        Some(one)
            if one.version != package.version
                && matches!(one.local, Local::Selected(Readiness::Waiting)) =>
        {
            format!("{} selected", one.version)
        }
        Some(one) if one.version != package.version => format!("{} installed", one.version),
        _ => version(package, this_year),
    }
}

/// The version and the day it was published: "1.0.0, published 7 Dec",
/// with the year when it isn't `this_year`.
pub fn version(package: &Package, this_year: i32) -> String {
    use chrono::Datelike;
    let Ok(at) = chrono::DateTime::parse_from_rfc3339(&package.published_at) else {
        return package.version.clone();
    };
    let day = if at.year() == this_year {
        at.format("%-d %b").to_string()
    } else {
        at.format("%-d %b %Y").to_string()
    };
    format!("{}, published {day}", package.version)
}

/// The kinds of project a project memory pack is for, by their names:
/// "Software engineering projects".
pub fn serves(package: &Package, kinds: Option<&[ProjectKind]>) -> Option<String> {
    let memory = package
        .memory
        .as_ref()
        .filter(|memory| memory.role == "project")?;
    let names: Vec<String> = memory
        .serves
        .iter()
        .map(|domain| crate::wire::projects::kinds::kind_title(domain, kinds))
        .collect();
    (!names.is_empty()).then(|| format!("{} projects", and_list(&names)))
}

/// What the side says of a directory entry's sign-in, for one that signs
/// in.
pub fn sign_in(entry: &Entry) -> Option<String> {
    entry
        .signs_in()
        .then(|| format!("Your {} account, kept in your vault", entry.name))
}

/// What a row of the list stands for, which a pick names.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Pick {
    Package(String),
    /// Connection id on this computer, never a package selection.
    Server(String),
    Entry(String),
    /// A release this computer selected and must approve here, which the
    /// public list doesn't show: by its exact name and version, so a later
    /// version never takes the place of the one picked.
    LocalOnly {
        name: String,
        version: String,
    },
    /// A program set up in this computer's MCP server settings that
    /// CortexKit hasn't installed, by its slug.
    NotInstalled(String),
    /// A local program CortexKit installed, by its connection's id.
    LocalServer(String),
    /// One kept version of a private persona on this computer, by its slot
    /// reference, so another version never takes the place of the one
    /// picked.
    Private(crate::wire::persona_authoring::SlotReference),
}

impl Pick {
    /// The pick of `offer`'s row of its own.
    pub fn local(offer: &local_only::Offer) -> Self {
        Self::LocalOnly {
            name: offer.subject.package.clone(),
            version: offer.subject.version.clone(),
        }
    }
}

/// Arrow keys follow the visible list: private personas, installed MCP
/// servers (by address, then local programs), public packages, unlisted
/// releases awaiting local approval, the programs in this computer's MCP
/// server settings not installed, then the open directory.
pub fn rows(
    private: &[&crate::wire::persona_authoring::private::ListRow],
    servers: &[crate::panes::connections::added::Server<'_>],
    local_servers: &[mcp::LocalServer<'_>],
    packages: &[&Package],
    local: &[&local_only::Offer],
    not_installed: &[&crate::wire::connections::NotAdded],
    entries: &[&Entry],
) -> Vec<Pick> {
    private
        .iter()
        .map(|row| Pick::Private(row.slot().clone()))
        .chain(
            servers
                .iter()
                .map(|server| Pick::Server(server.id().to_owned())),
        )
        .chain(
            local_servers
                .iter()
                .map(|server| Pick::LocalServer(server.id().to_owned())),
        )
        .chain(
            packages
                .iter()
                .map(|package| Pick::Package(package.name.clone())),
        )
        .chain(local.iter().map(|offer| Pick::local(offer)))
        .chain(
            not_installed
                .iter()
                .map(|row| Pick::NotInstalled(row.server.clone())),
        )
        .chain(entries.iter().map(|entry| Pick::Entry(entry.id.clone())))
        .collect()
}

/// What the review of approving a release on this computer shows and the
/// words around it. It separates the reviewed packages that need this
/// computer's approval from those that don't, says what the one approval
/// covers, names an earlier approval still pending that holds another,
/// and gives the Catalog's line for each approval whose outcome isn't known
/// yet. Only the review's own checked facts, and the marks a complete
/// reading of this computer's installed list confirmed, are shown.
pub mod approval {
    use super::review::present::{self, Callout, FlowView, PluginView};
    use super::review::words::{self, Noun};
    use super::review::{Attempt, Attempts, NOT_OURS, Operation, Origin, Outside, Part, Reviewed};
    use crate::wire::projects::kinds::{Installed, Local, Origin as InstalledOrigin};
    use crate::wire::projects::review::PackageRef;

    /// The line in place of the subject's summary when the review holds one
    /// release and it is the one this computer must approve.
    pub const ALREADY_SELECTED: &str = "This version is already selected for your computers.";
    /// The note under the computers of a saved choice while any of them
    /// still needs approval: each Review… covers one computer, and the
    /// person confirms it here.
    pub const EACH_COMPUTER: &str =
        "Each approval covers one computer. You verify it\u{2019}s you on this device.";

    pub fn here_label(name: Option<&str>) -> String {
        match name {
            Some(name) => format!("{name} · This computer"),
            None => "This computer".into(),
        }
    }
    /// The command that shows an approval whose outcome isn't known yet.
    pub const VIEW_STATUS: &str = "View status";

    /// The caption over the reviewed packages this approval doesn't cover.
    pub fn no_approval_needed(computer: &str) -> String {
        format!("No approval needed on {computer}")
    }

    /// The caption over the releases this approval covers.
    pub fn needs_approval(computer: &str) -> String {
        format!("Needs approval on {computer}")
    }

    /// The note under a review whose only release to approve is a flow.
    pub fn covers_flow(version: &str, computer: &str) -> String {
        format!("Only version {version} of this automation will be approved for {computer}.")
    }

    /// The note under every other review: of the one listed version, or of
    /// several.
    pub fn covers_listed(computer: &str, several: bool) -> String {
        if several {
            format!("This approval covers only the listed versions on {computer}.")
        } else {
            format!("This approval covers only the listed version on {computer}.")
        }
    }

    /// What a review says in place of its button while an earlier approval
    /// of an overlapping release, `release`, hasn't ended.
    pub fn pending(release: &PackageRef, computer: &str) -> String {
        format!(
            "An earlier approval for {} {} is still pending on {computer}.",
            release.package, release.version
        )
    }

    /// The Catalog's line for an approval of `release` whose outcome isn't
    /// known yet: "@example/flow-board-tidy 1.0.0 · Approval on Studio".
    pub fn status_line(release: &PackageRef, computer: &str) -> String {
        format!(
            "{} {} \u{b7} Approval on {computer}",
            release.package, release.version
        )
    }

    /// The warning's body for a package not published by CortexKit: "The
    /// publisher is @example. This computer asks you to verify it’s you." Whichever
    /// computer the approval is for, the person confirms it on the device
    /// they review it on.
    pub fn not_ours_body(outside: &Outside, root: &str) -> String {
        let confirm = "This computer asks you to verify it\u{2019}s you.";
        if outside.package == root {
            format!("The publisher is {}. {confirm}", outside.scope)
        } else {
            format!(
                "{} {} is published by {}. {confirm}",
                outside.package, outside.version, outside.scope
            )
        }
    }

    /// The computer an approval names: the name the directory gave this
    /// computer when it was sent, or "this computer".
    pub fn computer_of(attempt: &Attempt) -> &str {
        attempt
            .computer_name
            .as_deref()
            .unwrap_or(words::THIS_COMPUTER)
    }

    /// One reviewed package on a row of its own.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct Release {
        pub release: PackageRef,
        /// The kind of package, as the review names it.
        pub noun: Noun,
        pub skills: Option<present::Fact>,
    }

    impl Release {
        /// Its exact name and version: "@example/persona-cto · 1.0.0".
        pub fn line(&self) -> String {
            format!("{} \u{b7} {}", self.release.package, self.release.version)
        }

        /// Its kind: "Persona".
        pub fn kind(&self) -> String {
            crate::phrases::capitalized(self.noun.word())
        }
    }

    /// One block of the review, in the order the dialog draws them.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub enum Block<'a> {
        /// The line under the package's identity.
        Lead(String),
        Callout(Callout),
        Caption(String),
        Release(Release),
        /// A flow this approval covers: its card, with its exact name and
        /// version under its title ("@example/flow-board-tidy · Version
        /// 1.0.0").
        Flow(FlowView<'a>, String),
        Plugin(PluginView<'a>),
        /// A module's plain report, under its caption.
        Report(&'a str),
        /// What the one approval covers, under everything else.
        Note(String),
    }

    /// The blocks of `reviewed`, a checked review of approving a release on
    /// `computer`, with the exact releases that approval covers as the
    /// review and this computer's installed list both mark them.
    pub fn blocks<'a>(reviewed: &'a Reviewed, computer: &str) -> Vec<Block<'a>> {
        layout(reviewed, reviewed.marked(), computer)
    }

    fn layout<'a>(reviewed: &'a Reviewed, marked: &[PackageRef], computer: &str) -> Vec<Block<'a>> {
        let assessment = reviewed.assessment();
        let root = reviewed.opening().package.as_str();
        let covers = |name: &str, version: &str| {
            marked
                .iter()
                .any(|release| release.package == name && release.version == version)
        };
        // The fleet layout's cards, warnings and reports for the same
        // review: each is placed here under the caption it belongs to.
        let noun = Noun::of_review(&reviewed.review().subject.kind);
        let fleet = present::blocks(reviewed, Operation::ApproveHere, noun);
        let mut blocks = Vec::new();
        match assessment.packages.as_slice() {
            [only] if covers(&only.name, &only.version) => {
                blocks.push(Block::Lead(ALREADY_SELECTED.into()));
            }
            _ => {
                if let Some(line) = assessment.line(root)
                    && !line.summary.trim().is_empty()
                {
                    blocks.push(Block::Lead(line.summary.clone()));
                }
            }
        }
        // As in the fleet layout, a package from the subject's own publisher
        // needs no second warning; only the body names this computer.
        let root_scope = assessment
            .outside
            .iter()
            .find(|outside| outside.package == root)
            .map(|outside| outside.scope.as_str());
        for outside in &assessment.outside {
            if outside.package != root && Some(outside.scope.as_str()) == root_scope {
                continue;
            }
            blocks.push(Block::Callout(Callout {
                label: NOT_OURS.into(),
                body: Some(not_ours_body(outside, root)),
            }));
        }
        for block in &fleet {
            if let present::Block::Callout(callout) = block
                && callout.label != NOT_OURS
            {
                blocks.push(Block::Callout(callout.clone()));
            }
        }
        let release = |line: &super::review::Line| Release {
            release: PackageRef {
                package: line.name.clone(),
                version: line.version.clone(),
            },
            noun: Noun::of_review(&line.kind),
            skills: line.skills(),
        };
        let unmarked: Vec<_> = assessment
            .packages
            .iter()
            .filter(|line| !covers(&line.name, &line.version))
            .collect();
        if !unmarked.is_empty() {
            blocks.push(Block::Caption(no_approval_needed(computer)));
            blocks.extend(
                unmarked
                    .into_iter()
                    .map(|line| Block::Release(release(line))),
            );
        }
        if !marked.is_empty() {
            blocks.push(Block::Caption(needs_approval(computer)));
        }
        for one in marked {
            let card = fleet.iter().find_map(|block| match block {
                present::Block::Flow(view)
                    if view.card.package == one.package && view.card.version == one.version =>
                {
                    Some(Block::Flow(
                        view.clone(),
                        format!("{} \u{b7} Version {}", one.package, one.version),
                    ))
                }
                present::Block::Plugin(view)
                    if view.card.package == one.package && view.card.version == one.version =>
                {
                    // Under this computer's caption the card names itself
                    // and its publisher in full, as every card here does.
                    let mut view = view.clone();
                    view.show_title = true;
                    view.show_publisher = true;
                    Some(Block::Plugin(view))
                }
                _ => None,
            });
            let row = || {
                let line = assessment
                    .packages
                    .iter()
                    .find(|line| line.name == one.package && line.version == one.version);
                Block::Release(Release {
                    release: one.clone(),
                    noun: line.map_or(Noun::Package, |line| Noun::of_review(&line.kind)),
                    skills: line.and_then(|line| line.skills()),
                })
            };
            blocks.push(card.unwrap_or_else(row));
        }
        for part in &assessment.parts {
            if let Part::Report { label, text, .. } = part {
                blocks.push(Block::Caption(label.clone()));
                blocks.push(Block::Report(text));
            }
        }
        let flow = |one: &PackageRef| {
            assessment.packages.iter().any(|line| {
                line.name == one.package && line.version == one.version && line.kind == "flow"
            })
        };
        match marked {
            [] => {}
            [one] if flow(one) => blocks.push(Block::Note(covers_flow(&one.version, computer))),
            _ => blocks.push(Block::Note(covers_listed(computer, marked.len() > 1))),
        }
        blocks
    }

    /// The publisher of `package` at `version` as this computer's installed
    /// list gives it for its selected row: who the dialog names while no
    /// checked review is shown. GitHub skills have no signing publisher.
    pub fn installed_publisher(rows: &[Installed], package: &str, version: &str) -> Option<Origin> {
        rows.iter()
            .find(|row| {
                row.name == package
                    && row.version == version
                    && matches!(row.local, Local::Selected(_))
            })
            .and_then(|row| match &row.origin {
                InstalledOrigin::Github(_) => None,
                InstalledOrigin::Catalog { publisher } => Some(Origin {
                    scope: publisher.scope.clone(),
                    first_party: publisher.first_party(),
                }),
            })
    }

    /// One approval this session sent here whose outcome isn't known yet,
    /// as the Catalog lists it above its packages. The key it went out
    /// under finds it again; it is never shown or spoken.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct StatusLine {
        pub key: String,
        pub words: String,
    }

    /// The Catalog's lines for the approvals here whose outcome isn't known
    /// yet, the latest sent first.
    pub fn status_lines(attempts: &Attempts) -> Vec<StatusLine> {
        attempts
            .unresolved_approvals()
            .map(|attempt| StatusLine {
                key: attempt.tuple.request_key.clone(),
                words: status_line(&attempt.subject(), computer_of(attempt)),
            })
            .collect()
    }

    /// What a review held by `blocker` says in place of its button, when
    /// `blocker` is an approval here. An install or an update that holds a
    /// review leaves its button disabled with no words of its own.
    pub fn pending_words(blocker: &Attempt) -> Option<String> {
        (blocker.tuple.operation == Operation::ApproveHere)
            .then(|| pending(&blocker.subject(), computer_of(blocker)))
    }

    #[cfg(test)]
    mod tests {
        //! The local approval's layout and words, over the service's recorded
        //! approve-here reviews, read through the app's own reader.

        use serde_json::{Value, json};

        use super::*;
        use crate::panes::catalog::review::{
            Answered, Inventory, Now, Opened, Opening, ServiceContinuity,
        };
        use crate::wire::Op;
        use crate::wire::projects::kinds::{Answer, installed_reply};
        use crate::wire::projects::review::{Reply, Review, review_reply};

        const PERSONA: &str = "@example/persona-cto";
        const FLOW: &str = "@example/flow-board-tidy";
        const SKILL: &str = "@example/hello-skill";

        fn v1(name: &str) -> PackageRef {
            PackageRef {
                package: name.into(),
                version: "1.0.0".into(),
            }
        }

        fn opening(subject: &str) -> Opening {
            Opening {
                route: "here".into(),
                operation: Operation::ApproveHere,
                package: subject.into(),
                version: "1.0.0".into(),
                id: 3,
            }
        }

        fn answered() -> Answered {
            Answered {
                route: "here".into(),
                opening: 3,
            }
        }

        /// The recorded reply bytes of `case`.
        fn recorded(case: &str) -> Vec<u8> {
            let rows: Vec<Value> =
                serde_json::from_str(fixture!("catalog-review-v2/approve-here.json")).unwrap();
            rows.into_iter()
                .find(|row| row["case"] == case)
                .unwrap_or_else(|| panic!("no case {case}"))["reply_bytes"]
                .as_str()
                .unwrap()
                .as_bytes()
                .to_vec()
        }

        fn decoded(case: &str) -> Review {
            match review_reply(Op::CatalogReviewPrepare, Ok(recorded(case))) {
                Reply::Read(review) => review,
                other => panic!("{case} is not a review: {other:?}"),
            }
        }

        fn reviewed(subject: &str, case: &str) -> Reviewed {
            Reviewed::new(opening(subject), &answered(), decoded(case))
        }

        /// What each block says, in order, with a flow card by its package
        /// line and title.
        fn said(blocks: &[Block<'_>]) -> Vec<String> {
            blocks
                .iter()
                .map(|block| match block {
                    Block::Lead(words) => format!("lead: {words}"),
                    Block::Callout(callout) => format!(
                        "callout: {}: {}",
                        callout.label,
                        callout.body.as_deref().unwrap_or("")
                    ),
                    Block::Caption(words) => format!("caption: {words}"),
                    Block::Release(release) => {
                        format!("release: {} | {}", release.line(), release.kind())
                    }
                    Block::Flow(view, line) => format!("flow: {line} | {}", view.card.title),
                    Block::Plugin(view) => format!("plugin: {}", view.title),
                    Block::Report(text) => format!("report: {text}"),
                    Block::Note(words) => format!("note: {words}"),
                })
                .collect()
        }

        const PUBLISHER: &str = "callout: Not published by CortexKit: The publisher is @example. This computer asks you to verify it\u{2019}s you.";

        /// The approved `review` picture: the persona needs no approval, its
        /// flow does, and the note covers that flow's version alone.
        #[test]
        fn a_persona_whose_flow_needs_approval_lists_each_under_its_caption() {
            let shown = reviewed(PERSONA, "phone-prepare");
            let blocks = layout(&shown, &[v1(FLOW)], "Studio");
            let said = said(&blocks);
            assert_eq!(said[0], "lead: A chief technology officer");
            assert_eq!(said[1], PUBLISHER);
            assert_eq!(
                said[2..4],
                [
                    "caption: No approval needed on Studio",
                    "release: @example/persona-cto \u{b7} 1.0.0 | Persona",
                ]
            );
            assert_eq!(said[4], "caption: Needs approval on Studio");
            assert!(
                said[5].starts_with("flow: @example/flow-board-tidy \u{b7} Version 1.0.0 | "),
                "{}",
                said[5]
            );
            assert_eq!(
                said[6..],
                ["note: Only version 1.0.0 of this automation will be approved for Studio."]
            );
            // The flow keeps the fleet card's facts, Details and Source code.
            let Block::Flow(view, _) = &blocks[5] else {
                panic!("a flow card");
            };
            assert_eq!(view.facts.len(), 2);
            assert_eq!(view.card.package, FLOW);
        }

        /// The approved `standalone` picture: a skill reviewed alone, which
        /// is the one release to approve.
        #[test]
        fn a_skill_reviewed_alone_is_already_selected_and_covers_the_listed_versions() {
            let shown = reviewed(SKILL, "prepare-before-selection-change");
            assert_eq!(
                said(&layout(&shown, &[v1(SKILL)], "Studio")),
                [
                    format!("lead: {ALREADY_SELECTED}"),
                    PUBLISHER.into(),
                    "caption: Needs approval on Studio".into(),
                    "release: @example/hello-skill \u{b7} 1.0.0 | Skill".into(),
                    "note: This approval covers only the listed version on Studio.".into(),
                ]
            );
        }

        /// A flow reviewed alone is already selected too, and its note names
        /// its own version even though it is a dependency.
        #[test]
        fn a_flow_reviewed_alone_takes_the_narrow_note() {
            let shown = reviewed(FLOW, "prepare-dependency-only");
            let said = said(&layout(&shown, &[v1(FLOW)], "Studio"));
            assert_eq!(said[0], format!("lead: {ALREADY_SELECTED}"));
            assert!(!said.iter().any(|line| line.contains("No approval needed")));
            assert_eq!(
                said.last().unwrap(),
                "note: Only version 1.0.0 of this automation will be approved for Studio."
            );
        }

        /// Two marked releases are both listed under the one caption that
        /// needs approval, and never get the narrow note. Nothing marked
        /// lists nothing as needing approval and has no note.
        #[test]
        fn two_marked_releases_take_the_general_note_and_none_marked_takes_none() {
            let shown = reviewed(PERSONA, "phone-prepare");
            let said_two = said(&layout(&shown, &[v1(FLOW), v1(PERSONA)], "Studio"));
            assert!(
                !said_two
                    .iter()
                    .any(|line| line.contains("No approval needed"))
            );
            let needs = said_two
                .iter()
                .position(|line| line == "caption: Needs approval on Studio")
                .unwrap();
            assert!(said_two[needs + 1].starts_with("flow: @example/flow-board-tidy"));
            assert_eq!(
                said_two[needs + 2],
                "release: @example/persona-cto \u{b7} 1.0.0 | Persona"
            );
            assert_eq!(
                said_two.last().unwrap(),
                "note: This approval covers only the listed versions on Studio."
            );
            let said_none = said(&layout(&shown, &[], "Studio"));
            assert!(!said_none.iter().any(|line| line.contains("Needs approval")));
            assert!(!said_none.iter().any(|line| line.starts_with("note:")));
        }

        /// Without a verified name the words say "this computer", and a
        /// sentence starts with "This computer".
        #[test]
        fn an_unnamed_computer_is_this_computer() {
            let shown = reviewed(SKILL, "prepare-before-selection-change");
            let said = said(&layout(&shown, &[v1(SKILL)], words::THIS_COMPUTER));
            assert_eq!(
                said[1],
                "callout: Not published by CortexKit: The publisher is @example. This computer asks you to verify it\u{2019}s you."
            );
            assert_eq!(said[2], "caption: Needs approval on this computer");
            assert_eq!(
                said[4],
                "note: This approval covers only the listed version on this computer."
            );
        }

        fn installed(rows: Vec<Value>) -> Answer<Vec<Installed>> {
            Answer::Read(
                installed_reply(
                    &serde_json::to_vec(&json!({"result": {"packages": rows}})).unwrap(),
                )
                .unwrap(),
            )
        }

        fn row(name: &str, kind: &str, marked: bool) -> Value {
            let mut row = json!({
                "name": name, "version": "1.0.0", "kind": kind, "pinned": true,
                "here": "unknown", "publisher": {"scope": "@example"},
                "used_by": {"agents": [], "projects": []}
            });
            if marked {
                row["approval_here"] = json!("needed");
            }
            row
        }

        /// Sends the approval of `subject` under `key` from a checked review
        /// of the recorded `case`, on Studio.
        fn send(attempts: &mut Attempts, now: &Now<'_>, subject: &str, case: &str, key: &str) {
            let (mut dialog, asked) = Opened::open_approval(
                opening(subject),
                Noun::Package,
                now.origin.unwrap().clone(),
                Some("Studio".into()),
                &now.inventory,
                None,
                attempts,
            )
            .unwrap();
            dialog.prepared_approval(
                &answered(),
                asked.unwrap().ticket,
                review_reply(Op::CatalogReviewPrepare, Ok(recorded(case))),
                &now.inventory,
                &mut || key.into(),
            );
            let drawn = dialog.drawn(attempts, now);
            dialog.dispatch(&drawn, now, attempts, |_| true).unwrap();
        }

        /// Each approval sent here whose outcome isn't known has a line, the
        /// latest first, naming its release and computer and never its key;
        /// once its outcome is known the line goes. A review an approval
        /// here holds names it; an install holds none with words.
        #[test]
        fn each_pending_approval_has_a_line_the_latest_first_and_names_its_blocker() {
            let answer = installed(vec![row(FLOW, "flow", true), row(SKILL, "skill", true)]);
            let origin = crate::panes::catalog::review::AttemptOrigin {
                connection: 1,
                epoch: 1,
                service: Some(ServiceContinuity {
                    incarnation: "projects-test".into(),
                    watch: 1,
                }),
                computer: Some("studio-id".into()),
            };
            let now = Now {
                origin: Some(&origin),
                connection: Some(1),
                inventory: Inventory {
                    answer: Some(&answer),
                    current: true,
                    revision: 1,
                },
            };
            let mut attempts = Attempts::default();
            assert!(status_lines(&attempts).is_empty());
            send(
                &mut attempts,
                &now,
                FLOW,
                "prepare-dependency-only",
                "first-key",
            );
            send(
                &mut attempts,
                &now,
                SKILL,
                "prepare-before-selection-change",
                "second-key",
            );
            let lines = status_lines(&attempts);
            assert_eq!(
                lines,
                [
                    StatusLine {
                        key: "second-key".into(),
                        words: "@example/hello-skill 1.0.0 \u{b7} Approval on Studio".into(),
                    },
                    StatusLine {
                        key: "first-key".into(),
                        words: "@example/flow-board-tidy 1.0.0 \u{b7} Approval on Studio".into(),
                    },
                ]
            );
            assert!(lines.iter().all(|line| !line.words.contains("key")));
            assert_eq!(
                pending_words(attempts.get("first-key").unwrap()).as_deref(),
                Some(
                    "An earlier approval for @example/flow-board-tidy 1.0.0 is still pending on Studio."
                )
            );
            assert!(attempts.apply_answered(
                "second-key",
                crate::wire::projects::review::apply_reply(Ok(recorded("apply-dependency-only")))
            ));
            assert_eq!(
                status_lines(&attempts)
                    .into_iter()
                    .map(|line| line.key)
                    .collect::<Vec<_>>(),
                ["first-key"]
            );
        }

        /// The publisher named while no review is shown is the selected
        /// row's, never another version's.
        #[test]
        fn the_publisher_comes_from_the_selected_row_only() {
            let mut previous = row(PERSONA, "persona", false);
            previous["version"] = json!("0.9.0");
            previous["pinned"] = json!(false);
            previous["here"] = json!("active");
            previous["publisher"] = json!({"scope": "@other"});
            let Answer::Read(rows) = installed(vec![previous, row(PERSONA, "persona", false)])
            else {
                panic!("read");
            };
            assert_eq!(
                installed_publisher(&rows, PERSONA, "1.0.0"),
                Some(Origin {
                    scope: "@example".into(),
                    first_party: false,
                })
            );
            assert_eq!(installed_publisher(&rows, PERSONA, "0.9.0"), None);
        }
    }
}

#[cfg(test)]
mod tests;
