//! Rules an item of one particular list must keep, beyond its schema.
//!
//! A module's schema says what type an item has; some lists need more
//! than that before a new item may be saved. Each such list is named here
//! by its module and its pointer, with the rule its items keep, and both
//! the draft's check and every list edit look rules up here and nowhere
//! else. Other named sources of items (tools, providers) are meant to join
//! the same table.
//!
//! A rule judges only what the person entered or changed in this draft.
//! An item that was already saved, and is still untouched where it
//! stands, is never judged: a saved value the rule would refuse stays
//! exactly as it is, shown without an error, and never stops another edit
//! from going ahead. Which items are untouched is recorded in the draft,
//! item by item, as the saved item each one still is; two equal texts
//! never stand in for each other.

use std::collections::BTreeMap;

use serde_json::Value;

use super::{
    Draft, DraftForms, DraftIssue, ListEdit, allowed_field, covers, field_allows, forms, join,
    words,
};
use crate::wire::settings::{DraftKey, EditAction, Field, Schema, ShowPair};

/// What an item of a ruled list must be.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EntryRule {
    /// A plain host name ([`super::host::is_host`]), not already in the list.
    Host,
}

/// Every ruled list: its module, its pointer and the rule.
const RULES: &[(&str, &str, EntryRule)] = &[
    // The websites Automations may reach without asking the person first.
    ("basal", "/flow_install/net_hosts", EntryRule::Host),
];

impl EntryRule {
    /// Whether the list `field` is still the list the rule was written
    /// for, as the schema declares it now and at `key`'s level.
    fn fits(self, field: &Field, key: &DraftKey) -> bool {
        match self {
            Self::Host => {
                forms::form(field, forms::Position::Row) == forms::Form::List(forms::Scalar::Text)
                    && field.items.as_deref().is_some_and(|item| {
                        field_allows(item, &key.level)
                            && item.ck_kind.is_none()
                            && item.choices.is_empty()
                    })
            }
        }
    }

    /// Why the item at `index` of `items` is refused, or None when it is
    /// accepted. The item is judged exactly as it stands.
    pub fn refusal(self, items: &[Value], index: usize) -> Option<String> {
        let item = items.get(index)?;
        match self {
            Self::Host => {
                let Some(name) = item.as_str().filter(|name| super::host::is_host(name)) else {
                    return Some(super::host::INVALID_HOST.into());
                };
                items
                    .iter()
                    .enumerate()
                    .any(|(at, other)| at != index && other == item)
                    .then(|| words::duplicate_name(name))
            }
        }
    }
}

/// The rule the items of the list at `list` keep in `key`'s draft, if
/// any: the list is named in the table and, at this level, is still the
/// editable list of plain text the rule was written for.
pub fn rule_at(schema: &Schema, key: &DraftKey, list: &str) -> Option<EntryRule> {
    let rule = RULES
        .iter()
        .find(|(module, pointer, _)| *module == key.module_id && *pointer == list)
        .map(|(_, _, rule)| *rule)?;
    let field = allowed_field(schema, &key.level, list)?;
    rule.fits(field, key).then_some(rule)
}

/// For each ruled list the draft changes, which saved item each of its
/// items still is: the saved item's index, or None for an item entered
/// or changed in this draft.
///
/// Only a list edit carries a record forward. Anything else that writes
/// the list, or an object around it, replaces the list and forgets its
/// record ([`Provenance::forget_under`]); the next check then rebuilds it
/// by place. An edit beside the list, even one folded into the same Set
/// around it, leaves the record alone.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Provenance(BTreeMap<String, Vec<Option<usize>>>);

/// The saved list at `list`: what the page shows before any edit.
fn saved_list<'p>(pair: &'p ShowPair, list: &str) -> &'p [Value] {
    pair.shown
        .value_at(list)
        .and_then(Value::as_array)
        .map_or(&[], Vec::as_slice)
}

/// Where each item came from when nothing records it: an item is the
/// saved item at its own index only where it equals that item.
fn same_place(items: &[Value], saved: &[Value]) -> Vec<Option<usize>> {
    items
        .iter()
        .enumerate()
        .map(|(at, item)| (saved.get(at) == Some(item)).then_some(at))
        .collect()
}

/// What one list edit does to its items, for carrying each item's origin
/// along with it.
#[derive(Clone, Copy, Debug)]
pub(super) enum Step {
    /// A new item at the end.
    Push,
    /// The item at this index is replaced or retyped.
    Touch(usize),
    Remove(usize),
    /// An item moves; it stays the item it was.
    Move {
        from: usize,
        to: usize,
    },
}

impl Step {
    pub(super) fn of(edit: &ListEdit<'_>) -> Self {
        match edit {
            ListEdit::Add | ListEdit::Append(_) => Self::Push,
            ListEdit::Set(at, _) | ListEdit::Type(at, _) => Self::Touch(*at),
            ListEdit::Remove(at) => Self::Remove(*at),
            ListEdit::Move { from, to } => Self::Move {
                from: *from,
                to: *to,
            },
        }
    }

    /// Applies the step to `origins`, one entry per item. The list edit
    /// has already checked every index against the list.
    pub(super) fn apply(self, origins: &mut Vec<Option<usize>>) {
        match self {
            Self::Push => origins.push(None),
            Self::Touch(at) => {
                if let Some(origin) = origins.get_mut(at) {
                    *origin = None;
                }
            }
            Self::Remove(at) if at < origins.len() => {
                origins.remove(at);
            }
            Self::Move { from, to } if from < origins.len() && to < origins.len() => {
                let origin = origins.remove(from);
                origins.insert(to, origin);
            }
            Self::Remove(_) | Self::Move { .. } => {}
        }
    }
}

impl Provenance {
    /// Records each item's origin for the list a list edit just staged at
    /// `list`.
    pub(super) fn keep(&mut self, list: &str, origins: Vec<Option<usize>>) {
        self.0.insert(list.to_owned(), origins);
    }

    /// Forgets the record of every list at or inside `path`, because
    /// something other than a list edit is writing it there.
    pub(super) fn forget_under(&mut self, path: &str) {
        self.0.retain(|list, _| !covers(path, list));
    }
}

impl DraftForms<'_> {
    /// Where each item of `items`, the list at `list` as a list edit is
    /// about to change it, came from. None when no rule applies there, so
    /// nothing needs recording.
    pub(super) fn item_origins(&self, list: &str, items: &[Value]) -> Option<Vec<Option<usize>>> {
        rule_at(self.schema, self.key, list)?;
        Some(match self.draft.provenance.0.get(list) {
            Some(origins) if origins.len() == items.len() => origins.clone(),
            _ => same_place(items, saved_list(self.pair, list)),
        })
    }

    /// Why `value`, added as a new item at the end of the list at `list`,
    /// would break that list's rule; None when it wouldn't, or when no
    /// rule applies there. Only reads the draft, so a form may ask while
    /// the person types.
    pub fn entry_refusal(&self, list: &str, value: &Value) -> Option<String> {
        let rule = rule_at(self.schema, self.key, list)?;
        let mut items = match self.preview(list) {
            Some(Value::Array(items)) => items,
            _ => Vec::new(),
        };
        items.push(value.clone());
        rule.refusal(&items, items.len() - 1)
    }
}

/// Brings the draft's record of each ruled list up to date and judges the
/// items entered or changed in this draft. Returns, by the path of the
/// edit that carries each list, the first item that breaks its rule.
///
/// A list replaced by anything but a list edit (taken back with its reset
/// arrow, overwritten by a Set at it or around it, replaced by a
/// feature's setup, or dropped after a schema change) has had its record
/// forgotten, and gets a fresh one here: with no edit left there is none,
/// and otherwise an item counts as saved only where it equals the saved
/// item at its own index. An item recorded as a saved one counts as saved
/// only while it still equals the saved item at its recorded index, so
/// once the saved settings change under it, it is judged, and stays so.
pub(super) fn judge(
    draft: &mut Draft,
    schema: &Schema,
    key: &DraftKey,
    pair: &ShowPair,
) -> BTreeMap<String, DraftIssue> {
    let mut records = std::mem::take(&mut draft.provenance.0);
    let mut kept = BTreeMap::new();
    let mut issues = BTreeMap::new();
    for (module, list, _) in RULES {
        if *module != key.module_id {
            continue;
        }
        let Some(rule) = rule_at(schema, key, list) else {
            continue;
        };
        let Some(change) = draft
            .changes
            .iter()
            .find(|change| covers(&change.path, list))
        else {
            continue;
        };
        let EditAction::Set(whole) = &change.action else {
            continue;
        };
        let Some(Value::Array(items)) = whole.pointer(&list[change.path.len()..]) else {
            continue;
        };
        let saved = saved_list(pair, list);
        let mut origins = match records.remove(*list) {
            Some(origins) if origins.len() == items.len() => origins,
            _ => same_place(items, saved),
        };
        for (origin, item) in origins.iter_mut().zip(items) {
            if origin.is_some_and(|at| saved.get(at) != Some(item)) {
                *origin = None;
            }
        }
        let broken = origins
            .iter()
            .enumerate()
            .filter(|(_, origin)| origin.is_none())
            .find_map(|(at, _)| Some((at, rule.refusal(items, at)?)));
        if let Some((at, reason)) = broken {
            issues
                .entry(change.path.clone())
                .or_insert_with(|| DraftIssue {
                    path: join(list, &at.to_string()),
                    reason,
                });
        }
        kept.insert((*list).to_owned(), origins);
    }
    draft.provenance.0 = kept;
    issues
}
