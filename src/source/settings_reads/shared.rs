//! The shared budget review source. The poll takes daemon replies from the
//! Settings inbox and is the only place that uses a window's press to approve a write.

use std::{
    collections::BTreeMap,
    time::{Duration, Instant},
};

use alfonso_core::{
    approval_registration::{
        LocalState, Rules,
        first_allow::{Carried, FirstAllow},
    },
    gate::Press,
    panes::{
        approval_key::first_allow::{NOT_CONFIRMED, Step},
        settings::shared::{
            Cause, CompanionState, Opening, PairTicket, PendingReview, Preparation, PublishPress,
            RegistrationIdentity, RetryProgress, Review, ReviewState, ReviewedChange,
        },
        spending::{
            day_start::{self, Zones},
            settings as limits,
            shared::SharedEdit,
        },
    },
    wire::settings::{DraftKey, Schema, ShowPair, WatchEvent},
};
use rune::Tx;

use super::{Data, Transport};
use crate::{
    dialog::{
        Dialog,
        budget::{Opened, SharedOpened},
    },
    panes::analytics::{budget_shared, budgets},
    shown::{self, Shown},
    source::approval_key::{
        first_allow,
        owner::{Seat, Surface},
        presses,
    },
    state::{App, WindowId},
};

pub(crate) mod delivery;
mod transport;

#[cfg(test)]
pub(in crate::source) use transport::window_tests::service as offline_transport;
#[cfg(test)]
pub(in crate::source) use transport::window_tests::status::StatusService;

#[cfg(test)]
pub(crate) fn install_control_pair(
    data: &mut Data,
    key: &DraftKey,
    schema: Schema,
    pair: ShowPair,
) {
    data.sign_ins_transport_epoch = Some(19);
    let inbox = Shown::quiet(&mut data.settings_reads);
    inbox.transport = Transport::Restored(19);
    inbox.levels.schemas_requested.insert(key.module_id.clone());
    inbox.levels.due.remove(key);
    super::take_schema(data, key.module_id.clone(), Ok(schema));
    super::Driver::sample_shows(data, key, pair.shown, pair.above);
    assert!(current_pair(data, key).is_some());
}
pub(super) use transport::Answer;
pub(in crate::source) use transport::publish_once;
use transport::{Call, ReplyTurn, send, sign};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Owner {
    pub(crate) window: WindowId,
    pub(crate) pane: u64,
    pub(crate) opening: u64,
}

/// How long a review waits to learn whether this computer can approve
/// before it says that it couldn't. The answer comes from this computer's
/// own Connected Devices, usually within a second.
const READY_WAIT: Duration = Duration::from_secs(10);

/// What a review says while this computer has no approval key registered.
pub(crate) const NOT_SET_UP: &str = "This computer can’t approve changes yet.";
/// What a review says when it couldn't learn whether this computer can
/// approve.
pub(crate) const READY_UNKNOWN: &str = "Alfonso couldn’t check whether this computer can approve.";
/// What a review says once this computer can approve again.
pub(crate) const READY_NOW: &str = "This computer can approve the change now.";
pub(crate) const NOT_SENT: &str = "The change wasn’t sent.";

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Action {
    Apply,
    /// Confirm a typed confirmation of this computer's own set-up, which an
    /// Apply here started.
    Confirm,
    Retry,
    Compare,
    ReviewAgain,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Gesture {
    Pointer,
    Enter,
    Space,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Frame {
    Checking,
    Approvable,
    Signing,
    Saving,
    RetryChecking,
    Published,
    Unknown,
    Stale(&'static str),
    Offline(&'static str, bool),
    /// This computer's approvals aren't set up yet: Apply also sets them up.
    /// The service can plan the change only once they are, so it is reviewed
    /// on the amounts the page holds.
    FirstApply,
    /// Such an Apply runs, at this step.
    First(Step),
    /// Connected Devices waits for its typed confirmation.
    Typed,
}

struct Activation {
    instance: u64,
    action: Action,
    press: Press,
    now: Instant,
}

struct Active {
    owner: Owner,
    dialog_version: u64,
    draft: SharedEdit,
    opening: Option<Opening<Owner>>,
    activation: Option<Activation>,
    held: Option<(Gesture, u64)>,
    instance: u64,
    enabled: Option<Action>,
    frame: Frame,
    comparison: Option<bool>,
    comparing: Option<(u64, Option<u64>)>,
    pair_busy: Option<PairTicket>,
    refresh_due: bool,
    verified_stale: bool,
    reacquired: Option<u64>,
    was_published: bool,
    /// When the review began to wait for what this computer can approve
    /// with; none once it began its checks.
    waiting: Option<Instant>,
    /// Apply may set this computer's approvals up now, as the last poll
    /// found it.
    offers_first: bool,
    /// The step of the first Apply pressed here, while one runs.
    first: Option<Step>,
    /// This review owns the typed confirmation that waits.
    typed: bool,
    /// Why the last first Apply here changed nothing.
    first_reason: Option<String>,
    /// The signature under way goes on from a first Apply.
    from_first: bool,
}

impl Active {
    fn new(owner: Owner, dialog_version: u64, draft: SharedEdit) -> Self {
        Self {
            owner,
            dialog_version,
            draft,
            opening: None,
            activation: None,
            held: None,
            instance: 0,
            enabled: None,
            frame: Frame::Checking,
            comparison: None,
            comparing: None,
            pair_busy: None,
            refresh_due: false,
            verified_stale: false,
            reacquired: None,
            was_published: false,
            waiting: None,
            offers_first: false,
            first: None,
            typed: false,
            first_reason: None,
            from_first: false,
        }
    }

    /// The review couldn't be prepared, or can't be approved any more.
    fn rejected(&self) -> bool {
        matches!(&self.opening, Some(Opening::Reviewed(review))
            if matches!(review.state(), ReviewState::NotApprovable { .. }))
    }

    fn reviewed(&mut self, review: Review<Owner>) {
        self.opening = Some(Opening::Reviewed(review));
    }

    fn invalidate(&mut self) {
        match &mut self.opening {
            Some(Opening::Preparing(pending)) => {
                if let Some(review) = pending.invalidate() {
                    self.reviewed(review);
                }
            }
            Some(Opening::Reviewed(review)) => review.invalidate(),
            None => {}
        }
    }

    fn observe(&mut self, rules: &Rules, machine: Option<&str>) {
        match &mut self.opening {
            Some(Opening::Preparing(pending)) => {
                if let Some(review) = pending.observe_registration(rules, machine) {
                    self.reviewed(review);
                }
            }
            Some(Opening::Reviewed(review)) => review.observe_registration(rules, machine),
            None => {}
        }
    }

    fn retire_activation(&mut self) {
        self.instance = self
            .instance
            .checked_add(1)
            .expect("budget action instances exhausted");
        self.activation = None;
        self.held = None;
    }

    fn project(&mut self, rules: &Rules, machine: Option<&str>) -> bool {
        let (frame, enabled) = match &self.opening {
            _ if self.typed => (Frame::Typed, Some(Action::Confirm)),
            _ if let Some(step) = self.first
                && !self.rejected() =>
            {
                (Frame::First(step), None)
            }
            None if self.offers_first => (Frame::FirstApply, Some(Action::Apply)),
            _ if self.comparing.is_some() => (Frame::Checking, None),
            _ if self.comparison == Some(true) => (
                Frame::Offline("The shared budget already matches this change.", false),
                None,
            ),
            _ if self.comparison == Some(false) => (
                Frame::Offline("Alfonso couldn’t check the current shared budget.", true),
                Some(Action::ReviewAgain),
            ),
            Some(Opening::Reviewed(review)) => self.review_frame(review, rules, machine),
            _ => (Frame::Checking, None),
        };
        let changed = self.frame != frame || self.enabled != enabled;
        if changed {
            // The dialog says it in plain words, and an owner of the service
            // behind it needs the cause.
            if let (Frame::Offline(why, _) | Frame::Stale(why), Some(Opening::Reviewed(review))) =
                (frame, &self.opening)
            {
                alfonso_core::log_line!(
                    "budgets: a shared limit can't be saved now: {why} ({:?}, approvals here {:?}, this computer {})",
                    review.state(),
                    rules.local_state(),
                    if machine.is_some() {
                        "known"
                    } else {
                        "not known"
                    }
                );
            }
            self.retire_activation();
            self.frame = frame;
            self.enabled = enabled;
        }
        changed
    }

    fn review_frame(
        &self,
        review: &Review<Owner>,
        rules: &Rules,
        machine: Option<&str>,
    ) -> (Frame, Option<Action>) {
        match review.state() {
            ReviewState::Approvable if self.pair_busy.is_some() || self.refresh_due => {
                (Frame::Checking, None)
            }
            ReviewState::Approvable
                if machine
                    .and_then(|id| RegistrationIdentity::from_rules(rules, id))
                    .is_none() =>
            {
                ineligible(rules, machine)
            }
            ReviewState::Approvable => (Frame::Approvable, Some(Action::Apply)),
            ReviewState::Signing => (Frame::Signing, None),
            ReviewState::InFlight => (Frame::Saving, None),
            ReviewState::Published { .. } => (Frame::Published, None),
            ReviewState::Unknown { .. } => match review.retry_progress() {
                Some(RetryProgress::Checking) => (Frame::RetryChecking, None),
                Some(RetryProgress::Saving) => (Frame::Saving, None),
                None => (
                    Frame::Unknown,
                    (!self.refresh_due && review.retry_ready(rules, machine))
                        .then_some(Action::Retry),
                ),
            },
            ReviewState::NotApprovable {
                cause: Cause::Ineligible,
            } => ineligible(rules, machine),
            // The person said no to the second of a first Apply's questions.
            ReviewState::NotApprovable {
                cause: Cause::SignerCancelled,
            } if self.from_first => (
                Frame::Offline(NOT_CONFIRMED, true),
                Some(Action::ReviewAgain),
            ),
            ReviewState::NotApprovable { cause } => {
                rejection(cause, review.initial_pair_changed() || self.verified_stale)
            }
        }
    }

    fn prepared(&mut self, next: Option<Preparation<Owner>>) -> Option<Call> {
        match next? {
            Preparation::ReadStatus(ticket) => Some(Call::Status(ticket)),
            Preparation::Plan(plan) => Some(Call::Plan(plan)),
            Preparation::Finished(review) => {
                self.reviewed(review);
                None
            }
        }
    }

    fn begin(&mut self, rules: &Rules, machine: Option<&str>) -> Option<Call> {
        self.verified_stale = false;
        self.reacquired = None;
        self.pair_busy = None;
        self.refresh_due = false;
        self.from_first = false;
        match PendingReview::begin(self.owner, self.draft.review_draft(), rules, machine) {
            Ok((pending, ticket)) => {
                self.opening = Some(Opening::Preparing(pending));
                self.pair_busy = Some(ticket.clone());
                Some(Call::Pair(ticket))
            }
            Err(review) => {
                self.reviewed(review);
                None
            }
        }
    }
}

/// Whether it is known if this computer can approve: its registration was
/// read, and this computer's own id is known. A read that failed says
/// nothing, and is made again while a review waits for it.
fn known(rules: &Rules, machine: Option<&str>) -> bool {
    // The vault signs no limit, whatever it still has to say of its key.
    if rules.vault_keeps_key() {
        return true;
    }
    match rules.local_state() {
        None | Some(LocalState::Reading | LocalState::CheckFailed) => false,
        Some(LocalState::On) => machine.is_some(),
        Some(_) => true,
    }
}

/// Why this computer can't approve the change. Once it can, or when that
/// couldn't be read, the person can review the same change again.
fn ineligible(rules: &Rules, machine: Option<&str>) -> (Frame, Option<Action>) {
    if machine
        .and_then(|id| RegistrationIdentity::from_rules(rules, id))
        .is_some()
    {
        return (Frame::Offline(READY_NOW, true), Some(Action::ReviewAgain));
    }
    if !known(rules, machine) {
        return (
            Frame::Offline(READY_UNKNOWN, true),
            Some(Action::ReviewAgain),
        );
    }
    (Frame::Offline(registration_note(rules), false), None)
}

fn registration_note(rules: &Rules) -> &'static str {
    use alfonso_core::panes::approval_key as words;
    if rules.vault_keeps_key() {
        return alfonso_core::wire::consent::ON_YOUR_PHONE;
    }
    match rules.local_state() {
        Some(LocalState::Reading) => words::READING,
        Some(LocalState::SettingUp | LocalState::Confirming) => words::FINISH_SETUP,
        Some(LocalState::TurningOff) => words::TURNING_OFF_APPROVALS,
        Some(LocalState::Off) => NOT_SET_UP,
        Some(LocalState::DifferentKey) => words::DIFFERENT_KEY,
        Some(LocalState::KeyGone) => words::KEY_GONE,
        Some(LocalState::KeyUnavailable) => words::KEY_UNAVAILABLE,
        Some(LocalState::CheckUnavailable) => words::CANT_CONFIRM_NOW,
        Some(LocalState::NotServed) => words::CHECK_UNAVAILABLE,
        Some(LocalState::CheckFailed) => words::CHECK_FAILED,
        Some(LocalState::Unconfirmed) => words::HERE_UNCONFIRMED,
        None | Some(LocalState::On) => READY_UNKNOWN,
    }
}

/// What the page says when this computer's service can't save such a limit
/// for all computers, whatever the person tries.
const NEVER_SHARED: &str = "This limit can’t be saved for all computers yet.";

/// Whether the service refused a plan because it keeps no such setting for
/// all computers, which reviewing the change again can't alter.
fn never_shared(error: &subc_client_rs::CallError) -> bool {
    let subc_client_rs::CallError::Module(refusal) = error else {
        return false;
    };
    matches!(
        refusal.code.as_str(),
        "unknown_module" | "module_ungated" | "not_fleet_setting" | "layer_not_served"
    )
}

fn rejection(cause: &Cause, verified_stale: bool) -> (Frame, Option<Action>) {
    let frame = match cause {
        _ if verified_stale => Frame::Stale("Someone changed the shared budget."),
        Cause::Stale => Frame::Stale("Someone changed the shared budget."),
        Cause::RecordConflict => Frame::Stale("Another change conflicts with this one."),
        Cause::Invalidated => Frame::Stale("The review is no longer current."),
        Cause::HubUnavailable => Frame::Offline("The hub isn’t available.", true),
        Cause::NotSent(_) => Frame::Offline(NOT_SENT, true),
        Cause::PlanFailed(Some(error)) if never_shared(error) => {
            Frame::Offline(NEVER_SHARED, false)
        }
        Cause::PlanFailed(_) => Frame::Offline("Alfonso couldn’t prepare this change.", true),
        Cause::CheckFailed => {
            Frame::Offline("Alfonso couldn’t check the current shared budget.", true)
        }
        Cause::SignerCancelled => {
            Frame::Offline("Verifying it\u{2019}s you didn\u{2019}t complete.", true)
        }
        Cause::SignerFailed => {
            Frame::Offline("This computer couldn’t ask you to verify it’s you.", true)
        }
        Cause::Ineligible => Frame::Offline(READY_UNKNOWN, true),
        Cause::OperatorRequired => {
            Frame::Offline("This copy of Alfonso can’t approve the change.", false)
        }
        Cause::BadSignature => Frame::Offline("Alfonso couldn’t verify the confirmation.", false),
        Cause::InvalidRequest => Frame::Offline("The service didn’t accept this change.", false),
    };
    let action = match frame {
        Frame::Stale(_) => Some(Action::Compare),
        Frame::Offline(_, true) => Some(Action::ReviewAgain),
        _ => None,
    };
    (frame, action)
}

/// Kept alongside the Rules that the openings observe. Only the owner poll
/// consumes asynchronous answers; a Rules mutation can revoke work immediately.
#[derive(Default)]
pub(crate) struct Registrations {
    machine: Option<(u64, String)>,
    /// Moves whenever `machine` does, so what draws from it is drawn again
    /// without rebuilding the reviews here.
    described: Shown<u64>,
    active: BTreeMap<u64, Active>,
    shown: Shown<u64>,
}

impl Registrations {
    /// Whether any window has a shared limit under review, which needs to
    /// know what this computer can approve with.
    pub(in crate::source) fn reviewing(&self) -> bool {
        !self.active.is_empty()
    }

    pub(in crate::source) fn describe(&mut self, machine: Option<(u64, String)>, rules: &Rules) {
        if self.machine != machine {
            self.machine = machine;
            // A screen that draws from this computer's machine id, such as
            // a fleet card's Allow, is drawn again when it changes or goes,
            // whether or not a review here is open.
            *self.described += 1;
            self.observe_registration(rules);
        }
    }

    /// This computer's machine id as its own description gave it, with the
    /// connection epoch it was given on; none before it answers or after
    /// that connection changed. Reading it draws again whoever reads it
    /// when it changes.
    pub(in crate::source) fn machine(&self) -> Option<(u64, &str)> {
        let _drawn = *self.described;
        self.machine
            .as_ref()
            .map(|(epoch, machine)| (*epoch, machine.as_str()))
    }

    pub(in crate::source) fn observe_registration(&mut self, rules: &Rules) {
        self.observe_current(rules, self.machine.as_ref().map(|(epoch, _)| *epoch));
    }

    fn observe_current(&mut self, rules: &Rules, epoch: Option<u64>) {
        let machine = self
            .machine
            .as_ref()
            .filter(|(at, _)| Some(*at) == epoch)
            .map(|(_, id)| id.as_str());
        let mut changed = false;
        for active in self.active.values_mut() {
            active.observe(rules, machine);
            changed |= active.project(rules, machine);
        }
        if changed {
            *self.shown += 1;
        }
    }

    pub(super) fn notice(&mut self, event: &WatchEvent) {
        for active in self.active.values_mut() {
            if matches!(event, WatchEvent::Resync(_))
                || matches!(event, WatchEvent::Change { module_id, project_id: None, workspace_id: None, .. }
                    if *module_id == active.draft.review_draft().edit.module_id)
            {
                active.retire_activation();
                active.refresh_due = true;
                if matches!(active.opening, Some(Opening::Preparing(_))) {
                    active.invalidate();
                }
            }
        }
    }
}

pub(crate) fn current_pair<'a>(
    data: &'a Data,
    key: &DraftKey,
) -> Option<(&'a Schema, &'a ShowPair)> {
    let inbox = &data.settings_reads;
    let Transport::Restored(epoch) = inbox.transport else {
        return None;
    };
    if data.sign_ins_transport_epoch != Some(epoch)
        || inbox.levels.due.contains(key)
        || !inbox.levels.schemas_requested.contains(&key.module_id)
        || inbox.levels.schemas_reading.contains(&key.module_id)
    {
        return None;
    }
    let state = &data.settings;
    Some((
        state.schemas.get(&key.module_id)?.as_ref().ok()?,
        inbox.levels.reads.pair(state, key)?,
    ))
}

/// The zone whose midnight starts the day of the limits, as this computer's
/// settings hold it; none too where no zone can be shared.
pub(crate) fn zones(s: &App) -> Option<Zones> {
    let (schema, pair) = current_pair(&s.data, &limits::key())?;
    Zones::read(Some(schema), Some(pair))
}

/// The zone the Spending Tracker of the computer whose limits are edited
/// counts in, by its report on this very connection.
fn counted_zone(s: &App) -> Option<String> {
    let read = s.data.spending.read_on(route_epoch(s)?)?;
    day_start::counted_in(&read.status).map(str::to_owned)
}

/// The zone that a limit saved for all computers brings with it now, while
/// they share none.
pub(crate) fn first_zone(s: &App) -> Option<String> {
    zones(s)?.shared.is_none().then(|| counted_zone(s))?
}

/// Whether the limit of the review `owner` was saved, and the zone it was to
/// bring wasn't, as far as anything here says.
pub(crate) fn day_start_left(s: &App, owner: Owner) -> bool {
    let reviews = &s.data.approval_keys.shared_reviews;
    let _shown = *reviews.shown;
    let left = reviews.active.get(&owner.opening).is_some_and(|active| {
        matches!(&active.opening, Some(Opening::Reviewed(review))
            if review.companion() == Some(CompanionState::NotSaved))
    });
    // A call whose answer was lost can have arrived all the same.
    left && zones(s).is_none_or(|zones| zones.shared.is_none())
}

pub(crate) fn open(s: &mut App, owner: Owner, draft: SharedEdit) {
    let dialog_version = Shown::version(&s.windows.get(owner.window).dialog);
    let registrations = &mut s.data.approval_keys.shared_reviews;
    registrations
        .active
        .insert(owner.opening, Active::new(owner, dialog_version, draft));
    *registrations.shown += 1;
}

pub(crate) fn close(s: &mut App, owner: Owner) {
    let registrations = &mut s.data.approval_keys.shared_reviews;
    if registrations.active.remove(&owner.opening).is_some() {
        *registrations.shown += 1;
    }
}

/// Whether the computer is asking the person to verify it's them for the
/// review of `owner`, or for the setup of approvals before it.
pub(crate) fn verifies(s: &App, owner: Owner) -> bool {
    view(s, owner).is_some_and(|view| matches!(view.frame, Frame::Signing | Frame::First(_)))
}

#[derive(Clone, Copy)]
pub(crate) struct View<'a> {
    pub(crate) draft: &'a SharedEdit,
    pub(crate) frame: Frame,
    pub(crate) enabled: Option<(Action, u64)>,
    /// Why the last Apply that was to set approvals up changed nothing.
    pub(crate) first_reason: Option<&'a str>,
}

pub(crate) fn view(s: &App, owner: Owner) -> Option<View<'_>> {
    let registrations = &s.data.approval_keys.shared_reviews;
    let _shown = *registrations.shown;
    let active = registrations.active.get(&owner.opening)?;
    let action = active
        .enabled
        .filter(|_| !s.windows.get(owner.window).gate.looks_only());
    Some(View {
        draft: &active.draft,
        frame: active.frame,
        enabled: action.map(|action| (action, active.instance)),
        first_reason: active.first_reason.as_deref(),
    })
}

pub(crate) fn published(s: &App, owner: Owner) -> Option<delivery::Published> {
    let active = s
        .data
        .approval_keys
        .shared_reviews
        .active
        .get(&owner.opening)?;
    let Some(Opening::Reviewed(review)) = &active.opening else {
        return None;
    };
    let ReviewState::Published { record_key, .. } = review.state() else {
        return None;
    };
    (active.owner == owner).then(|| delivery::Published {
        unit: delivery::Unit::of(&active.draft),
        key: record_key.clone(),
        value: match &active.draft {
            SharedEdit::Limit(limit) => delivery::Saved::Limit(limit.change()),
            SharedEdit::DayStart(picked) => delivery::Saved::Zone(picked.zone().to_owned()),
        },
    })
}

pub(crate) fn on_top(s: &App, owner: Owner) -> bool {
    s.windows.has(owner.window)
        && budgets::shown_in(s, owner.window)
        && budget_shared::selected(s, owner.window, owner.pane)
        && s.shown_panes(owner.window).iter().any(|(pane, component)| {
            *pane == owner.pane && *component == crate::views::Component::Analytics
        })
        && matches!(&*s.windows.get(owner.window).dialog,
            Some(Dialog::Budget(opened)) if matches!(&**opened, Opened::Shared(SharedOpened::Review(current)) if *current == owner))
}

pub(crate) fn activate(
    s: &mut App,
    owner: Owner,
    action: Action,
    instance: u64,
    key: &str,
    gesture: Option<Gesture>,
    tx: &Tx,
) {
    if s.windows.id_of(tx.window_key()) != owner.window
        || !on_top(s, owner)
        || s.windows.get(owner.window).gate.looks_only()
    {
        return;
    }
    let dialog_version = Shown::version(&s.windows.get(owner.window).dialog);
    if let Some(active) = s
        .data
        .approval_keys
        .shared_reviews
        .active
        .get_mut(&owner.opening)
    {
        if active.dialog_version != dialog_version
            || (!tx.assistive_press() && active.held.take() != gesture.map(|kind| (kind, instance)))
        {
            return;
        }
    } else {
        return;
    }
    let press = if tx.key_repeat()
        || !tx.window_visible()
        || (gesture.is_none() && !tx.assistive_press())
    {
        Press::Refused
    } else {
        s.press_kind(key, tx)
    };
    let now = crate::gate::now(s);
    if let Some(active) = s
        .data
        .approval_keys
        .shared_reviews
        .active
        .get_mut(&owner.opening)
        && active.instance == instance
        && active.enabled == Some(action)
        && active.activation.is_none()
    {
        active.activation = Some(Activation {
            instance,
            action,
            press,
            now,
        });
        s.wake_for_poll();
    }
}

pub(crate) fn hold(
    s: &mut App,
    owner: Owner,
    action: Action,
    instance: u64,
    gesture: Gesture,
    tx: &Tx,
) {
    if s.windows.id_of(tx.window_key()) != owner.window
        || !on_top(s, owner)
        || s.windows.get(owner.window).gate.looks_only()
        || !tx.window_visible()
        || tx.key_repeat()
        || s.windows
            .get(owner.window)
            .gate
            .check_press(Press::Direct, crate::gate::now(s))
            .is_err()
    {
        return;
    }
    if let Some(active) = s
        .data
        .approval_keys
        .shared_reviews
        .active
        .get_mut(&owner.opening)
        && active.instance == instance
        && active.dialog_version == Shown::version(&s.windows.get(owner.window).dialog)
        && active.enabled == Some(action)
    {
        active.held = Some((gesture, instance));
    }
}

pub(crate) fn cancel_hold(s: &mut App, owner: Owner, instance: u64) {
    if let Some(active) = s
        .data
        .approval_keys
        .shared_reviews
        .active
        .get_mut(&owner.opening)
        && active.instance == instance
    {
        active.held = None;
    }
}

pub(crate) fn window_unsettled(s: &mut App, window: WindowId) {
    let registrations = &mut s.data.approval_keys.shared_reviews;
    let mut changed = false;
    for active in registrations
        .active
        .values_mut()
        .filter(|active| active.owner.window == window)
    {
        changed = true;
        active.retire_activation();
        if let Some(Opening::Reviewed(review)) = &mut active.opening {
            review.cancel_retry_press();
        }
    }
    if changed {
        *registrations.shown += 1;
        s.wake_for_poll();
    }
}

fn route_epoch(s: &App) -> Option<u64> {
    s.live
        .as_ref()?
        .shared_consumer(&s.data)
        .map(|(epoch, _)| epoch)
}

fn owner_still_here(s: &App, owner: Owner) -> bool {
    s.windows.has(owner.window) && budgets::shown_in(s, owner.window)
        && budget_shared::selected(s, owner.window, owner.pane)
        && s.shown_panes(owner.window).iter().any(|(pane, component)| *pane == owner.pane && *component == crate::views::Component::Analytics)
        && s.windows.get(owner.window).dialog.iter()
            .chain(s.windows.get(owner.window).covered_dialogs.iter().map(|(dialog, _)| dialog))
            .any(|dialog| matches!(dialog, Dialog::Budget(opened) if matches!(&**opened, Opened::Shared(SharedOpened::Review(current)) if *current == owner)))
}

fn prepare(s: &mut App, owner: Owner, epoch: Option<u64>) -> Vec<Call> {
    let now = crate::gate::now(s);
    let window = s.windows.get(owner.window);
    let allowed = on_top(s, owner) && !window.gate.looks_only();
    let dialog_version = Shown::version(&window.dialog);
    let current_draft = s
        .data
        .approval_keys
        .shared_reviews
        .active
        .get(&owner.opening)
        .is_some_and(|active| budget_shared::holds(s, owner, &active.draft));
    let first = first_state(s, owner);
    let keys = &mut s.data.approval_keys;
    let registrations = &mut keys.shared_reviews;
    let machine = registrations
        .machine
        .as_ref()
        .filter(|(at, _)| Some(*at) == epoch)
        .map(|(_, id)| id.as_str());
    let Some(active) = registrations.active.get_mut(&owner.opening) else {
        return Vec::new();
    };
    let rules = &keys.registration;
    (active.offers_first, active.first, active.typed) =
        (first.offers && current_draft, first.step, first.typed);
    active.observe(rules, machine);
    if !current_draft {
        active.invalidate();
    }
    // Covering and restoring a dialog can both happen before a frame draws.
    // A held press cannot survive either change to the window's dialog.
    let changed_dialog = active.dialog_version != dialog_version;
    active.dialog_version = dialog_version;
    if active.comparing.is_some_and(|(_, at)| at != epoch) {
        active.comparing = None;
        active.comparison = Some(false);
    }
    if active
        .pair_busy
        .as_ref()
        .is_some_and(|ticket| Some(ticket.id().epoch) != epoch)
    {
        active.pair_busy = None;
        if matches!(active.opening, Some(Opening::Preparing(_))) {
            active.invalidate();
        }
    }
    if !allowed || changed_dialog {
        if changed_dialog || active.held.is_some() || active.activation.is_some() {
            active.retire_activation();
            *registrations.shown += 1;
        }
        if active.comparing.take().is_some() {
            active.comparison = Some(false);
        }
        if let Some(Opening::Reviewed(review)) = &mut active.opening {
            review.look_only();
        } else {
            active.invalidate();
        }
        if !allowed
            && !matches!(&active.opening, Some(Opening::Reviewed(review))
                if matches!(review.state(), ReviewState::InFlight | ReviewState::Unknown { .. }))
        {
            return Vec::new();
        }
    }
    if current_draft
        && active.opening.is_none()
        && active.comparing.is_none()
        && active.comparison.is_none()
    {
        // Until this computer is set up no review can be prepared, so the
        // draft itself stands there with an Apply that does that first.
        if active.offers_first
            || active.typed
            || rules.local_state() == Some(LocalState::SettingUp) && active.first.is_some()
        {
            active.waiting = None;
            return Vec::new();
        }
        // This computer's registration is read only once something needs
        // it, so the review waits for that first answer instead of taking
        // "not read yet" for a refusal.
        if !known(rules, machine) {
            let since = *active.waiting.get_or_insert(now);
            if now.saturating_duration_since(since) < READY_WAIT {
                return Vec::new();
            }
        }
        active.waiting = None;
        return active.begin(rules, machine).into_iter().collect();
    }
    let Some(Opening::Reviewed(review)) = &mut active.opening else {
        return Vec::new();
    };
    let mut work = Vec::new();
    if matches!(
        review.state(),
        ReviewState::InFlight | ReviewState::Unknown { .. }
    ) && machine.is_some()
        && active.reacquired != epoch
        && let Some(ticket) = review.observe(rules, machine)
    {
        active.reacquired = epoch;
        active.refresh_due = true;
        work.push(Call::Status(ticket));
    }
    if active.refresh_due && active.pair_busy.is_none() && machine.is_some() {
        active.refresh_due = false;
        if let Some(ticket) = review.request_pair_refresh(owner, rules, machine) {
            active.pair_busy = Some(ticket.clone());
            work.push(Call::Pair(ticket));
        }
    }
    work
}

fn consume(s: &mut App, owner: Owner, epoch: Option<u64>) {
    let allowed = on_top(s, owner) && !s.windows.get(owner.window).gate.looks_only();
    let now = crate::gate::now(s);
    let keys = &mut s.data.approval_keys;
    let registrations = &mut keys.shared_reviews;
    let machine = registrations
        .machine
        .as_ref()
        .filter(|(at, _)| Some(*at) == epoch)
        .map(|(_, id)| id.as_str());
    let Some(active) = registrations.active.get_mut(&owner.opening) else {
        return;
    };
    let Some(input) = active.activation.take() else {
        return;
    };
    if !allowed
        || input.instance != active.instance
        || active.enabled != Some(input.action)
        || now.saturating_duration_since(input.now) >= alfonso_core::gate::EXPIRY
    {
        return;
    }
    if matches!(active.frame, Frame::FirstApply | Frame::Typed) {
        return first_pressed(s, owner, input.action, input.press);
    }
    let gate = &mut s.windows.get_mut(owner.window).gate;
    let press = input.press;
    match input.action {
        Action::Apply | Action::Retry => {
            let Some(Opening::Reviewed(review)) = &mut active.opening else {
                return;
            };
            let action = PublishPress {
                owner,
                review: review.id(),
                press,
                now,
            };
            if input.action == Action::Apply {
                if let Some(job) = active
                    .opening
                    .as_mut()
                    .and_then(|opening| opening.publish(action, gate, &keys.registration, machine))
                {
                    active.reacquired = epoch;
                    sign(s, owner, job);
                }
            } else if let Some(ticket) = review.retry(action, gate, &keys.registration, machine) {
                send(s, owner, Call::Status(ticket));
            }
        }
        Action::Confirm => {}
        Action::Compare | Action::ReviewAgain if gate.check_press(press, now).is_ok() => {
            active.retire_activation();
            active.comparison = None;
            if input.action == Action::Compare {
                active.comparing = Some((active.instance, epoch));
                let next = Call::Compare(active.instance);
                send(s, owner, next);
            } else if let Some(next) = active.begin(&keys.registration, machine) {
                send(s, owner, next);
            }
        }
        _ => {}
    }
}

/// How this computer's own set-up bears on the review `owner` shows.
struct FirstState {
    offers: bool,
    step: Option<Step>,
    typed: bool,
}

fn first_seat(owner: Owner) -> Seat {
    Seat {
        window: owner.window,
        surface: Surface::Limit(owner),
        control: CONTROL.into(),
    }
}

/// The review's one action, as the gate logs it.
const CONTROL: &str = "budget-shared-action";

fn first_state(s: &App, owner: Owner) -> FirstState {
    let keys = &s.data.approval_keys;
    let rules = &keys.registration;
    let seat = first_seat(owner);
    let read = keys
        .shared_reviews
        .active
        .get(&owner.opening)
        .is_some_and(|active| budget_shared::still_read(s, &active.draft));
    FirstState {
        // The vault signs no limit, so a set-up that makes its key is no use.
        offers: keys.first_allow_offered()
            && !rules.vault_keeps_key()
            && rules.prepare_local_setup().is_some()
            && read,
        step: keys.first_allow_step(owner.window, &seat.surface, FIRST_SERIAL),
        typed: rules
            .local_confirmation()
            .is_some_and(|(attempt, _)| keys.owns_local(&seat, attempt)),
    }
}

/// A limit's surface names its opening itself, so it needs no serial.
const FIRST_SERIAL: u64 = 0;

/// A press on Apply that also sets this computer's approvals up, or on the
/// Confirm of the typed confirmation it led to.
fn first_pressed(s: &mut App, owner: Owner, action: Action, press: Press) {
    let seat = first_seat(owner);
    let keys = &mut s.data.approval_keys;
    let Some(active) = keys.shared_reviews.active.get_mut(&owner.opening) else {
        return;
    };
    let rules = &keys.registration;
    match action {
        Action::Apply => {
            let first = rules.prepare_local_setup().and_then(|setup| {
                let change = ReviewedChange::new(owner.opening, &active.draft.review_draft())?;
                FirstAllow::new(setup, change)
            });
            let Some(first) = first else {
                return;
            };
            if first_allow::begin(s, seat, FIRST_SERIAL, first, press, |carried| {
                first_allow::Answer::Limit(carried, owner)
            }) && let Some(active) = s
                .data
                .approval_keys
                .shared_reviews
                .active
                .get_mut(&owner.opening)
            {
                active.first_reason = None;
                active.retire_activation();
            }
        }
        Action::Confirm => {
            let attempt = rules
                .local_confirmation()
                .map(|(attempt, _)| attempt.clone());
            if let Some((prepared, attempt)) = rules.prepare_local_confirm().zip(attempt) {
                presses::local(s, seat, prepared, Some(&attempt), press);
            }
        }
        _ => {}
    }
}

/// How far the ordinary review that a first Apply goes on with has come.
pub(crate) enum FirstReview {
    Reading,
    Ready,
    Failed,
}

pub(crate) fn first_review(s: &App, owner: Owner) -> FirstReview {
    let registrations = &s.data.approval_keys.shared_reviews;
    let Some(active) = registrations.active.get(&owner.opening) else {
        return FirstReview::Failed;
    };
    match &active.opening {
        Some(Opening::Reviewed(review)) => match review.state() {
            ReviewState::Approvable if active.pair_busy.is_none() && !active.refresh_due => {
                FirstReview::Ready
            }
            ReviewState::Approvable => FirstReview::Reading,
            _ => FirstReview::Failed,
        },
        Some(Opening::Preparing(_)) | None => FirstReview::Reading,
    }
}

/// Goes on with the Apply that set this computer's approvals up, on the
/// review prepared since. Its press was used then: `carried` stands for it,
/// and the review's rules check it. Whether the ordinary signature started.
pub(crate) fn publish_carried(
    s: &mut App,
    owner: Owner,
    carried: Carried<ReviewedChange>,
    now: Instant,
) -> bool {
    let epoch = route_epoch(s);
    let keys = &mut s.data.approval_keys;
    let registrations = &mut keys.shared_reviews;
    let machine = registrations
        .machine
        .as_ref()
        .filter(|(at, _)| Some(*at) == epoch)
        .map(|(_, id)| id.as_str());
    let Some(active) = registrations.active.get_mut(&owner.opening) else {
        return false;
    };
    let Some(Opening::Reviewed(review)) = &mut active.opening else {
        return false;
    };
    let Some(job) = review.publish_carried(
        owner,
        owner.opening,
        carried,
        &keys.registration,
        machine,
        now,
    ) else {
        return false;
    };
    active.reacquired = epoch;
    active.from_first = true;
    sign(s, owner, job);
    true
}

/// Whether the change a first Apply went on with is being signed.
pub(crate) fn first_signing(s: &App, owner: Owner) -> bool {
    let registrations = &s.data.approval_keys.shared_reviews;
    registrations
        .active
        .get(&owner.opening)
        .is_some_and(|active| {
            matches!(&active.opening, Some(Opening::Reviewed(review))
            if matches!(review.state(), ReviewState::Signing))
        })
}

/// A first Apply ended without a change: the review says why.
pub(crate) fn first_ended(s: &mut App, owner: Owner, words: String) {
    let registrations = &mut s.data.approval_keys.shared_reviews;
    if let Some(active) = registrations.active.get_mut(&owner.opening) {
        active.first_reason = Some(words);
        active.first = None;
        *registrations.shown += 1;
    }
}

pub(crate) fn poll(s: &mut App, tx: &mut Tx) -> bool {
    let before = shown::write_stamp();
    let owners: Vec<_> = s
        .data
        .approval_keys
        .shared_reviews
        .active
        .values()
        .map(|active| active.owner)
        .collect();
    let epoch = route_epoch(s);
    for &owner in &owners {
        if !owner_still_here(s, owner) {
            if s.windows.id_of(tx.window_key()) == owner.window
                && matches!(&*s.windows.get(owner.window).dialog,
                    Some(Dialog::Budget(opened)) if matches!(&**opened, Opened::Shared(SharedOpened::Review(current)) if *current == owner))
            {
                crate::dialog::close(s, tx);
            }
            close(s, owner);
            continue;
        }
        for call in prepare(s, owner, epoch) {
            send(s, owner, call);
        }
    }
    let mut answers = std::mem::take(&mut Shown::quiet(&mut s.data.settings_reads).shared_answers);
    answers.sort_by_key(|answer| answer.turn);
    let later = answers.split_off(answers.partition_point(|answer| answer.turn == ReplyTurn::Read));
    for answer in answers {
        finish(s, answer);
    }
    // If settings changed while the two budget values were being read, ask
    // for the values again before letting Apply or Try again go through.
    for &owner in &owners {
        if owner_still_here(s, owner) {
            for call in prepare(s, owner, epoch) {
                send(s, owner, call);
            }
        }
    }
    for answer in later {
        finish(s, answer);
    }
    let keys = &mut s.data.approval_keys;
    keys.shared_reviews
        .observe_current(&keys.registration, epoch);
    for owner in owners {
        consume(s, owner, epoch);
        let keys = &mut s.data.approval_keys;
        let registrations = &mut keys.shared_reviews;
        if let Some(active) = registrations.active.get_mut(&owner.opening)
            && !active.was_published
            && matches!(&active.opening, Some(Opening::Reviewed(review)) if matches!(review.state(), ReviewState::Published { .. }))
        {
            active.was_published = true;
            let revision = active.draft.review_draft().revision;
            budget_shared::published(s, owner, revision);
            // The totals and the shared settings have separate readers. A
            // new period in the totals cannot tell us whether this computer
            // follows the shared zone or overrides it. Refresh even if an
            // earlier read is in flight: its answer predates this save.
            Shown::apply(&mut s.data.settings_reads, |inbox| {
                inbox.levels.due.insert(limits::key())
            });
        }
    }
    let keys = &mut s.data.approval_keys;
    keys.shared_reviews
        .observe_current(&keys.registration, epoch);
    delivery::poll(s);
    // A review that waits is asked again when its wait is over, whether or
    // not anything arrives.
    let now = crate::gate::now(s);
    if let Some(left) = s
        .data
        .approval_keys
        .shared_reviews
        .active
        .values()
        .filter_map(|active| active.waiting)
        .map(|since| READY_WAIT.saturating_sub(now.saturating_duration_since(since)))
        .min()
    {
        tx.wake_after(left.max(Duration::from_millis(50)));
    }
    before != shown::write_stamp()
}

fn finish(s: &mut App, answer: Answer) {
    if (answer.epoch.is_none() || answer.epoch == route_epoch(s))
        && owner_still_here(s, answer.owner)
    {
        (answer.apply)(s);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shared_budget_verified_difference_has_compare_not_review_again() {
        assert!(matches!(
            rejection(&Cause::CheckFailed, true),
            (
                Frame::Stale("Someone changed the shared budget."),
                Some(Action::Compare)
            )
        ));
        assert!(matches!(
            rejection(&Cause::CheckFailed, false),
            (
                Frame::Offline("Alfonso couldn’t check the current shared budget.", true),
                Some(Action::ReviewAgain)
            )
        ));
        assert!(matches!(
            rejection(&Cause::OperatorRequired, false),
            (Frame::Offline(_, false), None)
        ));
    }
}
