//! Who is editing Budgets' draft, in which window, and what each editor
//! puts back. Windows share one draft (`settings::key()`), so a row is open
//! in at most one window at a time, and so is the dialog for the two rules.
//!
//! An editor whose input can't be staged, because it isn't an amount or the
//! settings refuse it, is unresolved. Its record holds the reason, so every
//! window can see that the draft isn't ready for review, even while the
//! editor's own window is hidden. Its typing writes nothing: the draft keeps
//! the editor's last valid entry until the input is fixed, and Escape or
//! closing puts back the row as the editor found it, unless something else
//! has changed the row since.
//!
//! The record also keeps, for each row written here, which periods the
//! person changed. A refreshed value can differ from the one a field opened
//! with, and a person can type that original value back. Only the window
//! knows which fields received input. Untouched fields follow the settings
//! even when they change more than once while the editor is open.
//!
//! A row's entry is the draft's change at that row, also while the settings
//! refuse it for now and it waits outside the plan.
//!
//! The window is whatever the app identifies its windows with. Every action
//! carries the window and the ticket its editor or dialog was opened with,
//! so a press queued for one that has since closed or been replaced does
//! nothing.

use std::collections::BTreeMap;

use serde_json::Value;

use super::base::BASE_UNREAD;
use super::draft::{self, AT_LIMIT_CHOICES, Changes, NOT_ADDED, WHEN_UNREACHABLE_CHOICES};
use super::media::{self, editor::MediaDialog};
use super::money::{self, NotAmount};
use super::named_maps::{self, RowProof};
use super::{Scope, Span, not_amount, settings};
use crate::panes::settings::levels::Reads;
use crate::panes::settings::state::SettingsState;
use crate::wire::settings::EditAction;

#[cfg(test)]
mod periods_tests;

/// Why a row can't be opened while another window has it open.
pub const OPEN_ELSEWHERE: &str = "This limit is open in another window.";

/// Why whole-draft actions wait for input another window hasn't finished.
pub const FINISH_ELSEWHERE: &str = "Finish editing in the other window first.";

/// Which opening of an editor or the rules dialog an action is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Ticket(u64);

/// Why an action did nothing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// The editor or dialog it was for has closed or been replaced since.
    Stale,
    /// It can't be done now, in words for the person.
    Blocked(String),
}

/// Why an editor's input isn't in the draft.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Unresolved {
    /// The first field whose text isn't an amount.
    Malformed { span: Span, why: NotAmount },
    /// The amounts read, but the settings didn't take them.
    Unstaged(String),
}

impl Unresolved {
    pub fn words(&self) -> String {
        match self {
            Self::Malformed { why, .. } => not_amount(why.clone()),
            Self::Unstaged(why) => why.clone(),
        }
    }
}

/// The periods a row's write changed, and the entry it left in the draft.
#[derive(Clone, Debug, PartialEq)]
struct Written {
    changes: Changes,
    entry: EditAction,
}

/// What the draft holds at a row's object and at each of its two periods.
/// A row written whole holds only the first; a row whose periods are
/// shared one by one ([`draft::shared_periods`]) only the other two.
type Held = [Option<EditAction>; 3];

/// A row as an editor found it.
#[derive(Clone, Debug, PartialEq)]
struct Snapshot {
    entry: Held,
    written: Option<Written>,
}

#[derive(Clone, Debug, PartialEq)]
struct NamedRow {
    proof: RowProof,
    snapshot: Changes,
}

/// An amount editor open on one row.
#[derive(Clone, Debug, PartialEq)]
pub struct Editor<W> {
    pub window: W,
    pub ticket: Ticket,
    snapshot: Snapshot,
    /// The changes already in the draft when this editor opened. An
    /// untouched field keeps its earlier edit across settings refreshes.
    carried: Changes,
    /// The entry this editor last left at the row: the one it found until it
    /// writes.
    wrote: Held,
    named: Option<NamedRow>,
    /// Whether the row's periods were shared one by one when it opened. An
    /// editor opened under the other rule is stale once the schema changes.
    periods: bool,
    /// None while what it holds is in the draft.
    pub unresolved: Option<Unresolved>,
}

/// One rule as the dialog shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rule {
    pub path: &'static str,
    pub choices: [&'static str; 2],
    /// Whether the settings take both choices here. A rule that can't be
    /// edited still shows its current choice.
    pub editable: bool,
    /// The choice when the dialog opened, with the draft's change, as
    /// written even when this app doesn't know it; none when none is in
    /// effect.
    pub opened: Option<String>,
    /// The choice the dialog shows now.
    pub picked: Option<String>,
}

impl Rule {
    fn changed(&self) -> bool {
        self.picked != self.opened
    }
}

/// The dialog for the two rules, open in one window.
#[derive(Clone, Debug, PartialEq)]
pub struct RulesDialog<W> {
    pub window: W,
    pub ticket: Ticket,
    pub at_limit: Rule,
    /// None when the dialog leaves the rule out: with no second computer,
    /// or settings that don't take both choices.
    pub when_unreachable: Option<Rule>,
}

impl<W> RulesDialog<W> {
    pub fn rules(&self) -> impl Iterator<Item = &Rule> {
        std::iter::once(&self.at_limit).chain(&self.when_unreachable)
    }

    /// Whether a choice was changed and not yet confirmed.
    pub fn changed(&self) -> bool {
        self.rules().any(Rule::changed)
    }
}

/// Every editor and rules dialog open on Budgets' draft, in any window,
/// and the periods each row written here changed.
#[derive(Clone, Debug)]
pub struct Editors<W> {
    last_ticket: u64,
    rows: BTreeMap<Scope, Written>,
    amounts: BTreeMap<Scope, Editor<W>>,
    rules: Option<RulesDialog<W>>,
    /// The media rule dialog ([`super::media::editor`]).
    pub(super) media: Option<MediaDialog<W>>,
}

impl<W> Default for Editors<W> {
    fn default() -> Self {
        Self {
            last_ticket: 0,
            rows: BTreeMap::new(),
            amounts: BTreeMap::new(),
            rules: None,
            media: None,
        }
    }
}

impl<W: Copy + Eq> Editors<W> {
    pub(super) fn ticket(&mut self) -> Ticket {
        self.last_ticket += 1;
        Ticket(self.last_ticket)
    }

    /// The row's entry in the draft, if it holds one.
    fn entry(state: &SettingsState, scope: &Scope) -> Option<EditAction> {
        draft::entry(state, &settings::object(scope))
    }

    /// The paths of a row's object and of its two periods.
    fn paths(scope: &Scope) -> [String; 3] {
        [
            settings::object(scope),
            draft::period_path(scope, Span::Day),
            draft::period_path(scope, Span::Month),
        ]
    }

    /// What the draft holds at the row's object and at its two periods.
    fn held(state: &SettingsState, scope: &Scope) -> Held {
        Self::paths(scope).map(|path| draft::entry(state, &path))
    }

    /// The row's write, while the draft still holds the entry it left.
    fn written(&self, state: &SettingsState, scope: &Scope) -> Option<&Written> {
        let written = self.rows.get(scope)?;
        (Self::entry(state, scope).as_ref() == Some(&written.entry)).then_some(written)
    }

    /// The periods of the row the person changed, while the draft holds
    /// what they wrote.
    pub fn changes(&self, state: &SettingsState, scope: &Scope) -> Option<Changes> {
        if let Some((category, id)) = named_maps::marked_row(state, scope) {
            let intent = state
                .drafts
                .get(&settings::key())?
                .named_map_intent(category)?;
            let changes = intent.row_changes(id);
            return (intent.blocked().is_none() && !changes.is_empty()).then_some(changes);
        }
        if draft::split_row(state, scope) {
            return draft::period_changes(state, scope);
        }
        self.written(state, scope).map(|written| written.changes)
    }

    /// The periods of a row the draft holds as changed from the `saved`
    /// limits: the person's, as recorded here, or for a row not written
    /// here, every period its entry differs in.
    fn carried(
        &self,
        state: &SettingsState,
        scope: &Scope,
        saved: (Option<u64>, Option<u64>),
    ) -> Changes {
        if let Some(written) = self.written(state, scope) {
            return written.changes;
        }
        match Self::entry(state, scope) {
            Some(EditAction::Set(value)) => Changes::between(saved, settings::limits_of(&value)),
            Some(EditAction::Remove) => Changes::between(saved, (None, None)),
            None => Changes::default(),
        }
    }

    /// What a row's fields show when its editor opens, and what one left
    /// alone shows as the saved settings change: the saved limits with the
    /// periods the person changed. None while the settings aren't read.
    pub fn seed(&self, state: &SettingsState, scope: &Scope) -> Option<(Option<u64>, Option<u64>)> {
        if let Some((category, id)) = named_maps::marked_row(state, scope) {
            let saved = named_maps::shown_seed(state, category, id)?;
            return Some(self.changes(state, scope).unwrap_or_default().over(saved));
        }
        let saved = draft::saved_limits(state, scope)?;
        if draft::split_row(state, scope) {
            let changes = draft::period_changes(state, scope).unwrap_or_default();
            return Some(changes.over(saved));
        }
        Some(self.carried(state, scope, saved).over(saved))
    }

    /// Without read status, count a switch back to shared budgets once.
    /// The saved and shared lists may have changed since they were last read.
    pub fn change_count(&self, state: &SettingsState) -> usize {
        self.count_changes(state, false)
    }

    /// How many values the draft changes, as the bar pinned below the list
    /// and the review count them: each period of each row on its own, an
    /// emptied period and one going back to the default included, each
    /// rule, and each media rule added, updated or removed (never the one
    /// list they are written in). For a row written here only the person's
    /// periods count, never one they left alone that the saved settings
    /// have since moved under. A switch back to shared budgets only counts
    /// affected amounts when both lists came back in the latest matched read.
    pub fn change_count_with_reads(&self, state: &SettingsState, reads: &Reads) -> usize {
        self.count_changes(state, reads.pair(state, &settings::key()).is_some())
    }

    fn count_changes(&self, state: &SettingsState, has_current_pair: bool) -> usize {
        let Some(draft) = state.drafts.get(&settings::key()) else {
            return 0;
        };
        let recorded: Vec<(String, usize)> = self
            .rows
            .iter()
            .filter(|(scope, _)| self.written(state, scope).is_some())
            .map(|(scope, written)| {
                let count = draft::saved_limits(state, scope)
                    .map_or(written.changes.count(), |saved| {
                        Changes::between(saved, written.changes.over(saved)).count()
                    });
                (settings::object(scope), count)
            })
            .collect();
        let others: usize = draft
            .held()
            .iter()
            .filter(|edit| {
                !recorded.iter().any(|(path, _)| *path == edit.path)
                    && !named_maps::Category::at(&edit.path)
                        .is_some_and(|category| draft.named_map_intent(category).is_some())
            })
            .map(|edit| match draft.media_record() {
                Some(record) if edit.path == media::PATH => record.len(),
                _ => draft::held_count(state, edit),
            })
            .sum();
        recorded.iter().map(|(_, count)| count).sum::<usize>()
            + others
            + super::review::named::count(draft, has_current_pair)
    }

    /// The rows whose held entry the saved settings have moved under:
    /// staging them again with the person's changes writes something else.
    /// Each waits for the person to revise it.
    pub fn revisions(&self, state: &SettingsState) -> Vec<Scope> {
        let mut list: Vec<Scope> = self
            .rows
            .keys()
            .filter(|scope| {
                self.written(state, scope).is_some_and(|written| {
                    draft::row_change(state, scope, written.changes)
                        .ok()
                        .is_none_or(|(action, _)| action.as_ref() != Some(&written.entry))
                })
            })
            .cloned()
            .collect();
        // A period of a row shared one by one is its own edit, with no record
        // here: the draft's change at that period is the person's.
        for scope in draft::period_rows() {
            if draft::period_revision(state, &scope) && !list.contains(&scope) {
                list.push(scope);
            }
        }
        list
    }

    /// Writes the person's `wanted` changes to a row, against the settings
    /// read now, and records the periods it changes. Says whether the draft
    /// changed; on refusal the draft is as it was.
    fn stage_row(
        &mut self,
        state: &mut SettingsState,
        scope: &Scope,
        wanted: Changes,
    ) -> Result<bool, String> {
        let (action, changes) = draft::row_change(state, scope, wanted)?;
        let changed = draft::stage_all(state, &[(settings::object(scope), action)])?;
        match Self::entry(state, scope) {
            Some(entry) if !changes.is_empty() => {
                self.rows.insert(scope.clone(), Written { changes, entry });
            }
            _ => {
                self.rows.remove(scope);
            }
        }
        Ok(changed)
    }

    /// Writes the typed periods of a row shared one by one, each at its own
    /// period ([`draft::period_edits`]); a period not typed stays as the
    /// draft holds it. Says whether the draft changed; on refusal the draft
    /// is as it was.
    fn stage_periods(
        state: &mut SettingsState,
        scope: &Scope,
        typed: [Option<Option<u64>>; 2],
    ) -> Result<bool, String> {
        let edits = draft::period_edits(state, scope, typed)?;
        if edits.is_empty() {
            return Ok(false);
        }
        draft::stage_all(state, &edits)
    }

    /// Use shared, pressed for one period in the row's open editor: this
    /// computer's own amount for that period is taken out of its settings
    /// in the draft, so the period takes the shared amount again, and the
    /// other period stays as it is. `previewed` is the shared amount the
    /// person was shown ([`draft::shared_period`]); when the settings now
    /// give another, or the period isn't this computer's own, nothing is
    /// staged and the words say why. Only for a row whose periods are
    /// shared one by one. The window then passes no input for that field
    /// until the person types in it again: typing an amount makes it local.
    pub fn use_shared(
        &mut self,
        window: W,
        ticket: Ticket,
        state: &mut SettingsState,
        span: Span,
        previewed: u64,
    ) -> Result<bool, Refusal> {
        let scope = self.pressed(window, ticket)?;
        let editor = &self.amounts[&scope];
        if !editor.periods
            || !draft::split_row(state, &scope)
            || Self::held(state, &scope) != editor.wrote
        {
            self.amounts.remove(&scope);
            return Err(Refusal::Stale);
        }
        let edit = draft::use_shared(state, &scope, span, previewed)
            .map_err(|why| Refusal::Blocked(why.into()))?;
        let changed = draft::stage_all(state, &[edit]).map_err(Refusal::Blocked)?;
        let wrote = Self::held(state, &scope);
        self.amounts
            .get_mut(&scope)
            .expect("the editor pressed")
            .wrote = wrote;
        Ok(changed)
    }

    /// The editor open on `scope`, in any window.
    pub fn editor(&self, scope: &Scope) -> Option<&Editor<W>> {
        self.amounts.get(scope)
    }

    /// Every editor open, in any window.
    pub fn editors(&self) -> impl Iterator<Item = (&Scope, &Editor<W>)> {
        self.amounts.iter()
    }

    /// The rules dialog, open in any window.
    pub fn rules(&self) -> Option<&RulesDialog<W>> {
        self.rules.as_ref()
    }

    /// Opens a row's editor in `window`, or finds the one it has open. A
    /// row open in another window stays there.
    pub fn open(
        &mut self,
        window: W,
        scope: &Scope,
        state: &SettingsState,
    ) -> Result<Ticket, Refusal> {
        if let Some(editor) = self.amounts.get(scope) {
            if editor
                .named
                .as_ref()
                .is_some_and(|row| row.proof.invalidated(state))
                || (editor.named.is_none() && editor.periods != draft::split_row(state, scope))
            {
                self.amounts.remove(scope);
                return Err(Refusal::Stale);
            }
            return if editor.window == window {
                Ok(editor.ticket)
            } else {
                Err(Refusal::Blocked(OPEN_ELSEWHERE.into()))
            };
        }
        let ticket = self.ticket();
        let periods = draft::split_row(state, scope);
        let (carried, entry, written, named) = if named_maps::marked_row(state, scope).is_some() {
            let proof = named_maps::open_row(state, scope, ticket).map_err(named_refusal)?;
            let changes = self.changes(state, scope).unwrap_or_default();
            (
                changes,
                Held::default(),
                None,
                Some(NamedRow {
                    proof,
                    snapshot: changes,
                }),
            )
        } else {
            let saved = draft::saved_limits(state, scope)
                .ok_or_else(|| Refusal::Blocked(BASE_UNREAD.into()))?;
            // A row whose periods are shared one by one keeps no record of
            // its own: each period's change in the draft is the person's.
            let (carried, written) = if periods {
                (Changes::default(), None)
            } else {
                (
                    self.carried(state, scope, saved),
                    self.written(state, scope).cloned(),
                )
            };
            (carried, Self::held(state, scope), written, None)
        };
        self.amounts.insert(
            scope.clone(),
            Editor {
                window,
                ticket,
                snapshot: Snapshot {
                    entry: entry.clone(),
                    written,
                },
                carried,
                wrote: entry,
                named,
                periods,
                unresolved: None,
            },
        );
        Ok(ticket)
    }

    /// The row of the editor `window` opened with `ticket`.
    fn pressed(&self, window: W, ticket: Ticket) -> Result<Scope, Refusal> {
        self.amounts
            .iter()
            .find(|(_, editor)| editor.window == window && editor.ticket == ticket)
            .map(|(scope, _)| scope.clone())
            .ok_or(Refusal::Stale)
    }

    /// Pass the window's current input for both fields, not their displayed
    /// labels. `None` means no input since opening; `Some("")` explicitly
    /// clears a limit. Keep a typed field in the pair while editing the other
    /// one. An invalid pair leaves the draft unchanged and blocks review.
    pub fn type_row(
        &mut self,
        window: W,
        ticket: Ticket,
        state: &mut SettingsState,
        typed: [Option<&str>; 2],
    ) -> Result<bool, Refusal> {
        let scope = self.pressed(window, ticket)?;
        if let Some(row) = &self.amounts[&scope].named {
            if row.proof.invalidated(state)
                || matches!(
                    row.proof.check(state, &scope, ticket),
                    Err(named_maps::Refusal::Stale
                        | named_maps::Refusal::ConflictingRestore
                        | named_maps::Refusal::UnrecordedEdit)
                )
            {
                self.amounts.remove(&scope);
                return Err(Refusal::Stale);
            }
            return self.type_named(state, &scope, ticket, typed);
        }
        if named_maps::marked_row(state, &scope).is_some()
            || self.amounts[&scope].periods != draft::split_row(state, &scope)
            || Self::held(state, &scope) != self.amounts[&scope].wrote
        {
            // Something else changed the row, or the schema now shares it
            // another way: the editor's snapshot and typing belong to a
            // draft that is gone.
            self.amounts.remove(&scope);
            return Err(Refusal::Stale);
        }
        let parsed = parse_row(typed);
        let outcome = match parsed {
            [Err(malformed), _] | [_, Err(malformed)] => Err(malformed),
            [Ok(day), Ok(month)] if self.amounts[&scope].periods => {
                Self::stage_periods(state, &scope, [day, month]).map_err(Unresolved::Unstaged)
            }
            [Ok(day), Ok(month)] => {
                let carried = self.amounts[&scope].carried;
                let wanted = Changes {
                    day: day.or(carried.day),
                    month: month.or(carried.month),
                };
                self.stage_row(state, &scope, wanted)
                    .map_err(Unresolved::Unstaged)
            }
        };
        let wrote = Self::held(state, &scope);
        let editor = self.amounts.get_mut(&scope).expect("the editor pressed");
        Ok(match outcome {
            Ok(changed) => {
                editor.wrote = wrote;
                editor.unresolved = None;
                changed
            }
            Err(unresolved) => {
                editor.unresolved = Some(unresolved);
                false
            }
        })
    }

    fn type_named(
        &mut self,
        state: &mut SettingsState,
        scope: &Scope,
        ticket: Ticket,
        typed: [Option<&str>; 2],
    ) -> Result<bool, Refusal> {
        let editor = self.amounts.get_mut(scope).expect("the editor pressed");
        let row = editor.named.as_mut().expect("a named budget row");
        let outcome = match parse_row(typed) {
            [Err(malformed), _] | [_, Err(malformed)] => Err(malformed),
            [Ok(day), Ok(month)] => {
                let wanted = row.proof.wanted(Changes { day, month });
                let keep = |typed: Option<Option<u64>>, wanted, snapshot| {
                    if typed.is_none() || typed == snapshot {
                        snapshot
                    } else {
                        wanted
                    }
                };
                let changes = Changes {
                    day: keep(day, wanted.day, row.snapshot.day),
                    month: keep(month, wanted.month, row.snapshot.month),
                };
                named_maps::stage_row(state, scope, ticket, &mut row.proof, changes)
                    .map_err(|why| Unresolved::Unstaged(why.words().into()))
            }
        };
        Ok(match outcome {
            Ok(changed) => {
                editor.unresolved = None;
                changed
            }
            Err(unresolved) => {
                editor.unresolved = Some(unresolved);
                false
            }
        })
    }

    /// Done or Return: closes the editor, keeping what it wrote, unless its
    /// input is unresolved, which keeps it open and says why.
    pub fn done(&mut self, window: W, ticket: Ticket) -> Result<(), Refusal> {
        let scope = self.pressed(window, ticket)?;
        if let Some(unresolved) = &self.amounts[&scope].unresolved {
            return Err(Refusal::Blocked(unresolved.words()));
        }
        self.amounts.remove(&scope);
        Ok(())
    }

    /// Escape, or the editor closing any other way: a valid entry stays, and
    /// an unresolved editor puts back the row as it found it, as long as the
    /// draft still holds what this editor last left there. Says whether the
    /// draft changed.
    pub fn close(
        &mut self,
        window: W,
        ticket: Ticket,
        state: &mut SettingsState,
    ) -> Result<bool, Refusal> {
        let scope = self.pressed(window, ticket)?;
        let editor = self.amounts.remove(&scope).expect("the editor pressed");
        self.resolve(state, &scope, editor)
    }

    fn resolve(
        &mut self,
        state: &mut SettingsState,
        scope: &Scope,
        editor: Editor<W>,
    ) -> Result<bool, Refusal> {
        if let Some(mut row) = editor.named {
            if row.proof.invalidated(state) {
                return Err(Refusal::Stale);
            }
            let check = row.proof.check(state, scope, editor.ticket);
            if check == Err(named_maps::Refusal::Unread) {
                return if editor.unresolved.is_some() {
                    named_maps::restore_unread_row(
                        state,
                        scope,
                        editor.ticket,
                        &row.proof,
                        row.snapshot,
                    )
                    .map_err(named_refusal)
                } else {
                    Ok(false)
                };
            }
            check.map_err(named_refusal)?;
            return if editor.unresolved.is_some() {
                named_maps::stage_row(state, scope, editor.ticket, &mut row.proof, row.snapshot)
                    .map_err(named_refusal)
            } else {
                Ok(false)
            };
        }
        let entry = Self::held(state, scope);
        if editor.unresolved.is_none() || entry != editor.wrote {
            return Ok(false);
        }
        let mut changed = false;
        for ((path, now), then) in Self::paths(scope)
            .iter()
            .zip(&entry)
            .zip(editor.snapshot.entry)
        {
            if *now != then {
                changed |= draft::put_back(state, path, then);
            }
        }
        match editor.snapshot.written {
            Some(written) => self.rows.insert(scope.clone(), written),
            None => self.rows.remove(scope),
        };
        Ok(changed)
    }

    /// A window closed, or may now only look: its editors close as Escape
    /// closes them and its rules and media dialogs close without staging.
    /// Says whether the draft changed.
    pub fn close_window(&mut self, window: W, state: &mut SettingsState) -> bool {
        let scopes: Vec<Scope> = self
            .amounts
            .iter()
            .filter(|(_, editor)| editor.window == window)
            .map(|(scope, _)| scope.clone())
            .collect();
        let mut changed = false;
        for scope in scopes {
            if let Some(editor) = self.amounts.remove(&scope) {
                changed |= self.resolve(state, &scope, editor).unwrap_or(false);
            }
        }
        if self
            .rules
            .as_ref()
            .is_some_and(|dialog| dialog.window == window)
        {
            self.rules = None;
        }
        if self
            .media
            .as_ref()
            .is_some_and(|dialog| dialog.window == window)
        {
            self.media = None;
        }
        changed
    }

    /// Why no window can start a review now, in words for the person: an
    /// unresolved editor's reason, or a rules or media dialog with choices
    /// not yet confirmed. Either dialog covers its own window's page, so its
    /// words are for the others.
    pub fn review_blocked(&self) -> Option<String> {
        if let Some(unresolved) = self
            .amounts
            .values()
            .find_map(|editor| editor.unresolved.as_ref())
        {
            return Some(unresolved.words());
        }
        let changed_dialog = self.rules.as_ref().is_some_and(RulesDialog::changed)
            || self.media.as_ref().is_some_and(MediaDialog::changed);
        changed_dialog.then(|| FINISH_ELSEWHERE.into())
    }

    /// Why `window` can't discard the whole draft now: another window holds
    /// input it hasn't finished, which a discard would lose unseen.
    pub fn discard_blocked(&self, window: W) -> Option<&'static str> {
        let amounts = self
            .amounts
            .values()
            .any(|editor| editor.window != window && editor.unresolved.is_some());
        let rules = self
            .rules
            .as_ref()
            .is_some_and(|dialog| dialog.window != window && dialog.changed())
            || self
                .media
                .as_ref()
                .is_some_and(|dialog| dialog.window != window && dialog.changed());
        (amounts || rules).then_some(FINISH_ELSEWHERE)
    }

    /// A review has taken the draft: every editor closes, keeping what it
    /// wrote, and so does a rules or media dialog with nothing changed. Their
    /// snapshots and queued actions go with them, so nothing later puts back
    /// a row over what was reviewed. Refused, changing nothing, while any
    /// input is unresolved.
    pub fn reserved(&mut self) -> bool {
        if self.review_blocked().is_some() {
            return false;
        }
        self.amounts.clear();
        self.rules = None;
        self.media = None;
        true
    }

    /// The whole draft was discarded: every editor and dialog closes and its
    /// queued actions do nothing, and no row's changes are remembered, so a
    /// draft made later never takes them back.
    pub fn discarded(&mut self) {
        self.rows.clear();
        self.amounts.clear();
        self.rules = None;
        self.media = None;
    }

    /// Forgets the changes of every row whose entry the draft no longer
    /// holds, after a save took them or anything else changed the draft.
    pub fn prune(&mut self, state: &SettingsState) {
        self.rows
            .retain(|scope, written| Self::entry(state, scope).as_ref() == Some(&written.entry));
        self.amounts.retain(|_, editor| {
            editor
                .named
                .as_ref()
                .is_none_or(|row| !row.proof.invalidated(state))
        });
    }

    /// Whether [`Self::prune`] would forget anything, so a caller can leave
    /// the record untouched when it wouldn't.
    pub fn outdated(&self, state: &SettingsState) -> bool {
        self.rows
            .iter()
            .any(|(scope, written)| Self::entry(state, scope).as_ref() != Some(&written.entry))
            || self.amounts.values().any(|editor| {
                editor
                    .named
                    .as_ref()
                    .is_some_and(|row| row.proof.invalidated(state))
            })
    }

    /// Opens the rules dialog in `window`, or finds the one it has open.
    /// `second_computer` says whether another computer shares the limits,
    /// without which the sync rule is left out.
    pub fn open_rules(
        &mut self,
        window: W,
        state: &SettingsState,
        second_computer: bool,
    ) -> Result<Ticket, Refusal> {
        if let Some(dialog) = &self.rules {
            return if dialog.window == window {
                Ok(dialog.ticket)
            } else {
                Err(Refusal::Blocked(OPEN_ELSEWHERE.into()))
            };
        }
        let rule = |path, choices| {
            let opened = draft::rule_word(state, path)?;
            Some(Rule {
                path,
                choices,
                editable: draft::rule_supported(state, path, choices),
                picked: opened.clone(),
                opened,
            })
        };
        let at_limit = rule(settings::AT_LIMIT, AT_LIMIT_CHOICES)
            .ok_or_else(|| Refusal::Blocked(BASE_UNREAD.into()))?;
        let when_unreachable = rule(settings::WHEN_UNREACHABLE, WHEN_UNREACHABLE_CHOICES)
            .filter(|rule| second_computer && rule.editable);
        let ticket = self.ticket();
        self.rules = Some(RulesDialog {
            window,
            ticket,
            at_limit,
            when_unreachable,
        });
        Ok(ticket)
    }

    fn dialog(&mut self, window: W, ticket: Ticket) -> Result<&mut RulesDialog<W>, Refusal> {
        self.rules
            .as_mut()
            .filter(|dialog| dialog.window == window && dialog.ticket == ticket)
            .ok_or(Refusal::Stale)
    }

    /// Picks one of a rule's two choices in the dialog. Nothing is staged
    /// until Done.
    pub fn pick(
        &mut self,
        window: W,
        ticket: Ticket,
        path: &str,
        choice: &str,
    ) -> Result<(), Refusal> {
        let dialog = self.dialog(window, ticket)?;
        let rule = std::iter::once(&mut dialog.at_limit)
            .chain(&mut dialog.when_unreachable)
            .find(|rule| rule.path == path)
            .filter(|rule| rule.editable && rule.choices.contains(&choice))
            .ok_or_else(|| Refusal::Blocked(NOT_ADDED.into()))?;
        rule.picked = Some(choice.into());
        Ok(())
    }

    /// Done: stages exactly the choices changed in the dialog, all or none,
    /// and closes it. A choice changed back to the saved one takes the
    /// draft's change out. Nothing changed is not an edit. A rule's draft
    /// changed since the dialog opened makes the dialog stale: it closes and
    /// stages nothing. If either changed rule no longer supports both choices,
    /// neither is staged and the dialog stays open. Done never saves.
    pub fn rules_done(
        &mut self,
        window: W,
        ticket: Ticket,
        state: &mut SettingsState,
    ) -> Result<bool, Refusal> {
        let dialog = self.dialog(window, ticket)?.clone();
        if dialog
            .rules()
            .any(|rule| draft::rule_word(state, rule.path).as_ref() != Some(&rule.opened))
        {
            self.rules = None;
            return Err(Refusal::Stale);
        }
        if dialog
            .rules()
            .any(|rule| rule.changed() && !draft::rule_supported(state, rule.path, rule.choices))
        {
            return Err(Refusal::Blocked(NOT_ADDED.into()));
        }
        let mut edits = Vec::new();
        for rule in dialog.rules().filter(|rule| rule.changed()) {
            let Some(choice) = &rule.picked else {
                continue;
            };
            let saved = draft::saved_word(state, rule.path).flatten();
            let action = (saved.as_ref() != Some(choice))
                .then(|| EditAction::Set(Value::from(choice.as_str())));
            edits.push((rule.path.to_owned(), action));
        }
        if edits.is_empty() {
            self.rules = None;
            return Ok(false);
        }
        let changed = draft::stage_all(state, &edits).map_err(Refusal::Blocked)?;
        self.rules = None;
        Ok(changed)
    }

    /// Cancel, Escape or closing the dialog: its choices go, the draft is
    /// left as it was.
    pub fn cancel_rules(&mut self, window: W, ticket: Ticket) -> Result<(), Refusal> {
        self.dialog(window, ticket)?;
        self.rules = None;
        Ok(())
    }
}

fn parse_row(typed: [Option<&str>; 2]) -> [Result<Option<Option<u64>>, Unresolved>; 2] {
    [Span::Day, Span::Month].map(|span| {
        typed[usize::from(span == Span::Month)]
            .map(money::parse)
            .transpose()
            .map_err(|why| Unresolved::Malformed { span, why })
    })
}

fn named_refusal(why: named_maps::Refusal) -> Refusal {
    match why {
        named_maps::Refusal::Stale
        | named_maps::Refusal::ConflictingRestore
        | named_maps::Refusal::UnrecordedEdit => Refusal::Stale,
        _ => Refusal::Blocked(why.words().into()),
    }
}
