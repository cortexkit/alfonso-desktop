//! Where the persona editor opens from, and what the Catalog's persona cards
//! show and offer, by rules that hold without a window.
//!
//! The editor opens from the Catalog: Fork… on an installed persona's card
//! makes a copy of it, Edit… on a private persona's card edits that
//! persona, and New persona… starts one from nothing. Any other place may
//! open it too, by naming the computer and saying the editor should hand
//! the person back to it ([`Origin::Caller`]). Each opening is one
//! [`Opening`](crate::panes::persona_authoring::Opening) on one computer
//! over one connection.
//!
//! A card's buttons act only on what the card was drawn for: the same
//! persona, on the same computer, over the same connection ([`pressed`]). A
//! press that lands on a card drawn before the list changed, or before the
//! connection was made again, opens nothing.
//!
//! What the editor's Overview holds and lets the person change is in
//! [`draft`]; its tool groups, skills and flows are in [`lists`], and the
//! read of what the service names and offers for them in [`served`]; what is
//! said of an update of a persona's base is in [`renewals`]; the
//! review of a save, the deletion of a private copy and where a pressed
//! write stands are in [`save`].

pub mod discard;
pub mod draft;
pub mod lists;
mod offers;
pub mod renewals;
pub mod save;
pub mod served;

#[cfg(test)]
mod tests;

pub use offers::Offers;

use crate::panes::catalog::Chip;
use crate::panes::persona_authoring::ComputerId;
use crate::wire::persona_authoring::private::{ForkedFrom, ListRow, PersonaList};
use crate::wire::persona_authoring::{Base, Failure, Refusal, SlotReference};

// --- Words ----------------------------------------------------------------------

/// The button over the Catalog's persona list that starts a new persona.
pub const NEW_PERSONA: &str = "New persona\u{2026}";
pub const EDIT: &str = "Edit\u{2026}";
pub const FORK: &str = "Fork\u{2026}";
pub const PUBLISH: &str = "Publish\u{2026}";
pub const DELETE: &str = "Delete\u{2026}";
/// The caption over a persona card's facts.
pub const ABOUT: &str = "About";
pub const VERSION: &str = "Version";
pub const BASED_ON: &str = "Based on";
pub const AVAILABLE_FOR: &str = "Available for";
pub const COPIED_FROM: &str = "Copied from";
/// The caption over who uses a private persona, under its facts.
pub const USED_BY: &str = "Used by";
/// What a private card says under its facts, whatever it was copied from.
pub const PUBLISH_ONLY_TO_SHARE: &str = "Publish only if you want to share it publicly.";
/// A fact the service says is empty: no base, or copied from nothing.
pub const NONE: &str = "None";
/// A fact the service didn't give. Never "None": that would claim it said so.
pub const UNKNOWN: &str = "\u{2014}";
pub const HIRING_AND_QUICK_SESSIONS: &str = "Hiring and quick sessions";
pub const HIRING_ONLY: &str = "Hiring only";
/// The Catalog persona most Fonsos build on, by its package name.
pub const FONSO_BASE_PACKAGE: &str = "@cortexkit/persona-base";
/// What the person calls that base, and the one built into prefrontal.
pub const FONSO_BASE: &str = "Fonso base";
/// The editor's title for a persona started from nothing.
pub const NEW_TITLE: &str = "New persona";
/// The editor's main button for each way in: a new persona is created, a
/// copy is saved, and an edit is reviewed before it is saved.
pub const CREATE: &str = "Create";
pub const SAVE_COPY: &str = "Save copy";
pub const REVIEW_CHANGES: &str = "Review changes\u{2026}";

/// A computer's name as a sentence uses it, for one whose name isn't known.
const THIS_COMPUTER: &str = "this computer";

/// The computer's name when it has one worth showing.
fn named(computer: Option<&str>) -> Option<&str> {
    computer.map(str::trim).filter(|name| !name.is_empty())
}

/// The line under a private persona's name in the list: "Private · Studio".
pub fn private_line(computer: Option<&str>) -> String {
    match named(computer) {
        Some(name) => format!("Private \u{b7} {name}"),
        None => "Private \u{b7} This computer".into(),
    }
}

/// Where a private persona is kept, under its title on its card and at the
/// editor's foot: "Private on Studio".
pub fn private_on(computer: Option<&str>) -> String {
    format!("Private on {}", named(computer).unwrap_or(THIS_COMPUTER))
}

/// The note on a copy of a Catalog persona: the copy keeps its own text,
/// whatever the original publishes later.
pub fn follows_no_updates(original: &str) -> String {
    format!("A private copy does not follow updates to {original}.")
}

/// The persona a step acts on and where it is kept: "Reviewer · Private on
/// Studio".
pub fn kept_on(title: &str, computer: Option<&str>) -> String {
    format!("{title}  \u{b7}  {}", private_on(computer))
}

/// The question over the confirmation that deletes a private persona.
pub fn delete_title(title: &str) -> String {
    format!("Delete {title}?")
}

// --- The private personas in the Catalog's list ------------------------------------

/// The private personas the Catalog's list shows for `chip` and the words
/// typed: each persona's latest version once, in the service's order. Only
/// the All and Personas chips show them. Earlier versions stay apart in the
/// list the service gave and are never shown in a latest one's place.
pub fn shown_private<'a>(list: &'a PersonaList, chip: Chip, query: &str) -> Vec<&'a ListRow> {
    if !matches!(chip, Chip::All | Chip::Personas) {
        return Vec::new();
    }
    let query = query.trim().to_lowercase();
    list.rows()
        .iter()
        .filter(|row| row.is_latest())
        .filter(|row| {
            query.is_empty()
                || row.title().to_lowercase().contains(&query)
                || row.description().to_lowercase().contains(&query)
                || row.slot().slug.local_name().to_lowercase().contains(&query)
        })
        .collect()
}

// --- A card's facts ------------------------------------------------------------------

/// One line of a card's facts: its label and what the service says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fact {
    pub label: &'static str,
    pub value: String,
}

fn fact(label: &'static str, value: impl Into<String>) -> Fact {
    Fact {
        label,
        value: value.into(),
    }
}

/// What a version builds on, as the person calls it: "None", "Fonso base", or
/// the base by its `title` in the Catalog with its package name after it; a
/// dash when the service didn't say.
pub fn based_on(extends: Option<Option<&Base>>, title: Option<&str>) -> String {
    match extends {
        None => UNKNOWN.into(),
        Some(None) => NONE.into(),
        Some(Some(Base::Builtin)) => FONSO_BASE.into(),
        Some(Some(Base::Catalog(name))) if name.as_str() == FONSO_BASE_PACKAGE => {
            format!("{FONSO_BASE} \u{b7} {FONSO_BASE_PACKAGE}")
        }
        Some(Some(Base::Catalog(name))) => match named(title) {
            Some(title) if title != name.as_str() => format!("{title} \u{b7} {}", name.as_str()),
            _ => name.as_str().into(),
        },
    }
}

/// Where the persona can be used, from what it builds on: a persona with
/// no base serves hiring and quick sessions, one built on Fonso base
/// serves hiring only. Any other base, or none known, is a dash: the
/// service hasn't said, and quick sessions take anything not built on
/// Fonso base, which a base of a base could still be.
pub fn available_for(extends: Option<Option<&Base>>) -> &'static str {
    match extends {
        Some(None) => HIRING_AND_QUICK_SESSIONS,
        Some(Some(Base::Catalog(name))) if name.as_str() == FONSO_BASE_PACKAGE => HIRING_ONLY,
        _ => UNKNOWN,
    }
}

/// The release a copy was made from, by its title when the caller knows
/// it ("Code 2.0.0") and otherwise its package name.
pub fn copied_from(forked: Option<Option<&ForkedFrom>>, title: Option<&str>) -> String {
    match forked {
        None => UNKNOWN.into(),
        Some(None) => NONE.into(),
        Some(Some(release)) => format!(
            "{} {}",
            named(title).unwrap_or(release.name.as_str()),
            release.version.as_str()
        ),
    }
}

/// A private card's facts. `version` is the version's number in words
/// ([`renewals::version_words`]), `base` the Catalog title of what the persona
/// builds on and `title` that of the release it was copied from, when the
/// caller has them.
pub fn private_facts(
    row: &ListRow,
    version: String,
    base: Option<&str>,
    title: Option<&str>,
) -> [Fact; 4] {
    [
        fact(VERSION, version),
        fact(BASED_ON, based_on(row.extends(), base)),
        fact(AVAILABLE_FOR, available_for(row.extends())),
        fact(COPIED_FROM, copied_from(row.forked_from(), title)),
    ]
}

/// The notes under a private card's facts: that a copy doesn't follow its
/// original, when it is one, and, beside a Publish… button (`publishes`),
/// that publishing is only for sharing.
pub fn private_notes(row: &ListRow, title: Option<&str>, publishes: bool) -> Vec<String> {
    let original = match row.forked_from() {
        Some(Some(release)) => Some(named(title).unwrap_or(release.name.as_str()).to_owned()),
        _ => None,
    };
    original
        .map(|original| follows_no_updates(&original))
        .into_iter()
        .chain(publishes.then(|| PUBLISH_ONLY_TO_SHARE.to_owned()))
        .collect()
}

/// An installed Catalog persona's facts. The Catalog's list says nothing
/// of what a persona builds on or was copied from, so only its version shows.
pub fn installed_facts(version: &str) -> [Fact; 1] {
    [fact(VERSION, version)]
}

// --- Reading what a persona is made of ----------------------------------------------

/// Where the read of the version an editor edits, or of the persona it
/// copies, stands while it hasn't filled the editor.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Unread {
    Reading,
    /// It was refused, or no answer came. It goes out again only on the
    /// person's press, or once the connection is back.
    Failed,
    /// It was refused because this package, which the persona needs, isn't
    /// installed. The service refuses a copy for the same reason.
    Missing {
        package: String,
    },
}

impl Unread {
    /// What to say after `failure` of the read.
    pub fn after(failure: &Failure) -> Self {
        match failure {
            Failure::Refused(Refusal::DependencyMissing { package, .. }) => Self::Missing {
                package: package.clone(),
            },
            Failure::Refused(_) | Failure::Unanswered { .. } | Failure::Malformed => Self::Failed,
        }
    }

    /// The line in place of what isn't known yet, for an editor opened on
    /// `start`. A copy can be saved without the read, since the service
    /// copies, unless a package is missing.
    pub fn words(&self, start: &Start) -> String {
        let (title, copies) = match start {
            Start::New => return String::new(),
            Start::Edit { title, .. } => (title, false),
            Start::ForkPrivate { title, .. } | Start::ForkCatalog { title, .. } => (title, true),
        };
        match self {
            Self::Reading => format!("Reading what {title} is made of\u{2026}"),
            Self::Failed if copies => format!(
                "What {title} is made of couldn\u{2019}t be read. Save copy copies it as it is."
            ),
            Self::Failed => format!("What {title} is made of couldn\u{2019}t be read."),
            Self::Missing { package } => format!(
                "{title} needs {package}, which isn\u{2019}t installed on this computer. Install it in Catalog, then try again."
            ),
        }
    }
}

// --- Opening the editor --------------------------------------------------------------

/// What the editor starts on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Start {
    /// A persona made from nothing.
    New,
    /// A copy of an installed Catalog release, by its exact version.
    ForkCatalog { release: ForkedFrom, title: String },
    /// A copy of one kept version of a private persona.
    ForkPrivate { slot: SlotReference, title: String },
    /// A new version of a private persona, edited from this kept version.
    Edit { slot: SlotReference, title: String },
}

impl Start {
    /// The editor's title: "New persona", "Fork Code" or "Edit Reviewer".
    pub fn title(&self) -> String {
        match self {
            Self::New => NEW_TITLE.into(),
            Self::ForkCatalog { title, .. } | Self::ForkPrivate { title, .. } => {
                format!("Fork {title}")
            }
            Self::Edit { title, .. } => format!("Edit {title}"),
        }
    }

    /// The words of the editor's main button.
    pub fn action(&self) -> &'static str {
        match self {
            Self::New => CREATE,
            Self::ForkCatalog { .. } | Self::ForkPrivate { .. } => SAVE_COPY,
            Self::Edit { .. } => REVIEW_CHANGES,
        }
    }
}

/// Where the person goes back to when the editor closes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Origin {
    /// The Catalog's card or button it opened from.
    Catalog,
    /// The place that opened it, which keeps whatever it held (a message
    /// not yet sent, say) untouched while the editor is open.
    Caller,
}

/// One opening of the editor: what it starts on, on which computer, over
/// which connection to that computer, and where it hands back to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub start: Start,
    pub computer: ComputerId,
    pub generation: u64,
    pub origin: Origin,
}

/// The editor's tabs, in their order.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Tab {
    #[default]
    Overview,
    Instructions,
    Tools,
    Skills,
    Flows,
    Options,
}

impl Tab {
    pub const ALL: [Tab; 6] = [
        Tab::Overview,
        Tab::Instructions,
        Tab::Tools,
        Tab::Skills,
        Tab::Flows,
        Tab::Options,
    ];

    pub fn words(self) -> &'static str {
        match self {
            Tab::Overview => "Overview",
            Tab::Instructions => "Instructions",
            Tab::Tools => "Tools",
            Tab::Skills => "Skills",
            Tab::Flows => "Flows",
            Tab::Options => "Options",
        }
    }

    /// The tab `by` places along, stopping at either end.
    pub fn step(self, by: isize) -> Tab {
        let at = Self::ALL.iter().position(|tab| *tab == self).unwrap_or(0);
        Self::ALL[at.saturating_add_signed(by).min(Self::ALL.len() - 1)]
    }
}

// --- A card's buttons ------------------------------------------------------------------

/// What a persona card is about.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Subject {
    /// One kept version of a private persona.
    Private { slot: SlotReference, title: String },
    /// A Catalog persona installed on the computer, at its exact version.
    Installed { release: ForkedFrom, title: String },
}

/// What a card or the New persona… button was drawn for: the persona, if
/// any, and the computer and connection its list came from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Drawn {
    pub computer: ComputerId,
    pub generation: u64,
    pub subject: Option<Subject>,
}

/// A button of a card, or New persona….
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Press {
    New,
    Edit,
    Fork,
    Publish,
    Delete,
}

impl Press {
    pub fn words(self) -> &'static str {
        match self {
            Press::New => NEW_PERSONA,
            Press::Edit => EDIT,
            Press::Fork => FORK,
            Press::Publish => PUBLISH,
            Press::Delete => DELETE,
        }
    }
}

/// The buttons offered for `subject`, the first of them the main one: a
/// private persona is edited, copied, published or deleted; an installed
/// one is only copied; with no persona, only a new one is started.
pub fn presses(subject: Option<&Subject>) -> &'static [Press] {
    match subject {
        None => &[Press::New],
        Some(Subject::Private { .. }) => &[Press::Edit, Press::Fork, Press::Publish, Press::Delete],
        Some(Subject::Installed { .. }) => &[Press::Fork],
    }
}

/// What a press opens.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Opens {
    Editor(Start),
    /// The preparation of a release of this kept version.
    Publish {
        slot: SlotReference,
        title: String,
    },
    /// The confirmation that deletes this kept version.
    Delete {
        slot: SlotReference,
        title: String,
    },
}

/// What `press` on a card drawn as `drawn` opens, when the card as it would
/// be drawn now (`now`) is still the same one: the same persona, on the same
/// computer, over the same connection. Otherwise, or for a button the card
/// doesn't offer, nothing opens.
pub fn pressed(drawn: &Drawn, now: Option<&Drawn>, press: Press) -> Option<Opens> {
    if now != Some(drawn) || !presses(drawn.subject.as_ref()).contains(&press) {
        return None;
    }
    Some(match (&drawn.subject, press) {
        (None, _) => Opens::Editor(Start::New),
        (Some(Subject::Private { slot, title }), Press::Edit) => Opens::Editor(Start::Edit {
            slot: slot.clone(),
            title: title.clone(),
        }),
        (Some(Subject::Private { slot, title }), Press::Fork) => {
            Opens::Editor(Start::ForkPrivate {
                slot: slot.clone(),
                title: title.clone(),
            })
        }
        (Some(Subject::Private { slot, title }), Press::Publish) => Opens::Publish {
            slot: slot.clone(),
            title: title.clone(),
        },
        (Some(Subject::Private { slot, title }), _) => Opens::Delete {
            slot: slot.clone(),
            title: title.clone(),
        },
        (Some(Subject::Installed { release, title }), _) => Opens::Editor(Start::ForkCatalog {
            release: release.clone(),
            title: title.clone(),
        }),
    })
}
