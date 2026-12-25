//! What Budgets' page and its review need to know of a whole budget list
//! besides its comparison: whether the current read shows this computer's
//! own copy of it, what the shared list holds for an entry, whether the
//! list can go back to the shared one now, and which lists a draft holds.

use serde_json::Value;

use super::super::super::named_maps::{Category, Kind, Refusal};
use super::super::super::{Scope, draft, settings};
use super::super::entry_limits;
use super::words::{Defaults, Side};
use super::{Comparison, comparison, current_pair};
use crate::panes::settings::editing::Draft;
use crate::panes::settings::levels::Reads;
use crate::panes::settings::state::SettingsState;
use crate::wire::settings::Level;

/// A marked list as the current, matched read shows it: this computer's
/// own copy if it keeps one, and the shared list.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Standing<'a> {
    pub category: Category,
    pub local: Option<&'a Value>,
    pub shared: Option<&'a Value>,
}

impl Standing<'_> {
    /// Whether this computer keeps its own copy of the list.
    pub fn is_local(&self) -> bool {
        self.local.is_some()
    }

    /// For an entry of this computer's own copy whose amounts differ from
    /// the shared list's: what the shared list holds, as the line under its
    /// name ends.
    pub fn detail(&self, id: &str) -> Option<String> {
        let local = self.local?;
        super::words::shared_detail(
            self.category,
            local.get(id),
            self.shared.and_then(|shared| shared.get(id)),
        )
    }
}

/// The list's standing, only while the settings mark it as shared and a
/// current read of both this computer's settings and the shared ones
/// agrees. A list that can't be read that way has none: the page says
/// nothing about it rather than guess.
pub fn standing<'a>(
    state: &'a SettingsState,
    reads: &'a Reads,
    category: Category,
) -> Option<Standing<'a>> {
    let key = settings::key();
    let schema = state.schemas.get(&key.module_id)?.as_ref().ok()?;
    if !category.marked(schema) {
        return None;
    }
    let pair = reads.pair(state, &key)?;
    let shared = category.shared_preview(schema, pair).ok()?;
    let local = Level::User.document(&pair.shown)?.pointer(category.path());
    Some(Standing {
        category,
        local,
        shared,
    })
}

/// Whether the list can go back to the shared one now: a current read
/// shows this computer's own copy, and the draft holds nothing else that
/// the switch would carry along.
pub fn restorable(state: &SettingsState, reads: &Reads, category: Category) -> bool {
    standing(state, reads, category).is_some_and(|standing| standing.is_local())
        && state
            .drafts
            .get(&settings::key())
            .is_none_or(Draft::is_empty)
}

/// The lists the draft changes, in the page's order.
pub fn lists(draft: &Draft) -> Vec<Category> {
    Category::ALL
        .into_iter()
        .filter(|category| draft.named_map_intent(*category).is_some())
        .collect()
}

/// The one list the draft changes, when it changes nothing else.
pub fn sole(draft: &Draft) -> Option<Category> {
    let [category] = lists(draft)[..] else {
        return None;
    };
    let path = category.path();
    (draft.media_record().is_none()
        && draft.held().iter().all(|edit| edit.path == path)
        && draft.issues().keys().all(|at| at == path))
    .then_some(category)
}

/// Whether the draft holds nothing but the switch of `category` back to
/// the shared list.
pub fn sole_restore(draft: &Draft, category: Category) -> bool {
    sole(draft) == Some(category)
        && draft
            .named_map_intent(category)
            .is_some_and(|intent| intent.kind() == Kind::Restore)
}

/// Why a list can't be compared or saved, in words for the person.
pub fn refusal_words(refusal: Refusal) -> &'static str {
    refusal.words()
}

/// The two sides of a list's comparison: the default limits for every
/// Alfonso (an agent the person runs) as saved, then as the draft leaves
/// them. An Alfonso's period with no amount of its own takes these.
pub fn sides(state: &SettingsState, category: Category) -> [Side; 2] {
    let saved = draft::saved_limits(state, &Scope::EveryAlfonso);
    let new: Defaults = match draft::entry(state, &settings::object(&Scope::EveryAlfonso)) {
        Some(action) => Some(entry_limits(&action)),
        None => saved,
    };
    [Side::new(category, saved), Side::new(category, new)]
}

/// Every entry and period of both lists a switch back compares, the ones
/// with the same amounts included, from the current read; none while that
/// read can't show the shared list.
pub fn whole_restore(
    state: &SettingsState,
    reads: &Reads,
    category: Category,
) -> Option<Comparison> {
    let key = settings::key();
    let draft = state.drafts.get(&key)?;
    let intent = draft
        .named_map_intent(category)
        .filter(|intent| intent.kind() == Kind::Restore && !intent.is_stale())?;
    let schema = state.schemas.get(&key.module_id)?.as_ref().ok()?;
    let pair = current_pair(state, reads, &key).ok()?;
    let shared = category.shared_preview(schema, pair).ok()?;
    Some(comparison(intent.starting_user(), shared, None, true))
}

#[cfg(test)]
#[path = "page_tests.rs"]
mod tests;
