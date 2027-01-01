//! A switch goes back to off when the person has just turned it on and what
//! its ability may reach can't be read: there is nothing to choose then, and
//! nothing Save could send. The row says why it stays off until the person
//! presses the switch again, which also has the choices read again.

use std::collections::BTreeMap;

use super::batch::RowRefusal;
use super::{Abilities, Ability, ChoicesRead, Reader, Refusal};

pub(super) fn disk_reader(ability: &Ability) -> Option<Reader> {
    [Reader::Mail, Reader::Messages]
        .into_iter()
        .find(|r| r.ability() == ability.ability)
}

impl Abilities {
    /// Full Disk Access is a prerequisite, not a grant. A failed read turns
    /// the switch back off, but the row still needs its way to Settings.
    pub fn reader_setup(&self, ability: &Ability, choices: Option<&ChoicesRead>) -> bool {
        ability.unavailable.is_none()
            && !self.replaced(ability)
            && ((self.on(ability) == Some(true) && disk_reader(ability).is_some())
                || self.reader_turned_back(ability))
            && matches!(
                choices,
                Some(ChoicesRead::Refused(
                    Refusal::SetupNeeded | Refusal::SourceMissing { .. }
                ))
            )
    }

    pub(super) fn reader_turned_back(&self, ability: &Ability) -> bool {
        self.on(ability) == Some(false)
            && disk_reader(ability).is_some()
            && matches!(
                self.refused.get(&ability.ability),
                Some((
                    true,
                    RowRefusal::Reason(Refusal::SetupNeeded | Refusal::SourceMissing { .. })
                ))
            )
    }

    /// Whether [`Self::turn_back`] would turn any switch back. The page asks
    /// on every poll, so it changes nothing.
    pub fn turns_back(&self, read: &[Ability], choices: &BTreeMap<String, ChoicesRead>) -> bool {
        self.turned_on_in_vain(read, choices).next().is_some()
    }

    /// Turns off again what the person turned on in the list `read` and whose
    /// `choices` can't be read, with everything staged for it, and keeps why
    /// for its row. An ability that is saved as on keeps its switch, and so
    /// does one whose choices are still being read. Says whether any changed.
    pub fn turn_back(&mut self, read: &[Ability], choices: &BTreeMap<String, ChoicesRead>) -> bool {
        let in_vain: Vec<(String, RowRefusal)> = self.turned_on_in_vain(read, choices).collect();
        for (id, why) in &in_vain {
            self.wanted.remove(id);
            self.picks.remove(id);
            self.wanted_changes.remove(id);
            self.opened.remove(id);
            self.refused.insert(id.clone(), (true, why.clone()));
        }
        !in_vain.is_empty()
    }

    fn turned_on_in_vain<'a>(
        &'a self,
        read: &'a [Ability],
        choices: &'a BTreeMap<String, ChoicesRead>,
    ) -> impl Iterator<Item = (String, RowRefusal)> + 'a {
        read.iter().filter_map(|ability| {
            let id = &ability.ability;
            let turned_on = self.saved_on(ability) == Some(false) && self.on(ability) == Some(true);
            if !turned_on || self.sending.contains(id) {
                return None;
            }
            let why = match choices.get(id)? {
                ChoicesRead::Refused(refusal) => RowRefusal::Reason(refusal.clone()),
                ChoicesRead::Outdated => RowRefusal::Outdated,
                ChoicesRead::Reading | ChoicesRead::Read(_) | ChoicesRead::SetupNotAsked => {
                    return None;
                }
            };
            Some((id.clone(), why))
        })
    }
}
