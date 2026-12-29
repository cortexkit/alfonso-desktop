//! One shared spending-limit edit. The regular Spending draft and its local
//! settings plan never hold these edits.

use subc_client_rs::{AppConfirmAction, AppConfirmTargets};

use subc_control::config::FLEET_LAYER;

use crate::{
    panes::settings::shared::{PairReply, ReviewDraft, admit_with_pair},
    wire::settings::{Edit, EditAction, Schema, ShowPair},
};

use super::named_maps::Category;
use super::review::{Field, NO_LIMIT, USE_DEFAULT, choice_title, named::words};
use super::{Named, Scope, Span, day_start, draft, money, settings};
use serde_json::Value;

const PERIODS: [Span; 2] = [Span::Day, Span::Month];

/// A checked period, in cents. None denotes a proven absence, not a failed
/// or missing read. A local override can equal the shared amount.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Amounts {
    pub shared: Option<u64>,
    pub local_override: Option<u64>,
}

impl Amounts {
    pub fn effective(self) -> Option<u64> {
        self.local_override.or(self.shared)
    }

    /// Spending counts across computers. A refusal, however, belongs to
    /// the limit in force on this computer, not to the shared limit it
    /// overrides. Even equal amounts can come from different settings.
    pub fn comparison(self, reported: &super::Cell) -> Option<super::Cell> {
        let limit = self.shared?;
        let super::Spent::Cents(spent) = reported.spent else {
            return None;
        };
        let reached =
            reported.reached && self.local_override.is_none() && reported.limit == Some(limit);
        Some(super::Cell {
            paid_extras: reported.paid_extras,
            ..super::counted(spent, Some(limit), reached)
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReadError {
    /// An unmarked row keeps its ordinary local editor.
    LocalOnly,
    Unread,
    /// The row is not safe to edit as shared; this is not a local fallback.
    Refused,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Input<'a> {
    Unchanged,
    /// The money field's text. A blank can remove a proven shared amount.
    Typed(&'a str),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InputError {
    Amount { span: Span, why: money::NotAmount },
    TwoPeriods,
    Refused,
}

impl InputError {
    pub fn words(self) -> String {
        match self {
            Self::Amount { why, .. } => super::not_amount(why),
            Self::TwoPeriods => "Change one shared limit at a time.".into(),
            Self::Refused => draft::NOT_ADDED.into(),
        }
    }
}

/// The new shared setting, not a prediction about the effective amount after
/// removal (which could depend on defaults not supplied by the read).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    Set(u64),
    Remove,
}

/// A row whose two current amounts and their sources were checked against
/// the same user-level pair and schema. The caller supplies only current reads.
pub struct Row<'a> {
    scope: Scope,
    schema: &'a Schema,
    pair: &'a ShowPair,
    amounts: [Amounts; 2],
}

impl<'a> Row<'a> {
    pub fn read(
        scope: &Scope,
        schema: Option<&'a Schema>,
        pair: Option<&'a ShowPair>,
    ) -> Result<Self, ReadError> {
        let schema = schema.ok_or(ReadError::Unread)?;
        match draft::shared_periods(schema, scope) {
            Ok(true) => (),
            Ok(false) => return Err(ReadError::LocalOnly),
            Err(_) => return Err(ReadError::Refused),
        }
        let pair = pair.ok_or(ReadError::Unread)?;
        let [day, month] = PERIODS.map(|span| -> Result<_, ReadError> {
            // Both leaves are optional. A remove checks coverage without
            // inventing a value or depending on what the person will type.
            let edit = limit_edit(scope, span, Change::Remove);
            let period =
                checked_period(scope, span, schema, pair, &edit).ok_or(ReadError::Refused)?;
            Ok(Amounts {
                shared: period.shared.and_then(money::cents_of_usd),
                local_override: period.local.and_then(money::cents_of_usd),
            })
        });
        Ok(Self {
            scope: scope.clone(),
            schema,
            pair,
            amounts: [day?, month?],
        })
    }

    pub fn amounts(&self, span: Span) -> Amounts {
        self.amounts[index(span)]
    }

    /// Stage only if exactly one period changes. The other input may be left
    /// alone or may spell its existing limit differently at the same precision.
    pub fn stage(
        &self,
        revision: u64,
        day: Input<'_>,
        month: Input<'_>,
    ) -> Result<Option<StagedEdit>, InputError> {
        let [day, month] = [(day, Span::Day), (month, Span::Month)].map(
            |(input, span)| -> Result<_, InputError> {
                let Input::Typed(text) = input else {
                    return Ok(None);
                };
                let amount = money::parse(text).map_err(|why| InputError::Amount { span, why })?;
                Ok(self.change(span, amount.map_or(Change::Remove, Change::Set)))
            },
        );
        let (span, change) = match (day?, month?) {
            (Some(change), None) => (Span::Day, change),
            (None, Some(change)) => (Span::Month, change),
            (None, None) => return Ok(None),
            (Some(_), Some(_)) => return Err(InputError::TwoPeriods),
        };
        self.stage_change(revision, span, change).map(Some)
    }

    fn change(&self, span: Span, wanted: Change) -> Option<Change> {
        let next = match wanted {
            Change::Set(cents) => Some(cents),
            Change::Remove => None,
        };
        (self.amounts(span).shared != next).then_some(wanted)
    }

    fn stage_change(
        &self,
        revision: u64,
        span: Span,
        change: Change,
    ) -> Result<StagedEdit, InputError> {
        let edit = limit_edit(&self.scope, span, change);
        admit_with_pair(self.schema, &edit, self.pair).ok_or(InputError::Refused)?;
        Ok(StagedEdit {
            scope: self.scope.clone(),
            span,
            change,
            revision,
            edit,
            schema: self.schema.clone(),
            reference: self.pair.clone(),
            amounts: self.amounts,
            day_start: None,
        })
    }
}

/// A separate draft for one marked leaf and the pair the person edited. It
/// owns the reference so refreshing the displayed row never rebases the edit.
#[derive(Clone)]
pub struct StagedEdit {
    scope: Scope,
    span: Span,
    change: Change,
    revision: u64,
    edit: Edit,
    schema: Schema,
    reference: ShowPair,
    amounts: [Amounts; 2],
    /// The zone whose midnight starts the day on every computer, saved with
    /// the limit by the same press.
    day_start: Option<Edit>,
}

impl StagedEdit {
    /// The same change, which also has the day start at midnight in `zone` on
    /// every computer, where they share no zone yet. `zone` is the one the
    /// Spending Tracker of this computer counts in; without one, and for a
    /// limit being removed, the change stays as it is.
    pub fn starting_day_in(mut self, zone: Option<&str>) -> Self {
        self.day_start = self.zone_edit(zone);
        self
    }

    /// The unsaved change count includes a time zone only if the review would set it.
    pub fn changes_with(&self, zone: Option<&str>) -> usize {
        1 + usize::from(self.zone_edit(zone).is_some())
    }

    fn zone_edit(&self, zone: Option<&str>) -> Option<Edit> {
        zone.filter(|_| matches!(self.change, Change::Set(_)))
            .and_then(|zone| day_start::first(zone, &self.schema, &self.reference))
    }

    /// The zone that this change also sets for all computers.
    pub fn day_start(&self) -> Option<&str> {
        match &self.day_start.as_ref()?.action {
            EditAction::Set(zone) => zone.as_str(),
            EditAction::Remove => None,
        }
    }

    pub fn scope(&self) -> &Scope {
        &self.scope
    }

    pub fn span(&self) -> Span {
        self.span
    }

    pub fn change(&self) -> Change {
        self.change
    }

    pub fn amounts(&self, span: Span) -> Amounts {
        self.amounts[index(span)]
    }

    pub fn review_draft(&self) -> ReviewDraft<'_> {
        ReviewDraft {
            revision: self.revision,
            edit: &self.edit,
            also: self.day_start.as_ref(),
            schema: &self.schema,
            reference: &self.reference,
        }
    }

    /// Filter every answer to a review's settings read, including the read
    /// required before a retry. Pass the result to `pair_finished` with the
    /// original request ticket, even when it is None, so the review can finish
    /// a failed read instead of waiting for an answer that will never arrive.
    pub fn checked_reply<'a>(&self, reply: Option<PairReply<'a>>) -> Option<PairReply<'a>> {
        let reply = reply?;
        checked_period(&self.scope, self.span, reply.schema, reply.pair, &self.edit)?;
        if let Some(zone) = &self.day_start {
            admit_with_pair(reply.schema, zone, reply.pair)?;
        }
        Some(reply)
    }

    /// When the person asks to compare again, use the same intent and revision
    /// against a freshly checked row. None means it already matches, not that
    /// it was sent.
    pub fn recompare(&self, current: &Row<'_>) -> Result<Option<Self>, InputError> {
        if self.scope != current.scope {
            return Err(InputError::Refused);
        }
        current
            .change(self.span, self.change)
            .map(|change| current.stage_change(self.revision, self.span, change))
            .transpose()
    }
}

fn checked_period<'a>(
    scope: &Scope,
    span: Span,
    schema: &Schema,
    pair: &'a ShowPair,
    edit: &Edit,
) -> Option<draft::Period<'a>> {
    // `period` requires both leaves to remain marked. The publisher admits
    // one leaf at a time, so that row-wide check cannot be left to it.
    let period = draft::period(pair, schema, scope, span).ok()?;
    admit_with_pair(schema, edit, pair)?;
    Some(period)
}

fn limit_edit(scope: &Scope, span: Span, change: Change) -> Edit {
    Edit {
        module_id: settings::MODULE.into(),
        layer: FLEET_LAYER.into(),
        path: draft::period_path(scope, span),
        project_id: None,
        workspace_id: None,
        action: match change {
            Change::Set(cents) => EditAction::Set(money::usd(cents)),
            Change::Remove => EditAction::Remove,
        },
    }
}

fn index(span: Span) -> usize {
    usize::from(span == Span::Month)
}

/// Use the checked edit, not the field's raw text or the local override, so
/// the prompt describes the exact shared amount on every platform.
pub fn shared_limit_summary(edit: &StagedEdit) -> String {
    let period = match edit.span() {
        Span::Day => "daily",
        Span::Month => "monthly",
    };
    let scope = match edit.scope() {
        Scope::Overall => "all paid usage",
        Scope::EveryAlfonso => "each Fonso by default",
        _ => unreachable!("only overall and default Fonso limits can stage a shared edit"),
    };
    match edit.change() {
        Change::Set(cents) => {
            let day = edit
                .day_start()
                .map(|zone| format!(", with the day starting at midnight in {zone}"));
            format!(
                "Set the shared {period} limit for {scope} to {}{}",
                money::dollars(cents),
                day.unwrap_or_default()
            )
        }
        Change::Remove => format!("Remove the shared {period} limit for {scope}"),
    }
}

/// What one review for all computers changes.
#[derive(Clone)]
pub enum SharedEdit {
    /// One limit, with the zone it brings where they share none yet.
    Limit(Box<StagedEdit>),
    /// The zone whose midnight starts the day.
    DayStart(Box<day_start::ZoneEdit>),
}

impl SharedEdit {
    pub fn limit(&self) -> Option<&StagedEdit> {
        match self {
            Self::Limit(limit) => Some(limit),
            Self::DayStart(_) => None,
        }
    }

    pub fn review_draft(&self) -> ReviewDraft<'_> {
        match self {
            Self::Limit(limit) => limit.review_draft(),
            Self::DayStart(zone) => zone.review_draft(),
        }
    }

    /// See [`StagedEdit::checked_reply`].
    pub fn checked_reply<'a>(&self, reply: Option<PairReply<'a>>) -> Option<PairReply<'a>> {
        match self {
            Self::Limit(limit) => limit.checked_reply(reply),
            Self::DayStart(zone) => zone.checked_reply(reply),
        }
    }

    /// The same change over the settings as they are now; none inside when
    /// they hold it already. `zone` is the one this computer counts in, which
    /// a first limit brings.
    pub fn recompare(
        &self,
        schema: &Schema,
        pair: &ShowPair,
        zone: Option<&str>,
    ) -> Result<Option<Self>, InputError> {
        Ok(match self {
            Self::Limit(limit) => {
                let row = Row::read(limit.scope(), Some(schema), Some(pair))
                    .map_err(|_| InputError::Refused)?;
                let again = limit.recompare(&row)?;
                again.map(|limit| Self::Limit(Box::new(limit.starting_day_in(zone))))
            }
            Self::DayStart(picked) => picked
                .recompare(schema, pair)?
                .map(|zone| Self::DayStart(Box::new(zone))),
        })
    }

    /// What the system asks the person to confirm.
    pub fn approval(&self) -> AppConfirmAction {
        match self {
            Self::Limit(limit) => approve_shared_limit(limit),
            Self::DayStart(zone) => zone.approval(),
        }
    }
}

/// The Linux prompt for a shared spending limit is not a paired approval
/// for a computer with a particular name.
pub fn approve_shared_limit(edit: &StagedEdit) -> AppConfirmAction {
    AppConfirmAction::ApproveGrant {
        targets: AppConfirmTargets::EveryComputer,
        summary: shared_limit_summary(edit),
    }
}

/// Whose spending a limit for all computers is about, as its review says it.
pub fn scope_words(scope: &Scope) -> &'static str {
    match scope {
        Scope::Overall => "All paid usage",
        _ => "Each Fonso by default",
    }
}

/// The budget that the shared setting at `pointer` holds, by the name Budgets
/// gives it, and `value` in lines; none for any other setting, and for a
/// value Budgets can't read. `named` gives the names of a category's things.
pub fn signed_budget(
    pointer: &str,
    value: &Value,
    named: &dyn Fn(Category) -> Vec<Named>,
) -> Option<(String, Vec<String>)> {
    let amount = |span: Span, value: &Value| {
        let noun = words::period_noun(span);
        format!("{} a {noun}", words::dollars(value, true))
    };
    let amounts = |object: &serde_json::Map<String, Value>| -> Option<Vec<String>> {
        let known = [(Span::Day, settings::DAY), (Span::Month, settings::MONTH)];
        let whole = object
            .iter()
            .all(|(name, value)| known.iter().any(|(_, one)| one == name) && value.is_number());
        let set = known
            .into_iter()
            .filter_map(|(span, name)| Some(amount(span, object.get(name)?)));
        whole.then(|| set.collect())
    };
    let field = |field: Field| field.label().to_owned();
    match pointer {
        settings::AT_LIMIT => {
            let choice = choice_title(value.as_str()?)?;
            return Some((field(Field::AtLimit), vec![choice.into()]));
        }
        settings::WHEN_UNREACHABLE => {
            let choice = choice_title(value.as_str()?)?;
            return Some((field(Field::WhenUnreachable), vec![choice.into()]));
        }
        settings::TIME_ZONE => {
            let zone = value.as_str().filter(|zone| day_start::is_name(zone))?;
            return Some((day_start::TITLE.into(), vec![zone.into()]));
        }
        _ => {}
    }
    if let Some((scope, span)) = draft::period_of(pointer) {
        let label = format!(
            "{} \u{b7} {}",
            scope_words(&scope),
            Field::Period(span).label()
        );
        return value
            .is_number()
            .then(|| (label, vec![words::dollars(value, false)]));
    }
    if let Some(scope) = PERIOD_SCOPES
        .into_iter()
        .find(|scope| settings::object(scope) == pointer)
    {
        let set = amounts(value.as_object()?)?;
        let line = if set.is_empty() {
            NO_LIMIT.to_owned()
        } else {
            set.join(", ")
        };
        return Some((scope_words(&scope).into(), vec![line]));
    }
    let category = Category::at(pointer)?;
    let entries = value.as_object()?;
    let labels = words::Labels::new(
        category,
        &named(category),
        entries.keys().map(String::as_str),
    );
    let none = match category {
        Category::Alfonso => USE_DEFAULT,
        Category::Project | Category::SignIn => NO_LIMIT,
    };
    let mut lines = entries
        .iter()
        .map(|(id, limits)| {
            let set = amounts(limits.as_object()?)?;
            let said = if set.is_empty() {
                none.to_owned()
            } else {
                set.join(", ")
            };
            Some(format!("{}: {said}", labels.name(id)))
        })
        .collect::<Option<Vec<_>>>()?;
    if lines.is_empty() {
        lines.push(NO_LIMIT.into());
    }
    Some((words::nouns(category).section.into(), lines))
}

/// The rows whose two limits can be one shared setting.
const PERIOD_SCOPES: [Scope; 2] = [Scope::Overall, Scope::EveryAlfonso];
