use std::collections::HashMap;

use serde::Deserialize as _;

use super::{Effect, Generation, Input, Reply, State, WriteBody, WriteId, WriteKind};
use crate::gate::{Operation, Press};
use crate::hold::{Holds, Tick};
use crate::sign_ins::plans::LET_VAULT_FIND_PLAN;
use crate::sign_ins::rows::{
    RowAction, can_set_plan, clear_label, is_antigravity, row_buttons, worded_reason,
};
use crate::sign_ins::{PageLink, this_computer_only, words};
use crate::wire::connectors::{
    self, Action, Condition, ConditionReason, Connector, GrantSelector, Kind, RefusalCode,
    RemoveError, ReplyError, State as RowState,
};
use crate::wire::login::server::{self, Stored};
use crate::wire::out_of_reach;
use crate::wire::sync::{Candidate, Item, Synced};

/// The row facts a control was shown for. Names, notes and the plan's label
/// can change without turning it into a different confirmation target.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RowKey {
    generation: Generation,
    id: String,
    incarnation: String,
    kind: Kind,
    state: RowState,
    condition: Option<Condition>,
    /// Whether the vault groups the row as an Antigravity sign-in, which
    /// decides how its condition is worded and offered.
    antigravity: bool,
    home: Option<String>,
    provider: Option<String>,
    /// The exact server address an MCP sign-in is for, if the row has one.
    /// A row whose address changed is another target.
    resource: Option<String>,
    /// For a generic MCP server's record, which is only ever signed in to
    /// again with its own address, whether that record can be used
    /// ([`server::stored`]); None for every other row.
    server: Option<bool>,
    /// The vault catalog's provider, which replacing a synced key names.
    catalog: Option<String>,
    /// A synced name's values as listed: a change carries exactly this
    /// set, so a value added or edited since makes the row another target.
    set: Option<Vec<Item>>,
    /// The vault lists the row as synced, with values or without.
    synced: bool,
    /// The row is kept on this computer alone.
    this_computer_only: bool,
    /// The values of a name whose computers disagree, as listed.
    conflict: Option<Vec<Item>>,
}

impl RowKey {
    pub fn id(&self) -> &str {
        &self.id
    }

    /// For a generic MCP server's row, the address signing in again names:
    /// None inside when the row can't be signed in to again. None for every
    /// other row, which signs in again by its id alone.
    pub(super) fn server(&self) -> Option<Option<&str>> {
        self.server
            .map(|usable| self.resource.as_deref().filter(|_| usable))
    }

    /// The set of values a change to this row carries, for a synced name.
    pub(super) fn set(&self) -> Option<&[Item]> {
        self.set.as_deref()
    }

    /// The vault catalog's provider of this row, if the vault sent one.
    pub(super) fn catalog(&self) -> Option<&str> {
        self.catalog.as_deref()
    }

    /// Whether `other` is the same saved sign-in or key on the same link,
    /// whatever its status and condition say by now.
    pub(super) fn names_same_sign_in(&self, other: &Self) -> bool {
        *self
            == Self {
                state: self.state,
                condition: self.condition.clone(),
                ..other.clone()
            }
    }

    fn new(generation: Generation, row: &Connector) -> Self {
        Self {
            generation,
            id: row.id.clone(),
            incarnation: row.incarnation.clone(),
            kind: row.kind,
            state: row.status.state,
            condition: row.condition.clone(),
            antigravity: is_antigravity(row),
            home: row.home_computer.clone(),
            provider: row.fusiform_provider_id.clone(),
            resource: row.resource.clone(),
            server: match server::stored(row) {
                Stored::Ordinary => None,
                Stored::Server { .. } => Some(true),
                Stored::Unusable => Some(false),
            },
            catalog: row.provider.clone(),
            set: row.sync.as_ref().and_then(Synced::set),
            synced: row.sync.is_some(),
            this_computer_only: row.this_computer_only,
            conflict: row
                .sync_conflict
                .as_ref()
                .map(|conflict| conflict.candidates.iter().map(Candidate::item).collect()),
        }
    }
}

/// Resolved vault access, including its provenance and exact revoke selector.
/// A row merely referring to an id does not by itself establish either fact.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GrantOrigin<'a> {
    HandGiven(GrantSelector<'a>),
    Declared,
    Settings,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Grant<'a> {
    pub id: &'a str,
    pub label: &'a str,
    pub origin: GrantOrigin<'a>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct TakeAway {
    id: String,
    principal_kind: String,
    principal_id: String,
    selector_kind: String,
    selector: String,
    operation: String,
}

impl TakeAway {
    fn from_grant(grant: &Grant<'_>) -> Option<Self> {
        let GrantOrigin::HandGiven(selector) = grant.origin else {
            return None;
        };
        Some(Self {
            id: grant.id.into(),
            principal_kind: selector.principal_kind.into(),
            principal_id: selector.principal_id.into(),
            selector_kind: selector.selector_kind.into(),
            selector: selector.selector.into(),
            operation: selector.operation.into(),
        })
    }

    fn selector(&self) -> GrantSelector<'_> {
        GrantSelector {
            principal_kind: &self.principal_kind,
            principal_id: &self.principal_id,
            selector_kind: &self.selector_kind,
            selector: &self.selector,
            operation: &self.operation,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowWrite {
    ClearCondition,
    Reactivate,
    SignOut,
    Remove,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Change {
    Row(RowWrite),
    TakeAway(TakeAway),
    SetPlan(Option<String>),
    /// Keep the key on this computer alone (`true`), or let it sync again.
    ThisComputerOnly(bool),
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Target {
    row: RowKey,
    change: Change,
}

impl Target {
    fn wire(&self) -> Action<'_> {
        let id = self.row.id();
        match &self.change {
            Change::Row(RowWrite::ClearCondition) => Action::ClearCondition { credential_id: id },
            Change::Row(RowWrite::Reactivate) => Action::Reactivate { id },
            Change::Row(RowWrite::SignOut) => Action::Logout { id },
            Change::Row(RowWrite::Remove) => Action::Remove {
                id,
                items: self.row.set(),
            },
            Change::TakeAway(grant) => Action::RevokeGrant(grant.selector()),
            Change::SetPlan(tier) => Action::SetPlan {
                credential_id: id,
                plan_tier: tier.as_deref(),
                items: self.row.set(),
            },
            Change::ThisComputerOnly(keep) => Action::SetThisComputerOnly {
                credential_id: id,
                this_computer_only: *keep,
                items: self.row.set(),
            },
        }
    }

    fn operation(&self) -> Operation {
        let (kind, target, choice) = match &self.change {
            Change::Row(RowWrite::ClearCondition) => {
                // The clear control's own words, as the row showed them for
                // the facts this key holds.
                let reason = self
                    .row
                    .condition
                    .as_ref()
                    .map_or(ConditionReason::Unknown, |condition| {
                        worded_reason(condition.reason, self.row.antigravity)
                    });
                ("admin.clear_condition", self.row.id(), clear_label(reason))
            }
            Change::Row(RowWrite::Reactivate) => {
                ("admin.reactivate", self.row.id(), "Turn back on")
            }
            Change::Row(RowWrite::SignOut) => ("admin.logout", self.row.id(), "Sign out"),
            Change::Row(RowWrite::Remove) => ("admin.remove", self.row.id(), "Remove"),
            Change::TakeAway(grant) => ("admin.grant_revoke_v2", grant.id.as_str(), "Take away"),
            Change::SetPlan(tier) => (
                "admin.set_plan",
                self.row.id(),
                tier.as_deref().unwrap_or(LET_VAULT_FIND_PLAN),
            ),
            Change::ThisComputerOnly(keep) => (
                this_computer_only::KEY_OP,
                self.row.id(),
                this_computer_only::pressed_words(
                    if *keep {
                        this_computer_only::Change::Keep
                    } else {
                        this_computer_only::Change::Share
                    },
                    self.row.synced,
                ),
            ),
        };
        Operation {
            kind,
            target: target.into(),
            choice: choice.into(),
        }
    }
}

#[derive(Default)]
pub(super) struct Actions {
    armed: Option<Target>,
    holds: Holds,
    held: Option<Target>,
    timer: Option<u64>,
    picker: Option<Picker>,
    pub(super) pending: HashMap<WriteId, PendingWrite>,
    grants: HashMap<String, TakeAway>,
}

impl Actions {
    pub(super) fn is_passive(&self) -> bool {
        self.armed.is_none()
            && self.held.is_none()
            && self.timer.is_none()
            && self.picker.is_none()
            && self.pending.is_empty()
    }

    /// Whether a change of the row `id` is on its way that the vault may
    /// ask the person about.
    pub(super) fn waits_for_person(&self, id: &str) -> bool {
        self.pending
            .values()
            .any(|write| write.row.id() == id && (write.removing || write.marking))
    }
}

pub(super) struct PendingWrite {
    row: RowKey,
    removing: bool,
    /// It sets or clears the mark that keeps the key on this computer alone.
    marking: bool,
}

struct Picker {
    row: RowKey,
    plan_source: Option<String>,
}

impl State {
    pub fn row_key(&self, id: &str) -> Option<RowKey> {
        self.row(id).map(|row| RowKey::new(self.generation, row))
    }

    pub(super) fn live_row(&self, key: &RowKey) -> Option<&Connector> {
        self.rows_writable().then_some(())?;
        self.matching_row(key)
    }

    fn matching_row(&self, key: &RowKey) -> Option<&Connector> {
        let row = self.row(key.id())?;
        (*key == RowKey::new(self.generation, row)).then_some(row)
    }

    pub fn set_grants(&mut self, grants: &[Grant<'_>]) {
        self.actions.grants = grants
            .iter()
            .filter_map(TakeAway::from_grant)
            .map(|grant| (grant.id.clone(), grant))
            .collect();
        self.recheck_confirmations();
    }

    pub fn row_grants<'a>(&self, id: &str, grants: &'a [Grant<'a>]) -> Vec<&'a Grant<'a>> {
        let Some(row) = self.row(id).filter(|row| {
            row.home_computer.is_none()
                && row.kind != Kind::Unknown
                && row.status.state != RowState::Damaged
        }) else {
            return Vec::new();
        };
        row.permissions
            .iter()
            .filter_map(|id| {
                grants.iter().find(|grant| {
                    grant.id == id && matches!(grant.origin, GrantOrigin::HandGiven(_))
                })
            })
            .collect()
    }

    pub fn press_row(&mut self, key: &RowKey, write: RowWrite, input: Input<'_>) -> Option<Effect> {
        let target = Target {
            row: key.clone(),
            change: Change::Row(write),
        };
        if !self.valid(&target) {
            if self.actions.armed.as_ref() == Some(&target) {
                self.actions.armed = None;
            }
            return None;
        }
        match write {
            RowWrite::Remove => self.press_hold_target(target, input),
            RowWrite::SignOut => self.arm_or_send(target, input),
            RowWrite::ClearCondition | RowWrite::Reactivate => self.send(target, input),
        }
    }

    /// A press that keeps the open row `key` on this computer alone
    /// (`keep`), or lets it sync again: on a synced key, the press on the
    /// question's Keep only here; otherwise the row's own button. It sends
    /// the change once, while keys and secrets sync (`sync_on`), while the
    /// list still shows the row as it was drawn, while no other change to
    /// the row waits for its answer, and once the gate allows the press.
    pub fn press_this_computer_only(
        &mut self,
        key: &RowKey,
        keep: bool,
        sync_on: bool,
        input: Input<'_>,
    ) -> Option<Effect> {
        if !sync_on {
            return None;
        }
        self.send(
            Target {
                row: key.clone(),
                change: Change::ThisComputerOnly(keep),
            },
            input,
        )
    }

    pub fn press_condition_page(
        &self,
        key: &RowKey,
        link: &PageLink,
        input: Input<'_>,
    ) -> Option<Effect> {
        let row = self.live_row(key)?;
        let approved = row_buttons(row, false, None)
            .into_iter()
            .any(|button| button.action == RowAction::OpenPage(link.clone()));
        (approved && input.gate.check_press(input.press, input.now).is_ok())
            .then(|| Effect::OpenPage(link.clone()))
    }

    pub fn press_take_away(
        &mut self,
        row: &RowKey,
        grant: &str,
        input: Input<'_>,
    ) -> Option<Effect> {
        let grant = self.actions.grants.get(grant)?.clone();
        let target = Target {
            row: row.clone(),
            change: Change::TakeAway(grant),
        };
        self.valid(&target).then_some(())?;
        self.press_hold_target(target, input)
    }

    fn arm_or_send(&mut self, target: Target, input: Input<'_>) -> Option<Effect> {
        input.gate.check_press(input.press, input.now).ok()?;
        // The computer asked the person about exactly this, which stands in
        // for the first of the two presses.
        let confirmed =
            input.press == Press::Assistive && input.gate.confirms(&target.operation(), input.now);
        if confirmed || self.actions.armed.as_ref() == Some(&target) {
            self.actions.armed = None;
            self.send(target, input)
        } else {
            self.actions.armed = Some(target);
            None
        }
    }

    fn press_hold_target(&mut self, target: Target, input: Input<'_>) -> Option<Effect> {
        if input.press == Press::Assistive {
            return self.arm_or_send(target, input);
        }
        let operation = target.operation();
        let key = operation.target.clone();
        self.actions.timer = Some(self.actions.holds.start(
            &key,
            operation,
            input.press,
            crate::hold::DURATION,
            input.gate,
            input.now,
        )?);
        self.actions.armed = None;
        self.actions.held = Some(target);
        None
    }

    pub fn hold_timer(&self) -> Option<u64> {
        self.actions.timer
    }

    pub fn hold_progress(&self) -> Option<f32> {
        self.actions
            .holds
            .progress(&self.actions.held.as_ref()?.operation().target)
    }

    pub fn hold_tick(
        &mut self,
        timer: u64,
        gate: &mut crate::gate::Gate,
        now: std::time::Instant,
    ) -> Option<Effect> {
        let Tick::Finished(finished) = self.actions.holds.tick(timer) else {
            return None;
        };
        let target = self.actions.held.take()?;
        self.actions.timer = None;
        if self.valid(&target) && finished.finish(gate, now) {
            Some(self.operator_write(target))
        } else {
            None
        }
    }

    pub fn release_hold(&mut self) {
        self.actions.holds.let_go();
        self.actions.held = None;
        self.actions.timer = None;
    }

    pub fn armed(&self) -> Option<(&str, Operation)> {
        self.actions
            .armed
            .as_ref()
            .map(|target| (target.row.id(), target.operation()))
    }

    pub fn focus_left_row(&mut self, id: &str) {
        if self
            .actions
            .armed
            .as_ref()
            .is_some_and(|target| target.row.id() == id)
        {
            self.actions.armed = None;
        }
        if self
            .actions
            .held
            .as_ref()
            .is_some_and(|target| target.row.id() == id)
        {
            self.release_hold();
        }
    }

    pub fn open_plan_picker(&mut self, key: &RowKey) -> bool {
        let Some(row) = self
            .live_row(key)
            .filter(|row| self.opened_row() == Some(key.id()) && can_set_plan(row))
        else {
            return false;
        };
        self.actions.picker = Some(Picker {
            row: key.clone(),
            plan_source: row.plan.as_ref().map(|plan| plan.source.clone()),
        });
        true
    }

    pub fn plan_picker_row(&self) -> Option<&str> {
        self.actions.picker.as_ref().map(|picker| picker.row.id())
    }

    pub(super) fn close_plan_picker(&mut self) {
        self.actions.picker = None;
    }

    pub fn pick_plan(
        &mut self,
        key: &RowKey,
        tier: Option<&str>,
        input: Input<'_>,
    ) -> Option<Effect> {
        let picker = self.actions.picker.take()?;
        if picker.row != *key || !self.valid_picker(&picker) {
            return None;
        }
        self.send(
            Target {
                row: key.clone(),
                change: Change::SetPlan(tier.map(str::to_owned)),
            },
            input,
        )
    }

    fn valid_picker(&self, picker: &Picker) -> bool {
        self.matching_row(&picker.row).is_some_and(|row| {
            can_set_plan(row)
                && row.plan.as_ref().map(|plan| &plan.source) == picker.plan_source.as_ref()
        })
    }

    /// Forgets what a first press or a hold had readied, so no other press
    /// carries it out.
    pub fn drop_confirmations(&mut self) {
        self.actions.armed = None;
        self.actions.picker = None;
        self.release_hold();
    }

    pub(super) fn recheck_confirmations(&mut self) {
        if self
            .actions
            .armed
            .as_ref()
            .is_some_and(|target| !self.same_action(target))
        {
            self.actions.armed = None;
        }
        if self
            .actions
            .held
            .as_ref()
            .is_some_and(|target| !self.same_action(target))
        {
            self.release_hold();
        }
        if self
            .actions
            .picker
            .as_ref()
            .is_some_and(|picker| !self.valid_picker(picker))
        {
            self.actions.picker = None;
        }
    }

    fn valid(&self, target: &Target) -> bool {
        self.rows_writable() && self.same_action(target)
    }

    fn same_action(&self, target: &Target) -> bool {
        let Some(row) = self.matching_row(&target.row) else {
            return false;
        };
        if self
            .actions
            .pending
            .values()
            .any(|pending| pending.row.id() == row.id)
        {
            return false;
        }
        let opened = self.opened_row() == Some(row.id.as_str());
        match &target.change {
            Change::Row(write) => has_row_action(
                row,
                opened,
                match write {
                    RowWrite::ClearCondition => RowAction::ClearCondition,
                    RowWrite::Reactivate => RowAction::TurnBackOn,
                    RowWrite::SignOut => RowAction::SignOut,
                    RowWrite::Remove => RowAction::Remove,
                },
            ),
            Change::TakeAway(grant) => {
                opened
                    && row.home_computer.is_none()
                    && row.kind != Kind::Unknown
                    && row.status.state != RowState::Damaged
                    && row.permissions.contains(&grant.id)
                    && (grant.selector_kind != "exact" || grant.selector == row.id)
                    && self.actions.grants.get(&grant.id) == Some(grant)
            }
            Change::SetPlan(tier) => {
                let Some(provider) = row
                    .fusiform_provider_id
                    .as_deref()
                    .filter(|_| can_set_plan(row))
                else {
                    return false;
                };
                let prices = self.price_read(provider);
                match tier {
                    Some(tier) => {
                        prices.confirmed
                            && prices
                                .last_good
                                .unwrap_or_default()
                                .iter()
                                .any(|plan| plan.provider_id == provider && plan.tier == *tier)
                    }
                    // The panel offers nothing but Close while the list is
                    // withdrawn.
                    None if prices.withdrawn => false,
                    None => row
                        .plan
                        .as_ref()
                        .is_some_and(|plan| plan.source == "operator"),
                }
            }
            // Offered on the open row alone, only to change the mark it has,
            // and never while its computers hold different values or on a
            // copy another computer keeps.
            Change::ThisComputerOnly(keep) => {
                opened
                    && row.home_computer.is_none()
                    && row.kind != Kind::Unknown
                    && row.sync_conflict.is_none()
                    && row.this_computer_only != *keep
            }
        }
    }

    fn send(&mut self, target: Target, input: Input<'_>) -> Option<Effect> {
        if !self.valid(&target)
            || input
                .gate
                .press(&target.operation(), input.press, input.now)
                .is_err()
        {
            return None;
        }
        Some(self.operator_write(target))
    }

    fn operator_write(&mut self, target: Target) -> Effect {
        let id = self.next_id();
        let action = target.wire();
        let body = WriteBody::Plain(connectors::action_request(action));
        let removing = matches!(action, Action::Remove { .. });
        let marking = matches!(action, Action::SetThisComputerOnly { .. });
        self.row_notice.remove(target.row.id());
        self.actions.pending.insert(
            id,
            PendingWrite {
                row: target.row,
                removing,
                marking,
            },
        );
        Effect::Write {
            id,
            kind: if removing {
                WriteKind::Remove
            } else if marking {
                WriteKind::Mark
            } else {
                WriteKind::Operator
            },
            body,
        }
    }

    pub fn operator_reply(&mut self, id: WriteId, body: Reply<'_>) -> Option<Effect> {
        if !self.current(id.generation) {
            return None;
        }
        let PendingWrite {
            row: key,
            removing,
            marking,
        } = self.actions.pending.remove(&id)?;
        let row = self.row(key.id());
        let provider = row.map_or("The vault", |row| self.provider_of(row));
        // The row's name as the list shows it, for a refusal that names
        // what changed; None once the row has left the list.
        let name = row.map(|row| self.names.name(row));
        // A change the vault made shows once the list is read again: it is
        // read at once rather than when its watch next reports, which a
        // vault that is starting again does not.
        let (sentence, reread) = match body {
            Ok(body) if marking => match marking_answer(body, provider, name) {
                Some(answer) => answer,
                None => return Some(self.reread_list()),
            },
            // Whether the vault changed the mark is unknown: it is never sent
            // again, and the list read again shows what the vault holds.
            Err(error) if marking => (out_of_reach("The vault", error).into(), true),
            // `NotSent` can also mean an answer this app couldn't read. A
            // write here goes once, so one the router turned away was
            // never made.
            Err(
                error @ (subc_client_rs::CallError::OutcomeUnknown(_)
                | subc_client_rs::CallError::NotSent(_)),
            ) if removing && crate::wire::maybe_sent(error) => (
                concat!(
                    "No answer from ",
                    crate::panes::computer_check::verify_its_you!(),
                    " yet. Look at the list before trying again."
                )
                .into(),
                true,
            ),
            Err(error) => (out_of_reach("The vault", error).into(), false),
            Ok(body) => {
                let result = if removing {
                    connectors::decode_remove(body)
                } else {
                    connectors::decode_ack(body).map_err(RemoveError::Reply)
                };
                match result {
                    Ok(()) => return Some(self.reread_list()),
                    Err(RemoveError::Reply(error)) => refusal(error, provider, name),
                    Err(RemoveError::Confirmation(reason)) => {
                        reason.log(crate::wire::Op::VaultOperator);
                        (
                            crate::vault_view::confirmation_words(&reason, true, None).into(),
                            false,
                        )
                    }
                }
            }
        };
        self.row_notice.insert(key.id, sentence);
        reread.then(|| self.reread_list())
    }

    /// Shows under the row `id` what the vault's answer `body` to a change
    /// of its mark says, as the answer to a press would; true when the row
    /// shows a sentence. For a picture of a recorded answer: it sends
    /// nothing, passes no gate and reads nothing again.
    pub fn picture_marking_answer(&mut self, id: &str, body: &[u8]) -> bool {
        let Some(row) = self.row(id) else {
            return false;
        };
        let provider = self.provider_of(row);
        let name = Some(self.names.name(row));
        let Some((sentence, _)) = marking_answer(body, provider, name) else {
            return false;
        };
        self.row_notice.insert(id.into(), sentence);
        true
    }
}

/// The sentence for the vault's answer `body` to a change of a key's mark,
/// and whether the list must be read again; None when the vault made the
/// change. `provider` and `name` are as [`words::refusal`] takes them.
fn marking_answer(
    body: &[u8],
    provider: &str,
    name: Option<&str>,
) -> Option<(std::borrow::Cow<'static, str>, bool)> {
    Some(match this_computer_only::decode_reply(body) {
        this_computer_only::Reply::Set(_) => return None,
        this_computer_only::Reply::Refused(code) => (
            this_computer_only::refusal(&code).map_or_else(
                || {
                    let known = RefusalCode::deserialize(serde_json::Value::from(code.as_str()))
                        .unwrap_or(RefusalCode::Unknown);
                    words::refusal(known, provider, name)
                },
                Into::into,
            ),
            this_computer_only::rereads(&code),
        ),
        // Whether it changed is unknown, as for a lost answer.
        this_computer_only::Reply::Unreadable => {
            (refusal(ReplyError::Unreadable, provider, name).0, true)
        }
    })
}

pub(super) fn has_row_action(row: &Connector, opened: bool, action: RowAction) -> bool {
    row_buttons(row, opened, None)
        .iter()
        .any(|button| button.action == action)
}

/// The sentence for a refused write and whether the list must be read
/// again. `provider` and `name` are as [`words::refusal`] takes them.
pub(super) fn refusal(
    error: ReplyError,
    provider: &str,
    name: Option<&str>,
) -> (std::borrow::Cow<'static, str>, bool) {
    match error {
        ReplyError::Refused { code, .. } => {
            if code == RefusalCode::Unknown {
                crate::log_line!("vault write refused: unknown");
            } else {
                crate::log_line!("vault write refused: {code:?}");
            }
            (
                words::refusal(code, provider, name),
                // The row changed under the press (for a synced name, a
                // value added or edited, or computers now disagreeing):
                // the list is read again so the next press sends the
                // set the vault holds.
                matches!(
                    code,
                    RefusalCode::NotFound
                        | RefusalCode::Conflict
                        | RefusalCode::SyncConflictUnresolved
                ),
            )
        }
        _ => ("The vault can’t be reached right now.".into(), false),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    /// The pressed clear tells the input gate the words its row showed, for
    /// every condition, on Antigravity sign-ins and on other rows alike.
    #[test]
    fn a_clear_tells_the_gate_the_words_its_row_shows() {
        let pins: Value =
            serde_json::from_str(fixture!("login-conditions-v1/surfaces.json")).unwrap();
        let mut checked = Vec::new();
        for groups in [json!(["antigravity-native"]), json!(["llm-provider"])] {
            for reason in [
                "provider_verification_required",
                "provider_ineligible",
                "provider_suspended",
                "future_reason",
            ] {
                for state in ["ok", "needs_sign_in", "signed_out"] {
                    let mut reply = pins["connectors_condition"].clone();
                    let row = &mut reply["result"]["rows"][0];
                    row["groups"] = groups.clone();
                    row["condition"]["reason"] = json!(reason);
                    row["status"]["state"] = json!(state);
                    let row = connectors::decode_list(&serde_json::to_vec(&reply).unwrap())
                        .unwrap()
                        .remove(0);
                    let Some(button) = row_buttons(&row, false, None)
                        .into_iter()
                        .find(|button| button.action == RowAction::ClearCondition)
                    else {
                        continue;
                    };
                    let target = Target {
                        row: RowKey::new(Generation::default(), &row),
                        change: Change::Row(RowWrite::ClearCondition),
                    };
                    assert_eq!(
                        target.operation(),
                        Operation {
                            kind: "admin.clear_condition",
                            target: row.id.clone(),
                            choice: button.label.clone().into_owned(),
                        },
                        "{groups}, {reason}, {state}"
                    );
                    checked.push(button.label.into_owned());
                }
            }
        }
        checked.sort();
        checked.dedup();
        assert_eq!(
            checked,
            [
                "Google restored access",
                "I’ve confirmed it",
                "Try it again"
            ]
        );
    }
}
