//! The page a person sees in place of the views Focus, Chats and Fleet while
//! they have no active Fonso: two steps to the first one, connecting an AI
//! plan and hiring. This module says when the page shows, which rows and
//! choices it has and in which words. The page sends nothing: its buttons
//! open the Add dialog of Sign-ins & keys and New Fonso, whose own presses
//! do the writing.
//!
//! The page must never greet somebody who has Fonsos, so [`page`] asks for
//! proof: the list of Fonsos was read whole, its last read didn't fail, and
//! every connected computer answers. Anything less leaves the views as they
//! are, which say themselves what they wait for.

use crate::model::{Place, Source};
use crate::sign_ins::rows::{identity, shown_condition};
use crate::sign_ins::{row_name, uses};
use crate::wire::Link;
use crate::wire::connectors::{Connector, Kind, State};
use crate::wire::fleet::Fleet;
use crate::wire::login::{Provider, key_name};
use crate::wire::projects::Listing;

use super::hire::{self, Folders};
use super::new_alfonso::{Space, Spot};
use super::projects as places;

#[cfg(test)]
mod tests;

/// The widest the page's column stands, in points.
pub const WIDTH: f32 = 560.;

pub const WELCOME: &str = "Welcome to Alfonso";
pub const WELCOME_LINE: &str =
    "Two steps to your first Fonso, an AI partner that you work with over time.";
pub const NO_ACTIVE: &str = "No active Fonso";
pub const NO_ACTIVE_LINE: &str = "Make a new one, or open one you archived.";

/// Under the welcome's line on a person's further computer, whose Fonsos are
/// on another one already: they need no new Fonso, only their account.
pub const HAVE_FONSOS: &str = "Do you have Fonsos on another computer?";
pub const JOIN_ACCOUNT: &str = "Add this computer to your account";

pub const CONNECT: &str = "Connect an AI plan";
pub const CONNECT_LINE: &str =
    "Your Fonsos think with it. The sign-in stays in the vault on this computer.";
pub const MAKE_FIRST: &str = "Make your first Fonso";
/// Step 2's title once there have been Fonsos.
pub const MAKE_NEW: &str = "Make a new Fonso";

pub const SIGN_IN: &str = "Sign in\u{2026}";
pub const ADD: &str = "Add\u{2026}";
pub const ANOTHER: &str = "Another provider, or an API key";
/// The button of a sign-in that stopped working: it is put right where every
/// sign-in is kept.
pub const OPEN_SIGN_INS: &str = "Open Sign-ins & keys";
pub const READING_VAULT: &str = "Reading the vault\u{2019}s list\u{2026}";

/// Under step 2's title once its choices can be pressed.
pub const CHOOSE: &str = "You can still change everything before you hire.";
pub const PLAN_FIRST: &str = "Connect a plan first.";
pub const CHECKING: &str = "Checking which models you can use\u{2026}";
/// Routing listed no model though a sign-in is there. It gives no reason with
/// an empty list, so the page says what the empty list means.
pub const NO_MODEL: &str = "None of your sign-ins gives a model that a chat can use here.";

pub const LATER: &str = "Later, when you like:";

/* ------------------------------------------------------- when it shows */

/// Why the page shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    /// There is no Fonso at all.
    Welcome,
    /// There are some, and every one is archived.
    Archived,
}

/// What is known of the other computers connected to this one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Others {
    /// Whether there are any isn't known: the account is still opening, or
    /// can't be opened.
    Unread,
    /// One of them doesn't answer now, so what it holds isn't known.
    Silent,
    /// There are none, or each of them answers.
    Answer,
}

/// Whether the app shows the page. Off while it isn't finished: the views
/// then stand empty, as before.
const OFFERED: bool = false;

/// [`OFFERED`], and always in tests.
fn offered() -> bool {
    OFFERED || cfg!(any(test, feature = "test-support"))
}

/// Whether the page stands in place of the views, and as which. `place` is
/// where a Fonso lives, once Entorhinal has said; one whose place isn't known
/// counts as active. `hired` is a Fonso just hired that the list of Fonsos
/// doesn't hold yet: the views are back for it at once.
pub fn page<'a>(
    source: Source,
    link: &Link,
    fleet: &Fleet,
    others: Others,
    place: impl Fn(&str) -> Option<&'a Place>,
    hired: Option<&str>,
) -> Option<Page> {
    let known = offered()
        && source == Source::Live
        && link.is_connected()
        && fleet.read
        && fleet.failed.is_none()
        && others == Others::Answer
        && hired.is_none();
    if !known {
        return None;
    }
    if fleet.agents.is_empty() {
        return Some(Page::Welcome);
    }
    fleet
        .agents
        .keys()
        .all(|agent| place(agent).is_some_and(Place::is_archived))
        .then_some(Page::Archived)
}

impl Page {
    pub fn title(self) -> &'static str {
        match self {
            Self::Welcome => WELCOME,
            Self::Archived => NO_ACTIVE,
        }
    }

    pub fn line(self) -> &'static str {
        match self {
            Self::Welcome => WELCOME_LINE,
            Self::Archived => NO_ACTIVE_LINE,
        }
    }

    /// Whether step 1 stands on the page. Somebody who has archived Fonsos
    /// connected a plan long ago, so it comes back only when none is left.
    pub fn connects(self, plan: Option<bool>) -> bool {
        self == Self::Welcome || plan == Some(false)
    }

    /// Step 2's title.
    pub fn make(self) -> &'static str {
        match self {
            Self::Welcome => MAKE_FIRST,
            Self::Archived => MAKE_NEW,
        }
    }
}

/* -------------------------------------------------------- step 1: a plan */

/// The sign-ins that stand first when the vault offers them: the id of the
/// vault's entry, and the name the row shows.
pub const FIRST_SIGN_INS: [(&str, &str); 3] = [
    ("chatgpt:openai", "ChatGPT"),
    ("oauth:anthropic", "Claude"),
    ("oauth:google", "Google"),
];

/// One line of step 1.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plan {
    /// The vault's catalog entry its button opens the Add dialog at, or for
    /// something connected another way, the id of its row in the vault.
    pub id: String,
    pub name: String,
    pub state: PlanState,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PlanState {
    /// Nothing is there yet: the row has its Sign in button.
    Open,
    /// It is there and works, in these words.
    Done(String),
    /// It is there and doesn't work, for the reason these words give. `row`
    /// is its id in the vault.
    Broken { words: String, row: String },
}

fn for_models(row: &Connector) -> bool {
    uses::sections(row).contains(&uses::Section::AiModels)
}

fn works(row: &Connector) -> bool {
    row.status.state == State::Ok && shown_condition(row).is_none()
}

/// Whether the vault holds a working sign-in or key for an AI provider; none
/// while its list isn't read.
pub fn has_plan(rows: Option<&[Connector]>) -> Option<bool> {
    Some(rows?.iter().any(|row| for_models(row) && works(row)))
}

/// "Signed in as ada@example.com", "Signed in" where the vault knows no name,
/// and "Key added" for a key.
fn done(row: &Connector, more: usize) -> String {
    let words = match (row.kind, identity(row)) {
        (Kind::ApiKey, _) => return "Key added".into(),
        (_, Some(name)) => format!("Signed in as {name}"),
        (_, None) => "Signed in".into(),
    };
    match more {
        0 => words,
        more => format!("{words} and {more} more"),
    }
}

/// Step 1's lines: the three first sign-ins as far as the vault offers them,
/// then whatever else is connected and works.
pub fn plans(providers: &[Provider], rows: &[Connector]) -> Vec<Plan> {
    let mut plans = Vec::new();
    let first = |row: &Connector| {
        FIRST_SIGN_INS
            .iter()
            .any(|(entry, _)| key_name::holds_key(entry, [row.id.as_str()]))
    };
    for (entry, name) in FIRST_SIGN_INS {
        if !providers.iter().any(|provider| provider.id == entry) {
            continue;
        }
        let held: Vec<&Connector> = rows
            .iter()
            .filter(|row| key_name::holds_key(entry, [row.id.as_str()]))
            .collect();
        let working: Vec<&&Connector> = held.iter().filter(|row| works(row)).collect();
        let state = match (working.first(), held.first()) {
            (Some(row), _) => PlanState::Done(done(row, working.len() - 1)),
            (None, Some(row)) => PlanState::Broken {
                words: crate::sign_ins::rows::row_status(row, None)
                    .line
                    .map_or_else(|| "Not working".into(), |line| line.into_owned()),
                row: row.id.clone(),
            },
            (None, None) => PlanState::Open,
        };
        plans.push(Plan {
            id: entry.into(),
            name: name.into(),
            state,
        });
    }
    let others = rows
        .iter()
        .filter(|row| for_models(row) && works(row) && !first(row));
    plans.extend(others.map(|row| Plan {
        id: row.id.clone(),
        name: row_name(row).into(),
        state: PlanState::Done(done(row, 0)),
    }));
    plans
}

/* ------------------------------------------------------ step 2: a Fonso */

/// What Routing said of the models one harness can run.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Models {
    /// It hasn't answered yet.
    #[default]
    Reading,
    Listed {
        any: bool,
    },
    /// It refused or can't be reached, in words for the person.
    Failed(String),
}

/// How the list of workspaces and projects stands, which a new Fonso's place
/// is worked out from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Registry {
    Reading,
    Unread,
    Read,
}

/// Whether step 2 can be done now, or the line that says why not.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Ready {
    /// It can, on this harness: an index into the harnesses New Fonso offers.
    On(usize),
    Not(String),
}

impl Ready {
    pub fn on(&self) -> bool {
        matches!(self, Self::On(_))
    }
}

/// Step 2's state, from Routing's answer for each harness New Fonso offers,
/// in its order, whether a plan is connected (none while the vault's list
/// isn't read), and the registry.
pub fn ready(models: &[Models], plan: Option<bool>, registry: Registry) -> Ready {
    let not = |words: &str| Ready::Not(words.into());
    if let Some(at) = models
        .iter()
        .position(|models| *models == Models::Listed { any: true })
    {
        return match registry {
            Registry::Read => Ready::On(at),
            Registry::Reading => not(super::new_alfonso::READING),
            Registry::Unread => not(super::new_alfonso::UNREAD),
        };
    }
    if plan == Some(false) {
        return not(PLAN_FIRST);
    }
    if plan.is_none() || models.contains(&Models::Reading) {
        return not(CHECKING);
    }
    // One harness that can't be asked says nothing of the others: its reason
    // stands only when none of them gave a list.
    if models.contains(&Models::Listed { any: false }) {
        return not(NO_MODEL);
    }
    models
        .iter()
        .find_map(|models| match models {
            Models::Failed(why) => Some(Ready::Not(why.clone())),
            _ => None,
        })
        .unwrap_or_else(|| not(NO_MODEL))
}

/// The two Fonsos a person can start with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum First {
    Assistant,
    Partner,
}

/// The Catalog package of the persona Assistant. The name comes from Agent
/// Coordination's starter list, the personas it brings to every new computer.
const ASSISTANT_PERSONA: &str = "@cortexkit/persona-assistant";
const PARTNER_PERSONA: &str = "@cortexkit/persona-swe-head";

/// What New Fonso opens with for one of the two.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Persona {
    pub package: &'static str,
    /// What the form calls it while it isn't installed here.
    pub title: &'static str,
}

impl First {
    pub const ALL: [Self; 2] = [Self::Assistant, Self::Partner];

    pub fn title(self) -> &'static str {
        match self {
            Self::Assistant => "Personal assistant",
            Self::Partner => "Project partner",
        }
    }

    pub fn line(self) -> &'static str {
        match self {
            Self::Assistant => "Helps with everyday work. Needs no folder.",
            Self::Partner => "Works on code in a folder you choose.",
        }
    }

    pub fn persona(self) -> Persona {
        match self {
            Self::Assistant => Persona {
                package: ASSISTANT_PERSONA,
                title: "Assistant",
            },
            Self::Partner => Persona {
                package: PARTNER_PERSONA,
                title: "Software Head",
            },
        }
    }
}

/// The workspace and the project of a personal assistant.
pub const PERSONAL: &str = "Personal";
/// The workspace a project partner's folder goes into when there is none yet.
pub const PROJECTS: &str = "Projects";
/// The name a personal assistant starts with, which the person can change.
const ASSISTANT_NAME: &str = "Assistant";

fn same(name: &str, wanted: &str) -> bool {
    name.trim().eq_ignore_ascii_case(wanted)
}

fn listed_space(list: &Listing, wanted: impl Fn(&str) -> bool) -> Option<Space> {
    list.workspaces.iter().flatten().find_map(|space| {
        let id = space.workspace_id.as_deref().filter(|id| !id.is_empty())?;
        wanted(&space.name).then(|| Space::Listed {
            id: id.into(),
            name: space.name.clone(),
        })
    })
}

/// Where a personal assistant goes: the workspace Personal and its project
/// Personal, with no folder. Those the registry already lists are used, as
/// after a hire that stopped halfway; but a project somebody already heads,
/// archived or not, keeps its head, and the new Fonso gets a project of the
/// next free name.
pub fn assistant_place(list: &Listing, fleet: &Fleet) -> (Space, Spot) {
    let space = listed_space(list, |name| same(name, PERSONAL)).unwrap_or_else(|| Space::New {
        name: PERSONAL.into(),
    });
    let Space::Listed { id, .. } = &space else {
        return (space, new_personal(PERSONAL.into()));
    };
    let projects: Vec<_> = list
        .projects
        .iter()
        .flatten()
        .filter(|project| project.workspace_id.as_deref() == Some(id.as_str()))
        .collect();
    let mut number = 1;
    let spot = loop {
        let name = if number == 1 {
            PERSONAL.to_owned()
        } else {
            format!("{PERSONAL} {number}")
        };
        let Some(project) = projects.iter().find(|project| same(&project.name, &name)) else {
            break new_personal(name);
        };
        let free = places::tree(fleet, project).is_some_and(|tree| tree.head.is_none());
        if let Some(id) = project.id().filter(|_| free) {
            break Spot::Project {
                id: id.into(),
                name: project.name.clone(),
            };
        }
        number += 1;
    };
    (space, spot)
}

fn new_personal(name: String) -> Spot {
    Spot::NewProject { name, folder: None }
}

/// The workspace a project partner's folder goes into: the one there is, when
/// there is exactly one, or one called Projects, made if need be.
pub fn partner_space(list: &Listing) -> Space {
    let count = list.workspaces.iter().flatten().count();
    listed_space(list, |name| count == 1 || same(name, PROJECTS)).unwrap_or_else(|| Space::New {
        name: PROJECTS.into(),
    })
}

/// The name a personal assistant's form starts with: Assistant, with a number
/// when a Fonso in `taken` has it.
pub fn assistant_name(taken: &[&str]) -> String {
    hire::first_name(
        &hire::Place::project("", ASSISTANT_NAME, None, Folders::Private),
        taken,
    )
}

/* ---------------------------------------------------------------- later */

/// The quiet links at the page's foot, in their order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Later {
    Archive,
    Phone,
    Backup,
    Account,
    /// Chats a scan found in Magic Context 0.49, the version before this one.
    OldChats,
}

impl Later {
    pub fn words(self) -> &'static str {
        match self {
            Self::Archive => "Open the archive",
            Self::Phone => "Add a phone",
            Self::Backup => "Turn on backup",
            Self::Account => "Sign in to a CortexKit account",
            Self::OldChats => "Bring chats from Magic Context 0.49\u{2026}",
        }
    }
}

/// Whether the page asks first, above its steps, if the person has Fonsos on
/// another computer: on the welcome, while this app is in no account.
pub fn asks_for_account(page: Page, in_account: bool) -> bool {
    page == Page::Welcome && !in_account
}

/// Which links show: the account's only while this app is in none and the page
/// doesn't ask for it above, and the old chats only when a scan found some.
pub fn later(page: Page, in_account: bool, old_chats: bool) -> Vec<Later> {
    let mut links = Vec::new();
    if page == Page::Archived {
        links.push(Later::Archive);
    }
    links.extend([Later::Phone, Later::Backup]);
    if !in_account && !asks_for_account(page, in_account) {
        links.push(Later::Account);
    }
    if old_chats {
        links.push(Later::OldChats);
    }
    links
}
