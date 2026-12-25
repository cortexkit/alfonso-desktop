//! Whether an Alfonso may also make changes through an ability, such as
//! creating an event in a calendar it reads: the tick that lets it, what is
//! saved of it, and whether a save gives the Alfonso anything it doesn't have.

use super::{Abilities, Ability, Change, ChangeKind, Choices, selections};
use crate::wire::ability_access::Reader;
use crate::wire::card_picks::Selections;

/// What the tick says.
pub const CHANGES: &str = "It can make changes";

/// The tick under an ability that is on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChangesTick {
    pub on: bool,
    /// Whether a press changes it.
    pub checkable: bool,
    /// Where it may make changes, and that the Alfonso asks first.
    pub detail: String,
    /// What a screen reader says of it: a page can show one under each of
    /// several abilities.
    pub label: String,
}

/// Whether a save of an ability gives the Alfonso anything it doesn't have,
/// so that the person must pass this computer's check. One that turns changes
/// off, or leaves them as they are, and picks nothing that isn't already
/// saved gives nothing. `saved` is what the ability reaches now, none while it
/// is off or can't be told, and `could` whether it may make changes now.
pub fn gives(saved: Option<&Selections>, could: bool, picks: &Selections, changes: bool) -> bool {
    let Some(saved) = saved else {
        return true;
    };
    let new = |(key, ids): (&String, &Vec<String>)| {
        let had = saved.get(key).map_or(&[][..], Vec::as_slice);
        ids.iter().any(|id| !had.contains(id))
    };
    changes && !could || picks.iter().any(new)
}

/// What the row says once only the access was saved.
pub(super) fn only_reading(title: &str) -> String {
    format!("{title} is on, but only for reading. Turn changes on again to try once more.")
}

/// Where an ability may make changes: only in what the person picked for it.
/// Calendar, Contacts and Reminders are named by their packages, any other by
/// what its lists list, when they say.
fn place(ability: &str, noun: Option<&str>) -> String {
    let known = [
        (Reader::Calendar, "calendars"),
        (Reader::Contacts, "contacts"),
        (Reader::Reminders, "lists"),
    ]
    .into_iter()
    .find_map(|(reader, plural)| (reader.ability() == ability).then_some(plural.to_owned()));
    match known.or_else(|| noun.map(|noun| format!("{noun}s"))) {
        Some(picked) => format!("Only in the {picked} you picked."),
        None => "Only in what you picked.".to_owned(),
    }
}

impl Abilities {
    /// Whether `ability` may make changes before anything the person changed
    /// since: as its last accepted grant left it, until a list read after that
    /// lands, and otherwise as listed. `None` where the list says nothing of
    /// changes: its computer can't keep the permission.
    pub(super) fn saved_changes(&self, ability: &Ability) -> Option<bool> {
        let listed = ability.changes?;
        if self.saved_on(ability) != Some(true) {
            return Some(false);
        }
        Some(
            self.confirmed_changes
                .get(&ability.ability)
                .copied()
                .filter(|_| !self.replaced(ability))
                .unwrap_or(listed),
        )
    }

    /// The same in the draft. An ability just ticked on starts for reading
    /// alone, so that letting it make changes is always the person's own
    /// press.
    pub(super) fn may_change(&self, ability: &Ability) -> Option<bool> {
        let saved = self.saved_changes(ability)?;
        if ability.unavailable.is_some() || self.replaced(ability) {
            return Some(saved);
        }
        let wanted = self.wanted_changes.get(&ability.ability).copied();
        Some(wanted.unwrap_or(saved))
    }

    /// Whether the person changed the tick from what is saved, on an ability
    /// that is on in the draft.
    pub(super) fn changes_edited(&self, ability: &Ability) -> bool {
        self.on(ability) == Some(true) && self.may_change(ability) != self.saved_changes(ability)
    }

    /// Ticks or unticks that `id` of the list `read` may make changes. False
    /// when it can't change: it is off in the draft, its list says nothing of
    /// changes, or nothing of it may change now ([`Self::editable`]).
    pub fn toggle_changes(&mut self, read: &[Ability], id: &str) -> bool {
        let Some(ability) = self
            .editable(read, id)
            .filter(|ability| self.on(ability) == Some(true))
        else {
            return false;
        };
        let (Some(saved), Some(may)) = (self.saved_changes(ability), self.may_change(ability))
        else {
            return false;
        };
        self.staging(ability);
        if !may == saved {
            self.wanted_changes.remove(id);
        } else {
            self.wanted_changes.insert(id.to_owned(), !may);
        }
        self.refused.remove(id);
        true
    }

    /// Whether `change`, made for `ability` over its `choices`, gives the
    /// Alfonso anything ([`gives`]). Where the list says nothing of changes,
    /// every grant is taken to, since an older Browser and Computer Use asks
    /// for the check on each.
    pub(super) fn gives(
        &self,
        ability: &Ability,
        choices: Option<&Choices>,
        change: &Change,
    ) -> bool {
        let ChangeKind::Grant { picks, changes, .. } = &change.kind else {
            return false;
        };
        let (Some(changes), Some(could)) = (*changes, self.saved_changes(ability)) else {
            return true;
        };
        let saved = choices
            .filter(|_| self.saved_on(ability) == Some(true))
            .and_then(|choices| {
                let saved = self.saved_picks(ability, choices)?;
                Some(selections(&choices.sections, saved))
            });
        gives(saved.as_ref(), could, picks, changes)
    }

    /// The tick for `ability`, while it is on in the draft and can run on its
    /// computer. `name` is the Alfonso's, `noun` what the ability's lists list
    /// and `checkable` whether a press may change the row at all.
    pub(super) fn changes_tick(
        &self,
        ability: &Ability,
        name: &str,
        noun: Option<&str>,
        checkable: bool,
    ) -> Option<ChangesTick> {
        let on = self.may_change(ability)?;
        if self.on(ability) != Some(true) || ability.unavailable.is_some() {
            return None;
        }
        Some(ChangesTick {
            on,
            checkable,
            detail: format!(
                "{} {name} asks first, unless you allowed that kind of change before.",
                place(&ability.ability, noun)
            ),
            label: format!("{}: it can make changes", ability.title),
        })
    }
}
