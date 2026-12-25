//! What a list to choose from shows wherever the person picks from one:
//! under an ability on an Alfonso's configuration page, and on an approval
//! card with picks. A section says how many of its options may be picked;
//! a section that takes exactly one is picked from as a radio group. While
//! a list's fewest isn't met, the line that asks for a pick names it.

use crate::wire::card_picks::{InputKind, Section, Selections};

/// What an empty field for an email address asks for.
pub const ENTER_ADDRESS: &str = "Enter an email address first.";
/// In place of a field for a kind of text this app doesn't know.
pub const UPDATE_TO_CHANGE: &str = "Update Alfonso to change this.";

/// One option as the card shows it.
pub struct ShownOption<'a> {
    pub id: &'a str,
    pub label: &'a str,
    pub picked: bool,
}

/// One list as the card shows it.
pub struct ShownSection<'a> {
    pub key: &'a str,
    pub label: &'a str,
    /// A quiet line under the label; only a Catalog review's list has one.
    pub note: Option<&'a str>,
    /// "Choose up to 2".
    pub hint: String,
    /// A list that takes exactly one is picked from as a radio group.
    pub one: bool,
    pub options: Vec<ShownOption<'a>>,
}

/// "Choose up to 2", "Choose 1", "Choose 1 or 2": how many of `section`'s
/// options may be picked.
pub fn hint(section: &Section) -> String {
    match (section.min, section.max) {
        (min, max) if min == max => format!("Choose {max}"),
        (0, max) => format!("Choose up to {max}"),
        (min, max) if max == min + 1 => format!("Choose {min} or {max}"),
        (min, max) => format!("Choose {min} to {max}"),
    }
}

/// The order of a list the person ticks Fonsos in: the ones ticked when the
/// list opened first, so that who already has something is seen without
/// looking for it, then the others, each group in the list's usual order.
/// `at_opening` says who was ticked then, never who is ticked now: a row
/// that moved as it was ticked would jump away from under the pointer. A
/// search shows its matches in this same order.
pub fn ticked_first<T>(
    usual: impl IntoIterator<Item = T>,
    at_opening: impl Fn(&T) -> bool,
) -> Vec<T> {
    let (mut list, others): (Vec<T>, Vec<T>) = usual.into_iter().partition(at_opening);
    list.extend(others);
    list
}

/// Picks or unpicks option `id` of `section`, where `picked` holds the
/// section's ids in the order picked. A section that takes at most one
/// swaps its pick, and one that takes exactly one can't be left empty; a
/// fuller section takes no more once it holds its most. An option that
/// must stand alone ("All chats") replaces every other pick, and picking
/// any other option drops it. Says whether anything changed.
pub fn toggle(section: &Section, picked: &mut Vec<String>, id: &str) -> bool {
    if section.option(id).is_none() {
        return false;
    }
    if let Some(at) = picked.iter().position(|held| held == id) {
        if section.one() {
            return false;
        }
        picked.remove(at);
        return true;
    }
    let alone = |held: &str| section.exclusive.iter().any(|only| only == held);
    if section.max == 1 || alone(id) {
        picked.clear();
    } else {
        let kept = picked.iter().filter(|held| !alone(held)).count();
        if u32::try_from(kept).unwrap_or(u32::MAX) >= section.max {
            return false;
        }
        picked.retain(|held| !alone(held));
    }
    picked.push(id.to_owned());
    true
}

/// The options `sections` pick at first on a grant made fresh, each
/// section's in its own order, only those it offers and no more than its
/// most. A section that picks none at first is left out.
pub fn defaults(sections: &[Section]) -> Selections {
    sections
        .iter()
        .filter_map(|section| {
            let most = usize::try_from(section.max).unwrap_or(usize::MAX);
            let ids: Vec<String> = section
                .default
                .iter()
                .filter(|id| section.option(id).is_some())
                .take(most)
                .cloned()
                .collect();
            (!ids.is_empty()).then(|| (section.key.clone(), ids))
        })
        .collect()
}

/// Whether option `id` of section `key` is picked.
pub fn is_picked(picked: &Selections, key: &str, id: &str) -> bool {
    picked
        .get(key)
        .is_some_and(|ids| ids.iter().any(|held| held == id))
}

/// The first of `sections` that `picked` holds fewer than its fewest of.
pub fn short<'a>(sections: &'a [Section], picked: &Selections) -> Option<&'a Section> {
    sections.iter().find(|section| {
        let count = picked.get(&section.key).map_or(0, Vec::len);
        u32::try_from(count).unwrap_or(u32::MAX) < section.min
    })
}

/// The line that asks for a pick in `section` before going on: "Choose at
/// least one calendar first." when the section names what it lists, and
/// otherwise "Choose in “Calendars it may read” first." A section the
/// person types into asks for its text instead.
pub fn pick_first(section: &Section) -> String {
    match section.input.as_ref().map(|input| input.kind) {
        Some(InputKind::Email) => return ENTER_ADDRESS.to_owned(),
        Some(InputKind::Other) => return UPDATE_TO_CHANGE.to_owned(),
        None => {}
    }
    match &section.item_noun {
        Some(noun) if section.min <= 1 && section.max == 1 => format!("Choose one {noun} first."),
        Some(noun) if section.min <= 1 => format!("Choose at least one {noun} first."),
        _ => format!("Choose in \u{201c}{}\u{201d} first.", section.label),
    }
}

/// The labels of the options `picked` holds, list by list, each list's in
/// the order picked; ids no list offers are left out. For a section the
/// person types into, the text itself.
pub fn picked_labels<'a>(sections: &'a [Section], picked: &'a Selections) -> Vec<&'a str> {
    sections
        .iter()
        .flat_map(|section| {
            picked
                .get(&section.key)
                .into_iter()
                .flatten()
                .filter_map(|id| match section.input {
                    Some(_) => Some(id.as_str()),
                    None => section.option(id).map(|option| option.label.as_str()),
                })
        })
        .collect()
}

/// What stays of `picked`, made on the lists `old`, once the lists are
/// `new`: every pick a list still offers, up to its most, in the order
/// picked. Also the labels of the picks that are gone.
pub fn carry(old: &[Section], new: &[Section], picked: &Selections) -> (Selections, Vec<String>) {
    let mut kept = Selections::new();
    let mut gone = Vec::new();
    for section in old {
        let Some(ids) = picked.get(&section.key) else {
            continue;
        };
        let now = new.iter().find(|now| now.key == section.key);
        for id in ids {
            let held = kept.entry(section.key.clone()).or_default();
            match now {
                Some(now)
                    if now.option(id).is_some()
                        && u32::try_from(held.len()).unwrap_or(u32::MAX) < now.max =>
                {
                    held.push(id.clone());
                }
                _ => gone.extend(section.option(id).map(|option| option.label.clone())),
            }
        }
    }
    kept.retain(|_, ids| !ids.is_empty());
    (kept, gone)
}

/// The line over picks whose request changed while the person chose:
/// which picks are gone, by label, and whether the rest are kept.
pub fn changed_band(gone: &[String], kept_any: bool) -> String {
    const CHANGED: &str = "This request changed while you were choosing.";
    let quoted: Vec<String> = gone
        .iter()
        .map(|label| format!("\u{201c}{label}\u{201d}"))
        .collect();
    let named = match quoted.as_slice() {
        [] => None,
        [one] => Some(format!("{one} is gone")),
        [rest @ .., last] => Some(format!("{} and {last} are gone", rest.join(", "))),
    };
    match (named, kept_any) {
        (None, true) => format!("{CHANGED} Your choices are kept."),
        (None, false) => CHANGED.to_owned(),
        (Some(named), true) => format!("{CHANGED} {named}; your other choices are kept."),
        (Some(named), false) => format!("{CHANGED} {named}."),
    }
}

#[cfg(test)]
mod tests;
