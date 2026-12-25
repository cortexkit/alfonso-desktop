//! What must hold before a draft is saved: that its edits are ones this
//! page may make, that Subconscious's plan does exactly those, and that
//! routing still gives the effect the person saw. Also reads, after an
//! answer was lost, whether the edits took effect. Answers in codes; the
//! sentences are in [`super::words`].
//!
//! A save goes in three steps, each checked here against what stood when
//! Save changes was pressed ([`Press`]): Subconscious plans the edits,
//! routing serves the page for the same draft once more (the check read),
//! and Subconscious applies the plan.

use std::collections::BTreeSet;

use serde::Deserialize;
use serde_json::Value;
use subc_client_rs::{ConfigEdit, ConfigEditAction};

use super::super::editing::{allowed_field, covers};
use super::super::levels::Reads;
use super::super::review::{self, Evidence, LevelReview, Verdict};
use super::super::routing::{self, Role};
use crate::panes::settings::state::SettingsState;
use crate::wire::Op;
use crate::wire::health::ModuleNames;
use crate::wire::routing_page::{Catalog, Changes, Draft, Failure, Outcome, Page};
use crate::wire::settings::{DraftKey, Edit, EditAction, Level, PlanView, Schema, Show};

/// Why a draft can't be saved on this page now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unsavable {
    /// The module's current schema or this computer's own settings, as the
    /// draft's base has them, aren't here, so nothing can be checked yet.
    Unread,
    /// The draft holds an edit this page may not save, or one it can't show.
    NotHere,
}

/// The settings this page saves: the module's own, on this computer, for
/// every project.
pub(super) fn key() -> DraftKey {
    DraftKey::new(Op::RoutingSettingsPage.module(), Level::User)
}

/// The edits of `page`'s draft, when every one of them is an edit this page
/// may save; else why not. `reads` are Settings' reads of the module at
/// Everywhere. A draft without edits can't be saved.
///
/// Whether the draft's effect is known is not asked here: the page says so
/// itself, with its reasons (`complete` and `unknown` in [`Changes`]).
pub fn savable(
    page: &Page,
    state: &SettingsState,
    reads: &Reads,
    names: &ModuleNames,
) -> Result<Vec<Edit>, Unsavable> {
    let key = key();
    let schema = current_schema(state, &key).ok_or(Unsavable::Unread)?;
    // The plan is checked against this read, which proves nothing about
    // another generation than the draft's.
    let own = reads
        .pair(state, &key)
        .filter(|pair| pair.shown.base_generation == page.base.generation)
        .and_then(|pair| key.level.document(&pair.shown))
        .ok_or(Unsavable::Unread)?;
    // An edit made elsewhere has no line on this page, so a save here would
    // take it along unseen.
    let shown = page
        .changes
        .as_ref()
        .is_some_and(|changes| changes.other.is_empty());
    let edits = page
        .edits
        .rows()
        .iter()
        .map(|row| edit_of(&key, row))
        .collect::<Option<Vec<_>>>()
        .filter(|edits| shown && !edits.is_empty())
        .ok_or(Unsavable::NotHere)?;
    let allowed = edits.iter().enumerate().all(|(at, edit)| {
        allowed_field(schema, &key.level, &edit.path).is_some()
            && edits[..at].iter().all(|before| {
                !covers(&before.path, &edit.path) && !covers(&edit.path, &before.path)
            })
    });
    let role = Role::of(names, &key.module_id);
    if !allowed || routing::plan_refusal(role, Some(own), &edits).is_some() {
        return Err(Unsavable::NotHere);
    }
    Ok(edits)
}

/// The module's schema, unless Settings' watch names another one: a schema
/// read again and not answered yet leaves the old one in place.
fn current_schema<'a>(state: &'a SettingsState, key: &DraftKey) -> Option<&'a Schema> {
    let schema = state.schemas.get(&key.module_id)?.as_ref().ok()?;
    let announced = state
        .modules
        .as_ref()
        .and_then(|modules| modules.as_ref().ok())
        .and_then(|modules| {
            modules
                .modules
                .iter()
                .find(|row| row.module_id == key.module_id)
        })
        .and_then(|row| row.schema_digest.as_ref());
    announced
        .is_none_or(|digest| *digest == schema.schema_digest)
        .then_some(schema)
}

/// One row of the draft as Settings holds an edit, when it writes `key`'s
/// settings. [`ConfigEdit`] reads the row as Subconscious does: exactly one
/// of `set` and `remove: true`, and no member it doesn't know, so what is
/// planned is all that the row says.
pub(super) fn edit_of(key: &DraftKey, row: &Value) -> Option<Edit> {
    let edit = ConfigEdit::deserialize(row).ok()?;
    let own = edit.module_id == key.module_id
        && edit.layer == key.level.layer()
        && edit.workspace_id.is_none()
        && edit.project_id.is_none();
    (own && well_formed(&edit.path)).then(|| {
        let action = match edit.action {
            ConfigEditAction::Set { set } => EditAction::Set(set),
            ConfigEditAction::Remove { .. } => EditAction::Remove,
        };
        key.edit(edit.path, action)
    })
}

/// Whether `path` is a JSON pointer below the whole document. Each setting
/// then has one spelling, so two paths can be compared as text.
fn well_formed(path: &str) -> bool {
    path.starts_with('/')
        && path
            .split('~')
            .skip(1)
            .all(|after| after.starts_with(['0', '1']))
}

/// What one press of Save changes stands for: the draft and its effect as
/// the page showed them, and the settings as read at that moment. Later
/// answers are checked against this, never against what the page shows by
/// then.
pub struct Press {
    key: DraftKey,
    draft: Draft,
    edits: Vec<Edit>,
    evidence: Evidence,
    catalog: Catalog,
    changes: Changes,
}

/// What the check read says about the effect the person saw.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CheckRead {
    /// The settings and the effect are the same, so the plan may be applied.
    Same,
    /// The saved settings aren't the ones the draft started from any more.
    Stale,
    /// The settings are the same and the effect isn't.
    OtherEffect,
    /// No answer the app can use.
    Failed,
}

/// How many of the edits the settings hold.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Held {
    All,
    Nothing,
    Part,
}

impl Press {
    /// What a press on `page`'s Save changes stands for, or why its draft
    /// can't be saved ([`savable`]).
    pub fn new(
        page: &Page,
        state: &SettingsState,
        reads: &Reads,
        names: &ModuleNames,
    ) -> Result<Self, Unsavable> {
        let edits = savable(page, state, reads, names)?;
        let key = key();
        Ok(Self {
            evidence: Evidence::of(state, reads, &key, &edits).ok_or(Unsavable::Unread)?,
            changes: page.changes.clone().ok_or(Unsavable::NotHere)?,
            draft: page.draft(),
            catalog: page.catalog.clone(),
            key,
            edits,
        })
    }

    /// The draft as routing served it, which the check read sends back.
    pub fn draft(&self) -> &Draft {
        &self.draft
    }

    /// The same edits as Subconscious is asked to plan them.
    pub fn edits(&self) -> &[Edit] {
        &self.edits
    }

    /// Whether `plan` does exactly the press's edits. Only the full
    /// admission of Settings' own check counts, so one that still waits for
    /// a read is a no. Besides that, every edit must show in the plan: one
    /// without a row changes nothing, though the page said it would.
    pub fn admits(
        &self,
        plan: &PlanView,
        review: &LevelReview,
        state: &SettingsState,
        reads: &Reads,
    ) -> bool {
        self.verdict(plan, review, state, reads) == Verdict::Admitted
            && self
                .edits
                .iter()
                .all(|edit| plan.fields.iter().any(|row| covers(&edit.path, &row.path)))
    }

    /// What Settings' own check of a plan says about `plan`. As in Settings'
    /// review, a plan that something else shows to the person for approval
    /// is never this press's; `review` knows those.
    fn verdict(
        &self,
        plan: &PlanView,
        review: &LevelReview,
        state: &SettingsState,
        reads: &Reads,
    ) -> Verdict {
        if review.named_elsewhere(state, &plan.digest) {
            return Verdict::Unverified;
        }
        let request = review::Request {
            key: &self.key,
            generation: self.draft.base.generation,
            edits: &self.edits,
            media: None,
            evidence: &self.evidence,
        };
        review::admit(&request, plan, state, reads)
    }

    /// What routing's answer to the check read, asked with the press's draft,
    /// means for the save.
    pub fn check_read(&self, answer: Result<&Page, &Failure>) -> CheckRead {
        let page = match answer {
            Ok(page) => page,
            Err(Failure::SettingsChanged(_)) => return CheckRead::Stale,
            Err(_) => return CheckRead::Failed,
        };
        if page.base != self.draft.base {
            return CheckRead::Stale;
        }
        let same = page.edits == self.draft.edits
            && page.catalog == self.catalog
            && page
                .changes
                .as_ref()
                .is_some_and(|now| same_effect(&self.changes, now));
        if same {
            CheckRead::Same
        } else {
            CheckRead::OtherEffect
        }
    }

    /// After the answer to the apply was lost: how many of the edits stand
    /// in the module's settings, as `show` reads them without a project.
    /// Only this computer's own document counts: a value in effect can come
    /// from a default or from the settings for all computers. None when the
    /// reply doesn't have that document, which says nothing about the edits.
    pub fn held(&self, show: &Show) -> Option<Held> {
        if show.module_id != self.key.module_id {
            return None;
        }
        let own = self.key.level.document(show)?;
        let held = self
            .edits
            .iter()
            .filter(|edit| match (&edit.action, own.pointer(&edit.path)) {
                (EditAction::Set(value), there) => there == Some(value),
                (EditAction::Remove, there) => there.is_none(),
            })
            .count();
        Some(match held {
            0 => Held::Nothing,
            some if some == self.edits.len() => Held::All,
            _ => Held::Part,
        })
    }
}

/// Whether `now` is the effect the person saw as `was`. Every new job moves
/// the counts a little, so of the tasks only what the bar tells in words is
/// compared ([`Takers`]).
fn same_effect(was: &Changes, now: &Changes) -> bool {
    was.complete
        && now.complete
        && was.warnings == now.warnings
        && was.panels == now.panels
        && was.chat == now.chat
        && was.rules == now.rules
        && was.settings == now.settings
        && was.other == now.other
        && takers(was) == takers(now)
}

/// Who takes a task's jobs, without how many.
#[derive(PartialEq)]
struct Takers<'a> {
    /// The models that take any. None while the jobs can't be counted, as
    /// for `refused`.
    models: Option<BTreeSet<&'a str>>,
    /// Whether some jobs get no model.
    refused: Option<bool>,
    /// The model of each range of difficulty, from the easiest up; None in
    /// a range that no model takes.
    ranges: Option<Vec<Option<&'a str>>>,
}

impl<'a> Takers<'a> {
    fn of(side: &'a Outcome) -> Self {
        Self {
            models: side
                .mix
                .as_ref()
                .map(|mix| mix.iter().map(|share| share.model.as_str()).collect()),
            refused: side.refused.as_ref().map(|refused| refused.jobs > 0),
            ranges: side
                .ranges
                .as_ref()
                .map(|ranges| ranges.iter().map(|range| range.model.as_deref()).collect()),
        }
    }
}

/// Each changed task with who took its jobs before and who would after, by
/// id: the order they are served in says nothing about the effect.
fn takers(changes: &Changes) -> Vec<(&str, Takers<'_>, Takers<'_>)> {
    let mut tasks: Vec<_> = changes
        .tasks
        .iter()
        .map(|task| {
            (
                task.id.as_str(),
                Takers::of(&task.before),
                Takers::of(&task.after),
            )
        })
        .collect();
    tasks.sort_by_key(|(id, ..)| *id);
    tasks
}

#[cfg(test)]
mod tests;
