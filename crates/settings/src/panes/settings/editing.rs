//! How a setting is edited before the person approves it.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{Map, Value};
use subc_client_rs::ConfigEdit;

use crate::panes::settings::state::SettingsState;
use crate::wire::settings::{
    DraftKey, DraftPart, Edit, EditAction, Field, FieldKind, Level, Schema, ShowPair,
};

use super::review::admission::{belongs, part_allows};
pub use super::validation::{DraftIssue, validate};
use super::validation::{members, named, own_rule};
use super::{autonomy, forms, schedule, words};
use crate::panes::autonomy_level;
use crate::panes::spending::media::{self, record::Record as MediaRecord};
use crate::panes::spending::{named_maps, settings as budgets};
use crate::typed_number::normalize;

/// Schema ownership of settings keyed by project in the user's file.
pub mod personal;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CopyKind {
    NewKey,
    List,
    NamedMap,
}

#[derive(Clone, Debug, PartialEq)]
struct Change {
    path: String,
    action: EditAction,
    copy: Option<CopyKind>,
}

/// One module at one level. Candidates that do not pass validation stay here
/// so the person can finish editing them, but never enter the plan.
#[derive(Clone, Debug, PartialEq)]
pub struct Draft {
    base_generation: u64,
    changes: Vec<Change>,
    text: BTreeMap<String, String>,
    json: BTreeMap<String, String>,
    /// Schedule controls that show something their drafted value alone
    /// would not: a choice picked whose value reads as another, or a time
    /// field that doesn't hold a time yet, which drafts nothing until it
    /// does.
    schedules: BTreeMap<String, schedule::Control>,
    /// New list items and map keys that still hold the blank they were
    /// added with, because their schema gives nothing to start at. Each
    /// waits, out of the plan and with no error, until the person gives it
    /// a value.
    pending: BTreeSet<String>,
    held: Vec<Edit>,
    issues: BTreeMap<String, DraftIssue>,
    checked: bool,
    schema_dropped: usize,
    /// The media rule changes the person confirmed, kept beside the list
    /// held at that setting and never worked out from it. Only Budgets'
    /// draft holds one; taking back the list takes it with it.
    media: Option<MediaRecord>,
    /// The typed budget changes that belong to each staged whole map.
    named_maps: named_maps::Intents,
    /// Which saved item each item of a list with an entry rule still is,
    /// so only items entered or changed here are judged by the rule.
    provenance: entry_rules::Provenance,
    pub(super) personal_binding: Option<std::sync::Arc<super::levels::PersonalBinding>>,
    remote_builds_account: Option<u64>,
}

impl Draft {
    pub(super) fn new(base_generation: u64) -> Self {
        Self {
            base_generation,
            changes: Vec::new(),
            text: BTreeMap::new(),
            json: BTreeMap::new(),
            schedules: BTreeMap::new(),
            pending: BTreeSet::new(),
            held: Vec::new(),
            issues: BTreeMap::new(),
            checked: true,
            schema_dropped: 0,
            media: None,
            named_maps: named_maps::Intents::default(),
            provenance: entry_rules::Provenance::default(),
            personal_binding: None,
            remote_builds_account: None,
        }
    }

    pub fn base_generation(&self) -> u64 {
        self.base_generation
    }

    pub fn held(&self) -> &[Edit] {
        &self.held
    }

    /// Keep affected edits with the account in which they began. Removing
    /// every affected edit frees a mixed draft to take edits for a new account.
    pub fn bind_remote_builds(&mut self, key: &DraftKey, account: Option<u64>) {
        if self.edits_remote_builds(key) {
            self.remote_builds_account = self.remote_builds_account.or(account);
        } else {
            self.remote_builds_account = None;
        }
    }

    pub fn edits_remote_builds(&self, key: &DraftKey) -> bool {
        key.part == DraftPart::Module
            && !self.every_edit_path(|path| {
                super::Visibility::default().edit_allowed(&key.module_id, path)
            })
    }

    pub fn remote_builds_account(&self) -> Option<u64> {
        self.remote_builds_account
    }

    /// The last verified name of this draft's own project, not the current
    /// window's name. It remains available when proof is lost.
    pub fn personal_label(&self) -> Option<&str> {
        Some(&self.personal_binding.as_ref()?.label)
    }

    pub fn personal_stranded(&self) -> bool {
        self.personal_binding
            .as_ref()
            .is_some_and(|binding| binding.stranded)
    }

    pub(super) fn claims_page(&self) -> bool {
        !self.personal_stranded() && (!self.changes.is_empty() || !self.issues.is_empty())
    }

    pub(super) fn same_discard_revision(&self, saved: &Self) -> bool {
        self == saved
            && match (&self.personal_binding, &saved.personal_binding) {
                (Some(now), Some(then)) => std::sync::Arc::ptr_eq(now, then),
                _ => true,
            }
    }

    /// Includes candidates, unfinished entries and invalid input, but not
    /// the editor's formatting of a value that was not changed.
    pub(super) fn every_edit_path(&self, allows: impl FnMut(&str) -> bool) -> bool {
        self.changes
            .iter()
            .map(|change| change.path.as_str())
            .chain(self.held.iter().map(|edit| edit.path.as_str()))
            .chain(self.pending.iter().map(String::as_str))
            .chain(
                self.issues
                    .iter()
                    .flat_map(|(path, issue)| [path.as_str(), issue.path.as_str()]),
            )
            .all(allows)
    }

    /// Whether the person changed anything here that isn't applied, also
    /// one they haven't finished. An open editor alone is no change.
    pub fn has_edits(&self) -> bool {
        !self.every_edit_path(|_| false)
    }

    #[cfg(test)]
    pub(super) fn held_mut(&mut self) -> &mut Vec<Edit> {
        &mut self.held
    }

    /// The media rule changes the person confirmed, if the draft holds any.
    pub fn media_record(&self) -> Option<&MediaRecord> {
        self.media.as_ref()
    }

    /// Records the confirmed media rule changes beside the list just
    /// staged for them; none, or an empty record, records nothing.
    pub(crate) fn set_media_record(&mut self, record: Option<MediaRecord>) {
        self.media = record.filter(|record| !record.is_empty());
    }

    pub fn named_map_intent(&self, category: named_maps::Category) -> Option<&named_maps::Intent> {
        self.named_maps.get(category)
    }

    pub(crate) fn named_map_intents(&self) -> &named_maps::Intents {
        &self.named_maps
    }

    /// Cancel one row in the record without staging from unread settings.
    /// Keep a surviving map's slot so replay can replace its withheld payload.
    pub(crate) fn withhold_named_map(
        &mut self,
        category: named_maps::Category,
        row: &str,
        intent: Option<named_maps::Intent>,
    ) {
        let path = category.path();
        self.held.retain(|edit| edit.path != path);
        if intent.is_some() {
            self.issues.insert(
                path.into(),
                DraftIssue {
                    path: path.into(),
                    reason: named_maps::Refusal::Unread.words().into(),
                },
            );
        } else {
            self.changes.retain(|change| change.path != path);
            self.issues.remove(path);
        }
        self.named_maps.write(category, Some(row), intent);
    }

    /// The change at exactly `path`, whether or not it is in the plan: one
    /// that breaks a rule stays here, out of `held`, until it is fixed or
    /// taken back.
    pub fn change_at(&self, path: &str) -> Option<&EditAction> {
        self.changes
            .iter()
            .find(|change| change.path == path)
            .map(|change| &change.action)
    }

    /// There is nothing to keep once the last edit or editor is gone.
    pub fn is_empty(&self) -> bool {
        self.changes.is_empty()
            && self.text.is_empty()
            && self.json.is_empty()
            && self.schedules.is_empty()
            && self.schema_dropped == 0
    }

    /// A newly added key can always be thrown away, even while unfinished.
    pub(super) fn is_new_key(&self, path: &str) -> bool {
        self.changes
            .iter()
            .any(|change| change.path == path && change.copy == Some(CopyKind::NewKey))
    }

    pub fn issues(&self) -> &BTreeMap<String, DraftIssue> {
        &self.issues
    }

    pub fn typed_text(&self, path: &str) -> Option<&str> {
        self.text.get(path).map(String::as_str)
    }

    pub fn json_text(&self, path: &str) -> Option<&str> {
        self.json.get(path).map(String::as_str)
    }

    /// The schedule control at `path`, where it shows something its
    /// drafted value alone would not.
    pub fn schedule(&self, path: &str) -> Option<&schedule::Control> {
        self.schedules.get(path)
    }

    /// Use the same candidate for the Done button and the edit it stages.
    pub fn json_candidate(&self, schema: &Schema, level: &Level, path: &str) -> Option<Value> {
        let field = allowed_field(schema, level, path)?;
        let value = checked_json(field, path, self.json_text(path)?).ok()?;
        writable(field, level, &value).then_some(value)
    }

    pub fn schema_dropped(&self) -> usize {
        self.schema_dropped
    }

    pub fn schema_notice(&self) -> Option<String> {
        (self.schema_dropped > 0).then(|| words::schema_changes_dropped(self.schema_dropped))
    }

    /// What the row draws, including any unfinished working copy.
    pub fn preview(&self, schema: &Schema, pair: &ShowPair, path: &str) -> Option<Value> {
        let edits = self.changes.iter().filter(|change| {
            matches!(change.copy, Some(CopyKind::NewKey | CopyKind::List))
                || self.held.iter().any(|edit| edit.path == change.path)
        });
        preview(schema, pair, path, edits)
    }

    /// The enclosing working copy, even while its Set is withheld.
    pub fn working_copy(&self, path: &str) -> Option<&Value> {
        let change = self.changes.iter().find(|c| {
            c.copy.is_some()
                && covers(&c.path, path)
                && (c.copy != Some(CopyKind::NamedMap)
                    || self.held.iter().any(|edit| edit.path == c.path))
        })?;
        let EditAction::Set(value) = &change.action else {
            return None;
        };
        value.pointer(path.strip_prefix(&change.path)?)
    }

    fn clear_under(&mut self, path: &str) {
        self.changes.retain(|c| !covers(path, &c.path));
        self.clear_text_under(path);
        self.named_maps.clear_under(path);
        // Whatever writes here next replaces any ruled list at or inside
        // `path`, so no item there keeps the origin it had.
        self.provenance.forget_under(path);
        if covers(path, media::PATH) {
            self.media = None;
        }
    }

    fn clear_text_under(&mut self, path: &str) {
        self.text.retain(|p, _| !covers(path, p));
        self.json.retain(|p, _| !covers(path, p));
        self.schedules.retain(|p, _| !covers(path, p));
        self.pending.retain(|p| !covers(path, p));
    }

    /// Whether a new item or key at or inside `path` still waits for its
    /// first value.
    pub fn waiting(&self, path: &str) -> bool {
        self.pending
            .iter()
            .any(|p| covers(path, p) || covers(p, path))
    }

    /// Whether an item of the list at `path` holds text the person is still
    /// typing, or still waits for its first value: the unfinished items a
    /// list edit carries along with the list (see [`DraftForms::list_edit`]).
    pub fn list_unfinished(&self, path: &str) -> bool {
        let item = |at: &String| {
            at.strip_prefix(path)
                .and_then(|tail| tail.strip_prefix('/'))
                .is_some_and(|index| !index.is_empty() && !index.contains('/'))
        };
        self.text.keys().any(item) || self.pending.iter().any(item)
    }

    fn stage(
        &mut self,
        pair: &ShowPair,
        key: &DraftKey,
        path: &str,
        action: EditAction,
        copy: Option<CopyKind>,
    ) {
        // A form action may not rewrite a typed budget map's payload.
        if self.changes.iter().any(|change| {
            change.copy == Some(CopyKind::NamedMap)
                && (covers(&change.path, path) || covers(path, &change.path))
        }) {
            return;
        }
        let was_new = self
            .changes
            .iter()
            .any(|c| c.path == path && c.copy == Some(CopyKind::NewKey));
        self.clear_under(path);
        if was_new && action == EditAction::Remove {
            return;
        }
        let document = key.level.document(&pair.shown);
        let mut expanded = false;
        if let Some(at) = self.changes.iter().position(|c| covers(&c.path, path)) {
            let ancestor = &mut self.changes[at];
            match &mut ancestor.action {
                EditAction::Set(value) => {
                    change_value(value, &path[ancestor.path.len()..], action);
                    // A nested list cannot send its own Set while an outer Set
                    // owns it. Keep the outer value visible if the list breaks a rule.
                    if copy == Some(CopyKind::List) && ancestor.copy.is_none() {
                        ancestor.copy = copy;
                    }
                    return;
                }
                EditAction::Remove => {
                    let ancestor = self.changes.remove(at);
                    if let Some(value) = document.and_then(|doc| doc.pointer(&ancestor.path)) {
                        expand_remove(&ancestor.path, value, path, &mut self.changes);
                    }
                    expanded = true;
                }
            }
        }

        let unchanged = match &action {
            // A default that was never saved is still a new choice. Only
            // the member in the user's document can make a Set redundant.
            EditAction::Set(value) if matches!(key.part, DraftPart::PersonalProject(_)) => {
                document.and_then(|doc| doc.pointer(path)) == Some(value)
            }
            EditAction::Set(value) => {
                !expanded && copy.is_none() && pair.shown.value_at(path) == Some(value)
            }
            EditAction::Remove => document.and_then(|doc| doc.pointer(path)).is_none(),
        };
        if !unchanged {
            self.changes.push(Change {
                path: path.into(),
                action,
                copy: was_new.then_some(CopyKind::NewKey).or(copy),
            });
        }
    }

    fn check(&mut self, schema: &Schema, key: &DraftKey, pair: &ShowPair) {
        // A named map was already checked when its payload was written. Reuse
        // its held edit so typing in one category doesn't copy the others.
        let mut maps: BTreeMap<_, _> = std::mem::take(&mut self.held)
            .into_iter()
            .filter_map(|edit| Some((named_maps::Category::at(&edit.path)?, edit)))
            .collect();
        self.issues.clear();
        self.checked = true;
        let mut broken_entries = entry_rules::judge(self, schema, key, pair);
        let mut open_json_issues = Vec::new();
        for (path, text) in &self.json {
            if let Some(field) = allowed_field(schema, &key.level, path)
                && let Err(reason) = checked_json(field, path, text)
            {
                let issue = DraftIssue {
                    path: path.clone(),
                    reason,
                };
                if let Some(copy) = self
                    .changes
                    .iter()
                    .find(|c| c.copy.is_some() && covers(&c.path, path))
                {
                    self.issues.entry(copy.path.clone()).or_insert(issue);
                } else {
                    open_json_issues.push((path.clone(), issue));
                }
            }
        }
        for (path, text) in &self.text {
            if self.pending.iter().any(|p| covers(p, path)) {
                continue;
            }
            if let Some(field) = allowed_field(schema, &key.level, path)
                && let Err(reason) = if autonomy::eligible(&key.module_id, field) {
                    autonomy::typed_issue(text).map_or(Ok(()), |why| Err(why.to_owned()))
                } else {
                    typed_value(field, text).and_then(|value| {
                        validate(field, &value, path).map_or(Ok(()), |issue| Err(issue.reason))
                    })
                }
            {
                let owner = self
                    .changes
                    .iter()
                    .find(|c| covers(&c.path, path))
                    .map_or(path, |c| &c.path);
                self.issues
                    .entry(owner.clone())
                    .or_insert_with(|| DraftIssue {
                        path: path.clone(),
                        reason,
                    });
            }
        }
        for (path, control) in &self.schedules {
            if let Err(reason) = control.value() {
                let owner = self
                    .changes
                    .iter()
                    .find(|c| covers(&c.path, path))
                    .map_or(path, |c| &c.path);
                self.issues
                    .entry(owner.clone())
                    .or_insert_with(|| DraftIssue {
                        path: path.clone(),
                        reason: reason.into(),
                    });
            }
        }
        for change in &self.changes {
            if change.copy == Some(CopyKind::NamedMap)
                && let Some(category) = named_maps::Category::at(&change.path)
                && let Some(intent) = self.named_map_intent(category)
                && intent.belongs(category, schema)
            {
                if let Some(why) = intent.blocked() {
                    self.issues.insert(
                        change.path.clone(),
                        DraftIssue {
                            path: change.path.clone(),
                            reason: why.words().into(),
                        },
                    );
                    continue;
                }
                if !self.issues.contains_key(&change.path)
                    && let Some(held) = maps.remove(&category)
                {
                    self.held.push(held);
                    continue;
                }
            }
            if key == &budgets::key()
                && if change.copy == Some(CopyKind::NamedMap) {
                    !named_maps::Category::at(&change.path).is_some_and(|category| {
                        self.named_map_intent(category)
                            .is_some_and(|intent| intent.belongs(category, schema))
                    })
                } else {
                    named_maps::overlaps(schema, &change.path)
                }
            {
                self.issues.insert(
                    change.path.clone(),
                    DraftIssue {
                        path: change.path.clone(),
                        reason: crate::panes::spending::draft::NOT_ADDED.into(),
                    },
                );
                continue;
            }
            // A new item or key still holding its blank stays out of the
            // plan, and isn't an error the person has to fix yet.
            if self.pending.iter().any(|p| covers(&change.path, p)) {
                continue;
            }
            if self.issues.contains_key(&change.path)
                || !permitted(schema, key, pair, &change.path, &change.action)
            {
                continue;
            }
            if let EditAction::Set(value) = &change.action
                && let Some(field) = allowed_field(schema, &key.level, &change.path)
                && let Some(issue) = validate(field, value, &change.path)
            {
                self.issues.insert(change.path.clone(), issue);
                continue;
            }
            if let Some(issue) = broken_entries.remove(&change.path) {
                self.issues.insert(change.path.clone(), issue);
                continue;
            }
            self.held
                .push(key.edit(change.path.clone(), change.action.clone()));
        }
        self.issues.extend(open_json_issues);
        // Check an enclosing object's own rules, not those of its untouched
        // members. A group at the page's top level is checked only when the
        // saved settings don't hold it yet: then the draft would create it
        // (a new key or member inside it), and the plan must never write an
        // object that lacks a field it requires. Below the top level every
        // enclosing object is checked.
        let ancestors: BTreeSet<_> = self
            .changes
            .iter()
            .map(|change| &change.path)
            .chain(self.issues.keys())
            .flat_map(|path| path.match_indices('/').skip(1).map(|(i, _)| &path[..i]))
            .map(str::to_owned)
            .collect();
        for path in &ancestors {
            if let Some(field) = allowed_field(schema, &key.level, path)
                && matches!(field.kind, FieldKind::Object)
                && (path[1..].contains('/')
                    || pair.shown.value_at(path).is_none()
                    || forms::form(field, forms::Position::TopLevel) != forms::Form::Group)
                && let Some(value) = preview(
                    schema,
                    pair,
                    path,
                    self.changes
                        .iter()
                        .filter(|c| self.held.iter().any(|e| e.path == c.path)),
                )
                && let Some(reason) = own_rule(field, &value)
            {
                self.issues
                    .entry(path.clone())
                    .or_insert_with(|| DraftIssue {
                        path: path.clone(),
                        reason,
                    });
            }
        }
    }

    /// Takes out each edit that asks for what the level's own file already
    /// holds in `pair`: a Set of the value saved at its place, or a Remove
    /// where nothing is saved.
    fn drop_saved(&mut self, schema: &Schema, key: &DraftKey, pair: &ShowPair) {
        let document = key.level.document(&pair.shown);
        let saved: Vec<String> = self
            .held
            .iter()
            .filter(|edit| {
                let now = document.and_then(|document| document.pointer(&edit.path));
                match &edit.action {
                    EditAction::Set(value) => now == Some(value),
                    EditAction::Remove => now.is_none(),
                }
            })
            .map(|edit| edit.path.clone())
            .collect();
        if saved.is_empty() {
            return;
        }
        for path in &saved {
            self.clear_under(path);
        }
        self.check(schema, key, pair);
    }

    pub fn recheck(&mut self, schema: &Schema, key: &DraftKey, pair: Option<&ShowPair>) {
        if key == &budgets::key() {
            self.schema_dropped += self
                .changes
                .iter()
                .filter(|change| change.copy == Some(CopyKind::NamedMap))
                .count();
            self.held.retain(|edit| {
                !self.changes.iter().any(|change| {
                    change.copy == Some(CopyKind::NamedMap) && change.path == edit.path
                })
            });
            self.changes
                .retain(|change| change.copy != Some(CopyKind::NamedMap));
            self.named_maps = named_maps::Intents::default();
        }
        let mut dropped = BTreeSet::new();
        self.changes.retain(|change| {
            // A schema can change who owns an edit while the values are being
            // read again. Do not let another schema change bring that edit back.
            let keep = part_allows(key, schema, &change.path, &change.action)
                && pair.is_none_or(|pair| {
                    forbidden_path(schema, key, pair, &change.path, &change.action).is_none()
                });
            if !keep {
                dropped.insert(change.path.clone());
            }
            keep
        });
        self.text.retain(|path, _| {
            if dropped.iter().any(|p| covers(p, path)) {
                return false;
            }
            let target = outermost_list(schema, path).unwrap_or(path);
            if personal::owns_path(key, schema, target)
                && (pair.is_none() || allowed_field(schema, &key.level, path).is_some())
            {
                return true;
            }
            dropped.insert(path.clone());
            false
        });
        self.json.retain(|path, _| {
            if dropped.iter().any(|p| covers(p, path)) {
                return false;
            }
            let keep = personal::owns_path(key, schema, path)
                && (pair.is_none()
                    || allowed_field(schema, &key.level, path)
                        .is_some_and(|field| field.ck_kind.as_deref() == Some("json")));
            if !keep {
                dropped.insert(path.clone());
            }
            keep
        });
        self.schedules.retain(|path, _| {
            if dropped.iter().any(|p| covers(p, path)) {
                return false;
            }
            let keep = personal::owns_path(key, schema, path)
                && (pair.is_none()
                    || allowed_field(schema, &key.level, path).is_some_and(schedule::marks));
            if !keep {
                dropped.insert(path.clone());
            }
            keep
        });
        self.schema_dropped += dropped.len();
        self.held.retain(|edit| !dropped.contains(&edit.path));
        for path in &dropped {
            self.clear_text_under(path);
            self.provenance.forget_under(path);
        }
        if dropped.iter().any(|path| covers(path, media::PATH)) {
            self.media = None;
        }
        let Some(pair) = pair else {
            self.checked = false;
            return;
        };

        // A new type or rule may turn previously invalid typing into a Set.
        for (path, text) in std::mem::take(&mut self.text) {
            self.type_at(schema, key, pair, &path, &text);
        }
        self.check(schema, key, pair);
    }

    pub fn refresh(&mut self, schema: &Schema, key: &DraftKey, pair: &ShowPair) {
        if self.checked {
            if key == &budgets::key() {
                for category in named_maps::Category::ALL {
                    let Some(intent) = self.named_maps.get_mut(category) else {
                        continue;
                    };
                    let action = intent.refresh(schema, pair);
                    if action.is_some() || intent.blocked().is_some() {
                        self.held.retain(|edit| edit.path != category.path());
                    }
                    if let Some(action) = action
                        && let Some(change) = self
                            .changes
                            .iter_mut()
                            .find(|change| change.path == category.path())
                    {
                        change.action = action;
                    }
                }
            }
            self.check(schema, key, pair);
        } else {
            self.recheck(schema, key, Some(pair));
        }
    }

    fn type_at(
        &mut self,
        schema: &Schema,
        key: &DraftKey,
        pair: &ShowPair,
        path: &str,
        text: &str,
    ) -> bool {
        let Some(field) = allowed_field(schema, &key.level, path) else {
            return false;
        };
        let target = outermost_list(schema, path).unwrap_or(path);
        if !personal::owns_path(key, schema, target) {
            return false;
        }
        if autonomy::eligible(&key.module_id, field) {
            // An emptied box stages nothing, never taking the value out.
            match autonomy_level::Level::parse_text(text) {
                Some(level) => {
                    let value = autonomy::value(pair, path, level);
                    self.stage(pair, key, path, EditAction::Set(value), None);
                    // The box keeps what was typed ("0." on the way to
                    // "0.5") wherever the number writes it otherwise.
                    if text != level.to_string() {
                        self.text.insert(path.into(), text.into());
                    }
                }
                None => self.hold_unread(path, text),
            }
            return true;
        }
        if text.is_empty()
            && !matches!(key.part, DraftPart::PersonalProject(_))
            && cleared_by_removing(field, pair, path)
        {
            // Emptying an optional text that has no default takes its value
            // out, as its reset arrow does; it never saves an empty text.
            // The box keeps showing what was typed: nothing.
            let action = EditAction::Remove;
            if target == path && !part_allows(key, schema, path, &action) {
                return false;
            }
            self.stage(pair, key, path, action, None);
            self.text.insert(path.into(), String::new());
            return true;
        }
        if let Ok(value) = typed_value(field, text) {
            let valid = validate(field, &value, path).is_none();
            // A number shown in a unit keeps what was typed while its box
            // has the keyboard, so "90 s" is never rewritten mid-word; it
            // takes its written form when the box lets go
            // ([`DraftForms::settle_typing`]).
            let keep = !valid || field.unit.is_some() || keeps_typing(&value, text);
            let action = EditAction::Set(value);
            if target == path && !part_allows(key, schema, path, &action) {
                return false;
            }
            self.stage(pair, key, path, action, None);
            if keep {
                self.text.insert(path.into(), text.into());
            }
        } else {
            self.hold_unread(path, text);
        }
        true
    }

    /// Keeps typed `text` that sets no value at `path`, for the person to
    /// finish. Inside a copy, keep the last parseable item and the exact
    /// typing: the text withholds the enclosing Set until it parses.
    /// Otherwise what was drafted at `path` is taken back.
    fn hold_unread(&mut self, path: &str, text: &str) {
        if !self
            .changes
            .iter()
            .any(|c| covers(&c.path, path) && (c.path != path || c.copy.is_some()))
        {
            self.clear_under(path);
        }
        self.text.insert(path.into(), text.into());
    }
}

/// A draft and the accepted reads that its form actions need.
pub struct DraftForms<'a> {
    key: &'a DraftKey,
    pair: &'a ShowPair,
    schema: &'a Schema,
    draft: &'a mut Draft,
}

pub(super) enum FeatureDraftRefusal {
    Disallowed(String),
    StillOn,
    Unavailable,
}

impl SettingsState {
    /// Stage a checked budget map and its record atomically. Ordinary form
    /// staging cannot turn an equal shared value into an explicit local copy.
    pub(crate) fn stage_named_map(
        &mut self,
        category: named_maps::Category,
        row: Option<&str>,
        candidate: Option<named_maps::Candidate>,
    ) -> Result<(), named_maps::Refusal> {
        use named_maps::Refusal;

        let key = budgets::key();
        let path = category.path();
        let forms = self.draft_forms(&key).ok_or(Refusal::Unread)?;
        let draft = forms.draft;
        if draft.changes.iter().any(|change| {
            (covers(&change.path, path) || covers(path, &change.path))
                && !(change.path == path && change.copy == Some(CopyKind::NamedMap))
        }) {
            // A plain form value is not proof of what the person changed.
            return Err(Refusal::UnrecordedEdit);
        }
        let (intent, action) = candidate.map_or((None, None), |candidate| {
            let (intent, action) = candidate.into_parts();
            (Some(intent), Some(action))
        });
        let index = draft
            .changes
            .iter()
            .position(|change| change.path == path)
            .unwrap_or(draft.changes.len());
        let previous = (index < draft.changes.len()).then(|| draft.changes.remove(index));
        let previous_held = draft
            .held
            .iter()
            .position(|edit| edit.path == path)
            .map(|index| draft.held.remove(index));
        let previous_intent = draft.named_maps.replace(category, intent);
        let previous_issues = draft.issues.clone();
        let adds_change = action.is_some();
        if let Some(action) = action {
            draft.changes.insert(
                index,
                Change {
                    path: path.into(),
                    action,
                    copy: Some(CopyKind::NamedMap),
                },
            );
        }
        draft.check(forms.schema, &key, forms.pair);
        let is_held = draft.held.iter().any(|edit| edit.path == path);
        let new_issue = draft.issues.iter().any(|(at, issue)| {
            (covers(path, at) || covers(at, path)) && previous_issues.get(at) != Some(issue)
        });
        if is_held != adds_change || new_issue {
            if adds_change {
                draft.changes.remove(index);
                draft.held.retain(|edit| edit.path != path);
            }
            if let Some(previous) = previous {
                draft.changes.insert(index, previous);
            }
            draft.held.extend(previous_held);
            draft.named_maps.replace(category, previous_intent);
            draft.check(forms.schema, &key, forms.pair);
            if draft.is_empty() {
                self.drafts.remove(&key);
            }
            return Err(Refusal::NotRepresentable);
        }
        draft.named_maps.advance(category, row);
        if draft.is_empty() {
            self.drafts.remove(&key);
        }
        Ok(())
    }

    /// Simulate a feature press on the same form state used to draw its settings.
    pub(super) fn proposed_feature_draft(
        &self,
        key: &DraftKey,
        pair: &ShowPair,
        recommended: &BTreeMap<String, Value>,
        on: bool,
    ) -> Result<Draft, FeatureDraftRefusal> {
        if self.sibling_draft_claims(key) {
            return Err(FeatureDraftRefusal::Unavailable);
        }
        let schema = self
            .schemas
            .get(&key.module_id)
            .and_then(|schema| schema.as_ref().ok())
            .ok_or(FeatureDraftRefusal::Unavailable)?;
        let mut draft = self
            .drafts
            .get(key)
            .cloned()
            .unwrap_or_else(|| Draft::new(pair.shown.base_generation));
        let mut forms = DraftForms {
            key,
            pair,
            schema,
            draft: &mut draft,
        };
        for (path, value) in recommended {
            if allowed_field(schema, &key.level, path).is_none() {
                return Err(FeatureDraftRefusal::Disallowed(path.clone()));
            }
            if on && forms.preview(path).as_ref() == Some(value) {
                forms.draft.clear_text_under(path);
                forms.check();
                continue;
            }
            if !on
                && key
                    .level
                    .document(&pair.shown)
                    .and_then(|doc| doc.pointer(path))
                    .is_none()
                && !forms.draft.changes.iter().any(|change| {
                    change.path != *path
                        && covers(&change.path, path)
                        && matches!(change.action, EditAction::Set(_))
                })
            {
                forms.draft.clear_under(path);
                forms.check();
                continue;
            }
            let action = if on {
                EditAction::Set(value.clone())
            } else {
                EditAction::Remove
            };
            if let Some(path) = forbidden_path(schema, key, pair, path, &action) {
                return Err(FeatureDraftRefusal::Disallowed(path));
            }
            if !forms.stage(path, action) {
                return Err(FeatureDraftRefusal::Unavailable);
            }
        }
        let now_on = recommended
            .iter()
            .all(|(path, value)| forms.preview(path).as_ref() == Some(value));
        match (on, now_on) {
            (true, false) => Err(FeatureDraftRefusal::Unavailable),
            (false, true) => Err(FeatureDraftRefusal::StillOn),
            _ => Ok(draft),
        }
    }

    pub fn draft_forms<'a>(&'a mut self, key: &'a DraftKey) -> Option<DraftForms<'a>> {
        if self.sibling_draft_claims(key)
            || self.drafts.get(key).is_some_and(Draft::personal_stranded)
        {
            return None;
        }
        let schema = self.schemas.get(&key.module_id)?.as_ref().ok()?;
        let pair = self.show_pairs.get(key)?;
        let draft = self
            .drafts
            .entry(key.clone())
            .or_insert_with(|| Draft::new(pair.shown.base_generation));
        Some(DraftForms {
            key,
            pair,
            schema,
            draft,
        })
    }

    pub(super) fn sibling_draft_claims(&self, key: &DraftKey) -> bool {
        personal::sibling(key)
            .and_then(|other| self.drafts.get(&other))
            .is_some_and(Draft::claims_page)
    }

    /// Inputs for the reviewed plan, not authority to send it. The draft's
    /// original generation is kept even after a later show has arrived.
    pub fn draft_plan_inputs(
        &self,
        key: &DraftKey,
    ) -> Option<(BTreeMap<String, u64>, Vec<ConfigEdit>)> {
        let draft = self.drafts.get(key)?;
        let pair = self.show_pairs.get(key)?;
        if (!draft.named_maps.is_empty()
            && !self.schemas.get(&key.module_id).is_some_and(Result::is_ok))
            || !draft.checked
            || !draft.issues.is_empty()
            || draft.held.is_empty()
        {
            return None;
        }
        Some((
            BTreeMap::from([(key.module_id.clone(), draft.base_generation)]),
            match self.schemas.get(&key.module_id) {
                Some(Ok(schema)) => together(schema, pair, &draft.held),
                _ => draft.held.clone(),
            }
            .iter()
            .map(Edit::config_edit)
            .collect(),
        ))
    }

    /// Use a newer accepted pair after the daemon says the review's base changed.
    pub fn rebase_draft(&mut self, key: &DraftKey) -> bool {
        let (Some(pair), Some(draft)) = (self.show_pairs.get(key), self.drafts.get_mut(key)) else {
            return false;
        };
        if pair.shown.base_generation <= draft.base_generation {
            return false;
        }
        draft.base_generation = pair.shown.base_generation;
        true
    }

    /// Moves `key`'s draft onto the pair read now, which must be at
    /// `generation`, once the person compared the two after the saved
    /// settings changed under a review: a later pair at the same generation
    /// counts, an older one never does. The edits stay and are checked
    /// again against that pair.
    pub fn revise_draft(&mut self, key: &DraftKey, generation: u64) -> bool {
        let (Some(pair), Some(Ok(schema)), Some(draft)) = (
            self.show_pairs.get(key),
            self.schemas.get(&key.module_id),
            self.drafts.get_mut(key),
        ) else {
            return false;
        };
        if pair.shown.base_generation != generation || generation < draft.base_generation {
            return false;
        }
        draft.base_generation = generation;
        draft.refresh(schema, key, pair);
        // The draft now rests on another reading of the settings, so no
        // Add form opened over the old one may add to it, even where
        // every value it watches reads the same.
        self.add_sheets.latch_key(key);
        true
    }

    /// Moves `key`'s draft onto the settings read now, when they are newer
    /// than those it was made over, without the edits their own file already
    /// holds. A draft with no other edit ends. Says whether the draft
    /// changed.
    pub(super) fn adopt_draft(&mut self, key: &DraftKey) -> bool {
        let (Some(pair), Some(draft)) = (self.show_pairs.get(key), self.drafts.get(key)) else {
            return false;
        };
        let generation = pair.shown.base_generation;
        if generation <= draft.base_generation || !self.revise_draft(key, generation) {
            return false;
        }
        self.drop_saved(key);
        true
    }

    /// Takes out of `key`'s draft each edit its own file already holds in
    /// the settings read now. A draft with nothing else ends.
    pub(super) fn drop_saved(&mut self, key: &DraftKey) {
        if let (Some(pair), Some(Ok(schema)), Some(draft)) = (
            self.show_pairs.get(key),
            self.schemas.get(&key.module_id),
            self.drafts.get_mut(key),
        ) {
            draft.drop_saved(schema, key, pair);
            if draft.is_empty() {
                self.drafts.remove(key);
            }
        }
    }
}

/// What a control's press must find again to act, beside the schema and
/// the item: the key's review round it was drawn in and, for a setting a
/// rule hides without some outside evidence, the revision of the evidence
/// it was drawn with. The two are compared separately and exactly; a
/// control no such rule affects carries no revision, as a bare round does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EditContext {
    round: u64,
    proof: Option<u64>,
}

impl EditContext {
    /// A control drawn in the key's `round`th draft with the evidence
    /// revision `proof`, or with none held then.
    pub fn bound(round: u64, proof: Option<u64>) -> Self {
        Self { round, proof }
    }
}

/// A control bound to the review round alone, as every control was before.
impl From<u64> for EditContext {
    fn from(round: u64) -> Self {
        Self { round, proof: None }
    }
}

/// What a settings control acts on, recorded as it is drawn: the draft's
/// key and the setting's exact pointer, which schema and which of the
/// key's drafts it was drawn over ([`EditContext`]), and, for one item of
/// a list, the item as it was drawn. A press, a pick from a menu the
/// control opened or a chooser's late answer acts only while every one of
/// these still holds, so once its row, its draft or its schema has been
/// replaced it does nothing. The window and the scope are checked where
/// the press arrives.
#[derive(Clone, Debug, PartialEq)]
pub struct Target {
    pub key: DraftKey,
    pub path: String,
    schema: Option<String>,
    context: EditContext,
    item: Option<Option<Value>>,
}

impl Target {
    /// The control for the setting at `path` in `key`'s draft, drawn in
    /// `context`: the key's round (see `LevelReview::round`), and the
    /// evidence revision where a rule binds one.
    pub fn new(
        state: &SettingsState,
        context: impl Into<EditContext>,
        key: &DraftKey,
        path: &str,
    ) -> Self {
        Self {
            key: key.clone(),
            path: path.to_owned(),
            schema: digest_of(state, &key.module_id),
            context: context.into(),
            item: None,
        }
    }

    /// The same control on one item of a list, its path the item's: it
    /// acts only while that place in the list still holds `drawn`. An
    /// index names a place, not an item, so once the list has moved or
    /// lost items the press would reach another item, and does nothing.
    pub fn item(mut self, drawn: Option<Value>) -> Self {
        self.item = Some(drawn);
        self
    }

    /// The same control acting on `path` instead, the item check dropped.
    pub fn at(&self, path: &str) -> Self {
        Self {
            path: path.to_owned(),
            item: None,
            ..self.clone()
        }
    }

    /// Whether the schema and the draft the control was drawn over are
    /// still the ones in force, in the same `context` as now: the key's
    /// round now, and the evidence revision held now where it binds one.
    pub fn holds(&self, state: &SettingsState, context: impl Into<EditContext>) -> bool {
        context.into() == self.context && digest_of(state, &self.key.module_id) == self.schema
    }

    /// Whether the list item the control was drawn on still stands where
    /// it stood, as `forms` previews it now.
    pub fn same_item(&self, forms: &DraftForms<'_>) -> bool {
        self.item
            .as_ref()
            .is_none_or(|drawn| forms.preview(&self.path) == *drawn)
    }
}

fn digest_of(state: &SettingsState, module: &str) -> Option<String> {
    state
        .schemas
        .get(module)?
        .as_ref()
        .ok()
        .map(|schema| schema.schema_digest.clone())
}

/// A list operation changes the whole list, never an index in the plan.
pub enum ListEdit<'a> {
    Add,
    Append(Value),
    Set(usize, Value),
    Type(usize, &'a str),
    Remove(usize),
    Move { from: usize, to: usize },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AddRefusal {
    Empty,
    NamedMember,
    Duplicate,
    /// The name breaks the map's rule for names; the words say what names
    /// look like where the map shows that.
    Pattern(String),
    Unavailable,
}

impl AddRefusal {
    pub fn reason(&self, name: &str) -> Option<String> {
        Some(match self {
            Self::Empty => words::EMPTY_NAME.into(),
            Self::NamedMember => words::member_name(name),
            Self::Duplicate => words::duplicate_name(name),
            Self::Pattern(why) => why.clone(),
            Self::Unavailable => return None,
        })
    }
}

impl DraftForms<'_> {
    pub fn draft(&self) -> &Draft {
        self.draft
    }

    /// Simulate a whole budget map left in an older draft without its row
    /// edits. The form now refuses it before it can reach schema rechecking.
    #[cfg(test)]
    pub(crate) fn seed_unrecorded_map(&mut self, category: named_maps::Category, value: Value) {
        assert_eq!(self.key, &budgets::key());
        self.draft.stage(
            self.pair,
            self.key,
            category.path(),
            EditAction::Set(value),
            None,
        );
        assert!(
            self.draft
                .changes
                .iter()
                .any(|change| change.path == category.path())
        );
        self.check();
    }

    /// Drops every change held at or under `path`, so it reads as saved.
    pub fn revert(&mut self, path: &str) {
        self.draft.clear_under(path);
        self.check();
    }

    pub fn preview(&self, path: &str) -> Option<Value> {
        if let Some((field, owner)) = personal::value_target(self.key, self.schema, path) {
            return super::project_rows::preview(&self.pair.shown, field, owner, Some(self.draft))?
                .pointer(&path[owner.len()..])
                .cloned();
        }
        self.draft.preview(self.schema, self.pair, path)
    }

    /// Stage a value or a Remove from a form. An invalid Set stays as a
    /// candidate, while a Remove that breaks a required rule stays held.
    pub fn stage(&mut self, path: &str, action: EditAction) -> bool {
        self.stage_edit(self.key.edit(path.into(), action))
    }

    fn stage_edit(&mut self, edit: Edit) -> bool {
        let path = &edit.path;
        let action = &edit.action;
        if !belongs(self.key, self.schema, &edit)
            || inside_list(self.schema, path)
            || forbidden_path(self.schema, self.key, self.pair, path, action).is_some()
            || (self.key == &budgets::key() && named_maps::overlaps(self.schema, path))
        {
            return false;
        }
        let copy = matches!(action, EditAction::Set(_))
            .then(|| allowed_field(self.schema, &self.key.level, path))
            .flatten()
            .filter(|field| {
                matches!(
                    forms::form(field, forms::Position::Row),
                    forms::Form::List(_)
                )
            })
            .map(|_| CopyKind::List);
        self.draft
            .stage(self.pair, self.key, path, edit.action, copy);
        self.check();
        true
    }

    /// Sets the number at `path` to exactly `level`, as its slider does;
    /// nothing when the setting there isn't the number the slider is drawn
    /// for ([`autonomy::eligible`]).
    pub fn stage_level(&mut self, path: &str, level: autonomy_level::Level) -> bool {
        if !allowed_field(self.schema, &self.key.level, path)
            .is_some_and(|field| autonomy::eligible(&self.key.module_id, field))
        {
            return false;
        }
        let value = autonomy::value(self.pair, path, level);
        self.stage(path, EditAction::Set(value))
    }

    /// Holds what the schedule control at `path` shows: the value it gives,
    /// and the control itself where it shows something that value alone
    /// would not (see [`schedule::Control::differs_from`]). A time field
    /// that doesn't hold a time drafts nothing: what was drafted at `path`
    /// is taken back, and the control stays, needing a fix, until it does.
    pub fn type_schedule(&mut self, path: &str, control: schedule::Control) -> bool {
        if inside_list(self.schema, path)
            || !personal::owns_path(self.key, self.schema, path)
            || !allowed_field(self.schema, &self.key.level, path).is_some_and(schedule::marks)
        {
            return false;
        }
        match control.value() {
            Ok(text) => {
                if !self.stage(path, EditAction::Set(Value::String(text.clone()))) {
                    return false;
                }
                if control.differs_from(&text) {
                    self.draft.schedules.insert(path.into(), control);
                }
            }
            Err(_) => {
                // Inside a copy (a new key's value), the copy keeps its
                // last value and the issue withholds it, as typing does.
                if !self
                    .draft
                    .changes
                    .iter()
                    .any(|c| covers(&c.path, path) && (c.path != path || c.copy.is_some()))
                {
                    self.draft.clear_under(path);
                }
                self.draft.schedules.insert(path.into(), control);
            }
        }
        self.check();
        true
    }

    pub fn type_value(&mut self, path: &str, text: &str) -> bool {
        if inside_list(self.schema, path)
            || !allowed_field(self.schema, &self.key.level, path).is_some_and(|field| {
                matches!(
                    forms::form(field, forms::Position::Row),
                    forms::Form::Scalar(_)
                )
            })
        {
            return false;
        }
        let typed = self
            .draft
            .type_at(self.schema, self.key, self.pair, path, text);
        if typed {
            self.check();
        }
        typed
    }

    /// What was typed in the number box at `path` gives way to the value as
    /// the box writes it when editing ends; invalid text stays to be fixed.
    /// False when nothing changed.
    pub fn settle_typing(&mut self, path: &str) -> bool {
        let Some(field) = allowed_field(self.schema, &self.key.level, path) else {
            return false;
        };
        let Some(text) = self.draft.text.get(path) else {
            return false;
        };
        let takes = if autonomy::eligible(&self.key.module_id, field) {
            autonomy_level::Level::parse_text(text).is_some()
        } else {
            typed_value(field, text)
                .is_ok_and(|value| value.is_number() && validate(field, &value, path).is_none())
        };
        if !takes {
            return false;
        }
        self.draft.text.remove(path);
        self.check();
        true
    }

    pub fn add_key(&mut self, map: &str, name: &str) -> Result<String, AddRefusal> {
        let field =
            allowed_field(self.schema, &self.key.level, map).ok_or(AddRefusal::Unavailable)?;
        let forms::Form::Map(form) = forms::form(field, forms::Position::Row) else {
            return Err(AddRefusal::Unavailable);
        };
        if name.is_empty() {
            return Err(AddRefusal::Empty);
        }
        let path = join(map, name);
        if named(field, name).is_some() {
            return Err(AddRefusal::NamedMember);
        }
        if self.preview(&path).is_some() {
            return Err(AddRefusal::Duplicate);
        }
        if !form.accepts_key(name) {
            return Err(AddRefusal::Pattern(self.name_rule(map, form)));
        }
        let value_schema =
            allowed_field(self.schema, &self.key.level, &path).ok_or(AddRefusal::Unavailable)?;
        let (value, blank) = initial_value(value_schema, &self.key.level);
        let action = EditAction::Set(value);
        if !permitted(self.schema, self.key, self.pair, &path, &action) {
            return Err(AddRefusal::Unavailable);
        }
        self.draft
            .stage(self.pair, self.key, &path, action, Some(CopyKind::NewKey));
        if blank {
            self.draft.pending.insert(path.clone());
        }
        self.check();
        Ok(path)
    }

    /// What a refused name says: what names look like in this map, from the
    /// keys it already holds or the module ships for it.
    fn name_rule(&self, map: &str, form: forms::Map<'_>) -> String {
        map_name_rule(self.preview(map).as_ref(), self.pair, map, form)
    }

    pub fn list_edit(&mut self, path: &str, edit: ListEdit<'_>) -> bool {
        let Some(field) = allowed_field(self.schema, &self.key.level, path) else {
            return false;
        };
        if !matches!(
            forms::form(field, forms::Position::Row),
            forms::Form::List(_)
        ) {
            return false;
        }
        let Some(item) = field
            .items
            .as_deref()
            .filter(|item| field_allows(item, &self.key.level))
        else {
            return false;
        };
        // A list inside another list's item has no address of its own the
        // daemon can write: an index names a position, not an entry. The
        // whole outer list is written instead, at its own pointer, with
        // only this list changed in it.
        let outer = outermost_list(self.schema, path);
        if outer.is_some() && self.list_refusal(path).is_some() {
            return false;
        }
        let mut list = match self.preview(path) {
            Some(Value::Array(list)) => list,
            _ => Vec::new(),
        };
        let mut typing = Vec::new();
        let mut blank = Vec::new();
        for i in 0..list.len() {
            let at = join(path, &i.to_string());
            typing.push(self.draft.typed_text(&at).map(str::to_owned));
            blank.push(self.draft.pending.contains(&at));
        }
        // Where a list's items keep an entry rule, each item's origin moves
        // with it, so the rule judges only what this edit entered or changed.
        let step = entry_rules::Step::of(&edit);
        let origins = self.item_origins(path, &list);
        match edit {
            ListEdit::Add => {
                let (value, waits) = initial_value(item, &self.key.level);
                list.push(value);
                typing.push(None);
                blank.push(waits);
            }
            ListEdit::Append(value) => {
                list.push(value);
                typing.push(None);
                blank.push(false);
            }
            ListEdit::Set(i, value) if i < list.len() => {
                list[i] = value;
                typing[i] = None;
                blank[i] = false;
            }
            ListEdit::Type(i, text) if i < list.len() => {
                let at = join(path, &i.to_string());
                blank[i] = false;
                typing[i] = match typed_value(item, text) {
                    Ok(value) => {
                        let keep = validate(item, &value, &at).is_some()
                            || item.unit.is_some()
                            || keeps_typing(&value, text);
                        list[i] = value;
                        keep.then(|| text.to_owned())
                    }
                    Err(_) => Some(text.into()),
                };
            }
            ListEdit::Remove(i) if i < list.len() => {
                list.remove(i);
                typing.remove(i);
                blank.remove(i);
            }
            ListEdit::Move { from, to } if from < list.len() && to < list.len() => {
                let value = list.remove(from);
                list.insert(to, value);
                let text = typing.remove(from);
                typing.insert(to, text);
                let waits = blank.remove(from);
                blank.insert(to, waits);
            }
            _ => return false,
        }
        let recorded = origins.map(|mut origins| {
            step.apply(&mut origins);
            origins
        });
        let (target, action) = match outer {
            None => (path, EditAction::Set(Value::Array(list))),
            Some(outer) => {
                let Some(mut whole) = self.preview(outer) else {
                    return false;
                };
                change_value(
                    &mut whole,
                    &path[outer.len()..],
                    EditAction::Set(Value::Array(list)),
                );
                (outer, EditAction::Set(whole))
            }
        };
        if !permitted(self.schema, self.key, self.pair, target, &action) {
            return false;
        }
        // Staging the outer list starts its typing afresh; what was typed in
        // its other lists stays as it was.
        let kept_text: Vec<(String, String)> = self
            .draft
            .text
            .iter()
            .filter(|(at, _)| covers(target, at) && !covers(path, at))
            .map(|(at, text)| (at.clone(), text.clone()))
            .collect();
        let kept_blank: Vec<String> = self
            .draft
            .pending
            .iter()
            .filter(|at| covers(target, at) && !covers(path, at))
            .cloned()
            .collect();
        self.draft
            .stage(self.pair, self.key, target, action, Some(CopyKind::List));
        self.draft.text.extend(kept_text);
        self.draft.pending.extend(kept_blank);
        for (i, text) in typing.into_iter().enumerate() {
            if let Some(text) = text {
                self.draft.text.insert(join(path, &i.to_string()), text);
            }
        }
        for (i, waits) in blank.into_iter().enumerate() {
            if waits {
                self.draft.pending.insert(join(path, &i.to_string()));
            }
        }
        // Staging replaced the list and forgot its record; this edit carries
        // each item's origin forward instead.
        if let Some(origins) = recorded {
            self.draft.provenance.keep(path, origins);
        }
        self.check();
        true
    }

    pub fn open_json(&mut self, path: &str) -> bool {
        if !personal::owns_path(self.key, self.schema, path)
            || !allowed_field(self.schema, &self.key.level, path)
                .is_some_and(|field| field.ck_kind.as_deref() == Some("json"))
        {
            return false;
        }
        let value = self.preview(path);
        self.draft.json.entry(path.into()).or_insert_with(|| {
            value.as_ref().map_or_else(String::new, |v| {
                serde_json::to_string_pretty(v).unwrap_or_else(|_| v.to_string())
            })
        });
        self.check();
        true
    }

    pub fn type_json(&mut self, path: &str, text: String) -> bool {
        let Some(held) = self.draft.json.get_mut(path) else {
            return false;
        };
        *held = text;
        self.check();
        true
    }

    pub fn json_done(&self, path: &str) -> Option<Value> {
        self.draft
            .json_candidate(self.schema, &self.key.level, path)
    }

    pub fn done_json(&mut self, path: &str) -> bool {
        let Some(value) = self.json_done(path) else {
            return false;
        };
        self.stage(path, EditAction::Set(value))
    }

    pub fn cancel_json(&mut self, path: &str) {
        self.draft.json.remove(path);
        self.check();
    }

    fn check(&mut self) {
        self.draft.check(self.schema, self.key, self.pair);
    }

    /// Why the list at `path` can't be changed at this level, when it sits
    /// inside another list's item: see [`nested_refusal`].
    pub fn list_refusal(&self, path: &str) -> Option<String> {
        let outer = outermost_list(self.schema, path)?;
        nested_refusal(
            self.schema,
            &self.key.level,
            path,
            self.preview(outer).as_ref(),
        )
    }
}

/// The outermost list around `path`, not counting `path` itself: the list
/// whose item holds it. None when `path` is inside no list.
pub(super) fn outermost_list<'p>(schema: &Schema, path: &'p str) -> Option<&'p str> {
    path.match_indices('/')
        .skip(1)
        .map(|(at, _)| &path[..at])
        .find(|prefix| {
            field_at(schema, prefix, |_| true).is_some_and(|field| field.kind == FieldKind::Array)
        })
}

/// Why the list at `path` can't be changed at `level` when it sits inside
/// another list's item. Only the outermost list can be written, whole, so
/// a change carries every member of every one of its items: where any of
/// them can't be set at `level`, writing it would copy them into this
/// level. Nothing is ever stripped from the list to make it fit, so the
/// change is refused, saying which settings stand in the way. `whole` is
/// the outer list as the level shows it, with the draft's changes.
pub fn nested_refusal(
    schema: &Schema,
    level: &Level,
    path: &str,
    whole: Option<&Value>,
) -> Option<String> {
    let outer = outermost_list(schema, path)?;
    let field = known_field(schema, outer)?;
    let mut names = Vec::new();
    let mut first = None;
    denied_all(field, level, whole?, outer, &mut names, &mut first);
    let first = first?;
    let there = super::rows::change_at(schema, level, &first).unwrap_or(words::NOT_HERE_YET);
    Some(words::list_holds_others(&names, there))
}

/// Every setting inside `value` that `level` can't set, by its label, once
/// each, and the pointer of the first.
fn denied_all(
    field: &Field,
    level: &Level,
    value: &Value,
    path: &str,
    names: &mut Vec<String>,
    first: &mut Option<String>,
) {
    if !field_allows(field, level) {
        let name = super::label_of(field);
        if !names.contains(&name) {
            names.push(name);
        }
        first.get_or_insert_with(|| path.to_owned());
        return;
    }
    match value {
        Value::Object(object) => {
            for (name, value) in object {
                for member in members(field, name) {
                    denied_all(member, level, value, &join(path, name), names, first);
                }
            }
        }
        Value::Array(values) => {
            if let Some(item) = field.items.as_deref() {
                for (index, value) in values.iter().enumerate() {
                    denied_all(
                        item,
                        level,
                        value,
                        &join(path, &index.to_string()),
                        names,
                        first,
                    );
                }
            }
        }
        _ => {}
    }
}

/// Append one name, escaping it for a JSON pointer.
pub fn join(parent: &str, key: &str) -> String {
    format!("{parent}/{}", key.replace('~', "~0").replace('/', "~1"))
}

pub(super) fn split(path: &str) -> Option<(&str, String, &str)> {
    let tail = path.strip_prefix('/')?;
    let end = tail.find('/').unwrap_or(tail.len());
    let token = &tail[..end];
    Some((
        &path[..end + 1],
        token.replace("~1", "/").replace("~0", "~"),
        &tail[end..],
    ))
}

pub fn covers(parent: &str, path: &str) -> bool {
    path.strip_prefix(parent)
        .is_some_and(|tail| tail.is_empty() || tail.starts_with('/'))
}

/// `held` as a plan takes them. Subconscious up to 0.25.42 checks the user's
/// own settings after every single edit, so members that an object can't be
/// without (quiet hours need a start and an end) were refused, each for want
/// of the other. While such an object doesn't exist yet, its members go as
/// one value, which writes the same settings.
fn together(schema: &Schema, pair: &ShowPair, held: &[Edit]) -> Vec<Edit> {
    let group = |edit: &Edit| {
        if edit.action == EditAction::Remove {
            return None;
        }
        edit.path
            .match_indices('/')
            .skip(1)
            .map(|(cut, _)| &edit.path[..cut])
            .find(|path| {
                pair.shown.value_at(path).is_none_or(Value::is_null)
                    && known_field(schema, path)
                        .is_some_and(|field| !field.required_properties.is_empty())
            })
            .map(str::to_owned)
    };
    let groups: Vec<Option<String>> = held.iter().map(group).collect();
    let mut sent: Vec<Edit> = Vec::with_capacity(held.len());
    for (edit, group) in held.iter().zip(&groups) {
        let Some(path) = group else {
            sent.push(edit.clone());
            continue;
        };
        if groups.iter().filter(|other| *other == group).count() < 2 {
            sent.push(edit.clone());
            continue;
        }
        let tail = &edit.path[path.len()..];
        match sent.iter_mut().find(|sent| sent.path == *path) {
            Some(Edit {
                action: EditAction::Set(value),
                ..
            }) => change_value(value, tail, edit.action.clone()),
            _ => {
                let mut value = Value::Null;
                change_value(&mut value, tail, edit.action.clone());
                sent.push(Edit {
                    path: path.clone(),
                    action: EditAction::Set(value),
                    ..edit.clone()
                });
            }
        }
    }
    sent
}

fn change_value(value: &mut Value, path: &str, action: EditAction) {
    let Some((_, name, tail)) = split(path) else {
        *value = match action {
            EditAction::Set(new) => new,
            EditAction::Remove => Value::Null,
        };
        return;
    };
    if let Some(list) = value.as_array_mut() {
        if let Ok(i) = name.parse::<usize>()
            && let Some(item) = list.get_mut(i)
        {
            change_value(item, tail, action);
        }
        return;
    }
    if !value.is_object() && action != EditAction::Remove {
        *value = Value::Object(Map::new());
    }
    if let Some(object) = value.as_object_mut() {
        if action == EditAction::Remove {
            if tail.is_empty() {
                // The keys after it keep their order, as the page lists them.
                object.shift_remove(&name);
            } else if let Some(member) = object.get_mut(&name) {
                change_value(member, tail, action);
            }
        } else {
            change_value(object.entry(name).or_insert(Value::Null), tail, action);
        }
    }
}

fn above_value(schema: &Schema, pair: &ShowPair, path: &str) -> Option<Value> {
    // Only a setting the schema names has a default of its own to fall back
    // to. A map's key or a list's item resolves to the schema every key or
    // item shares, whose default is where a new one starts: a key taken out
    // goes, unless a level above holds it.
    pair.above
        .value_at(path)
        .or_else(|| {
            field_at(schema, path, |_| true)
                .filter(|field| field.pointer == path)?
                .default
                .as_ref()
        })
        .cloned()
}

/// Whether the box should keep what was typed rather than show the value
/// written out. Typing that reads as a value but isn't how that value is
/// written ("1." on the way to "1.25", "0.50") would otherwise be replaced
/// in the middle of a number. Digit groups don't count, so a whole number
/// still takes its groups as it is typed.
fn keeps_typing(value: &Value, text: &str) -> bool {
    text != super::text_of(value)
}

/// Whether emptying a setting's box takes its value out instead of setting
/// an empty text: an optional text the module gives no default.
fn cleared_by_removing(field: &Field, pair: &ShowPair, path: &str) -> bool {
    let takes_text = match &field.kind {
        FieldKind::String => true,
        FieldKind::Scalars(types) => types.iter().any(|kind| kind == "string"),
        _ => false,
    };
    takes_text
        && field.pointer == path
        && !field.required
        && field.default.is_none()
        && pair.shown.default_of(path).is_none()
}

fn preview<'a>(
    schema: &Schema,
    pair: &ShowPair,
    path: &str,
    changes: impl Iterator<Item = &'a Change>,
) -> Option<Value> {
    let mut value = pair.shown.value_at(path).cloned();
    for change in changes {
        if covers(&change.path, path) {
            value = match &change.action {
                EditAction::Set(value) => value.pointer(&path[change.path.len()..]).cloned(),
                EditAction::Remove => above_value(schema, pair, path),
            };
        } else if covers(path, &change.path) {
            let edit = match &change.action {
                EditAction::Remove => above_value(schema, pair, &change.path)
                    .map_or(EditAction::Remove, EditAction::Set),
                set => set.clone(),
            };
            if edit != EditAction::Remove || value.is_some() {
                change_value(
                    value.get_or_insert(Value::Null),
                    &change.path[path.len()..],
                    edit,
                );
            }
        }
    }
    value
}

fn expand_remove(parent: &str, value: &Value, target: &str, out: &mut Vec<Change>) {
    if parent == target {
        return;
    }
    if let Some(object) = value.as_object() {
        for (name, value) in object {
            let path = join(parent, name);
            if covers(&path, target) {
                expand_remove(&path, value, target, out);
            } else {
                out.push(Change {
                    path,
                    action: EditAction::Remove,
                    copy: None,
                });
            }
        }
    }
}

fn field_allows(field: &Field, level: &Level) -> bool {
    !field.annotations.contains_key("x-ck-layers")
        || field.layers.iter().any(|name| name == level.layer())
}

/// Resolve an edit pointer while intersecting permissions at each segment.
pub fn allowed_field<'a>(schema: &'a Schema, level: &Level, path: &str) -> Option<&'a Field> {
    field_at(schema, path, |field| field_allows(field, level))
}

/// Resolve a setting's pointer to the field that declares it, through list
/// items and map entries, whatever level may set it. None for a pointer the
/// schema doesn't declare.
pub fn known_field<'a>(schema: &'a Schema, path: &str) -> Option<&'a Field> {
    field_at(schema, path, |_| true)
}

fn field_at<'a>(
    schema: &'a Schema,
    path: &str,
    allowed: impl Fn(&Field) -> bool,
) -> Option<&'a Field> {
    let (token, _, mut tail) = split(path)?;
    let mut field = schema.fields.iter().find(|field| field.pointer == token)?;
    loop {
        if !allowed(field) {
            return None;
        }
        let Some((_, token, rest)) = split(tail) else {
            return Some(field);
        };
        field = if field.kind == FieldKind::Array {
            token.parse::<usize>().ok()?;
            field.items.as_deref()?
        } else {
            let mut candidates = members(field, &token);
            let first = candidates.next()?;
            if candidates.any(|field| !allowed(field)) {
                return None;
            }
            first
        };
        tail = rest;
    }
}

fn inside_list(schema: &Schema, path: &str) -> bool {
    path.match_indices('/').skip(1).any(|(i, _)| {
        field_at(schema, &path[..i], |_| true).is_some_and(|field| field.kind == FieldKind::Array)
    })
}

fn writable(field: &Field, level: &Level, value: &Value) -> bool {
    denied_member(field, level, value).is_none()
}

/// Build the refused member's path from the leaf back up, only on failure.
fn denied_member(field: &Field, level: &Level, value: &Value) -> Option<Vec<String>> {
    if !field_allows(field, level) {
        return Some(Vec::new());
    }
    match value {
        Value::Object(object) => object.iter().find_map(|(name, value)| {
            let mut denied =
                members(field, name).find_map(|field| denied_member(field, level, value))?;
            denied.push(name.clone());
            Some(denied)
        }),
        Value::Array(values) => {
            let item = field.items.as_deref()?;
            values.iter().enumerate().find_map(|(index, value)| {
                let mut denied = denied_member(item, level, value)?;
                denied.push(index.to_string());
                Some(denied)
            })
        }
        _ => None,
    }
}

pub(super) fn permitted(
    schema: &Schema,
    key: &DraftKey,
    pair: &ShowPair,
    path: &str,
    action: &EditAction,
) -> bool {
    part_allows(key, schema, path, action)
        && forbidden_path(schema, key, pair, path, action).is_none()
}

fn forbidden_path(
    schema: &Schema,
    key: &DraftKey,
    pair: &ShowPair,
    path: &str,
    action: &EditAction,
) -> Option<String> {
    let Some(field) = allowed_field(schema, &key.level, path) else {
        return Some(path.into());
    };
    let value = match action {
        EditAction::Set(value) => Some(value),
        EditAction::Remove => key
            .level
            .document(&pair.shown)
            .and_then(|doc| doc.pointer(path)),
    };
    let denied = denied_member(field, &key.level, value?)?;
    Some(
        denied
            .into_iter()
            .rev()
            .fold(path.to_owned(), |path, key| join(&path, &key)),
    )
}

/// The value a new list item or map key starts at, and whether that is only
/// a blank waiting for the person's first value: the schema's default, an
/// object of its members' defaults, off for a switch, else a blank.
fn initial_value(field: &Field, level: &Level) -> (Value, bool) {
    if let Some(mut value) = field.default.clone() {
        keep_allowed_defaults(field, level, &mut value);
        if writable(field, level, &value) {
            return (value, false);
        }
    }
    if field.kind == FieldKind::Object {
        let members = field
            .children
            .iter()
            .filter(|child| field_allows(child, level))
            .filter_map(|child| {
                let (_, name, _) = split(child.pointer.strip_prefix(&field.pointer)?)?;
                if child.default.is_none() && child.kind != FieldKind::Object {
                    return None;
                }
                let (value, _) = initial_value(child, level);
                if child.default.is_none() && value.as_object().is_some_and(Map::is_empty) {
                    return None;
                }
                Some((name, value))
            });
        return (Value::Object(members.collect()), false);
    }
    if field.kind == FieldKind::Boolean && field.choices.is_empty() {
        return (Value::Bool(false), false);
    }
    (Value::String(String::new()), true)
}

fn keep_allowed_defaults(field: &Field, level: &Level, value: &mut Value) {
    if let Some(object) = value.as_object_mut() {
        object.retain(|name, value| {
            for child in members(field, name) {
                if !field_allows(child, level) {
                    return false;
                }
                keep_allowed_defaults(child, level, value);
            }
            true
        });
    } else if let Some(values) = value.as_array_mut()
        && let Some(item) = field.items.as_deref()
    {
        if field_allows(item, level) {
            for value in values {
                keep_allowed_defaults(item, level, value);
            }
        } else {
            values.clear();
        }
    }
}

/// What a refused name says: what names look like in the map at `map`,
/// from the keys `held` (the map as the draft shows it) already has or the
/// module ships for it.
fn map_name_rule(held: Option<&Value>, pair: &ShowPair, map: &str, form: forms::Map<'_>) -> String {
    let shipped = pair.shown.default_of(map);
    let mut examples: Vec<String> = Vec::new();
    for value in [held, shipped].into_iter().flatten() {
        for name in value.as_object().into_iter().flat_map(|map| map.keys()) {
            if form.accepts_key(name) && !examples.contains(name) {
                examples.push(name.clone());
            }
        }
    }
    if form.model_keys {
        return words::use_model_id(
            examples
                .iter()
                .find(|name| name.as_str() != super::rows::EVERY_OTHER)
                .map(String::as_str),
        );
    }
    match examples.as_slice() {
        [] => words::NAME_PATTERN.into(),
        some => {
            words::names_look_like(&some.iter().take(2).map(String::as_str).collect::<Vec<_>>())
        }
    }
}

fn typed_value(field: &Field, text: &str) -> Result<Value, String> {
    // Only a single integer or number setting has a unit.
    if field.unit.is_some() {
        return typed_number(field, text);
    }
    match field.kind {
        FieldKind::String => Ok(Value::String(text.into())),
        FieldKind::Boolean => text
            .parse::<bool>()
            .map(Value::Bool)
            .map_err(|_| words::BOOLEAN.into()),
        FieldKind::Integer | FieldKind::Number => typed_number(field, text),
        FieldKind::Scalars(_) => read_typed(&field.kind, text, None, None),
        _ => read_json(text),
    }
}

fn typed_number(field: &Field, text: &str) -> Result<Value, String> {
    if let Some(unit) = field.unit {
        let plain =
            normalize(text).ok_or_else(|| super::units::unreadable_reason(unit).to_owned())?;
        return super::units::read(unit, field.kind == FieldKind::Integer, &plain);
    }
    read_typed(&field.kind, text, None, None)
}

fn checked_json(field: &Field, path: &str, text: &str) -> Result<Value, String> {
    let value = read_json(text)?;
    match validate(field, &value, path) {
        Some(issue) => Err(issue.reason),
        None => Ok(value),
    }
}

/// Typed JSON as one value, or why it can't be taken.
pub fn read_json(typed: &str) -> Result<Value, String> {
    if typed.trim().is_empty() {
        return Err("Write a JSON value.".into());
    }
    serde_json::from_str(typed).map_err(|error| {
        format!(
            "This isn\u{2019}t valid JSON (line {}, column {}).",
            error.line(),
            error.column()
        )
    })
}

/// A typed value as the field's kind, within its bounds.
pub fn read_typed(
    kind: &FieldKind,
    typed: &str,
    minimum: Option<f64>,
    maximum: Option<f64>,
) -> Result<Value, String> {
    let (minimum, maximum) = (
        crate::context_parts::schema_bound(minimum),
        crate::context_parts::schema_bound(maximum),
    );
    let number = |n: f64| -> Result<(), String> {
        if minimum.is_some_and(|min| n < min) || maximum.is_some_and(|max| n > max) {
            let bound = |b: Option<f64>| b.map_or_else(String::new, |b| b.to_string());
            return Err(match (minimum, maximum) {
                (Some(_), Some(_)) => {
                    format!("Use {} to {}.", bound(minimum), bound(maximum))
                }
                (Some(_), None) => format!("Use {} or more.", bound(minimum)),
                _ => format!("Use {} or less.", bound(maximum)),
            });
        }
        Ok(())
    };
    match kind {
        FieldKind::Integer => {
            let n: i64 = normalize(typed)
                .and_then(|plain| plain.parse().ok())
                .ok_or_else(|| words::INTEGER.to_owned())?;
            number(n as f64)?;
            Ok(Value::from(n))
        }
        FieldKind::Number => {
            let n: f64 = normalize(typed)
                .and_then(|plain| plain.parse().ok())
                .ok_or_else(|| words::NUMBER.to_owned())?;
            number(n)?;
            serde_json::Number::from_f64(n)
                .map(Value::Number)
                .ok_or_else(|| words::NUMBER.to_owned())
        }
        // A value of any of several scalar types keeps a number a number:
        // true and false read as a boolean, digits as a number, and the rest
        // as text, each only where the field takes that type.
        FieldKind::Scalars(types) => {
            let takes = |kind: &str| types.iter().any(|t| t == kind);
            if takes("boolean")
                && let Ok(flag) = typed.parse::<bool>()
            {
                return Ok(Value::Bool(flag));
            }
            let plain = normalize(typed);
            if (takes("integer") || takes("number"))
                && let Some(n) = plain.as_deref().and_then(|text| text.parse::<i64>().ok())
            {
                number(n as f64)?;
                return Ok(Value::from(n));
            }
            if takes("number")
                && let Some(n) = plain.as_deref().and_then(|text| text.parse::<f64>().ok())
                && let Some(n) = serde_json::Number::from_f64(n)
            {
                number(n.as_f64().unwrap_or_default())?;
                return Ok(Value::Number(n));
            }
            if takes("string") {
                return Ok(Value::String(typed.to_string()));
            }
            let words: Vec<&str> = types
                .iter()
                .filter_map(|kind| match kind.as_str() {
                    "boolean" => Some("true or false"),
                    "integer" => Some("a whole number"),
                    "number" => Some("a number"),
                    _ => None,
                })
                .collect();
            Err(format!("Use {}.", words.join(" or ")))
        }
        _ => Ok(Value::String(typed.to_string())),
    }
}

pub mod complete_add;
pub mod entry_rules;
pub mod host;
pub mod latch;
pub mod sheet_view;

#[cfg(test)]
mod complete_add_tests;

#[cfg(test)]
mod host_tests;
pub mod model_keys;

#[cfg(test)]
mod nested_tests;

#[cfg(test)]
mod draft_tests {
    use super::*;
    use crate::wire::settings::{decode_schema, decode_show, plan_request};
    use serde_json::json;

    fn schema(digest: &str, properties: Value) -> Schema {
        decode_schema(
            &serde_json::to_vec(&json!({
                "module_id": "demo", "schema_digest": digest,
                "schema": {"type": "object", "properties": properties}
            }))
            .unwrap(),
        )
        .unwrap()
    }

    fn show_pair(
        key: &DraftKey,
        base: u64,
        here: Value,
        above: Value,
        effective: Value,
    ) -> ShowPair {
        let project_id = match &key.level {
            Level::User => None,
            Level::Workspace(_) => Some("anchor"),
            Level::Project(id) => Some(id.as_str()),
        };
        let mut layer = json!({"layer": key.level.layer(), "document": here});
        match &key.level {
            Level::Workspace(id) => layer["workspace_id"] = json!(id),
            Level::Project(id) => layer["project_id"] = json!(id),
            Level::User => {}
        }
        let reply =
            |effective, layers| {
                decode_show(&serde_json::to_vec(&json!({
            "module_id": key.module_id, "base_generation": base, "project_id": project_id,
            "effective": effective, "sources": {}, "layers": layers, "stamped": true
        })).unwrap()).unwrap()
            };
        ShowPair {
            shown: reply(effective, json!([layer])),
            above: reply(above, json!([])),
        }
    }

    fn state(
        properties: Value,
        here: Value,
        above: Value,
        effective: Value,
    ) -> (SettingsState, DraftKey) {
        let key = DraftKey::new("demo", Level::User);
        let mut state = SettingsState::default();
        crate::panes::settings::state::take_schema(
            &mut state,
            key.module_id.clone(),
            Ok(schema("first", properties)),
        );
        assert!(state.accept_shows(key.clone(), show_pair(&key, 3, here, above, effective)));
        (state, key)
    }

    fn serialized_edits(draft: &Draft) -> Value {
        plan_request(draft.held(), BTreeMap::new())["edits"].clone()
    }

    /// Quiet hours need a start and an end. While there are none, the two go
    /// to the plan as one value, because the user's settings were checked after
    /// every single edit; the person's draft keeps its two edits.
    #[test]
    fn members_that_need_each_other_are_sent_as_one_value() {
        let schema: Value =
            serde_json::from_str(fixture!("settings-census/prefrontal.schema.json")).unwrap();
        let hours = find(&schema, "quiet_hours").expect("the census has quiet hours");
        let properties = json!({
            "notices": {"type": "object", "properties": {
                "quiet_hours": hours, "limit": {"type": "integer"}
            }}
        });
        let start = "/notices/quiet_hours/start";
        let end = "/notices/quiet_hours/end";
        let staged = |document: Value, edits: &[(&str, Value)]| {
            let (mut state, key) = state(
                properties.clone(),
                document.clone(),
                json!({}),
                document.clone(),
            );
            for (path, value) in edits {
                let action = EditAction::Set(value.clone());
                assert!(state.draft_forms(&key).unwrap().stage(path, action));
            }
            let (_, sent) = state.draft_plan_inputs(&key).expect("a plan can be asked");
            let sent = serde_json::to_value(sent).unwrap();
            let sent = sent.as_array().unwrap().iter();
            let sent: Vec<_> = sent
                .map(|edit| {
                    (
                        edit["path"].as_str().unwrap().to_owned(),
                        edit["set"].clone(),
                    )
                })
                .collect();
            (sent, state.drafts[&key].held().len())
        };
        let both = [
            (end, json!("07:00")),
            ("/notices/limit", json!(3)),
            (start, json!("22:00")),
        ];
        for none_yet in [
            json!({}),
            json!({"notices": {}}),
            json!({"notices": {"quiet_hours": null}}),
        ] {
            let (mut sent, held) = staged(none_yet, &both);
            sent.sort_by(|a, b| a.0.cmp(&b.0));
            assert_eq!(
                sent,
                [
                    ("/notices/limit".to_owned(), json!(3)),
                    (
                        "/notices/quiet_hours".to_owned(),
                        json!({"start": "22:00", "end": "07:00"})
                    ),
                ]
            );
            assert_eq!(held, 3, "the draft is the person's own edits");
        }
        // Where the hours exist, each edit goes alone, so nothing beside it
        // is written again.
        let there = json!({"notices": {"quiet_hours": {"start": "21:00", "end": "06:00"}}});
        let (sent, _) = staged(there.clone(), &both[..1]);
        assert_eq!(sent, [(end.to_owned(), json!("07:00"))]);
        let (sent, _) = staged(there, &both);
        assert_eq!(sent.len(), 3);
    }

    /// The first member called `name` anywhere in `value`.
    fn find(value: &Value, name: &str) -> Option<Value> {
        match value {
            Value::Object(object) => object
                .get(name)
                .cloned()
                .or_else(|| object.values().find_map(|value| find(value, name))),
            Value::Array(list) => list.iter().find_map(|value| find(value, name)),
            _ => None,
        }
    }

    #[test]
    fn levels_keep_their_own_ids_and_original_plan_generation() {
        let mut state = SettingsState::default();
        crate::panes::settings::state::take_schema(
            &mut state,
            "demo".into(),
            Ok(schema("first", json!({"limit": {"type": "integer"}}))),
        );
        let workspace = DraftKey::new("demo", Level::Workspace("W".into()));
        let project = DraftKey::new("demo", Level::Project("P".into()));
        let everywhere = DraftKey::new("demo", Level::User);
        for (key, base, value) in [(&workspace, 3, 8), (&project, 4, 9), (&everywhere, 5, 10)] {
            assert!(state.accept_shows(
                key.clone(),
                show_pair(key, base, json!({}), json!({}), json!({}))
            ));
            assert!(
                state
                    .draft_forms(key)
                    .unwrap()
                    .stage("/limit", EditAction::Set(json!(value)))
            );
        }
        let newer = show_pair(&workspace, 6, json!({}), json!({}), json!({}));
        assert!(state.accept_shows(workspace.clone(), newer));
        let wrong_workspace = show_pair(
            &DraftKey::new("demo", Level::Workspace("other".into())),
            7,
            json!({}),
            json!({}),
            json!({}),
        );
        assert!(!state.accept_shows(workspace.clone(), wrong_workspace));
        assert!(!state.accept_shows(
            workspace.clone(),
            show_pair(&workspace, 5, json!({}), json!({}), json!({}))
        ));
        let (bases, edits) = state.draft_plan_inputs(&workspace).unwrap();
        assert_eq!(bases, BTreeMap::from([("demo".into(), 3)]));
        assert_eq!(
            serde_json::to_value(edits).unwrap(),
            json!([
                {"layer":"workspace", "module_id":"demo", "workspace_id":"W", "path":"/limit", "set":8}
            ])
        );
        let (bases, edits) = state.draft_plan_inputs(&project).unwrap();
        assert_eq!(bases, BTreeMap::from([("demo".into(), 4)]));
        assert_eq!(
            serde_json::to_value(edits).unwrap(),
            json!([
                {"layer":"project", "module_id":"demo", "project_id":"P", "path":"/limit", "set":9}
            ])
        );
        assert_eq!(
            serialized_edits(&state.drafts[&everywhere]),
            json!([
                {"layer":"user", "module_id":"demo", "path":"/limit", "set":10}
            ])
        );
        assert!(state.rebase_draft(&workspace));
        assert_eq!(state.draft_plan_inputs(&workspace).unwrap().0["demo"], 6);
    }

    #[test]
    fn member_edits_escape_keys_and_do_not_pin_inherited_siblings() {
        let (mut state, key) = state(
            json!({"m":{"type":"object", "additionalProperties":{"type":"integer"}}}),
            json!({"m":{"odd/~key":2}}),
            json!({"m":{"inherited":9}}),
            json!({"m":{"odd/~key":2,"inherited":9}}),
        );
        let mut form = state.draft_forms(&key).unwrap();
        assert!(form.stage("/m/odd~1~0key", EditAction::Set(json!(3))));
        assert_eq!(
            serialized_edits(form.draft()),
            json!([
                {"layer":"user", "module_id":"demo", "path":"/m/odd~1~0key", "set":3}
            ])
        );
        assert_eq!(
            form.preview("/m"),
            Some(json!({"odd/~key":3,"inherited":9}))
        );
        assert!(form.stage("/m/inherited", EditAction::Remove));
        assert_eq!(form.draft().held().len(), 1);
        assert!(form.stage("/m/odd~1~0key", EditAction::Remove));
        assert_eq!(
            serialized_edits(form.draft()),
            json!([
                {"layer":"user", "module_id":"demo", "path":"/m/odd~1~0key", "remove":true}
            ])
        );
        assert_eq!(form.preview("/m"), Some(json!({"inherited":9})));
    }

    fn object_map() -> Value {
        json!({"m":{"type":"object","additionalProperties":{"type":"object","properties":{
            "a":{"type":"string"}, "b":{"type":"string"}, "model":{"type":"string"}
        }}}})
    }

    #[test]
    fn ancestor_remove_expands_only_the_layer_document_and_keeps_other_edits() {
        let (mut state, key) = state(
            object_map(),
            json!({"m":{"k":{"a":"A","b":"B"},"empty":{}}}),
            json!({"m":{"k":{"model":"above"}}}),
            json!({"m":{"k":{"a":"A","b":"B","model":"above"},"empty":{}}}),
        );
        let mut form = state.draft_forms(&key).unwrap();
        assert!(form.stage("/m/empty", EditAction::Remove));
        assert!(form.stage("/m/k", EditAction::Remove));
        assert_eq!(form.preview("/m/k"), Some(json!({"model":"above"})));
        // Even the old value must become a Set: the ancestor Remove was just expanded.
        assert!(form.stage("/m/k/a", EditAction::Set(json!("A"))));
        assert_eq!(
            serialized_edits(form.draft()),
            json!([
                {"layer":"user", "module_id":"demo", "path":"/m/empty", "remove":true},
                {"layer":"user", "module_id":"demo", "path":"/m/k/b", "remove":true},
                {"layer":"user", "module_id":"demo", "path":"/m/k/a", "set":"A"}
            ])
        );
        assert_eq!(
            form.preview("/m/k"),
            Some(json!({"a":"A", "model":"above"}))
        );
        let added = form.add_key("/m", "new").unwrap();
        assert!(form.type_value("/m/new/model", "first"));
        assert_eq!(
            form.draft().held().last().unwrap().action,
            EditAction::Set(json!({"model":"first"}))
        );
        assert!(form.stage(&added, EditAction::Remove));
        assert!(
            form.draft()
                .held()
                .iter()
                .all(|edit| !covers(&added, &edit.path))
        );
        assert_eq!(form.draft().held().len(), 3);
    }

    #[test]
    fn names_are_checked_and_added_values_use_only_defaults_allowed_here() {
        let properties = json!({
            "m":{"type":"object", "properties":{"named":{"type":"string"}}, "patternProperties":{
                "^key-":{"type":"string"}
            }},
            "entries":{"type":"object", "additionalProperties":{"type":"object", "properties":{
                "local":{"type":"string", "default":"yes"},
                "elsewhere":{"type":"string", "default":"no", "x-ck-layers":["workspace"]}
            }}}
        });
        let (mut state, key) = state(
            properties,
            json!({}),
            json!({"m":{"key-inherited":"v"}}),
            json!({"m":{"key-inherited":"v"}}),
        );
        let mut form = state.draft_forms(&key).unwrap();
        for (name, refusal, reason) in [
            ("", AddRefusal::Empty, "Type a name."),
            (
                "named",
                AddRefusal::NamedMember,
                "named is its own setting above.",
            ),
            (
                "key-inherited",
                AddRefusal::Duplicate,
                "key-inherited is already here.",
            ),
            (
                "no-match",
                AddRefusal::Pattern(
                    "This setting doesn’t take that name. Names look like key-inherited.".into(),
                ),
                "This setting doesn’t take that name. Names look like key-inherited.",
            ),
        ] {
            assert_eq!(form.add_key("/m", name), Err(refusal));
            assert_eq!(
                form.add_key("/m", name)
                    .unwrap_err()
                    .reason(name)
                    .as_deref(),
                Some(reason)
            );
        }
        assert!(form.draft().held().is_empty());
        assert_eq!(form.add_key("/m", "key-new").unwrap(), "/m/key-new");
        assert_eq!(form.add_key("/entries", "added").unwrap(), "/entries/added");
        // A new text key with no default waits, out of the plan and with no
        // error, until something is typed into it.
        assert_eq!(
            serialized_edits(form.draft()),
            json!([
                {"layer":"user", "module_id":"demo", "path":"/entries/added", "set":{"local":"yes"}}
            ])
        );
        assert!(form.draft().waiting("/m/key-new"));
        assert!(form.draft().issues().is_empty());
        assert!(form.type_value("/m/key-new", "typed"));
        assert!(!form.draft().waiting("/m/key-new"));
        assert_eq!(
            serialized_edits(form.draft()),
            json!([
                {"layer":"user", "module_id":"demo", "path":"/entries/added", "set":{"local":"yes"}},
                {"layer":"user", "module_id":"demo", "path":"/m/key-new", "set":"typed"}
            ])
        );
        assert!(form.draft().issues().is_empty());
        assert!(!form.stage(
            "/entries/added/elsewhere",
            EditAction::Set(json!("blocked"))
        ));
    }

    #[test]
    fn invalid_list_keeps_reorder_and_new_item_and_last_delete_is_not_remove() {
        let (mut state, key) = state(
            json!({"list":{"type":"array","minItems":1,
                "items":{"type":"integer","default":4,"minimum":0}},
            "emptyable":{"type":"array","items":{"type":"string"}}}),
            json!({"list":[1,2],"emptyable":["last"]}),
            json!({"emptyable":["above"]}),
            json!({"list":[1,2],"emptyable":["last"]}),
        );
        let mut form = state.draft_forms(&key).unwrap();
        assert!(form.list_edit("/list", ListEdit::Move { from: 0, to: 1 }));
        assert!(form.list_edit("/list", ListEdit::Add));
        assert!(form.list_edit("/list", ListEdit::Type(1, "bad number")));
        assert!(form.draft().held().is_empty());
        assert_eq!(form.draft().issues().len(), 1);
        assert_eq!(form.draft().issues()["/list"].path, "/list/1");
        assert_eq!(form.draft().typed_text("/list/1"), Some("bad number"));
        assert_eq!(form.draft().working_copy("/list"), Some(&json!([2, 1, 4])));
        assert!(form.list_edit("/list", ListEdit::Type(1, "7")));
        assert_eq!(
            serialized_edits(form.draft()),
            json!([
                {"layer":"user", "module_id":"demo", "path":"/list", "set":[2,7,4]}
            ])
        );
        for _ in 0..3 {
            assert!(form.list_edit("/list", ListEdit::Remove(0)));
        }
        assert!(form.draft().held().is_empty());
        assert_eq!(
            form.draft().issues()["/list"].reason,
            "Needs at least 1 item."
        );
        assert!(form.list_edit("/emptyable", ListEdit::Remove(0)));
        assert_eq!(
            serialized_edits(form.draft()),
            json!([
                {"layer":"user", "module_id":"demo", "path":"/emptyable", "set":[]}
            ])
        );
        assert!(form.stage("/emptyable", EditAction::Remove));
        assert_eq!(
            serialized_edits(form.draft()),
            json!([
                {"layer":"user", "module_id":"demo", "path":"/emptyable", "remove":true}
            ])
        );
        assert_eq!(form.preview("/emptyable"), Some(json!(["above"])));
        assert!(state.draft_plan_inputs(&key).is_none());
    }

    #[test]
    fn new_consumer_owns_its_invalid_ladder_and_sibling_edit_until_fixed() {
        let census: Value = serde_json::from_str(include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../fixtures/settings-census/striatum.schema.json"
        )))
        .unwrap();
        let (mut state, key) = state(
            census["properties"].clone(),
            json!({}),
            json!({}),
            json!({}),
        );
        let mut form = state.draft_forms(&key).unwrap();
        let consumer = form.add_key("/consumers", "assistant").unwrap();
        assert_eq!(
            serialized_edits(form.draft()),
            json!([
                {"layer":"user", "module_id":"demo", "path":"/consumers/assistant", "set":{"projects":{}}}
            ])
        );
        let ladder = "/consumers/assistant/ladder";
        assert!(form.list_edit(ladder, ListEdit::Add));
        // The consumer schema gives the ladder a type rule, but no string pattern.
        assert!(form.list_edit(ladder, ListEdit::Set(0, json!(false))));
        assert!(form.draft().held().is_empty());
        assert_eq!(form.draft().issues().len(), 1);
        assert_eq!(
            form.draft().issues()[&consumer].path,
            "/consumers/assistant/ladder/0"
        );
        assert!(form.type_value("/consumers/assistant/mode", "ladder"));
        assert!(form.draft().held().is_empty());
        assert_eq!(
            form.preview(&consumer),
            Some(json!({"ladder":[false], "mode":"ladder", "projects":{}}))
        );
        assert!(form.list_edit(ladder, ListEdit::Type(0, "provider/model")));
        assert!(form.draft().issues().is_empty());
        assert_eq!(
            serialized_edits(form.draft()),
            json!([
                {"layer":"user", "module_id":"demo", "path":"/consumers/assistant",
                    "set":{"ladder":["provider/model"],"mode":"ladder","projects":{}}}
            ])
        );
        assert!(form.stage(&consumer, EditAction::Remove));
        assert_eq!(form.preview(&consumer), None);
        assert!(form.draft().working_copy(&consumer).is_none());
        assert!(form.draft().held().is_empty());
        assert!(form.draft().issues().is_empty());
    }

    #[test]
    fn a_list_inside_an_existing_ancestor_set_keeps_its_working_copy() {
        let (mut state, key) = state(
            json!({"m":{"type":"object", "additionalProperties":{"type":"object", "properties":{
                "ladder":{"type":"array", "items":{"type":"string", "pattern":"^valid"}}
            }}}}),
            json!({"m":{"k":{"ladder":["valid-base"]}}}),
            json!({}),
            json!({"m":{"k":{"ladder":["valid-base"]}}}),
        );
        let mut form = state.draft_forms(&key).unwrap();
        assert!(form.stage(
            "/m/k",
            EditAction::Set(json!({"ladder":["valid-first", "valid-second"]}))
        ));
        let list = "/m/k/ladder";
        assert!(form.list_edit(list, ListEdit::Type(0, "bad")));
        assert_eq!(form.preview(list), Some(json!(["bad", "valid-second"])));
        assert!(form.draft().held().is_empty());
        assert!(form.list_edit(list, ListEdit::Type(0, "valid-fixed")));
        assert_eq!(
            serialized_edits(form.draft()),
            json!([
                {"layer":"user", "module_id":"demo", "path":"/m/k", "set":{"ladder":["valid-fixed","valid-second"]}}
            ])
        );
    }

    #[test]
    fn parent_permissions_restrict_unannotated_children_and_whole_removes() {
        let mut state = SettingsState::default();
        let schema = schema(
            "only",
            json!({
                "user_only":{"type":"object", "x-ck-layers":["user"], "properties":{"child":{"type":"string"}}},
                "m":{"type":"object","additionalProperties":{"type":"object","properties":{
                    "workspace":{"type":"string"}, "user":{"type":"string","x-ck-layers":["user"]}
                }}}
            }),
        );
        crate::panes::settings::state::take_schema(&mut state, "demo".into(), Ok(schema));
        let key = DraftKey::new("demo", Level::Workspace("W".into()));
        let here = json!({"m":{"k":{"user":"old", "workspace":"old"}}});
        let pair = show_pair(&key, 3, here.clone(), json!({}), here);
        assert!(state.accept_shows(key.clone(), pair));
        let mut form = state.draft_forms(&key).unwrap();
        assert!(!form.type_value("/user_only/child", "no"));
        assert!(!form.stage("/m/k", EditAction::Remove));
        assert!(!form.stage("/m/k", EditAction::Set(json!({"user":"no"}))));
        assert!(form.stage("/m/k/workspace", EditAction::Remove));
        assert_eq!(
            serialized_edits(form.draft()),
            json!([
                {"layer":"workspace", "workspace_id":"W", "module_id":"demo", "path":"/m/k/workspace", "remove":true}
            ])
        );
    }

    #[test]
    fn json_cancel_restores_held_set_and_done_never_uses_invalid_text() {
        let (mut state, key) = state(
            json!({"opaque":{"type":"object","x-ck-kind":"json"}}),
            json!({}),
            json!({}),
            json!({}),
        );
        {
            let mut form = state.draft_forms(&key).unwrap();
            assert!(form.stage("/opaque", EditAction::Set(json!({"first":true}))));
            assert!(form.open_json("/opaque"));
            assert!(form.type_json("/opaque", "{".into()));
            assert!(!form.done_json("/opaque"));
            assert_eq!(form.draft().issues().len(), 1);
        }
        assert!(state.draft_plan_inputs(&key).is_none());
        let mut form = state.draft_forms(&key).unwrap();
        form.cancel_json("/opaque");
        assert_eq!(form.draft().json_text("/opaque"), None);
        assert!(form.draft().issues().is_empty());
        assert_eq!(
            serialized_edits(form.draft()),
            json!([
                {"layer":"user", "module_id":"demo", "path":"/opaque", "set":{"first":true}}
            ])
        );
        assert!(form.open_json("/opaque"));
        assert!(form.type_json("/opaque", "[]".into()));
        assert!(!form.done_json("/opaque"));
        assert!(form.type_json("/opaque", "{\"new\": 1}".into()));
        assert!(form.done_json("/opaque"));
        assert_eq!(form.draft().json_text("/opaque"), None);
        assert_eq!(
            serialized_edits(form.draft()),
            json!([
                {"layer":"user", "module_id":"demo", "path":"/opaque", "set":{"new":1}}
            ])
        );
    }

    #[test]
    fn inherited_required_members_count_and_removing_a_whole_entry_checks_its_parent_only() {
        let properties = json!({"group":{"type":"object","properties":{
            "untouched":{"type":"integer","minimum":10},
            "m":{"type":"object","additionalProperties":{"type":"object","required":["a","b"],"properties":{
                "a":{"type":"string"}, "b":{"type":"string"}, "c":{"type":"integer"}
            }}}
        }}});
        let (mut state, key) = state(
            properties,
            json!({"group":{"m":{"k":{"b":"B"}}}}),
            json!({"group":{"m":{"k":{"a":"above"}}}}),
            json!({"group":{"untouched":0,"m":{"k":{"a":"above","b":"B"}}}}),
        );
        let mut form = state.draft_forms(&key).unwrap();
        assert!(form.stage("/group/m/k/c", EditAction::Set(json!(7))));
        assert!(form.draft().issues().is_empty());
        assert!(form.stage("/group/m/k/b", EditAction::Remove));
        assert_eq!(form.draft().issues()["/group/m/k"].reason, "b is missing.");
        assert_eq!(serialized_edits(form.draft())[1]["remove"], true);
        assert!(form.stage("/group/m/k", EditAction::Remove));
        assert!(form.draft().issues().is_empty());
        assert_eq!(form.preview("/group/m/k"), Some(json!({"a":"above"})));
        assert_eq!(
            serialized_edits(form.draft()),
            json!([
                {"layer":"user", "module_id":"demo", "path":"/group/m/k", "remove":true}
            ])
        );
    }

    #[test]
    fn schema_digest_change_rechecks_hidden_drafts() {
        let (mut state, user) = state(
            json!({"limit":{"type":"integer"}, "name":{"type":"string","minLength":4}}),
            json!({}),
            json!({}),
            json!({}),
        );
        let workspace = DraftKey::new("demo", Level::Workspace("W".into()));
        let pair = show_pair(&workspace, 3, json!({}), json!({}), json!({}));
        assert!(state.accept_shows(workspace.clone(), pair));
        let project = DraftKey::new("demo", Level::Project("P".into()));
        let pair = show_pair(&project, 3, json!({}), json!({}), json!({}));
        assert!(state.accept_shows(project.clone(), pair));
        assert!(state.draft_forms(&user).unwrap().type_value("/limit", "8"));
        assert!(state.draft_forms(&user).unwrap().type_value("/name", "ab"));
        assert!(
            state
                .draft_forms(&workspace)
                .unwrap()
                .type_value("/limit", "9")
        );
        assert!(
            state
                .draft_forms(&project)
                .unwrap()
                .type_value("/limit", "10")
        );
        let missing_pair = state.show_pairs.remove(&project).unwrap();
        let replacement = schema(
            "second",
            json!({
                "limit":{"type":"integer", "maximum":6, "x-ck-layers":["user"]},
                "name":{"type":"string","minLength":2}
            }),
        );
        assert!(crate::panes::settings::state::take_schema(
            &mut state,
            "demo".into(),
            Ok(replacement)
        ));
        assert!(state.drafts[&workspace].held().is_empty());
        assert_eq!(
            state.drafts[&workspace].schema_notice().as_deref(),
            Some("1 change was dropped: its setting is gone.")
        );
        assert_eq!(
            state.drafts[&user].issues()["/limit"].reason,
            "Must be at most 6."
        );
        assert_eq!(
            serialized_edits(&state.drafts[&user]),
            json!([
                {"layer":"user", "module_id":"demo", "path":"/name", "set":"ab"}
            ])
        );
        assert_eq!(
            state.drafts[&project].held().len(),
            1,
            "keep the unchecked draft until the pair returns"
        );
        assert!(state.draft_plan_inputs(&project).is_none());
        assert!(state.accept_shows(project.clone(), missing_pair));
        assert!(state.drafts[&project].held().is_empty());
        assert_eq!(state.drafts[&project].schema_dropped(), 1);
    }

    #[test]
    fn validation_checks_exact_text_and_numeric_rules_without_trimming() {
        let (mut state, key) = state(
            json!({
                "text":{"type":"string", "minLength":2, "maxLength":2, "pattern":"e"},
                "invalid_pattern":{"type":"string", "pattern":"["},
                "num":{"type":"number", "exclusiveMinimum":1,"exclusiveMaximum":3},
                "enum":{"type":"string", "enum":["on","off"]}
            }),
            json!({}),
            json!({}),
            json!({}),
        );
        let mut form = state.draft_forms(&key).unwrap();
        for (path, text, reason) in [
            ("/text", "e", "Must be at least 2 characters."),
            ("/text", " e ", "Must be at most 2 characters."),
            ("/text", "xx", words::PATTERN),
            ("/num", "1", "Must be more than 1."),
            ("/num", "3", "Must be less than 3."),
            ("/enum", "other", words::ENUM),
        ] {
            assert!(form.type_value(path, text));
            assert_eq!(form.draft().issues()[path].reason, reason);
        }
        assert!(form.type_value("/text", "e\u{301}"));
        assert!(form.type_value("/invalid_pattern", "fine"));
        assert_eq!(
            serialized_edits(form.draft()),
            json!([
                {"layer":"user", "module_id":"demo", "path":"/text", "set":"e\u{301}"},
                {"layer":"user", "module_id":"demo", "path":"/invalid_pattern", "set":"fine"}
            ])
        );
    }

    /// A number field shows its value with digit groups ("500,000"), so a
    /// person who types in that form gets the number, and the value sent
    /// carries no separators. A comma that isn't between two digits still
    /// makes the text no number, and text settings keep their commas.
    #[test]
    fn a_number_typed_with_digit_groups_reads_as_the_number() {
        let schema = schema(
            "grouped",
            json!({"whole":{"type":"integer"}, "share":{"type":"number"}, "words":{"type":"string"}}),
        );
        let field = |pointer: &str| {
            schema
                .fields
                .iter()
                .find(|field| field.pointer == pointer)
                .unwrap()
        };
        assert_eq!(typed_value(field("/whole"), "500,000"), Ok(json!(500000)));
        assert_eq!(typed_value(field("/whole"), "-1,000"), Ok(json!(-1000)));
        assert_eq!(typed_value(field("/share"), "1,234.5"), Ok(json!(1234.5)));
        assert_eq!(typed_value(field("/share"), "1,234"), Ok(json!(1234.0)));
        assert!(typed_value(field("/whole"), "5,").is_err());
        assert!(typed_value(field("/whole"), ",5").is_err());
        assert_eq!(typed_value(field("/words"), "a,b"), Ok(json!("a,b")));
    }

    #[test]
    fn a_decimal_comma_changes_the_value_not_just_the_display() {
        let schema = schema(
            "decimal-comma",
            json!({
                "whole": {"type":"integer"},
                "share": {"type":"number"},
                "wait": {"type":"integer", "x-ck-kind":"duration", "x-ck-unit":"ms"},
            }),
        );
        let read = |pointer: &str, text: &str| {
            let field = schema.fields.iter().find(|field| field.pointer == pointer);
            typed_value(field.unwrap(), text)
        };
        assert!(schema.fields.iter().any(|field| field.unit.is_some()));
        for (pointer, comma, point, expected) in [
            ("/share", "0,35", "0.35", json!(0.35)),
            ("/share", "0,350", "0.350", json!(0.35)),
            ("/share", "2,5", "2.5", json!(2.5)),
            ("/share", "1.234,5", "1,234.5", json!(1234.5)),
            ("/share", "-0,5", "-0.5", json!(-0.5)),
            ("/wait", "1,5 min", "1.5 min", json!(90000)),
            ("/wait", " 0,5 min ", " 0.5 min ", json!(30000)),
            ("/wait", "-0,5 min", "-0.5 min", json!(-30000)),
        ] {
            for text in [comma, point] {
                assert_eq!(
                    read(pointer, text),
                    Ok(expected.clone()),
                    "{pointer} {text}"
                );
            }
        }
        for text in ["1,2,3", "1,23,456", "1,5.2", "2,"] {
            assert_eq!(read("/share", text), Err(words::NUMBER.into()));
        }
        assert_eq!(read("/whole", "2,5"), read("/whole", "2.5"));
        assert_eq!(read("/whole", "2,5"), Err(words::INTEGER.into()));
    }

    #[test]
    fn a_decimal_comma_at_a_list_items_limit_is_kept_until_settled() {
        let (mut state, key) = state(
            json!({"shares":{"type":"array","items":{"type":"number","maximum":0.35}}}),
            json!({}),
            json!({}),
            json!({"shares":[0.2]}),
        );
        let mut form = state.draft_forms(&key).unwrap();
        for text in ["0,36", "0,"] {
            assert!(form.list_edit("/shares", ListEdit::Type(0, text)));
            assert_eq!(form.draft().typed_text("/shares/0"), Some(text));
            assert!(form.draft().held().is_empty());
            assert!(!form.settle_typing("/shares/0"));
        }
        assert!(form.list_edit("/shares", ListEdit::Type(0, "0,35")));
        assert_eq!(form.draft().typed_text("/shares/0"), Some("0,35"));
        assert!(form.settle_typing("/shares/0"));
        assert_eq!(form.draft().typed_text("/shares/0"), None);
        assert_eq!(
            form.draft().held()[0].action,
            EditAction::Set(json!([0.35]))
        );
    }

    /// The project is the key of a personal setting. It does not get to
    /// opt itself into maintenance by setting that key in its own file.
    #[test]
    fn a_project_ref_identifies_the_project_but_does_not_change_the_edit_layer() {
        const PROJECT: &str = "pj-0123456789abcdef";
        const PATH: &str = "/maintenance/pj-0123456789abcdef/enabled";
        let schema = decode_schema(fixture_bytes!(
            "config-settings-v1/schema-display-hints.reply.json"
        ))
        .unwrap();
        let field = known_field(&schema, "/maintenance").unwrap();
        assert_eq!(field.annotations["x-ck-key-kind"], "project_ref");
        let forms::Form::Map(map) = forms::form(field, forms::Position::TopLevel) else {
            panic!("expected a project map");
        };
        assert!(!map.model_keys);
        assert!(map.accepts_key(PROJECT));
        assert!(!map.accepts_key("pj-0123456789ABCDEF"));
        assert!(!map.accepts_key("Example project"));
        let enabled = allowed_field(&schema, &Level::User, PATH).unwrap();
        assert_eq!(enabled.default, Some(json!(false)));
        assert_eq!(enabled.apply.as_deref(), Some("live"));
        assert_eq!(
            forms::form(enabled, forms::Position::Row),
            forms::Form::Scalar(forms::Scalar::Switch)
        );

        let mut state = SettingsState::default();
        let module = schema.module_id.clone();
        crate::panes::settings::state::take_schema(&mut state, module.clone(), Ok(schema));
        let saved = json!({"maintenance": {PROJECT: {"enabled": false}}});
        for level in [
            Level::Project(PROJECT.into()),
            Level::Workspace("W".into()),
            Level::User,
        ] {
            let personal = level == Level::User;
            let key = if personal {
                DraftKey::personal_project(&module, PROJECT)
            } else {
                DraftKey::new(&module, level)
            };
            let (here, above) = if personal {
                (saved.clone(), json!({}))
            } else {
                (json!({}), saved.clone())
            };
            assert!(
                state.accept_shows(key.clone(), show_pair(&key, 3, here, above, saved.clone()))
            );
            let mut form = state.draft_forms(&key).unwrap();
            assert_eq!(form.stage(PATH, EditAction::Set(json!(true))), personal);
            if personal {
                assert_eq!(
                    serialized_edits(form.draft()),
                    json!([{
                        "layer":"user", "module_id":"sample-display-hints", "path":PATH, "set":true
                    }])
                );
            } else {
                assert!(form.draft().held().is_empty());
            }
        }
        let key = DraftKey::new(&module, Level::User);
        assert!(state.accept_shows(
            key.clone(),
            show_pair(&key, 3, saved.clone(), json!({}), saved)
        ));
        let mut form = state.draft_forms(&key).unwrap();
        assert!(!form.stage(PATH, EditAction::Set(json!(true))));
        assert!(form.draft().is_empty());
        assert!(state.draft_plan_inputs(&key).is_none());
    }

    #[test]
    fn personal_project_staging_rejects_routing_fields_before_touching_the_draft() {
        const PROJECT: &str = "pj-0123456789abcdef";
        const PATH: &str = "/maintenance/pj-0123456789abcdef/enabled";
        let schema = decode_schema(fixture_bytes!(
            "config-settings-v1/schema-display-hints.reply.json"
        ))
        .unwrap();
        let mut state = SettingsState::default();
        let key = DraftKey::personal_project(&schema.module_id, PROJECT);
        crate::panes::settings::state::take_schema(&mut state, key.module_id.clone(), Ok(schema));
        assert!(state.accept_shows(
            key.clone(),
            show_pair(&key, 3, json!({}), json!({}), json!({}))
        ));
        let mut form = state.draft_forms(&key).unwrap();
        let edit = key.edit(PATH.into(), EditAction::Set(json!(true)));
        for (project_id, workspace_id) in [
            (Some(PROJECT), None),
            (Some("pj-fedcba9876543210"), None),
            (None, Some("W")),
        ] {
            assert!(!form.stage_edit(Edit {
                project_id: project_id.map(str::to_owned),
                workspace_id: workspace_id.map(str::to_owned),
                ..edit.clone()
            }));
            assert!(form.draft().is_empty());
            assert!(form.draft().held().is_empty());
        }
        assert!(state.draft_plan_inputs(&key).is_none());
    }

    #[test]
    fn settings_idle_timeout_uses_the_units_from_the_pinned_schema() {
        let schema = decode_schema(fixture_bytes!(
            "config-settings-v1/schema-display-hints.reply.json"
        ))
        .unwrap();
        let idle = schema
            .fields
            .iter()
            .find(|field| field.pointer == "/idle_timeout")
            .expect("the schema declares an idle timeout");
        let default = idle.default.as_ref().unwrap();
        assert_eq!(default, &json!(600_000));
        assert_eq!(super::super::rows::field_text(idle, default), "10\u{a0}min");

        let key = DraftKey::new("sample-display-hints", Level::User);
        let mut state = SettingsState::default();
        crate::panes::settings::state::take_schema(&mut state, key.module_id.clone(), Ok(schema));
        let effective = json!({"idle_timeout": 600_000});
        assert!(state.accept_shows(
            key.clone(),
            show_pair(&key, 3, json!({}), effective.clone(), effective)
        ));
        let mut form = state.draft_forms(&key).unwrap();
        assert!(form.type_value("/idle_timeout", "90 s"));
        assert_eq!(
            serialized_edits(form.draft()),
            json!([{"layer":"user", "module_id":"sample-display-hints", "path":"/idle_timeout", "set":90_000}])
        );
    }

    /// A number the module keeps in milliseconds takes "90 s" as 90000.
    /// While its box has the keyboard, what was typed stays as typed, even
    /// a bare number, so the words never change under the person's keys;
    /// once the box lets go, a value the setting takes shows as the box
    /// writes values. A fraction of a millisecond, or a value past a bound,
    /// stays typed with its reason, and nothing goes to review. A unit this
    /// app doesn't know leaves the plain number box as it was.
    #[test]
    fn settings_a_number_kept_in_a_unit_reads_and_settles_what_is_typed() {
        let (mut state, key) = state(
            json!({
                "idle": {"type":"integer", "x-ck-kind":"duration", "x-ck-unit":"ms",
                    "minimum": 1, "maximum": 86400000},
                "plain": {"type":"integer", "x-ck-kind":"duration", "x-ck-unit":"weeks"}
            }),
            json!({}),
            json!({}),
            json!({}),
        );
        let set = |value: Value| json!([{"layer":"user", "module_id":"demo", "path":"/idle", "set":value}]);
        let mut form = state.draft_forms(&key).unwrap();
        assert!(form.type_value("/idle", "90 s"));
        assert_eq!(form.draft().typed_text("/idle"), Some("90 s"));
        assert_eq!(serialized_edits(form.draft()), set(json!(90000)));

        assert!(form.type_value("/idle", "5000"));
        assert_eq!(form.draft().typed_text("/idle"), Some("5000"));
        assert_eq!(serialized_edits(form.draft()), set(json!(5000)));
        assert!(form.settle_typing("/idle"));
        assert_eq!(form.draft().typed_text("/idle"), None);
        assert_eq!(serialized_edits(form.draft()), set(json!(5000)));
        assert!(!form.settle_typing("/idle"), "nothing typed is left");

        let idle = allowed_field(form.schema, &key.level, "/idle")
            .unwrap()
            .clone();
        for (typed, reason, range) in [
            ("1.5 ms", "Use a whole number of milliseconds.", false),
            ("1.5", "Use a whole number of milliseconds.", false),
            (
                "90 MiB",
                super::super::units::unreadable_reason(crate::wire::settings::Unit::Milliseconds),
                false,
            ),
            ("2 d", "Must be at most 1\u{a0}d.", true),
            ("0 s", "Must be at least 1\u{a0}ms.", true),
        ] {
            assert!(form.type_value("/idle", typed));
            let issue = &form.draft().issues()["/idle"];
            assert_eq!(issue.reason, reason, "{typed}");
            assert_eq!(
                super::super::validation::bound_reason(&idle, &issue.reason),
                range,
                "{typed} is tagged out of range only past a bound"
            );
            assert_eq!(serialized_edits(form.draft()), json!([]), "{typed}");
            assert!(!form.settle_typing("/idle"), "{typed} stays to be fixed");
            assert_eq!(form.draft().typed_text("/idle"), Some(typed));
        }

        assert!(form.type_value("/plain", "10 min"));
        assert_eq!(form.draft().issues()["/plain"].reason, words::INTEGER);
        assert!(form.type_value("/plain", "600,000"));
        assert_eq!(form.draft().typed_text("/plain"), Some("600,000"));
        assert!(form.settle_typing("/plain"));
        assert_eq!(form.draft().typed_text("/plain"), None);
        assert!(!form.settle_typing("/plain"));
    }

    /// A schedule's control drafts the text it gives; a time that doesn't
    /// read takes back what was drafted and holds the setting as needing
    /// a fix; and a choice whose text reads as another stays as picked.
    #[test]
    fn a_schedule_drafts_its_text_and_a_bad_time_drafts_nothing() {
        use super::schedule::{Choice, Control};
        let (mut state, key) = state(
            json!({"when": {"type": "string", "x-ck-kind": "schedule"}, "plain": {"type": "string"}}),
            json!({"when": ""}),
            json!({}),
            json!({"when": ""}),
        );
        let mut form = state.draft_forms(&key).unwrap();
        let daily = Control::of("").choose(Choice::Daily);
        assert!(form.type_schedule("/when", daily.clone()));
        assert_eq!(
            serialized_edits(form.draft()),
            json!([{"layer":"user", "module_id":"demo", "path":"/when", "set":"0 3 * * *"}])
        );
        assert_eq!(form.draft().schedule("/when"), None);
        let bad = Control {
            time: "3:0".into(),
            ..daily
        };
        assert!(form.type_schedule("/when", bad.clone()));
        assert!(form.draft().held().is_empty());
        assert_eq!(form.draft().change_at("/when"), None);
        assert_eq!(
            form.draft().issues()["/when"].reason,
            super::words::SCHEDULE_TIME
        );
        assert_eq!(form.draft().schedule("/when"), Some(&bad));
        // Custom holding the text Off writes drafts nothing, but stays
        // Custom on the control.
        let custom = bad.choose(Choice::Custom);
        assert_eq!(custom.custom, "");
        assert!(form.type_schedule("/when", custom.clone()));
        assert!(form.draft().held().is_empty());
        assert!(form.draft().issues().is_empty());
        assert_eq!(form.draft().schedule("/when"), Some(&custom));
        // Only a setting marked as a schedule takes one.
        assert!(!form.type_schedule("/plain", custom));
    }
}
