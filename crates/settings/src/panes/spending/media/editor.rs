//! The dialog that adds, edits or removes one media rule, and the changes
//! its Done, Remove… and a removal's Undo stage. Windows share Budgets'
//! one draft, so the dialog is open in at most one window at a time.
//!
//! A dialog remembers what it was opened over: the saved list and its
//! generation, and the changes the draft recorded then. Every press checks
//! all of them again, so a press queued for a dialog that has since closed
//! or been replaced, or that another window, a discard or a newer read has
//! moved under, changes nothing. Opening, picking, typing and Cancel never
//! change the draft; Done stages exactly the rule it shows, or nothing at
//! all when the rule is as it was.
//!
//! A rule keeps its id. Coming back to the target and kind of a saved rule
//! before it is applied (after removing it, or after moving it to another
//! target and kind) brings that saved rule back, with its id, its place in
//! the list and, for a one-off amount that stays one, the start it was
//! saved with: the allowance never starts again until a removal is
//! applied. A rule moved to another target or kind is the removal of the
//! old rule and a new rule with a new id.

use serde_json::Value;

use super::record::{self, Record, RuleChange, same_bytes};
use super::{
    Bar, Covers, Mode, PATH, Period, Roster, Rule, RuleTarget, Saved, editable, known, mode_value,
    reads, rule_of, rule_value,
};
use crate::panes::settings::state::SettingsState;
use crate::panes::spending::base::BASE_UNREAD;
use crate::panes::spending::draft::{self, NOT_ADDED};
use crate::panes::spending::editors::{Editors, FINISH_ELSEWHERE, OPEN_ELSEWHERE, Refusal, Ticket};
use crate::panes::spending::money::{self, NotAmount};
use crate::panes::spending::{not_amount, settings};

/// Why Done waits for an amount.
pub const AMOUNT_NEEDED: &str = "Type an amount in dollars, such as 12.50.";

/// Why Done waits for a choice the dialog hasn't been given.
pub const CHOOSE_ALL: &str = "Choose who, which media and a rule.";

/// How many new ids are tried before Done gives up: each one is new, so a
/// second is only ever needed if the first is already taken.
const ID_TRIES: usize = 8;

/// The rule a dialog shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModeChoice {
    Ask,
    Day,
    Month,
    Once,
}

impl ModeChoice {
    fn of(mode: &Mode) -> Self {
        match mode.period() {
            None => Self::Ask,
            Some(Period::Day) => Self::Day,
            Some(Period::Month) => Self::Month,
            Some(Period::Once) => Self::Once,
        }
    }

    /// The period of the allowance it grants; none for a rule that asks.
    pub fn period(self) -> Option<Period> {
        match self {
            Self::Ask => None,
            Self::Day => Some(Period::Day),
            Self::Month => Some(Period::Month),
            Self::Once => Some(Period::Once),
        }
    }
}

/// What the amount field holds.
#[derive(Clone, Debug, PartialEq)]
pub enum AmountField {
    /// Left alone: the amount the rule was opened with, exactly as saved,
    /// or none for a rule without one.
    Opened(Option<Value>),
    /// What the person typed.
    Typed(String),
}

/// The choices a dialog shows.
#[derive(Clone, Debug, PartialEq)]
pub struct Choices {
    pub target: Option<RuleTarget>,
    pub covers: Option<Covers>,
    pub mode: Option<ModeChoice>,
    pub amount: AmountField,
}

impl Choices {
    fn of(rule: &Rule) -> Self {
        Self {
            target: Some(rule.target.clone()),
            covers: Some(rule.covers),
            mode: Some(ModeChoice::of(&rule.mode)),
            amount: AmountField::Opened(rule.mode.limit().cloned()),
        }
    }

    fn empty() -> Self {
        Self {
            target: None,
            covers: None,
            mode: None,
            amount: AmountField::Opened(None),
        }
    }
}

/// What a dialog was opened over. Each must still hold when it acts.
#[derive(Clone, Debug, PartialEq)]
struct Opened {
    generation: u64,
    saved: Option<Value>,
    record: Option<Record>,
}

/// The media rule dialog, open in one window.
#[derive(Clone, Debug, PartialEq)]
pub struct MediaDialog<W> {
    pub window: W,
    pub ticket: Ticket,
    /// The rule it edits, by id, saved or waiting to be saved; none while
    /// it adds a new rule.
    pub rule: Option<String>,
    opened: Opened,
    /// The choices it opened with, and the ones it shows now.
    pub opened_choices: Choices,
    pub choices: Choices,
}

impl<W> MediaDialog<W> {
    /// Whether a choice was changed and not yet confirmed.
    pub fn changed(&self) -> bool {
        self.choices != self.opened_choices
    }
}

/// What Done did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Done {
    /// The rule is as it was: the dialog closed and nothing was staged.
    NoChange,
    /// The change was staged; Review opens.
    Staged,
}

/// The draft's media record now, if it holds one.
fn current_record(state: &SettingsState) -> Option<Record> {
    state.drafts.get(&settings::key())?.media_record().cloned()
}

/// The saved list, the generation it was read at, and what the draft
/// records against it, while the list can be edited.
fn current(state: &SettingsState) -> Result<(Saved, u64, Record), Refusal> {
    let (pair, schema) = reads(state).ok_or_else(|| Refusal::Blocked(BASE_UNREAD.into()))?;
    let saved = editable(pair, schema).map_err(|bar| Refusal::Blocked(bar.words().into()))?;
    Ok((
        saved,
        pair.shown.base_generation,
        current_record(state).unwrap_or_default(),
    ))
}

/// A rule as the draft would leave it: its confirmed value, else the saved
/// one. None for a rule the draft removes, or no rule of that id.
fn version(saved: &Saved, record: &Record, id: &str) -> Option<Rule> {
    match record.change(id) {
        Some(change) => rule_of(change.after.as_ref()?),
        None => saved.find(id).map(|(_, rule, _)| rule.clone()),
    }
}

/// Whether a rule other than `except` would hold this target and kind:
/// a saved rule the draft doesn't remove, or one it adds.
pub fn collides(
    saved: &Saved,
    record: &Record,
    except: Option<&str>,
    target: &RuleTarget,
    covers: Covers,
) -> bool {
    let live = saved
        .rules()
        .filter(|rule| {
            record
                .change(&rule.id)
                .is_none_or(|change| change.after.is_some())
        })
        .map(|rule| rule.id.as_str())
        .chain(
            record
                .changes()
                .iter()
                .filter(|change| change.after.is_some() && saved.find(&change.id).is_none())
                .map(|change| change.id.as_str()),
        );
    live.filter(|id| Some(*id) != except)
        .filter_map(|id| version(saved, record, id))
        .any(|rule| rule.target == *target && rule.covers == covers)
}

/// The terms Done is asked to write.
enum Terms {
    Ask,
    Allowance { period: Period, limit: Value },
}

/// A new rule's value, a one-off amount starting at `now` until Apply
/// sets the time it is applied.
fn new_value(id: &str, target: &RuleTarget, covers: Covers, terms: &Terms, now: i64) -> Value {
    let mode = match terms {
        Terms::Ask => Mode::Ask,
        Terms::Allowance { period, limit } => Mode::Allowance {
            period: *period,
            limit: limit.clone(),
            since_ms: (*period == Period::Once).then_some(now),
        },
    };
    rule_value(&Rule {
        id: id.to_owned(),
        target: target.clone(),
        covers,
        mode,
    })
}

/// A saved rule with new terms. Every member but its mode stays exactly as
/// saved; a mode keeping its period keeps every member but an amount the
/// person changed, so a one-off amount keeps its start.
fn updated(saved_value: &Value, saved_rule: &Rule, terms: &Terms, now: i64) -> Value {
    let mut members = saved_value.as_object().cloned().unwrap_or_default();
    let mode = match (terms, &saved_rule.mode) {
        (Terms::Ask, _) => Value::from("ask"),
        (Terms::Allowance { period, limit }, Mode::Allowance { period: was, .. })
            if was == period =>
        {
            let mut mode = members
                .get("mode")
                .and_then(Value::as_object)
                .cloned()
                .unwrap_or_default();
            if mode
                .get("limit")
                .is_none_or(|saved| !same_bytes(saved, limit))
            {
                mode.insert("limit".into(), limit.clone());
            }
            Value::Object(mode)
        }
        (Terms::Allowance { period, limit }, _) => mode_value(&Mode::Allowance {
            period: *period,
            limit: limit.clone(),
            since_ms: (*period == Period::Once).then_some(now),
        }),
    };
    members.insert("mode".into(), mode);
    Value::Object(members)
}

/// An id no saved entry and no confirmed change carries.
fn fresh_id(saved: &Saved, record: &Record, new_id: &mut dyn FnMut() -> String) -> Option<String> {
    (0..ID_TRIES)
        .map(|_| new_id())
        .find(|id| !id.trim().is_empty() && !saved.holds_id(id) && record.change(id).is_none())
}

/// The record Done leaves: `record` with the rule the dialog shows made
/// as asked. `source` is the rule the dialog opened on.
fn planned(
    saved: &Saved,
    record: &Record,
    source: Option<&str>,
    (target, covers, terms): (RuleTarget, Covers, Terms),
    now: i64,
    new_id: &mut dyn FnMut() -> String,
) -> Result<Record, Bar> {
    let mut record = record.clone();
    let change_to = |id: &str, after: Value| RuleChange {
        id: id.to_owned(),
        target: target.clone(),
        covers,
        after: Some(after),
    };
    if let Some(id) = source {
        let now_rule = version(saved, &record, id).ok_or(Bar::Mismatch)?;
        if now_rule.target == target && now_rule.covers == covers {
            let after = match saved.find(id) {
                Some((_, rule, value)) => updated(value, rule, &terms, now),
                None => new_value(id, &target, covers, &terms, now),
            };
            record.put(change_to(id, after));
            record.settle(saved);
            return Ok(record);
        }
        // Another target or kind: the rule opened on goes, and the one the
        // dialog shows is added.
        match saved.find(id) {
            Some((_, rule, _)) => record.put(RuleChange {
                id: id.to_owned(),
                target: rule.target.clone(),
                covers: rule.covers,
                after: None,
            }),
            None => record.take(id),
        }
    }
    if collides(saved, &record, None, &target, covers) {
        return Err(Bar::Collides);
    }
    // A saved rule for this target and kind that the draft removes comes
    // back as itself.
    if let Some(rule) = saved.with_tuple(&target, covers) {
        let (_, rule, value) = saved.find(&rule.id).ok_or(Bar::Mismatch)?;
        record.put(change_to(&rule.id, updated(value, rule, &terms, now)));
        record.settle(saved);
        return Ok(record);
    }
    let id = fresh_id(saved, &record, new_id).ok_or(Bar::Mismatch)?;
    record.put(change_to(&id, new_value(&id, &target, covers, &terms, now)));
    Ok(record)
}

/// Stages the list for `record` at [`PATH`] and keeps the record beside
/// it, together or not at all. An empty record takes the list's change
/// out, so the setting reads as saved. Says whether the draft changed.
fn stage(state: &mut SettingsState, saved: &Saved, record: Record) -> Result<bool, String> {
    let before = current_record(state);
    let action = record::action(saved, &record).map_err(|bar| bar.words().to_owned())?;
    let changed = draft::stage_all(state, &[(PATH.to_owned(), action)])?;
    let after = (!record.is_empty()).then_some(record);
    if let Some(draft) = state.drafts.get_mut(&settings::key()) {
        draft.set_media_record(after.clone());
    }
    Ok(changed || before != after)
}

impl<W: Copy + Eq> Editors<W> {
    /// The media rule dialog, open in any window.
    pub fn media(&self) -> Option<&MediaDialog<W>> {
        self.media.as_ref()
    }

    /// Opens the media rule dialog in `window` on the rule `rule` (by id),
    /// or on a new rule. The same dialog in the same window is found
    /// again; one on another rule is replaced, and nothing it was given
    /// stays. One open in another window stays there.
    pub fn open_media(
        &mut self,
        window: W,
        rule: Option<&str>,
        state: &SettingsState,
    ) -> Result<Ticket, Refusal> {
        if let Some(dialog) = &self.media {
            if dialog.window != window {
                return Err(Refusal::Blocked(OPEN_ELSEWHERE.into()));
            }
            if dialog.rule.as_deref() == rule {
                return Ok(dialog.ticket);
            }
        }
        let (saved, generation, record) = current(state)?;
        let choices = match rule {
            // A rule the draft removes shows Undo, not Edit: a press drawn
            // before the removal opens nothing.
            Some(id) => Choices::of(&version(&saved, &record, id).ok_or(Refusal::Stale)?),
            None => Choices::empty(),
        };
        let ticket = self.ticket();
        self.media = Some(MediaDialog {
            window,
            ticket,
            rule: rule.map(str::to_owned),
            opened: Opened {
                generation,
                saved: saved.value.clone(),
                record: (!record.is_empty()).then_some(record),
            },
            opened_choices: choices.clone(),
            choices,
        });
        Ok(ticket)
    }

    fn media_dialog(&mut self, window: W, ticket: Ticket) -> Result<&mut MediaDialog<W>, Refusal> {
        self.media
            .as_mut()
            .filter(|dialog| dialog.window == window && dialog.ticket == ticket)
            .ok_or(Refusal::Stale)
    }

    /// Changes what the dialog shows; nothing is staged until Done.
    pub fn pick_media(
        &mut self,
        window: W,
        ticket: Ticket,
        pick: impl FnOnce(&mut Choices),
    ) -> Result<(), Refusal> {
        pick(&mut self.media_dialog(window, ticket)?.choices);
        Ok(())
    }

    /// Whether the dialog's target and kind already belong to another rule,
    /// saved or waiting to be saved: Done would refuse it.
    pub fn media_collides(&self, state: &SettingsState) -> bool {
        let Some(dialog) = &self.media else {
            return false;
        };
        let (Some(target), Some(covers)) = (&dialog.choices.target, dialog.choices.covers) else {
            return false;
        };
        let Ok((saved, _, record)) = current(state) else {
            return false;
        };
        // Moving a rule back to a saved rule's target and kind that the
        // draft removes brings that rule back: no collision.
        let mut record = record;
        if let Some(id) = &dialog.rule
            && version(&saved, &record, id)
                .is_some_and(|rule| rule.target != *target || rule.covers != covers)
        {
            match saved.find(id) {
                Some((_, rule, _)) => record.put(RuleChange {
                    id: id.clone(),
                    target: rule.target.clone(),
                    covers: rule.covers,
                    after: None,
                }),
                None => record.take(id),
            }
        }
        collides(&saved, &record, dialog.rule.as_deref(), target, covers)
    }

    /// The dialog that `window` opened with `ticket`, while everything it
    /// was opened over still holds; a dialog that no longer holds closes.
    fn media_acting(
        &mut self,
        window: W,
        ticket: Ticket,
        state: &SettingsState,
    ) -> Result<(MediaDialog<W>, Saved, Record), Refusal> {
        let dialog = self.media_dialog(window, ticket)?.clone();
        let fresh = current(state).ok().filter(|(saved, generation, record)| {
            *generation == dialog.opened.generation
                && saved.value == dialog.opened.saved
                && *record == dialog.opened.record.clone().unwrap_or_default()
                && dialog
                    .rule
                    .as_deref()
                    .is_none_or(|id| version(saved, record, id).is_some())
        });
        let Some((saved, _, record)) = fresh else {
            self.media = None;
            return Err(Refusal::Stale);
        };
        Ok((dialog, saved, record))
    }

    /// Done: stages the rule the dialog shows against the saved list and
    /// the draft as they stood when it opened, all or nothing, and closes
    /// it. A rule left as it was stages nothing. `now` is the clock's time,
    /// a provisional start for a new one-off amount until Apply sets the
    /// time it is applied; `new_id` makes the id of a new rule (the app's
    /// is `wire::outbox::new_id`), and an id a rule already carries is
    /// never used. Done never saves.
    pub fn media_done(
        &mut self,
        window: W,
        ticket: Ticket,
        state: &mut SettingsState,
        roster: &Roster<'_>,
        now: i64,
        new_id: &mut dyn FnMut() -> String,
    ) -> Result<Done, Refusal> {
        let (dialog, saved, record) = self.media_acting(window, ticket, state)?;
        let choices = &dialog.choices;
        let (Some(target), Some(covers), Some(mode)) =
            (choices.target.clone(), choices.covers, choices.mode)
        else {
            return Err(Refusal::Blocked(CHOOSE_ALL.into()));
        };
        let opened_on = dialog
            .rule
            .as_deref()
            .and_then(|id| version(&saved, &record, id));
        // A new target must be one this computer lists; a rule whose
        // target isn't listed any more keeps it as it is.
        let kept = opened_on.as_ref().is_some_and(|rule| rule.target == target);
        if !kept && !known(&target, roster) {
            return Err(Refusal::Blocked(NOT_ADDED.into()));
        }
        let terms = match mode.period() {
            None => Terms::Ask,
            Some(period) => {
                let saved_limit = dialog
                    .rule
                    .as_deref()
                    .and_then(|id| saved.find(id))
                    .and_then(|(_, rule, _)| rule.mode.limit());
                let shown = opened_on.as_ref().and_then(|rule| rule.mode.limit());
                Terms::Allowance {
                    period,
                    limit: limit(&choices.amount, [shown, saved_limit])?,
                }
            }
        };
        let next = planned(
            &saved,
            &record,
            dialog.rule.as_deref(),
            (target, covers, terms),
            now,
            new_id,
        )
        .map_err(|bar| Refusal::Blocked(bar.words().into()))?;
        if next == record {
            self.media = None;
            return Ok(Done::NoChange);
        }
        stage(state, &saved, next).map_err(Refusal::Blocked)?;
        self.media = None;
        Ok(Done::Staged)
    }

    /// Remove…: stages the removal of the rule the dialog is open on, or
    /// for one waiting to be saved takes back just that addition, and
    /// closes the dialog. Says whether the draft changed.
    pub fn media_remove(
        &mut self,
        window: W,
        ticket: Ticket,
        state: &mut SettingsState,
    ) -> Result<bool, Refusal> {
        let (dialog, saved, mut record) = self.media_acting(window, ticket, state)?;
        let id = dialog
            .rule
            .ok_or_else(|| Refusal::Blocked(NOT_ADDED.into()))?;
        match saved.find(&id) {
            Some((_, rule, _)) => record.put(RuleChange {
                id: id.clone(),
                target: rule.target.clone(),
                covers: rule.covers,
                after: None,
            }),
            None => record.take(&id),
        }
        let changed = stage(state, &saved, record).map_err(Refusal::Blocked)?;
        self.media = None;
        Ok(changed)
    }

    /// Cancel, Escape or closing the dialog: what it was given goes, and
    /// the draft is left as it was.
    pub fn cancel_media(&mut self, window: W, ticket: Ticket) -> Result<(), Refusal> {
        self.media_dialog(window, ticket)?;
        self.media = None;
        Ok(())
    }

    /// Undo on a rule the draft removes: the saved rule comes back as
    /// saved, and every other change stays. `drawn` is the record the list
    /// was drawn over, so a press drawn over another draft does nothing.
    pub fn undo_media_removal(
        &mut self,
        state: &mut SettingsState,
        id: &str,
        drawn: Option<&Record>,
    ) -> Result<bool, Refusal> {
        let (saved, _, mut record) = current(state)?;
        let removes = record
            .change(id)
            .is_some_and(|change| change.after.is_none() && saved.find(id).is_some());
        if !removes || drawn.cloned().unwrap_or_default() != record {
            return Err(Refusal::Stale);
        }
        record.take(id);
        stage(state, &saved, record).map_err(Refusal::Blocked)
    }

    /// Takes back every media rule change and nothing else: the setting
    /// reads as saved again, absent or as the list saved, and every other
    /// change in the draft stays. Refused while a media dialog has
    /// unconfirmed choices in another window.
    pub fn revert_media(&mut self, window: W, state: &mut SettingsState) -> Result<bool, Refusal> {
        if self
            .media
            .as_ref()
            .is_some_and(|dialog| dialog.window != window && dialog.changed())
        {
            return Err(Refusal::Blocked(FINISH_ELSEWHERE.into()));
        }
        let before = current_record(state);
        let changed =
            draft::stage_all(state, &[(PATH.to_owned(), None)]).map_err(Refusal::Blocked)?;
        if let Some(draft) = state.drafts.get_mut(&settings::key()) {
            draft.set_media_record(None);
        }
        self.media = None;
        Ok(changed || before.is_some())
    }
}

/// The amount Done writes: one the person typed, in whole cents, or the
/// one the rule was opened with, exactly as saved, while the field is left
/// alone. Typing back the amount the rule showed, or the saved one, keeps
/// that amount exactly as it is written.
fn limit(field: &AmountField, kept: [Option<&Value>; 2]) -> Result<Value, Refusal> {
    match field {
        AmountField::Opened(Some(value)) => Ok(value.clone()),
        AmountField::Opened(None) => Err(Refusal::Blocked(AMOUNT_NEEDED.into())),
        AmountField::Typed(text) => match money::parse(text) {
            Ok(Some(cents)) => Ok(kept
                .into_iter()
                .flatten()
                .find(|kept| super::exact_cents(kept) == Some(cents))
                .cloned()
                .unwrap_or_else(|| money::usd(cents))),
            Ok(None) => Err(Refusal::Blocked(AMOUNT_NEEDED.into())),
            Err(NotAmount::TooLarge) => Err(Refusal::Blocked(not_amount(NotAmount::TooLarge))),
            Err(NotAmount::Unreadable) => Err(Refusal::Blocked(AMOUNT_NEEDED.into())),
        },
    }
}

/// Whether the media changes the draft records no longer fit the saved
/// list read now: the saved list changed under them, so they wait for the
/// person to revise or take them back. Nothing is rebased or merged.
pub fn stale(state: &SettingsState) -> bool {
    let Some(record) = current_record(state) else {
        return false;
    };
    let Some((pair, schema)) = reads(state) else {
        return false;
    };
    let held = state
        .drafts
        .get(&settings::key())
        .map(|draft| draft.held().to_vec())
        .unwrap_or_default();
    !record::draft_fits(pair, schema, &held, Some(&record))
}
