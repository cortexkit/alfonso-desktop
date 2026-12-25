//! One shared spending-limit edit. The regular Spending draft and its local
//! settings plan never hold these edits.

use subc_client_rs::{AppConfirmAction, AppConfirmTargets};

use subc_control::config::FLEET_LAYER;

use crate::{
    panes::settings::shared::{PairReply, ReviewDraft, admit_with_pair},
    wire::settings::{Edit, EditAction, Schema, ShowPair},
};

use super::{Scope, Span, draft, money, settings};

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
        Some(super::counted(spent, Some(limit), reached))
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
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
}

impl StagedEdit {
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
        Change::Set(cents) => format!(
            "Set the shared {period} limit for {scope} to {}",
            money::dollars(cents)
        ),
        Change::Remove => format!("Remove the shared {period} limit for {scope}"),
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
