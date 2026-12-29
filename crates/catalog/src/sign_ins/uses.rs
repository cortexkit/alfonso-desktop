//! What each saved sign-in or key is used for, as the vault's groups say,
//! and so under which sections of Sign-ins & keys it is listed. An entry
//! the vault groups for several uses, such as a model provider's key that
//! also searches the web, is listed once under each of them. Every listing
//! stands for the same saved entry: one vault row, which every write names
//! by its id and by its incarnation (the vault's mark of which saving of
//! that id it is), so replacing or removing it under one section changes
//! it under all of them.

use super::rows::{RowAction, RowButton, row_buttons, shown_condition};
use crate::wire::connectors::{Connector, Kind, State};

/// A section of the list, in the order the list shows them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Section {
    AiModels,
    Embeddings,
    Search,
    VoiceMedia,
    CloudServices,
    Communication,
    Other,
}

impl Section {
    /// Every section, in the list's order.
    pub const ALL: [Self; 7] = [
        Self::AiModels,
        Self::Embeddings,
        Self::Search,
        Self::VoiceMedia,
        Self::CloudServices,
        Self::Communication,
        Self::Other,
    ];

    /// The section's place in [`Section::ALL`].
    pub fn index(self) -> usize {
        self as usize
    }

    /// The section's heading, as the list shows it.
    pub fn heading(self) -> &'static str {
        match self {
            Self::AiModels => "AI models",
            Self::Embeddings => "Embeddings",
            Self::Search => "Search",
            Self::VoiceMedia => "Voice & media",
            Self::CloudServices => "Cloud services",
            Self::Communication => "Communication",
            Self::Other => "Other",
        }
    }

    /// A short word for the section in the keys of the window's elements,
    /// so the listings of one key under two sections never share a key.
    /// No word is another's start, so a key made of a word and an id can't
    /// be read as another word and another id.
    pub fn slug(self) -> &'static str {
        match self {
            Self::AiModels => "models",
            Self::Embeddings => "embeddings",
            Self::Search => "search",
            Self::VoiceMedia => "media",
            Self::CloudServices => "cloud",
            Self::Communication => "communication",
            Self::Other => "other",
        }
    }
}

/// One listing of a saved entry: its vault id and the section it is
/// listed under. The listings of one key under two sections differ by
/// their section alone.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Listing {
    pub section: Section,
    pub id: String,
}

impl Listing {
    pub fn new(section: Section, id: impl Into<String>) -> Self {
        Self {
            section,
            id: id.into(),
        }
    }
}

/// The section a vault group puts an entry in, for the groups that name a
/// use. Other groups, such as `antigravity-native`, name none.
fn group_section(group: &str) -> Option<Section> {
    Some(match group {
        "llm-provider" | "llm-gateway" => Section::AiModels,
        "embedding-provider" => Section::Embeddings,
        "web-search" => Section::Search,
        "media-provider" => Section::VoiceMedia,
        "infrastructure" => Section::CloudServices,
        "connector" => Section::Communication,
        _ => return None,
    })
}

/// The section the vault's category alone puts an entry in, as the list
/// grouped entries before it read their groups.
fn category_section(category: Option<&str>) -> Section {
    match category {
        Some("ai_models") => Section::AiModels,
        Some("embeddings") => Section::Embeddings,
        Some("search") => Section::Search,
        Some("infrastructure") => Section::CloudServices,
        Some("communication") => Section::Communication,
        _ => Section::Other,
    }
}

/// The sections that list `row`, in the list's order: one for each use
/// its groups name, with groups naming no use passed over. A row whose
/// groups name no use is listed under its category's section alone; one
/// whose groups name a use is never listed by its category as well, as a
/// key for voice and media alone still reports the AI models category.
pub fn sections(row: &Connector) -> Vec<Section> {
    let mut sections: Vec<Section> = row
        .groups
        .iter()
        .filter_map(|group| group_section(group))
        .collect();
    sections.sort();
    sections.dedup();
    if sections.is_empty() {
        sections.push(category_section(row.category.as_deref()));
    }
    sections
}

/// The section whose listing of `row` shows its plan and offers to set
/// one: its only section, or AI models among several, or else the first
/// other than Search, whose listing shows the searches instead. It comes
/// from every section the row is listed under, so a search that hides
/// some listings never moves it.
pub fn plan_section(row: &Connector) -> Section {
    let sections = sections(row);
    if sections.contains(&Section::AiModels) {
        return Section::AiModels;
    }
    sections
        .iter()
        .copied()
        .find(|section| sections.len() == 1 || *section != Section::Search)
        .unwrap_or(Section::Other)
}

/// Whether `row`'s listing under `section` shows its plan.
pub fn shows_plan(row: &Connector, section: Section) -> bool {
    plan_section(row) == section
}

/// Whether a listing under `section` shows a search provider's searches
/// this month and its monthly limit: only Search's listings do.
pub fn shows_searches(section: Section) -> bool {
    section == Section::Search
}

/// The buttons `row`'s listing under `section` offers, as
/// [`row_buttons`] gives them for the row, but setting a plan only where
/// [`shows_plan`] says the plan is shown.
pub fn buttons(
    row: &Connector,
    section: Section,
    opened: bool,
    catalog_name: Option<&str>,
) -> Vec<RowButton> {
    let mut buttons = row_buttons(row, opened, catalog_name);
    if !shows_plan(row, section) {
        buttons.retain(|button| button.action != RowAction::SetPlan);
    }
    buttons
}

/// A piece of the sentence an opened listing of a shared entry shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Part {
    Words(String),
    /// The heading of another section that lists the same entry, which
    /// the window draws as a link to that listing.
    Section(Section),
}

/// The sentence on an opened listing of an entry listed under several
/// sections, naming the others.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shared {
    pub parts: Vec<Part>,
}

impl Shared {
    /// The sentence as plain words, for its spoken label.
    pub fn sentence(&self) -> String {
        self.parts
            .iter()
            .map(|part| match part {
                Part::Words(words) => words,
                Part::Section(section) => section.heading(),
            })
            .collect()
    }

    /// The other sections the sentence names, in its order.
    pub fn others(&self) -> impl Iterator<Item = Section> + '_ {
        self.parts.iter().filter_map(|part| match part {
            Part::Section(section) => Some(*section),
            Part::Words(_) => None,
        })
    }
}

/// What `row` is called in the sentences about its listings, and the
/// changes made to it here that every listing shares.
fn noun_and_changes(row: &Connector) -> (&'static str, &'static str) {
    match row.kind {
        Kind::Account => ("sign-in", "Signing out or removing it"),
        // A gateway's key can't be replaced once added: it is removed and
        // added again.
        Kind::ApiKey if row.gateway.is_some() => ("gateway", "Removing it"),
        Kind::ApiKey => ("key", "Replacing or removing it"),
        Kind::Unknown => ("entry", "Changing or removing it"),
    }
}

/// "both uses" for two, "all three uses" for more.
fn uses_words(count: usize) -> String {
    let number = match count {
        0..=2 => return "both uses".into(),
        3 => "three",
        4 => "four",
        5 => "five",
        6 => "six",
        _ => "seven",
    };
    format!("all {number} uses")
}

/// `sections` as a list in words: "Search", "Search and Voice & media",
/// "Embeddings, Search and Voice & media". `part` makes each piece.
fn listed<T>(
    sections: &[Section],
    words: impl Fn(&str) -> T,
    part: impl Fn(Section) -> T,
) -> Vec<T> {
    let mut parts = Vec::new();
    for (at, section) in sections.iter().enumerate() {
        if at > 0 {
            parts.push(words(if at + 1 == sections.len() {
                " and "
            } else {
                ", "
            }));
        }
        parts.push(part(*section));
    }
    parts
}

fn joined(sections: &[Section]) -> String {
    listed(sections, str::to_owned, |section| {
        section.heading().to_owned()
    })
    .concat()
}

/// The sentence for `row`'s listing under `section`, when other sections
/// list it too: "This is the same key shown under Search. Replacing or
/// removing it affects both uses."
pub fn shared(row: &Connector, section: Section) -> Option<Shared> {
    let all = sections(row);
    let others: Vec<Section> = all.iter().copied().filter(|one| *one != section).collect();
    if others.is_empty() {
        return None;
    }
    let (noun, changes) = noun_and_changes(row);
    let mut parts = vec![Part::Words(format!("This is the same {noun} shown under "))];
    parts.extend(listed(
        &others,
        |words| Part::Words(words.to_owned()),
        Part::Section,
    ));
    parts.push(Part::Words(format!(
        ". {changes} affects {}.",
        uses_words(others.len() + 1)
    )));
    Some(Shared { parts })
}

/// The line the removal's review adds for an entry listed under several
/// sections, saying it goes from all of them.
pub fn remove_scope(row: &Connector) -> Option<String> {
    let all = sections(row);
    (all.len() > 1).then(|| format!("This removes it from {}.", joined(&all)))
}

/// The line a new key's form adds for a key listed under several
/// sections, saying the new key takes its place under all of them.
pub fn replace_scope(row: &Connector) -> Option<String> {
    let all = sections(row);
    (all.len() > 1 && row.kind == Kind::ApiKey && row.gateway.is_none())
        .then(|| format!("The new key replaces it under {}.", joined(&all)))
}

/// The line a new key's form adds while the old key works: work that began
/// before the change goes on with it. A key that doesn't work leaves no work
/// running.
pub fn replace_running(row: &Connector) -> Option<&'static str> {
    let works = row.status.state == State::Ok && shown_condition(row).is_none();
    (works && row.kind == Kind::ApiKey && row.gateway.is_none())
        .then_some("Work that is running now can still use the old key until it ends.")
}

#[cfg(test)]
mod tests;
