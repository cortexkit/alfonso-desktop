//! The media rule changes the person confirmed, kept in Budgets' draft
//! beside the list it holds, and the check every plan for that list
//! passes.
//!
//! Done records each rule it adds, updates or removes by id, with its
//! target, kind and value afterwards. The list the draft holds must be the
//! saved list with exactly those changes made: an updated rule keeps its
//! place, a removed one goes, and new ones follow the saved rules in the
//! order they were confirmed. Every entry not named stays exactly as saved.
//! The check never works out what changed by comparing the two lists; any
//! difference the record doesn't name, such as another rule edited before
//! the review, refuses the whole list.

use serde_json::Value;

use super::{Bar, Covers, Mode, PATH, Period, Rule, RuleTarget, Saved, editable, rule_of};
use crate::wire::settings::{Edit, EditAction, Schema, ShowPair};

/// One rule the person confirmed a change to.
#[derive(Clone, Debug, PartialEq)]
pub struct RuleChange {
    pub id: String,
    pub target: RuleTarget,
    pub covers: Covers,
    /// The rule's whole value afterwards, as written; none when it is
    /// removed.
    pub after: Option<Value>,
}

/// Whether a change adds, updates or removes its rule, by the saved list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Added,
    Updated,
    Removed,
}

/// Every media rule change the person confirmed, in the order they were
/// first confirmed, one per rule id.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Record {
    changes: Vec<RuleChange>,
}

impl Record {
    pub fn new(changes: Vec<RuleChange>) -> Self {
        Self { changes }
    }

    pub fn changes(&self) -> &[RuleChange] {
        &self.changes
    }

    pub fn is_empty(&self) -> bool {
        self.changes.is_empty()
    }

    /// Number of changed rules shown in the review and its summary bar.
    pub fn len(&self) -> usize {
        self.changes.len()
    }

    pub fn change(&self, id: &str) -> Option<&RuleChange> {
        self.changes.iter().find(|change| change.id == id)
    }

    /// Puts `change` in place of the one for its id, or after the others.
    pub(super) fn put(&mut self, change: RuleChange) {
        match self.changes.iter_mut().find(|held| held.id == change.id) {
            Some(held) => *held = change,
            None => self.changes.push(change),
        }
    }

    pub(super) fn take(&mut self, id: &str) {
        self.changes.retain(|change| change.id != id);
    }

    /// Drops every update that leaves its rule exactly as saved.
    pub(super) fn settle(&mut self, saved: &Saved) {
        self.changes
            .retain(|change| match (saved.find(&change.id), &change.after) {
                (Some((_, _, value)), Some(after)) => !same_bytes(value, after),
                _ => true,
            });
    }

    /// Whether `change` adds, updates or removes its rule.
    pub fn kind(change: &RuleChange, saved: &Saved) -> Kind {
        match (saved.find(&change.id).is_some(), change.after.is_some()) {
            (_, false) => Kind::Removed,
            (true, true) => Kind::Updated,
            (false, true) => Kind::Added,
        }
    }

    /// The rules that start a new one-off amount when the change is
    /// applied, by comparison with the saved list: a one-off amount added,
    /// or a rule that becomes one. A one-off amount whose amount changes
    /// keeps the start it was saved with.
    pub fn fresh_starts<'a>(&'a self, saved: &Saved) -> Vec<&'a str> {
        self.changes
            .iter()
            .filter(|change| fresh_start(change, saved))
            .map(|change| change.id.as_str())
            .collect()
    }

    /// The record with each new one-off amount ([`Self::fresh_starts`])
    /// counting from `since_ms`, the time Apply was pressed. That member of
    /// those rules is the only one that changes: every other change, and
    /// every other member, stays exactly as confirmed.
    pub fn started_at(&self, saved: &Saved, since_ms: i64) -> Self {
        let fresh: Vec<String> = self
            .fresh_starts(saved)
            .into_iter()
            .map(str::to_owned)
            .collect();
        let mut started = self.clone();
        for change in &mut started.changes {
            if !fresh.contains(&change.id) {
                continue;
            }
            if let Some(mode) = change
                .after
                .as_mut()
                .and_then(|after| after.get_mut("mode"))
                .and_then(Value::as_object_mut)
            {
                mode.insert("since_ms".into(), Value::from(since_ms));
            }
        }
        started
    }
}

fn after_rule(change: &RuleChange) -> Option<Rule> {
    rule_of(change.after.as_ref()?)
}

fn fresh_start(change: &RuleChange, saved: &Saved) -> bool {
    let Some(after) = after_rule(change) else {
        return false;
    };
    after.mode.period() == Some(Period::Once)
        && saved
            .find(&change.id)
            .is_none_or(|(_, rule, _)| rule.mode.period() != Some(Period::Once))
}

/// Whether two values are written alike, member order included.
pub(super) fn same_bytes(a: &Value, b: &Value) -> bool {
    serde_json::to_string(a).ok() == serde_json::to_string(b).ok()
}

/// Whether an amount is one the person may have entered: a whole number
/// of cents within the range a limit takes.
fn entered(limit: &Value) -> bool {
    super::exact_cents(limit).is_some()
}

/// Checks one confirmed change against the saved list.
fn change_fits(change: &RuleChange, saved: &Saved) -> bool {
    if change.id.trim().is_empty() {
        return false;
    }
    let after = match &change.after {
        None => None,
        Some(value) => match rule_of(value) {
            Some(rule)
                if rule.id == change.id
                    && rule.target == change.target
                    && rule.covers == change.covers =>
            {
                Some((rule, value))
            }
            _ => return false,
        },
    };
    let Some((_, was, was_value)) = saved.find(&change.id) else {
        // A new rule: never an id a saved entry carries, an amount the
        // person entered, and for a one-off amount a start.
        return match after {
            None => false,
            Some((rule, _)) => {
                !saved.holds_id(&change.id)
                    && rule.mode.limit().is_none_or(entered)
                    && (rule.mode.period() != Some(Period::Once) || rule.mode.since_ms().is_some())
            }
        };
    };
    if was.target != change.target || was.covers != change.covers {
        // A rule that changes whom or what it covers is a removal and an
        // addition, never the same id.
        return false;
    }
    let Some((rule, value)) = after else {
        return true;
    };
    // The rule keeps its members, their order and every one but its mode
    // exactly as saved.
    let (Some(was_members), Some(members)) = (was_value.as_object(), value.as_object()) else {
        return false;
    };
    if !was_members.keys().eq(members.keys())
        || ["id", "kind", "scope"]
            .iter()
            .any(|name| !same_bytes(&was_members[*name], &members[*name]))
    {
        return false;
    }
    let limit_fits = match (rule.mode.limit(), was.mode.limit()) {
        (None, _) => true,
        // An amount left as saved stays exactly as saved; any other is one
        // the person entered.
        (Some(limit), Some(saved_limit)) if same_bytes(limit, saved_limit) => true,
        (Some(limit), _) => entered(limit),
    };
    let start_fits = match (&was.mode, &rule.mode) {
        // A one-off amount keeps counting from its saved start.
        (
            Mode::Allowance {
                period: Period::Once,
                since_ms: was_start,
                ..
            },
            Mode::Allowance {
                period: Period::Once,
                since_ms,
                ..
            },
        ) => since_ms == was_start,
        (_, rule_mode) => {
            rule_mode.period() != Some(Period::Once) || rule_mode.since_ms().is_some()
        }
    };
    limit_fits && start_fits
}

/// Whether the record is one the media dialog's Done could have made
/// against `saved`: each rule changed once, each change fits the saved
/// rule it names, no new id takes the target and kind of a saved rule, and
/// the list afterwards has no two rules with one id or one target and kind.
pub fn check(saved: &Saved, record: &Record) -> Result<(), Bar> {
    if !saved.familiar() {
        return Err(Bar::Unfamiliar);
    }
    let changes = record.changes();
    for (at, change) in changes.iter().enumerate() {
        if changes[..at].iter().any(|other| other.id == change.id) || !change_fits(change, saved) {
            return Err(Bar::Mismatch);
        }
        // A saved rule's target and kind come back only as that rule, with
        // its id and its one-off start, even when this same record removes
        // it: only a removal already applied lets a new rule take them, or
        // the allowance would start again unseen. A saved rule this record
        // leaves in place is a collision, said below.
        let added = saved.find(&change.id).is_none() && change.after.is_some();
        if added
            && saved
                .with_tuple(&change.target, change.covers)
                .is_some_and(|rule| record.change(&rule.id).is_some_and(|c| c.after.is_none()))
        {
            return Err(Bar::Mismatch);
        }
    }
    let after = apply(saved, record)?;
    let rules: Vec<Rule> = after.iter().filter_map(rule_of).collect();
    if rules.len() != after.len() {
        return Err(Bar::Mismatch);
    }
    for (at, rule) in rules.iter().enumerate() {
        if rules[..at]
            .iter()
            .any(|other| other.id == rule.id || other.tuple() == rule.tuple())
        {
            return Err(Bar::Collides);
        }
    }
    Ok(())
}

/// The saved list with exactly the record's changes made: each updated
/// rule in its saved place, each removed one gone, new ones after the
/// saved rules in the order confirmed. Every other entry is the saved
/// value itself.
pub fn apply(saved: &Saved, record: &Record) -> Result<Vec<Value>, Bar> {
    if !saved.familiar() {
        return Err(Bar::Unfamiliar);
    }
    let mut list = Vec::new();
    for entry in &saved.entries {
        let id = entry.rule.as_ref().map(|rule| rule.id.as_str());
        match record
            .changes()
            .iter()
            .find(|change| Some(change.id.as_str()) == id)
        {
            None => list.push(entry.value.clone()),
            Some(RuleChange {
                after: Some(after), ..
            }) => list.push(after.clone()),
            Some(RuleChange { after: None, .. }) => {}
        }
    }
    for change in record.changes() {
        if saved.find(&change.id).is_some() {
            continue;
        }
        list.push(change.after.clone().ok_or(Bar::Mismatch)?);
    }
    Ok(list)
}

/// What the draft writes at [`PATH`] for the record: the whole list in one
/// set, or nothing at all once no change is left, so a list that was
/// absent stays absent and a saved empty list stays saved.
pub fn action(saved: &Saved, record: &Record) -> Result<Option<EditAction>, Bar> {
    if record.is_empty() {
        return Ok(None);
    }
    check(saved, record)?;
    Ok(Some(EditAction::Set(Value::Array(apply(saved, record)?))))
}

/// The typed check Budgets uses for the media list before a
/// plan is asked for and against every plan: the schema takes the list
/// here, the saved list can be rewritten exactly, the record is one Done
/// could have made, and the list `edit` sets is exactly the saved list
/// with the record's changes. An empty list is written only when the
/// record removes the last of a saved list's rules.
pub fn fits(pair: &ShowPair, schema: &Schema, edit: &Edit, record: Option<&Record>) -> bool {
    let EditAction::Set(Value::Array(held)) = &edit.action else {
        return false;
    };
    let Some(record) = record.filter(|record| !record.is_empty()) else {
        return false;
    };
    let Ok(saved) = editable(pair, schema) else {
        return false;
    };
    edit.path == PATH
        && edit.module_id == super::settings::MODULE
        && edit.layer == "user"
        && check(&saved, record).is_ok()
        && apply(&saved, record)
            .is_ok_and(|after| same_bytes(&Value::Array(after), &Value::Array(held.clone())))
}

/// Whether the media part of Budgets' held edits is exactly the record:
/// one edit at [`PATH`] that [`fits`] when the draft records changes, and
/// none when it records none.
pub fn draft_fits(
    pair: &ShowPair,
    schema: &Schema,
    edits: &[Edit],
    record: Option<&Record>,
) -> bool {
    let mut media = edits.iter().filter(|edit| edit.path == PATH);
    match (media.next(), media.next(), record) {
        (None, _, None) => true,
        (Some(edit), None, Some(record)) => fits(pair, schema, edit, Some(record)),
        _ => false,
    }
}
