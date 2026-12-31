//! The lists a request asks the person to choose from, such as "Calendars
//! it may read": an approval card's picks (`cardPicks` on Approvals'
//! consent cards, pinned by `fixtures/consent-card-picks-v1.1`) and an
//! ability's choices (`sections` of Browser and Computer Use's
//! `ability_access.choices`, pinned by `fixtures/ability-access-v8`). Both
//! use the same section shape. Each option is named by an id, which an
//! answer or a grant sends back unchanged, in the order the person picked.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Deserializer};
use serde_json::Value;

/// The ids picked in each section, by the section's key, in the order the
/// person picked them. For a section the person types into
/// ([`Section::input`]) it holds the text itself.
pub type Selections = BTreeMap<String, Vec<String>>;

/// One option of a section.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct PickOption {
    /// What an answer or a grant names the option by, sent back unchanged.
    pub id: String,
    pub label: String,
    /// A second line under the label, such as a mail account's address or a
    /// contact's numbers. A source may supply just the label.
    pub detail: Option<String>,
}

/// What a section takes that is typed instead of picked from its options.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Input {
    pub kind: InputKind,
    /// The most bytes the text may have, when the source gives a limit.
    pub max_bytes: Option<usize>,
    /// The source's line for the person about what the text is for.
    pub hint: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InputKind {
    /// One email address.
    Email,
    /// A kind newer than this app, or one it can't read: nothing can be
    /// typed for it here.
    Other,
}

impl Input {
    /// What `member`, a section's `input`, says. One this app can't read is
    /// a kind it doesn't know, never a section without an `input`: that one
    /// would show an empty list to pick from.
    fn of(member: &Value) -> Self {
        let line = |name: &str| member.get(name).and_then(Value::as_str);
        Self {
            kind: match line("kind") {
                Some("email") => InputKind::Email,
                _ => InputKind::Other,
            },
            max_bytes: member
                .get("max_bytes")
                .and_then(Value::as_u64)
                .and_then(|max| usize::try_from(max).ok()),
            hint: line("hint")
                .map(str::trim)
                .filter(|hint| !hint.is_empty())
                .map(str::to_owned),
        }
    }

    /// The start of `typed` that fits the limit, never cut inside a
    /// character.
    pub fn fitting<'a>(&self, typed: &'a str) -> &'a str {
        let max = self.max_bytes.unwrap_or(usize::MAX);
        if typed.len() <= max {
            return typed;
        }
        let end = (0..=max).rev().find(|&at| typed.is_char_boundary(at));
        &typed[..end.unwrap_or(0)]
    }
}

fn input<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Input>, D::Error> {
    Value::deserialize(d).map(|member| (!member.is_null()).then(|| Input::of(&member)))
}

/// One list to choose from, with how many of its options may be picked.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Section {
    /// What an answer or a grant names the section by.
    pub key: String,
    /// The list's name for the person, such as "Calendars it may read".
    pub label: String,
    /// The fewest options that must be picked.
    pub min: u32,
    /// The most options that may be picked.
    pub max: u32,
    pub options: Vec<PickOption>,
    /// One of the things the section lists, in the singular with no article
    /// ("calendar"), for the line that asks the person to pick first.
    /// Browser and Computer Use gives it on its choices and on its ability
    /// turn-on card's `card_picks`; a section without it, as on other
    /// Approvals cards, is named by its label instead. A section's kind is
    /// never turned into a noun. Approvals' records spell
    /// every member in camel case, hence the second spelling.
    #[serde(default, alias = "itemNoun")]
    pub item_noun: Option<String>,
    /// A list with no default starts empty on a new grant.
    #[serde(default)]
    pub default: Vec<String>,
    /// Only listed options (such as All chats) must stand alone.
    #[serde(default)]
    pub exclusive: Vec<String>,
    /// Only lists marked searchable offer a filter.
    #[serde(default)]
    pub searchable: bool,
    /// What the section says when it offers nothing but the options that
    /// must stand alone, such as "No chats yet.".
    pub empty: Option<String>,
    /// The section takes one typed text. Its options only show an app that
    /// can't take one what is saved, so they count for nothing here.
    #[serde(default, deserialize_with = "input")]
    pub input: Option<Input>,
}

impl Section {
    /// Whether the section takes exactly one option, which the person picks
    /// as from a radio group.
    pub fn one(&self) -> bool {
        self.min == 1 && self.max == 1
    }

    /// The option `id`, if the section offers it.
    pub fn option(&self, id: &str) -> Option<&PickOption> {
        self.options.iter().find(|option| option.id == id)
    }

    /// What of `held`, this section's picks, an answer or a grant sends: the
    /// ids it offers, or for a section the person types into, the text
    /// without the white space around it. A text of a kind this app doesn't
    /// know goes back exactly as it was read.
    fn sent(&self, held: &str) -> Option<String> {
        match &self.input {
            Some(input) => {
                let text = match input.kind {
                    InputKind::Email => held.trim(),
                    InputKind::Other => held,
                };
                (!text.is_empty()).then(|| text.to_owned())
            }
            None => self.option(held).map(|_| held.to_owned()),
        }
    }

    /// A saved list can have fewer than the required picks when an option
    /// disappears. It must still be a possible subset of this offer.
    pub fn accepts(&self, picks: &[String]) -> bool {
        if picks.len() > self.max as usize {
            return false;
        }
        if self.input.is_some() {
            return picks.iter().all(|typed| !typed.trim().is_empty());
        }
        let mut seen = BTreeSet::new();
        picks.iter().all(|id| {
            seen.insert(id)
                && self.option(id).is_some()
                && (picks.len() == 1 || !self.exclusive.contains(id))
        })
    }
}

/// An approval card's picks: its lists, and the digest of them that an
/// answer sends back unchanged, so Approvals can tell an answer made on an
/// older version of the lists.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CardPicks {
    pub sections: Vec<Section>,
    pub digest: String,
}

/// The picks of an Approvals record (`cardPicks` and `picksDigest`): `None`
/// when the card has none, and why they can't be used when they can't.
pub fn card_picks(record: &Value) -> Option<Result<CardPicks, String>> {
    let picks = record.get("cardPicks")?;
    let read = || -> Result<CardPicks, String> {
        let lists = picks
            .get("sections")
            .ok_or_else(|| "picks without lists".to_owned())?;
        let sections = sections(lists)?;
        let digest = record
            .get("picksDigest")
            .and_then(Value::as_str)
            .filter(|digest| !digest.is_empty())
            .ok_or_else(|| "picks without their digest".to_owned())?;
        Ok(CardPicks {
            sections,
            digest: digest.to_owned(),
        })
    };
    Some(read())
}

/// The sections in `value`, an array, or why they can't be used. A section
/// whose counts can't be met, or that names a key or an option twice,
/// makes the whole list unusable: a grant made from it could not say
/// exactly what the person picked.
pub fn sections(value: &Value) -> Result<Vec<Section>, String> {
    let sections: Vec<Section> = serde_json::from_value(value.clone())
        .map_err(|error| format!("lists to choose from that this app cannot read: {error}"))?;
    let mut keys = BTreeSet::new();
    for section in &sections {
        if section.key.is_empty() || !keys.insert(section.key.as_str()) {
            return Err(format!(
                "a list with a missing or repeated key {:?}",
                section.key
            ));
        }
        let mut ids = BTreeSet::new();
        if section
            .options
            .iter()
            .any(|option| option.id.is_empty() || !ids.insert(option.id.as_str()))
        {
            return Err(format!("list {:?} repeats an option", section.key));
        }
        if section.max == 0 || section.min > section.max {
            return Err(format!(
                "list {:?} has counts that can’t be met",
                section.key
            ));
        }
        let mut exclusive = BTreeSet::new();
        if section
            .exclusive
            .iter()
            .any(|id| !ids.contains(id.as_str()) || !exclusive.insert(id))
            || !section.accepts(&section.default)
        {
            return Err(format!("list {:?} has inconsistent choices", section.key));
        }
    }
    Ok(sections)
}

/// `picked` with every section of `sections` named, an empty list for one
/// with nothing picked, and only the ids each section offers, in the order
/// picked, or the text typed into it. This is what an answer or a grant
/// sends.
pub fn selections(sections: &[Section], picked: &Selections) -> Selections {
    sections
        .iter()
        .map(|section| {
            let ids = picked
                .get(&section.key)
                .into_iter()
                .flatten()
                .filter_map(|held| section.sent(held))
                .collect();
            (section.key.clone(), ids)
        })
        .collect()
}

/// Whether `picked` meets every section's counts.
pub fn meets(sections: &[Section], picked: &Selections) -> bool {
    sections.iter().all(|section| {
        let ids = picked.get(&section.key).map_or(&[][..], Vec::as_slice);
        ids.len() >= section.min as usize && section.accepts(ids)
    })
}

#[cfg(test)]
mod tests;
