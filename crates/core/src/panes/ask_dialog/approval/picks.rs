//! The lists an approval card asks the person to choose from before
//! allowing, such as "Calendars it may read": the person's picks over the
//! lists as the dialog last took them, what the card shows of them, and why
//! Allow waits. Any card with picks gets them, whoever asks.
//!
//! An Allow sends the card's picks digest back unchanged with what is
//! picked; Approvals refuses one made on lists it has since changed. When
//! the lists change while the dialog is open, the picks they still offer
//! stay, and a line over them says which are gone.

pub use crate::panes::card_picks::{ShownOption, ShownSection};
use crate::panes::card_picks::{carry, changed_band, hint, is_picked, pick_first, short, toggle};
use crate::wire::card_picks::{CardPicks, Selections};

/// The caption over the lists.
pub const CAPTION: &str = "Choose what it may use";

/// The person's picks on a card's lists, and the lists they were made on.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Chosen {
    /// The card's picks as last taken.
    seen: Option<CardPicks>,
    picked: Selections,
    /// The line over the lists once they changed while the person chose.
    band: Option<String>,
}

impl Chosen {
    /// Takes the card's picks as they are now. The first lists start with
    /// nothing picked; lists with another digest keep the picks they still
    /// offer, and the band says what is gone. Says whether anything changed.
    pub fn take(&mut self, now: Option<&CardPicks>) -> bool {
        match (&self.seen, now) {
            (None, None) => false,
            (Some(_), None) => {
                *self = Self::default();
                true
            }
            (None, Some(now)) => {
                self.seen = Some(now.clone());
                true
            }
            (Some(seen), Some(now)) if seen.digest == now.digest => {
                let differs = seen != now;
                if differs {
                    self.seen = Some(now.clone());
                }
                differs
            }
            (Some(seen), Some(now)) => {
                let (kept, gone) = carry(&seen.sections, &now.sections, &self.picked);
                self.band = Some(changed_band(&gone, !kept.is_empty()));
                self.picked = kept;
                self.seen = Some(now.clone());
                true
            }
        }
    }

    /// The digest of the lists the picks were made on.
    pub fn digest(&self) -> Option<&str> {
        self.seen.as_ref().map(|seen| seen.digest.as_str())
    }

    /// What is picked, list by list, in the order picked.
    pub fn picked(&self) -> &Selections {
        &self.picked
    }

    /// Picks or unpicks option `id` of the list `key`, within the list's
    /// counts. Says whether anything changed.
    pub fn toggle(&mut self, key: &str, id: &str) -> bool {
        let Some(section) = self
            .seen
            .as_ref()
            .and_then(|seen| seen.sections.iter().find(|section| section.key == key))
        else {
            return false;
        };
        let ids = self.picked.entry(key.to_owned()).or_default();
        let changed = toggle(section, ids, id);
        if ids.is_empty() {
            self.picked.remove(key);
        }
        changed
    }

    /// Why Allow waits: the line that names the first list short of its
    /// fewest. `None` once every list has enough, or with no lists.
    pub fn waits(&self) -> Option<String> {
        let seen = self.seen.as_ref()?;
        short(&seen.sections, &self.picked).map(pick_first)
    }
}

/// The block of lists under its caption.
pub struct Shown<'a> {
    /// The line over the lists once they changed while the person chose.
    pub band: Option<String>,
    pub sections: Vec<ShownSection<'a>>,
}

/// The card's lists `picks` with what `chosen` holds picked.
pub fn show<'a>(picks: &'a CardPicks, chosen: &Chosen) -> Shown<'a> {
    Shown {
        band: chosen.band.clone(),
        sections: picks
            .sections
            .iter()
            .map(|section| ShownSection {
                key: &section.key,
                label: &section.label,
                note: None,
                hint: hint(section),
                one: section.one(),
                options: section
                    .options
                    .iter()
                    .map(|option| ShownOption {
                        id: &option.id,
                        label: &option.label,
                        picked: is_picked(&chosen.picked, &section.key, &option.id),
                    })
                    .collect(),
            })
            .collect(),
    }
}

#[cfg(test)]
mod tests;
