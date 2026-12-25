//! Which rows of a tool list the Catalog's tool area shows while the person
//! searches it or narrows it by state and label, the number beside the
//! area's heading, and what a search that finds nothing says. Searching and
//! filtering only choose which rows are drawn: nothing here changes a tool.

use std::ops::Range;

use super::{BLOCKED, Face, NEEDS_APPROVAL, OFF, ON, label_words};
use crate::wire::connections::tools::{Label, Tool};

// ---- Words

/// The search field's placeholder and spoken name.
pub const SEARCH_TOOLS: &str = "Search tools";
/// The button that opens the filter menu, and the menu's spoken name.
pub const FILTER: &str = "Filter";
/// The heading over the filter menu's states.
pub const STATUS: &str = "Status";
/// The heading over the filter menu's labels.
pub const LABEL: &str = "Label";
pub const ALL_STATUSES: &str = "All statuses";
pub const ALL_LABELS: &str = "All labels";
/// Drawn and spoken at the end of each chosen row of the filter menu.
pub const SELECTED: &str = "Selected";
/// The button inside the search field, and under a search that finds
/// nothing.
pub const CLEAR_SEARCH: &str = "Clear search";
/// Under filters that leave no row, with no search typed.
pub const CLEAR_FILTERS: &str = "Clear filters";
/// Under a search and filters that together leave no row.
pub const CLEAR_SEARCH_AND_FILTERS: &str = "Clear search and filters";
/// The heading of a search or filter that leaves no row.
pub const NO_MATCHES: &str = "No matching tools";
/// Under [`NO_MATCHES`] when only a search narrows the rows.
pub const TRY_ANOTHER_NAME: &str = "Try a different name or clear the search.";
/// Under [`NO_MATCHES`] when a filter narrows the rows.
pub const TRY_ANOTHER_FILTER: &str = "Try a different search or filter.";

/// The line over a tool's description, naming whose words they are: the
/// plugin's title or the added server's name.
pub fn description_from(owner: &str) -> String {
    format!("Description from {owner}")
}

// ---- Filters

/// Which tool states the area shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum StatusFilter {
    #[default]
    All,
    On,
    Off,
    NeedsApproval,
    Blocked,
}

impl StatusFilter {
    /// The menu's choices, in the order it lists them.
    pub const CHOICES: [Self; 5] = [
        Self::All,
        Self::On,
        Self::Off,
        Self::NeedsApproval,
        Self::Blocked,
    ];

    pub fn words(self) -> &'static str {
        match self {
            Self::All => ALL_STATUSES,
            Self::On => ON,
            Self::Off => OFF,
            Self::NeedsApproval => NEEDS_APPROVAL,
            Self::Blocked => BLOCKED,
        }
    }

    /// Whether a row whose state reads as `face` shows. A state this app
    /// can't read shows only under All statuses, never as one it isn't.
    pub fn keeps(self, face: &Face) -> bool {
        match self {
            Self::All => true,
            Self::On => face.status == ON,
            Self::Off => face.status == OFF,
            Self::NeedsApproval => face.status == NEEDS_APPROVAL,
            Self::Blocked => face.status == BLOCKED,
        }
    }
}

/// Which tool labels the area shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LabelFilter {
    #[default]
    All,
    Read,
    Write,
    Destructive,
    Unclassified,
}

impl LabelFilter {
    /// The menu's choices, in the order it lists them.
    pub const CHOICES: [Self; 5] = [
        Self::All,
        Self::Read,
        Self::Write,
        Self::Destructive,
        Self::Unclassified,
    ];

    /// The label this choice keeps; none for All labels.
    fn label(self) -> Option<Label> {
        match self {
            Self::All => None,
            Self::Read => Some(Label::Read),
            Self::Write => Some(Label::Write),
            Self::Destructive => Some(Label::Destructive),
            Self::Unclassified => Some(Label::Unclassified),
        }
    }

    pub fn words(self) -> &'static str {
        self.label().map_or(ALL_LABELS, label_words)
    }

    /// Whether a tool labelled `label` shows. A label this app can't read
    /// shows only under All labels.
    pub fn keeps(self, label: Label) -> bool {
        self.label().is_none_or(|kept| kept == label)
    }
}

/// The state and the label the area shows; both must keep a row for it to
/// show.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Filters {
    pub status: StatusFilter,
    pub label: LabelFilter,
}

impl Filters {
    /// Whether either filter leaves rows out.
    pub fn on(self) -> bool {
        self != Self::default()
    }

    /// Whether `tool`, whose row reads as `face`, shows.
    pub fn keeps(self, tool: &Tool, face: &Face) -> bool {
        self.status.keeps(face) && self.label.keeps(tool.label)
    }

    /// What a screen reader hears of the Filter button: its name, and the
    /// filters on, if any.
    pub fn spoken(self) -> String {
        let chosen: Vec<&str> = [
            (self.status != StatusFilter::All).then(|| self.status.words()),
            (self.label != LabelFilter::All).then(|| self.label.words()),
        ]
        .into_iter()
        .flatten()
        .collect();
        if chosen.is_empty() {
            FILTER.into()
        } else {
            format!("{FILTER}, showing {}", chosen.join(" and "))
        }
    }
}

// ---- Search

/// A search as typed, ready to compare: without the spaces around it, and
/// in lower case letter by letter, so any case finds it. A blank search
/// finds every tool.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Query(String);

impl Query {
    pub fn new(typed: &str) -> Self {
        Self(typed.trim().chars().flat_map(char::to_lowercase).collect())
    }

    pub fn is_blank(&self) -> bool {
        self.0.is_empty()
    }

    /// Whether the tool's title or its name holds the search, whatever the
    /// case of either. Its description is not searched.
    pub fn finds(&self, tool: &Tool) -> bool {
        self.is_blank() || self.mark(&tool.title).is_some() || self.mark(&tool.name).is_some()
    }

    /// Where the search first stands in `words`, as a range of `words`'s
    /// own bytes, so the words can be drawn with it marked; none for a
    /// blank search or one not found. Letters are compared one at a time in
    /// lower case, as [`Query::new`] lowers the search.
    pub fn mark(&self, words: &str) -> Option<Range<usize>> {
        if self.is_blank() {
            return None;
        }
        for (start, _) in words.char_indices() {
            let mut lowered = String::new();
            for (offset, letter) in words[start..].char_indices() {
                lowered.extend(letter.to_lowercase());
                if lowered == self.0 {
                    return Some(start..start + offset + letter.len_utf8());
                }
                if !self.0.starts_with(lowered.as_str()) {
                    break;
                }
            }
        }
        None
    }
}

/// Where in `tools` the rows the area shows stand, in the list's order:
/// those `query` finds and `filters` keep.
pub fn find(tools: &[Tool], query: &Query, filters: Filters) -> Vec<usize> {
    tools
        .iter()
        .enumerate()
        .filter(|(_, tool)| query.finds(tool) && filters.keeps(tool, &super::face(tool)))
        .map(|(at, _)| at)
        .collect()
}

/// The number beside the heading. `total` is the list's count when it can
/// be trusted ([`super::shared::View::count`]); `shown` is how many rows
/// the search and filters leave, and `narrowed` whether either is on.
/// Whole, the list says its count or nothing; narrowed, how many of all
/// show, or how many match when the count can't be trusted.
pub fn count_words(shown: usize, total: Option<usize>, narrowed: bool) -> Option<String> {
    match (narrowed, total) {
        (false, total) => total.map(|total| total.to_string()),
        (true, Some(total)) => Some(format!("{shown} of {total}")),
        (true, None) => Some(format!("{shown} matching")),
    }
}

/// What the area says under [`NO_MATCHES`], and the words of the button
/// that clears what narrowed the rows: the search, the filters, or both.
pub fn no_matches(searching: bool, filtering: bool) -> (&'static str, &'static str) {
    match (searching, filtering) {
        (_, false) => (TRY_ANOTHER_NAME, CLEAR_SEARCH),
        (false, true) => (TRY_ANOTHER_FILTER, CLEAR_FILTERS),
        (true, true) => (TRY_ANOTHER_FILTER, CLEAR_SEARCH_AND_FILTERS),
    }
}

#[cfg(test)]
mod tests;
