//! The lists a Catalog persona offers on its hire card, such as which
//! calendars it may read, and the person's picks from them.
//!
//! The card starts with nothing picked: a proposal names no picks of its
//! own. A list that takes exactly one option is a set of radio buttons,
//! any other a set of checks. Approve waits until each list holds as many
//! picks as it asks for, and then sends exactly the picks shown, each
//! list's in the order the person picked them.

use std::collections::BTreeMap;

use crate::wire::hire::{Section, Selections};

/// The caption over the lists.
pub const TITLE: &str = "Choose what it may use";
/// Under the lists, once each holds its picks.
pub const READY: &str = "Approve installs the persona with these choices, then hires.";
/// Under the lists, while one still waits for its picks.
pub const WAITING: &str = "Approve waits until each list has its choices.";

/// Whether `section` takes exactly one option, which a press then swaps.
pub fn single(section: &Section) -> bool {
    section.min == 1 && section.max == 1
}

/// How many options a list takes, in words: "Choose 1", "Choose 1 to 3",
/// "Choose up to 2".
pub fn choose(section: &Section) -> String {
    match (section.min, section.max) {
        (min, max) if min == max => format!("Choose {max}"),
        (0, max) => format!("Choose up to {max}"),
        (min, max) => format!("Choose {min} to {max}"),
    }
}

/// The person's picks, each list's in the order picked, by the list's key.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Picked {
    chosen: BTreeMap<String, Vec<String>>,
}

impl Picked {
    pub fn is_on(&self, section: &Section, id: &str) -> bool {
        self.chosen
            .get(&section.key)
            .is_some_and(|ids| ids.iter().any(|one| one == id))
    }

    /// A press on option `id` of `section`: a radio button takes the pick
    /// from the others; a check turns off, or on while the list takes
    /// more. False when nothing changed.
    pub fn toggle(&mut self, section: &Section, id: &str) -> bool {
        if !section.options.iter().any(|option| option.id == id) {
            return false;
        }
        let ids = self.chosen.entry(section.key.clone()).or_default();
        if single(section) {
            if ids.len() == 1 && ids[0] == id {
                return false;
            }
            *ids = vec![id.to_owned()];
            return true;
        }
        if let Some(at) = ids.iter().position(|one| one == id) {
            ids.remove(at);
            return true;
        }
        if ids.len() >= section.max {
            return false;
        }
        ids.push(id.to_owned());
        true
    }

    /// Whether a check of `section` can turn on: the list takes more.
    pub fn takes_more(&self, section: &Section) -> bool {
        single(section) || self.chosen.get(&section.key).map_or(0, Vec::len) < section.max
    }

    /// Whether every list holds as many picks as it asks for.
    pub fn complete(&self, sections: &[Section]) -> bool {
        sections.iter().all(|section| {
            let count = self.chosen.get(&section.key).map_or(0, Vec::len);
            (section.min..=section.max).contains(&count)
        })
    }

    /// The picks an approval sends: every list's, by its key, even one left
    /// empty because it asks for none.
    pub fn selections(&self, sections: &[Section]) -> Selections {
        sections
            .iter()
            .map(|section| {
                let ids = self.chosen.get(&section.key).cloned().unwrap_or_default();
                (section.key.clone(), ids)
            })
            .collect()
    }

    /// Each list with the labels of its picks, in the list's own order.
    pub fn shown<'a>(&self, sections: &'a [Section]) -> Vec<(&'a str, Vec<&'a str>)> {
        sections
            .iter()
            .map(|section| {
                let labels = section
                    .options
                    .iter()
                    .filter(|option| self.is_on(section, &option.id))
                    .map(|option| option.label.as_str())
                    .collect();
                (section.label.as_str(), labels)
            })
            .collect()
    }
}
