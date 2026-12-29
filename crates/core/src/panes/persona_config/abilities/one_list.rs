//! What an ability's row says where the services and this computer's own
//! abilities stand in one list. There a row keeps its height whatever is
//! switched or read, so its one line under the name says in turn what the
//! ability does, what still has to be chosen, and what is. What it reaches
//! opens under the row only when the person asks for it, and stays there,
//! quiet, when the ability is switched off.

use super::{
    Abilities, Ability, ChangesTick, Choices, ChoicesRead, PickList, Read, picked_labels, row,
    selections, short,
};
use crate::wire::card_picks::{InputKind, Section, Selections};

/// The lists and the tick for changes of an ability that is switched off,
/// as they would stand if it were on, for a row that stays open.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Quiet {
    pub lists: Option<Vec<PickList>>,
    pub changes: Option<ChangesTick>,
}

/// What `id` of the list `read` would show if it were on; nothing where it
/// can't be switched on.
pub fn quiet(read: &Read<'_>, draft: &Abilities, id: &str) -> Option<Quiet> {
    let ability = read.list?.iter().find(|ability| ability.ability == id)?;
    if ability.unavailable.is_some() || draft.on(ability) != Some(false) {
        return None;
    }
    let mut on = draft.clone();
    if draft.saved_on(ability) == Some(true) {
        on.wanted.remove(id);
        on.opened.insert(id.to_owned());
    } else {
        on.wanted.insert(id.to_owned(), true);
    }
    let row = row(ability, read, &on);
    Some(Quiet {
        lists: row.lists,
        changes: row.changes,
    })
}

impl Abilities {
    /// Whether `ability` stands in the draft otherwise than it is saved, also
    /// while what it reaches is still to be chosen.
    pub fn changed(&self, ability: &Ability, choices: Option<&ChoicesRead>) -> bool {
        let on = self.on(ability);
        self.change(ability, choices)
            .is_some_and(|change| change.is_ok())
            || (on.is_some() && on != self.saved_on(ability))
            || self.changes_edited(ability)
    }

    /// Whether the lists of `id` show while it is on and saved.
    pub fn lists_shown(&self, id: &str) -> bool {
        self.opened.contains(id)
    }

    /// Shows what `id` reaches, so that it can be changed, and leaves every
    /// pick and every refusal as it is: the row that holds them was only
    /// opened. False where nothing of it can be changed now.
    pub fn show_lists(&mut self, read: &[Ability], id: &str) -> bool {
        let Some(ability) = self
            .editable(read, id)
            .filter(|ability| self.saved_on(ability) == Some(true))
            .filter(|ability| self.on(ability) == Some(true))
        else {
            return false;
        };
        self.staging(ability);
        self.opened.insert(id.to_owned())
    }

    /// The first ability of the list `read` that Save waits for because
    /// something of it is still to be chosen. One whose choices are still
    /// being read is not: there is nothing to choose yet.
    pub fn first_missing<'a>(&self, read: &'a Read<'_>) -> Option<&'a str> {
        read.list.into_iter().flatten().find_map(|ability| {
            let held = read.choices.get(&ability.ability);
            let waits = matches!(self.change(ability, held), Some(Err(_)));
            (waits && matches!(held, Some(ChoicesRead::Read(_))))
                .then_some(ability.ability.as_str())
        })
    }

    /// What `ability`, which is on in the draft, still has to be told, or
    /// else what is chosen for it. Neither before its choices are read.
    pub(super) fn standing(
        &self,
        ability: &Ability,
        choices: Option<&Choices>,
    ) -> (Option<String>, Option<String>) {
        if ability.unavailable.is_some() || self.on(ability) != Some(true) {
            return (None, None);
        }
        let Some(choices) = choices else {
            return (None, None);
        };
        let picked = self.picked(ability, choices);
        let picks = selections(&choices.sections, &picked);
        let empty = picks.values().all(Vec::is_empty);
        let missing =
            short(&choices.sections, &picks).or_else(|| choices.sections.first().filter(|_| empty));
        match missing {
            Some(section) => (Some(choose(section)), None),
            None => (None, chosen(&choices.sections, &picks)),
        }
    }
}

/// The way to what `section` still needs. It is pressed, so it asks for a
/// choice instead of saying that one is missing.
fn choose(section: &Section) -> String {
    match section.input.as_ref().map(|input| input.kind) {
        Some(InputKind::Email) => return "Choose an address\u{2026}".to_owned(),
        Some(InputKind::Other) => return crate::panes::card_picks::UPDATE_TO_CHANGE.to_owned(),
        None => {}
    }
    match &section.item_noun {
        Some(noun) if section.max == 1 => format!("Choose which {noun}\u{2026}"),
        Some(noun) => format!("Choose which {}\u{2026}", several(noun)),
        None => format!("Choose in \u{201c}{}\u{201d}\u{2026}", section.label),
    }
}

/// What is chosen in all `sections`: how many of one list whose things have a
/// name, or which one, when it is one alone; and otherwise by their labels.
fn chosen(sections: &[Section], picks: &Selections) -> Option<String> {
    let labels = picked_labels(sections, picks);
    match (sections, labels.as_slice()) {
        (_, []) => None,
        ([section], [_, _, ..]) if section.item_noun.is_some() => {
            let noun = section.item_noun.as_deref()?;
            Some(format!("{} {}", labels.len(), several(noun)))
        }
        ([section], [_]) => Some(only(section, picks).unwrap_or_else(|| labels.join(", "))),
        _ => Some(labels.join(", ")),
    }
}

/// "Only the calendar “Work”": the one thing picked of `section`. None where
/// its things have no name, where the person types one, and for a choice that
/// stands for all of them, such as "All conversations".
fn only(section: &Section, picks: &Selections) -> Option<String> {
    let noun = section.item_noun.as_deref()?;
    let [id] = picks.get(&section.key)?.as_slice() else {
        return None;
    };
    if section.input.is_some() || section.exclusive.contains(id) {
        return None;
    }
    let option = section.options.iter().find(|option| option.id == *id)?;
    let name = own_name(section, &option.label);
    Some(format!("Only the {noun} \u{201c}{name}\u{201d}"))
}

/// `label` as the thing itself is called. Browser and Computer Use numbers
/// things of one name in its list, two calendars "Work" as "Work · 1" and
/// "Work · 2". The number tells them apart in the open list and says nothing
/// to somebody who sees one of them alone.
fn own_name<'a>(section: &Section, label: &'a str) -> &'a str {
    let numbered = |label: &'a str| {
        let (name, number) = label.rsplit_once(" \u{b7} ")?;
        let number = !number.is_empty() && number.bytes().all(|byte| byte.is_ascii_digit());
        number.then_some(name)
    };
    let Some(name) = numbered(label) else {
        return label;
    };
    let twins = section.options.iter().filter(|other| {
        other
            .label
            .strip_prefix(name)
            .and_then(|rest| rest.strip_prefix(" \u{b7} "))
            .is_some_and(|number| number.bytes().all(|byte| byte.is_ascii_digit()))
    });
    if twins.count() > 1 { name } else { label }
}

/// The plural of an English noun as Browser and Computer Use names a list's
/// things: "calendar", "address", "diary".
fn several(noun: &str) -> String {
    let hisses = ["s", "x", "ch", "sh"].iter().any(|end| noun.ends_with(end));
    let mut before = noun.chars().rev().skip(1);
    match noun.strip_suffix('y') {
        Some(stem) if !before.next().is_some_and(|last| "aeiou".contains(last)) => {
            format!("{stem}ies")
        }
        _ if hisses => format!("{noun}es"),
        _ => format!("{noun}s"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn section(max: u32, noun: Option<&str>, input: Option<&str>) -> Section {
        serde_json::from_value(serde_json::json!({
            "key": "things",
            "label": "Things it may read",
            "min": 1,
            "max": max,
            "options": [
                {"id": "a", "label": "First"},
                {"id": "b", "label": "Second"},
            ],
            "item_noun": noun,
            "input": input.map(|kind| serde_json::json!({"kind": kind})),
        }))
        .unwrap()
    }

    #[test]
    fn the_line_asks_for_what_the_list_holds() {
        assert_eq!(
            choose(&section(3, Some("calendar"), None)),
            "Choose which calendars\u{2026}"
        );
        assert_eq!(
            choose(&section(1, Some("calendar"), None)),
            "Choose which calendar\u{2026}"
        );
        assert_eq!(
            choose(&section(1, None, Some("email"))),
            "Choose an address\u{2026}"
        );
        assert_eq!(
            choose(&section(3, None, None)),
            "Choose in \u{201c}Things it may read\u{201d}\u{2026}"
        );
    }

    #[test]
    fn what_is_chosen_is_counted_once_there_is_more_than_one() {
        let picks = |ids: &[&str]| {
            Selections::from([(
                "things".to_owned(),
                ids.iter().map(|id| (*id).to_owned()).collect(),
            )])
        };
        let named = [section(3, Some("inbox"), None)];
        assert_eq!(chosen(&named, &picks(&[])), None);
        assert_eq!(
            chosen(&named, &picks(&["a"])).as_deref(),
            Some("Only the inbox \u{201c}First\u{201d}")
        );
        assert_eq!(
            chosen(&named, &picks(&["a", "b"])).as_deref(),
            Some("2 inboxes")
        );
        assert_eq!(
            chosen(&[section(3, None, None)], &picks(&["a", "b"])).as_deref(),
            Some("First, Second")
        );
    }

    #[test]
    fn one_thing_alone_is_said_by_its_own_name_without_the_number_of_its_twin() {
        let said = |section: &Section, id: &str| {
            let picks = Selections::from([("things".to_owned(), vec![id.to_owned()])]);
            chosen(std::slice::from_ref(section), &picks).unwrap()
        };
        let mut calendars = section(2, Some("calendar"), None);
        for (at, label) in ["Work \u{b7} 1", "Work \u{b7} 2"].into_iter().enumerate() {
            calendars.options[at].label = label.into();
        }
        assert_eq!(
            said(&calendars, "a"),
            "Only the calendar \u{201c}Work\u{201d}"
        );
        // A number that no second one stands beside belongs to the name.
        calendars.options[1].label = "Home".into();
        assert_eq!(
            said(&calendars, "a"),
            "Only the calendar \u{201c}Work \u{b7} 1\u{201d}"
        );
        // A choice that stands for all of them is no single thing.
        calendars.options[0].label = "All calendars".into();
        calendars.exclusive = vec!["a".into()];
        assert_eq!(said(&calendars, "a"), "All calendars");
        let typed = section(1, Some("address"), Some("email"));
        assert_eq!(said(&typed, "ada@example.com"), "ada@example.com");
    }

    #[test]
    fn a_noun_gets_its_plural() {
        let all = ["calendar", "address", "diary", "day", "inbox"].map(several);
        assert_eq!(
            all,
            ["calendars", "addresses", "diaries", "days", "inboxes"]
        );
    }
}
