//! The gate between a person's input and an operation that changes something
//! outside the app, such as answering an ask.
//!
//! The daemon will let the genuine app act without its own confirmation only
//! if the app acts on the person's real input alone. So a privileged control
//! acts only when:
//!
//! - the input is a press on it: the person's own pointer or keyboard, or an
//!   assistive press the computer has just confirmed (below). Not a click
//!   that merely brought the window forward, and not a double click or a
//!   held key repeating;
//! - the window has been active and unmoved for at least [`DWELL`], so a
//!   window raised under a press already on its way cannot be hit;
//! - the press authorizes exactly the operation the person saw, and the
//!   authorization is used once, within [`EXPIRY`], before anything else runs.
//!
//! A press that opens the system's folder picker can't show the whole
//! operation, because the picker gives its last detail later. Such a press
//! authorizes one operation of a named kind on a named target, whatever the
//! picker answers ([`Gate::authorize_pick`]). Only that picker's answer can
//! spend it, once, within [`PICK_EXPIRY`]: it carries the [`PickToken`]
//! the press gave.
//!
//! Whether an input came from hardware at all is the platform's to tell.
//! When the app can't report it, the daemon keeps asking for confirmation
//! where it needs that proof.
//!
//! A screen reader's or switch control's press isn't the person's own
//! pointer or keyboard, and another program that steers the screen can make
//! one too. So the gate refuses such a press ([`Press::Assistive`]) and
//! notes what it was for ([`Gate::take_unconfirmed`]). The app then has the
//! computer ask the person to confirm exactly that, and says so to the gate
//! ([`Gate::confirm_assistive`]); the same press again passes, once, within
//! [`EXPIRY`]. This holds for every operation, because every write
//! authorizes here, whichever part of the app hands the gate its press. The
//! only exceptions are in [`unasked`], each with its reason.

use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};

pub mod unasked;
use crate::wire::consent::DeclineOnce;

/// How long the window must have been active and unmoved before a press acts.
pub const DWELL: Duration = Duration::from_millis(500);

/// How long an authorization stays usable.
pub const EXPIRY: Duration = Duration::from_secs(10);

/// How long a press that opens the system's folder picker stays usable for
/// the change the picker's answer makes: long enough to find a folder, and
/// no longer.
pub const PICK_EXPIRY: Duration = Duration::from_secs(600);

/// How long the press that answers a paired computer's card waits for the
/// presence request that computer sends because of it
/// ([`Gate::press_expecting_presence`]).
pub const PRESENCE_EXPIRY: Duration = Duration::from_secs(10);

/// What a privileged control does, exactly as the person saw it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Operation {
    /// What kind of change, such as `ask.answer`.
    pub kind: &'static str,
    /// What it changes, such as the ask's id.
    pub target: String,
    /// The choice shown, such as an option's label.
    pub choice: String,
}

impl Operation {
    /// Ask macOS about exactly the permission and installed process shown.
    pub fn permission_request(
        row: &crate::wire::permission_setup::VerifiedRow,
        epoch: u64,
    ) -> Self {
        Self {
            kind: crate::wire::Op::PermissionRequest.name(),
            target: row.request_scope(epoch),
            choice: row.permission.as_str().to_owned(),
        }
    }

    /// End only the wait the question showed, even if the same part waits again.
    pub fn drain_now(run: &str, part: &str, module: &str, seq: u64, attempt: u64) -> Self {
        Self {
            kind: crate::wire::Op::SupervisorDrainNow.name(),
            target: module.to_owned(),
            choice: format!("{}:{run}:{seq}:{attempt}:{part}", run.len()),
        }
    }

    /// A persona override changes one package for one agent, not the shared package.
    pub fn persona_flow(agent: &str, package: &str, clear: bool) -> Self {
        Self {
            kind: crate::wire::Op::CorePersonaFlowsOverride.name(),
            target: format!("{}:{agent}{package}", agent.len()),
            choice: if clear { "clear" } else { "disabled" }.into(),
        }
    }

    /// Done (or Return) on a voice message: turn recording `recording` into
    /// text. It authorises that recording's engine choice, upload and job,
    /// once; Try again is a fresh press of the same operation.
    pub fn transcribe(recording: u64) -> Self {
        Self {
            kind: TRANSCRIBE,
            target: recording.to_string(),
            choice: String::new(),
        }
    }
}

/// The kind of [`Operation::transcribe`].
pub const TRANSCRIBE: &str = "voice.transcribe";

/// The kinds of [`Operation::full_review`].
pub const REVIEW_APPROVE: &str = "review.approve";
pub const REVIEW_DECLINE: &str = "review.decline";

/// The kinds of operation that answer an approval card. Each can allow what
/// the card asks for, so none passes before the end of the card was in sight
/// ([`Gate::set_unread`]).
const CARD_ANSWERS: &[&str] = &[
    "ask.answer",
    "grant.answer",
    "approval_key.first_allow",
    "vault_card.allow",
    "recovery_transfer.allow",
    "fleet_secret_card.allow",
    "settings_card.approve",
    "lasting_card.allow",
    "lasting_card.press",
];

impl Operation {
    /// Whether this answers an approval card, in whichever way.
    pub fn answers_card(&self) -> bool {
        CARD_ANSWERS.contains(&self.kind)
    }
}

/// What a request holds that is made anew at each press and says nothing of
/// the change: the key a module knows a repeated write by, and the time an
/// answer was given.
const MADE_AT_THE_PRESS: &[&str] = &["request_key", "requestKey", "answeredAt"];

impl Operation {
    /// Whether the person would see this and `other` as the same change.
    /// Some operations name their whole request, with what is
    /// [`MADE_AT_THE_PRESS`] in it. Only that may differ; otherwise no second
    /// press of theirs could ever match the first.
    fn same_change(&self, other: &Self) -> bool {
        self.kind == other.kind
            && self.target == other.target
            && (self.choice == other.choice || lasting(&self.choice) == lasting(&other.choice))
    }
}

/// `choice`, a request in JSON on each line or plain words, without what is
/// [`MADE_AT_THE_PRESS`].
fn lasting(choice: &str) -> Vec<Result<serde_json::Value, &str>> {
    fn strip(value: &mut serde_json::Value) {
        match value {
            serde_json::Value::Object(fields) => {
                fields.retain(|name, _| !MADE_AT_THE_PRESS.contains(&name.as_str()));
                fields.values_mut().for_each(strip);
            }
            serde_json::Value::Array(items) => items.iter_mut().for_each(strip),
            _ => {}
        }
    }
    choice
        .split('\n')
        .map(|line| {
            let mut value = serde_json::from_str(line).map_err(|_| line)?;
            strip(&mut value);
            Ok(value)
        })
        .collect()
}

/// The choice of a press that opens the system's picker, in the place of
/// what the picker will answer: the press is confirmed before that is known.
pub const PICKED_LATER: &str = "what the picker answers";

impl Operation {
    /// Approve or Decline on a full review, as one opening of its dialog drew
    /// it (`opening`), for one version of what may answer the review
    /// (`authority`). Both are numbers the app gives out, so the operation
    /// carries nothing of the review itself; a press drawn for another
    /// opening or an earlier authority never matches it.
    pub fn full_review(approve: bool, opening: u64, authority: u64) -> Self {
        Self {
            kind: if approve {
                REVIEW_APPROVE
            } else {
                REVIEW_DECLINE
            },
            target: opening.to_string(),
            choice: authority.to_string(),
        }
    }
}

/// The one system check of the person that Approve on a full review may
/// have open, across every window of the app and every source of reviews.
/// Approve takes it in the same step as its press ([`Gate::press_verifying`])
/// and gives it back when the check returns, so no other review's Approve
/// can open a second check meanwhile. Decline opens no check and never
/// needs it.
///
/// The check is held by the press's [`Verifying`] ticket itself, not by a
/// number kept here: this only looks at the ticket through a weak
/// reference. So the check stays taken exactly as long as the work that
/// carries the ticket may still open or finish the check, wherever that
/// work went, and is free again as soon as that work is dropped unfinished.
/// A window closing, a dialog closing or a review expiring frees nothing
/// while the work that holds the ticket still runs.
#[derive(Default)]
pub struct Verification {
    held: Weak<Owner>,
    issued: u64,
}

/// What a [`Verifying`] ticket owns: one press's claim on the check,
/// numbered only so that two tickets read apart in a test's output.
#[derive(Debug, PartialEq, Eq)]
struct Owner(u64);

/// The press that holds [`Verification`]. Only it gives the check back, so
/// the late result of an earlier press can't free a later press's check.
/// It can't be cloned: whoever has it owns the check, and dropping it gives
/// the check back, so work that is abandoned before it finishes can't leave
/// the check taken.
#[derive(Debug, PartialEq, Eq)]
pub struct Verifying(Arc<Owner>);

impl Verification {
    /// A check is open, or about to open, for some review's Approve: the
    /// ticket that took it still exists.
    pub fn busy(&self) -> bool {
        self.held.strong_count() > 0
    }

    /// Whether `ticket`'s press still holds the check.
    pub fn holds(&self, ticket: &Verifying) -> bool {
        // While `ticket` exists, its allocation can't be reused, so the same
        // address means the same ticket.
        std::ptr::eq(self.held.as_ptr(), Arc::as_ptr(&ticket.0))
    }

    /// The check `ticket`'s press opened has returned, or will never open.
    /// Returns whether that press still held it; a ticket that no longer
    /// holds it changes nothing.
    pub fn release(&mut self, ticket: &Verifying) -> bool {
        let holds = self.holds(ticket);
        if holds {
            self.held = Weak::new();
        }
        holds
    }
}

/// How a press reached a privileged control.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Press {
    /// A mouse, keyboard or touch press on the control.
    Direct,
    /// A press that isn't the person's own pointer or keyboard: a screen
    /// reader's, a switch control's or another program's. It passes only for
    /// what the computer's own check has just confirmed.
    Assistive,
    /// Not a direct press on the control: a click that only brought the
    /// window forward, a double click, or a held key repeating.
    Refused,
}

impl Press {
    /// Refuses the click that brought the window forward and any click after
    /// the first in a multi-click.
    pub fn of_pointer(first_mouse: bool, click_count: usize) -> Self {
        if first_mouse || click_count > 1 {
            Press::Refused
        } else {
            Press::Direct
        }
    }

    /// Refuses repeats from a held key.
    pub fn of_key(held: bool) -> Self {
        if held { Press::Refused } else { Press::Direct }
    }
}

/// Why a press did not act.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// The input was not a direct press on the control.
    NotAPress,
    /// The window was not active and unmoved for long enough.
    TooSoon,
    /// No authorization, or one for another operation, or an expired one.
    NotAuthorized,
    /// An assistive press for something the person hasn't confirmed to the
    /// computer. The gate keeps what it was for until the app asks
    /// ([`Gate::take_unconfirmed`]).
    Unconfirmed,
    /// An answer that allows something, on a card whose end wasn't in sight in
    /// the window yet ([`Gate::set_unread`]).
    Unread,
}

/// What the person confirmed to the computer, for the assistive press that
/// follows.
struct Confirmation {
    /// One operation, or every one of a press that makes several.
    operations: Vec<Operation>,
    /// A press has shown that it makes exactly this list, so each of its
    /// operations may now pass in turn ([`Gate::check_all`]).
    whole: bool,
    until: Instant,
}

struct Authorization {
    operation: Operation,
    issued: Instant,
    pressed_in: Option<u64>,
}

use crate::wire::{
    head_model::Selection,
    model_change::{Moment, Target as ModelTarget},
};

/// A selection pressed in a model picker. `scope` identifies the same
/// computer and route the picker was drawn for, not just the chat id.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModelPick {
    scope: String,
    id: String,
    quick: bool,
    selection: Selection,
}

impl ModelPick {
    pub fn new(scope: String, target: ModelTarget<'_>, selection: Selection) -> Self {
        let (id, quick) = match target {
            ModelTarget::Fonso(id) => (id, false),
            ModelTarget::QuickSession(id) => (id, true),
        };
        Self {
            scope,
            id: id.into(),
            quick,
            selection,
        }
    }

    fn target(&self) -> ModelTarget<'_> {
        if self.quick {
            ModelTarget::QuickSession(&self.id)
        } else {
            ModelTarget::Fonso(&self.id)
        }
    }

    /// What an explicit press authorizes. The basis is part of the choice
    /// just as the effort and the speed are.
    pub fn operation(&self, moment: &Moment) -> Operation {
        let (op, params) = self.target().write(&self.selection, moment);
        Operation {
            kind: op.name(),
            target: format!("{:?}", (&self.scope, &self.id)),
            choice: params.to_string(),
        }
    }
}

/// Only reads and facts belonging to the picker that holds the token can
/// resolve its press. A sheet offering a decision drops the token instead.
pub enum ModelPickAnswer<'a> {
    AtRest,
    TurnEnded,
    CostsNotOffered,
    Costs(&'a [u8]),
}

impl ModelPickAnswer<'_> {
    fn permits(self, pick: &ModelPick, moment: &Moment) -> bool {
        match self {
            Self::AtRest | Self::CostsNotOffered => *moment == Moment::Unspecified,
            Self::TurnEnded => matches!(moment, Moment::Unspecified | Moment::NextRun),
            Self::Costs(body) => {
                let Some(costs) = pick
                    .target()
                    .result(body)
                    .and_then(model_change::Costs::read)
                else {
                    return false;
                };
                !costs.ask
                    && costs.model.is_none_or(|model| {
                        model.provider == pick.selection.provider
                            && model.model == pick.selection.model
                    })
                    && match (costs.basis.as_deref(), moment) {
                        (None, Moment::NextRun) => true,
                        (Some(given), Moment::NextStep(sent)) => given == sent,
                        _ => false,
                    }
            }
        }
    }
}

/// One press for a model pick, distinct from a system picker or a write
/// whose whole operation is already visible at the press.
#[derive(Debug)]
pub struct ModelPickToken(Arc<()>);

struct AuthorizedModelPick {
    token: Arc<()>,
    pick: ModelPick,
    issued: Instant,
    window: u64,
}

/// What a press that opened the system's picker authorized: one operation
/// of `kind` on `target`, whatever the picker answers, for the picker that
/// holds the token numbered `token`.
struct Picking {
    token: u64,
    kind: &'static str,
    target: String,
    issued: Instant,
}

/// The one picker a press opened ([`Gate::authorize_pick`]). Only that
/// picker's answer holds it, and spending it uses it up, so no other answer
/// can spend what the press authorized, and that answer can spend it once.
#[derive(Debug, PartialEq, Eq)]
pub struct PickToken(u64);

/// The paired computer, and this desktop's pairing with it, that a card's
/// press expects a presence request from ([`Gate::press_expecting_presence`]).
/// A request is taken for that press only when it names exactly these.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PresenceFacts {
    /// The computer's transport fingerprint, which picks its watch.
    pub computer: String,
    /// The computer's static key, as its presence requests name it.
    pub remote: String,
    /// This desktop's device fingerprint there.
    pub device_fingerprint: String,
    pub pairing_id: String,
}

/// What a press that waits for a presence request was for. It decides what
/// the request's check shows on when the check opens straight from the
/// press, and what ends the wait.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Awaiting {
    /// Approve on the paired computer's approval card `id`, in the card's
    /// review round `round` when the card was listed at the press. That
    /// card alone shows the check its request opens, and only an answer to
    /// that round ends the press.
    Card { id: String, round: Option<u64> },
    /// A confirmed change to an Alfonso a paired computer holds, numbered
    /// by the app so the change's outcome can end the wait. No card shows
    /// its check.
    Details(u64),
}

/// A press that a window closing left unanswered: it can never let a
/// request through, since its window is gone, but until it is over it
/// still makes another press on its pairing ambiguous.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unanswered {
    pub facts: PresenceFacts,
    pub awaiting: Awaiting,
}

/// A press that waits for the presence request it may cause. It counts as
/// unanswered on its pairing until a request is taken for it or the app
/// learns it is over ([`Gate::keep_presence`]); only while `open` can a
/// request be taken for it without another press.
struct Expecting {
    facts: PresenceFacts,
    awaiting: Awaiting,
    issued: Instant,
    /// The press can still let one request through: the window and its
    /// dialog stayed as they were, and no other unanswered press on the
    /// same pairing overlapped it. It also stops [`PRESENCE_EXPIRY`] after
    /// the press.
    open: bool,
}

impl Expecting {
    fn lets_through(&self, facts: &PresenceFacts, now: Instant) -> bool {
        self.open && self.facts == *facts && now.duration_since(self.issued) <= PRESENCE_EXPIRY
    }
}

/// The active window's stability and the one outstanding authorization.
#[derive(Default)]
pub struct Gate {
    /// The window that is active, by its id, and since when it has been
    /// active and unmoved; none while no window of the app is active. With
    /// several windows, one can report becoming active before another reports
    /// becoming inactive, so a window going inactive clears this only when it
    /// is the one held.
    stable: Option<(u64, Instant)>,
    authorization: Option<Authorization>,
    model_pick: Option<AuthorizedModelPick>,
    /// What the press that opened the system's picker authorized, while
    /// that picker may still answer.
    picking: Option<Picking>,
    /// How many pickers a press has opened, which numbers each one's token.
    picks: u64,
    /// The presses in this window that wait for a presence request from a
    /// paired computer, while one may still arrive for them.
    expecting: Vec<Expecting>,
    /// A script is driving the window to take pictures of it, in a
    /// development build made for that, so no press is a person's and none
    /// is authorized. The pictures are taken from this computer's live
    /// data: a scripted key or click that lands on a control must never
    /// answer, send, dismiss or stop anything.
    looking_only: bool,
    /// What the computer's check confirmed, until the assistive press it
    /// was asked for uses it.
    confirmed: Option<Confirmation>,
    /// What the last assistive press was for, when it was refused because
    /// nobody had confirmed it.
    unconfirmed: Vec<Operation>,
    /// The app has no connection, as it said at the press being handled
    /// ([`Gate::set_connected`]).
    unconnected: bool,
    /// The press being handled answers a card the person hasn't seen whole, as
    /// the app said just before it ([`Gate::set_unread`]).
    unread: bool,
    /// The kinds that asked here since the app last looked, for its check
    /// that each has words for the question.
    #[cfg(debug_assertions)]
    heard: Vec<&'static str>,
    /// Tests pin the window as settled, whatever the test platform reports.
    #[cfg(any(test, feature = "test-support"))]
    pinned: bool,
}

impl Gate {
    /// Window `window` became active, or stopped being.
    pub fn set_active(&mut self, window: u64, active: bool, now: Instant) {
        #[cfg(any(test, feature = "test-support"))]
        if self.pinned {
            return;
        }
        if active {
            self.stable = Some((window, now));
        } else if self.stable.is_some_and(|(held, _)| held == window) {
            self.stable = None;
        } else {
            return;
        }
        self.authorization = None;
        self.model_pick = None;
        self.drop_confirmation();
        self.close_waits();
    }

    /// Window `window` moved or resized: if it is the active one, the dwell
    /// starts over.
    pub fn moved(&mut self, window: u64, now: Instant) {
        #[cfg(any(test, feature = "test-support"))]
        if self.pinned {
            return;
        }
        if let Some((held, since)) = &mut self.stable
            && *held == window
        {
            *since = now;
            self.authorization = None;
            self.model_pick = None;
            self.drop_confirmation();
            self.close_waits();
        }
    }

    /// The app brought the window forward itself, from a press in another
    /// of its windows. It waits out the dwell again from when it reports
    /// becoming active, as a window the person brought forward does, so a
    /// press already on its way when it came to the front can't act in it.
    /// An authorization it held goes too. This holds for a window a test
    /// pinned as settled as well: the app asked for it, not the platform.
    pub fn unsettle(&mut self) {
        #[cfg(any(test, feature = "test-support"))]
        {
            self.pinned = false;
        }
        self.stable = None;
        self.authorization = None;
        self.model_pick = None;
        self.drop_confirmation();
        self.close_waits();
    }

    /// The page for a copy of the app Subconscious doesn't recognise came up
    /// in place of everything the window showed. What earlier presses there
    /// allowed and nothing has used yet goes: an authorization, a picker's
    /// permission and a wait for a presence request. The window itself
    /// neither moved nor stopped being active, so its dwell goes on, and the
    /// first press on the page counts.
    pub fn drop_unused(&mut self) {
        self.authorization = None;
        self.model_pick = None;
        self.drop_confirmation();
        self.picking = None;
        self.close_waits();
    }

    /// A press on a control showing `operation` authorizes it once, if the
    /// window has been active and unmoved for [`DWELL`]. An assistive press
    /// also needs the person's confirmation of exactly this operation, which
    /// it uses up.
    pub fn authorize(
        &mut self,
        operation: Operation,
        press: Press,
        now: Instant,
    ) -> Result<(), Refusal> {
        self.authorize_inner(operation, press, now, false)
    }

    fn authorize_inner(
        &mut self,
        operation: Operation,
        press: Press,
        now: Instant,
        declines_once: bool,
    ) -> Result<(), Refusal> {
        self.authorization = None;
        self.model_pick = None;
        // Before the confirmation: the person isn't asked to confirm what the
        // window hasn't shown them.
        if std::mem::take(&mut self.unread) {
            return Err(Refusal::Unread);
        }
        self.check_press(press, now)?;
        self.check_confirmed(&operation, press, now, declines_once)?;
        self.authorization = Some(Authorization {
            operation,
            issued: now,
            pressed_in: self.stable.map(|(window, _)| window),
        });
        Ok(())
    }

    /// Lets `press`, which counts, go on for `operation`, if it is the
    /// person's own, if the computer just confirmed this operation, or if it
    /// is one of [`unasked`]. Any press ends a confirmation: the one it was
    /// for uses it, and any other drops it.
    fn check_confirmed(
        &mut self,
        operation: &Operation,
        press: Press,
        now: Instant,
        declines_once: bool,
    ) -> Result<(), Refusal> {
        #[cfg(debug_assertions)]
        if !self.heard.contains(&operation.kind) {
            self.heard.push(operation.kind);
        }
        let confirmed = self.confirmed.take();
        self.unconfirmed.clear();
        if press != Press::Assistive
            || declines_once
            || unasked::why(operation, !self.unconnected).is_some()
        {
            return Ok(());
        }
        let held = confirmed.filter(|held| {
            now <= held.until
                && (held.whole || held.operations.len() == 1)
                && held.operations[0].same_change(operation)
        });
        let Some(mut held) = held else {
            self.unconfirmed = vec![operation.clone()];
            return Err(Refusal::Unconfirmed);
        };
        held.operations.remove(0);
        if !held.operations.is_empty() {
            self.confirmed = Some(held);
        }
        Ok(())
    }

    /// For one press that makes several operations, before it authorizes
    /// them one after the other in this order: an assistive press goes on
    /// only if exactly this list was confirmed. Otherwise the whole list is
    /// noted, so the person is asked one question about all of it.
    pub fn check_all(
        &mut self,
        operations: &[Operation],
        press: Press,
        now: Instant,
    ) -> Result<(), Refusal> {
        self.check_press(press, now)?;
        if press != Press::Assistive || operations.len() < 2 {
            return Ok(());
        }
        if let Some(held) = &mut self.confirmed
            && now <= held.until
            && held.operations.len() == operations.len()
            && held
                .operations
                .iter()
                .zip(operations)
                .all(|(held, now)| held.same_change(now))
        {
            held.whole = true;
            return Ok(());
        }
        self.confirmed = None;
        self.unconfirmed = operations.to_vec();
        Err(Refusal::Unconfirmed)
    }

    /// The person confirmed `operations` to the computer: the next assistive
    /// press for exactly them passes, once, within [`EXPIRY`]. Only the code
    /// that opens the computer's check may call this, with what the check
    /// named (`src/source/screen_reader.rs`; a test holds the app to it).
    pub fn confirm_assistive(&mut self, operations: Vec<Operation>, now: Instant) {
        self.confirmed = (!self.looking_only && !operations.is_empty()).then(|| Confirmation {
            operations,
            whole: false,
            until: now + EXPIRY,
        });
    }

    /// What was confirmed no longer counts, and nothing is left to ask: the
    /// window shows something else now.
    pub fn drop_confirmation(&mut self) {
        self.confirmed = None;
        self.unconfirmed.clear();
    }

    /// Drops a check for this operation alone. A check for a list of
    /// operations must not turn into a check for a different list.
    pub fn drop_single_confirmation(&mut self, operation: &Operation) {
        if self.unconfirmed.as_slice() == std::slice::from_ref(operation) {
            self.unconfirmed.clear();
        }
        if self
            .confirmed
            .as_ref()
            .is_some_and(|held| held.operations.as_slice() == std::slice::from_ref(operation))
        {
            self.confirmed = None;
        }
    }

    /// Whether an assistive press for `operation` would pass now because the
    /// person confirmed it. A control that readies itself with one press and
    /// acts with the next takes such a press as the one that acts.
    pub fn confirms(&self, operation: &Operation, now: Instant) -> bool {
        self.confirmed.as_ref().is_some_and(|held| {
            now <= held.until
                && held.operations.len() == 1
                && held.operations[0].same_change(operation)
        })
    }

    /// Whether anything confirmed still waits for its press.
    pub fn holds_confirmation(&self) -> bool {
        self.confirmed.is_some()
    }

    /// What the last assistive press was for, if it was refused for want of
    /// a confirmation. Given once, to be asked about.
    pub fn take_unconfirmed(&mut self) -> Vec<Operation> {
        std::mem::take(&mut self.unconfirmed)
    }

    /// Whether [`Gate::take_unconfirmed`] has something to give.
    pub fn wants_confirmation(&self) -> bool {
        !self.unconfirmed.is_empty()
    }

    /// Whether the app has its connection, said at each press before the
    /// press comes here. Without one the check can't be asked, and a few
    /// operations pass unasked ([`unasked::WITHOUT_CONNECTION`]).
    pub fn set_connected(&mut self, connected: bool) {
        self.unconnected = !connected;
    }

    /// Whether the press that comes next is an answer that allows something on
    /// a card whose end wasn't in sight in this window yet. The app says it
    /// before every press it brings here, and the press uses it up: such an
    /// answer is refused, however it was pressed.
    pub fn set_unread(&mut self, unread: bool) {
        self.unread = unread;
    }

    /// The kinds that asked here since [`Gate::take_heard`].
    #[cfg(debug_assertions)]
    pub fn heard(&self) -> &[&'static str] {
        &self.heard
    }

    /// The kinds that asked here since the last call, for the app's check
    /// that it has words for each.
    #[cfg(debug_assertions)]
    pub fn take_heard(&mut self) -> Vec<&'static str> {
        std::mem::take(&mut self.heard)
    }

    /// Checks a preliminary press without authorizing or consuming a write.
    /// A confirmation control can use this for the press that only readies it.
    pub fn check_press(&self, press: Press, now: Instant) -> Result<(), Refusal> {
        if self.looking_only || press == Press::Refused {
            return Err(Refusal::NotAPress);
        }
        match self.stable {
            Some((_, since)) if now.duration_since(since) >= DWELL => Ok(()),
            _ => Err(Refusal::TooSoon),
        }
    }

    /// From now on nothing is authorized, and an authorization already given
    /// is dropped: a script drives the window from here, not a person.
    pub fn look_only(&mut self) {
        self.looking_only = true;
        self.authorization = None;
        self.model_pick = None;
        self.drop_confirmation();
        self.picking = None;
        self.close_waits();
    }

    /// Whether a script drives the window ([`Gate::look_only`]), so nothing
    /// the window does is the person's: a picture of a room must not move
    /// the person's read position there either, which is no press and so
    /// never asks the gate.
    pub fn looks_only(&self) -> bool {
        self.looking_only
    }

    /// A pending folder check can stop waiting as soon as the press expires.
    /// Only `consume` may release the write when the check answers.
    pub fn authorized(&self, operation: &Operation, now: Instant) -> bool {
        self.authorization
            .as_ref()
            .is_some_and(|a| a.operation == *operation && now.duration_since(a.issued) <= EXPIRY)
    }

    /// Uses the authorization for exactly `operation`, once.
    pub fn consume(&mut self, operation: &Operation, now: Instant) -> Result<(), Refusal> {
        let valid = self.authorized(operation, now);
        self.authorization = None;
        valid.then_some(()).ok_or(Refusal::NotAuthorized)
    }

    /// Binds the selection before its cost read. The usual window dwell and
    /// confirmation still apply, but the runner's answer can supply one
    /// opaque basis that the person could not have seen in the picker.
    pub fn authorize_model_pick(
        &mut self,
        pick: ModelPick,
        press: Press,
        now: Instant,
    ) -> Result<ModelPickToken, Refusal> {
        self.authorization = None;
        self.model_pick = None;
        if std::mem::take(&mut self.unread) {
            return Err(Refusal::Unread);
        }
        self.check_press(press, now)?;
        self.check_confirmed(&pick.operation(&Moment::Unspecified), press, now, false)?;
        let (window, _) = self.stable.ok_or(Refusal::NotAuthorized)?;
        let token = Arc::new(());
        self.model_pick = Some(AuthorizedModelPick {
            token: token.clone(),
            pick,
            issued: now,
            window,
        });
        Ok(ModelPickToken(token))
    }

    /// Uses the initial press once, for the same pick in the same window and
    /// only for a change that needs no decision from the person.
    pub fn consume_model_pick(
        &mut self,
        token: ModelPickToken,
        pick: &ModelPick,
        moment: &Moment,
        answer: ModelPickAnswer<'_>,
        now: Instant,
    ) -> Result<Operation, Refusal> {
        let held = self
            .model_pick
            .take_if(|held| Arc::ptr_eq(&held.token, &token.0))
            .ok_or(Refusal::NotAuthorized)?;
        if held.pick != *pick
            || self.stable.map(|(window, _)| window) != Some(held.window)
            || now.duration_since(held.issued) > EXPIRY
            || !answer.permits(pick, moment)
        {
            return Err(Refusal::NotAuthorized);
        }
        Ok(pick.operation(moment))
    }

    /// The picker was closed, or a decision sheet took over from its press.
    pub fn drop_model_pick(&mut self) {
        self.model_pick = None;
    }

    /// A grant press belongs to the window showing the review. A press from a
    /// different window is spent even though it cannot start the grant.
    pub(crate) fn consume_grant(
        &mut self,
        operation: &Operation,
        window: u64,
        now: Instant,
    ) -> Result<(), Refusal> {
        let owns_press = self.authorization.as_ref().and_then(|a| a.pressed_in) == Some(window);
        self.consume(operation, now)?;
        owns_press.then_some(()).ok_or(Refusal::NotAuthorized)
    }

    /// Authorizes and uses `operation` in one step, for a control whose action
    /// runs straight from the press.
    pub fn press(
        &mut self,
        operation: &Operation,
        press: Press,
        now: Instant,
    ) -> Result<(), Refusal> {
        self.authorize(operation.clone(), press, now)?;
        self.consume(operation, now)
    }

    /// Only a refusal proved by the approval reader can omit the check.
    /// A plain operation with the same kind or words cannot do so.
    pub fn press_decline_once(
        &mut self,
        decline: &DeclineOnce,
        press: Press,
        now: Instant,
    ) -> Result<(), Refusal> {
        self.authorize_inner(decline.operation().clone(), press, now, true)?;
        self.consume(decline.operation(), now)
    }

    pub(crate) fn authorize_permission_decline(
        &mut self,
        decline: crate::grant_approval::PermissionDecline<'_>,
        now: Instant,
    ) -> Result<(), Refusal> {
        self.authorize_inner(decline.operation().clone(), Press::Assistive, now, true)
    }

    /// Approve on a full review, whose answer opens the system's check of
    /// the person: the press is used for `operation`, as [`Gate::press`]
    /// does, and in the same step takes the app's one check
    /// ([`Verification`]). While another press holds the check, the press is
    /// refused before it authorizes anything, and the gate stays as it was.
    pub fn press_verifying(
        &mut self,
        operation: &Operation,
        press: Press,
        now: Instant,
        verification: &mut Verification,
    ) -> Result<Verifying, Refusal> {
        if verification.busy() {
            return Err(Refusal::NotAuthorized);
        }
        self.press(operation, press, now)?;
        verification.issued += 1;
        let ticket = Arc::new(Owner(verification.issued));
        verification.held = Arc::downgrade(&ticket);
        Ok(Verifying(ticket))
    }

    /// A press on a control that opens the system's picker authorizes one
    /// operation of `kind` on `target` whose choice is what the picker
    /// answers, which nobody can see before the press. It lasts while the
    /// window goes inactive behind the picker and comes back, for up to
    /// [`PICK_EXPIRY`]. Only the token returned spends it
    /// ([`Gate::consume_pick`]), and a later picker's press replaces it.
    pub fn authorize_pick(
        &mut self,
        kind: &'static str,
        target: String,
        press: Press,
        now: Instant,
    ) -> Result<PickToken, Refusal> {
        self.picking = None;
        self.check_press(press, now)?;
        let opens = Operation {
            kind,
            target: target.clone(),
            choice: PICKED_LATER.into(),
        };
        self.check_confirmed(&opens, press, now, false)?;
        self.picks += 1;
        self.picking = Some(Picking {
            token: self.picks,
            kind,
            target,
            issued: now,
        });
        Ok(PickToken(self.picks))
    }

    /// The picker holding `token` answered: uses what its press authorized
    /// for `operation`, which must be of the kind and on the target the
    /// press was for. A token of another picker spends nothing and leaves
    /// what this one authorized as it was.
    pub fn consume_pick(
        &mut self,
        token: PickToken,
        operation: &Operation,
        now: Instant,
    ) -> Result<(), Refusal> {
        match self.picking.take_if(|held| held.token == token.0) {
            Some(held)
                if held.kind == operation.kind
                    && held.target == operation.target
                    && now.duration_since(held.issued) <= PICK_EXPIRY =>
            {
                Ok(())
            }
            _ => Err(Refusal::NotAuthorized),
        }
    }

    /// The picker holding `token` was cancelled: what its press authorized
    /// goes.
    pub fn cancel_pick(&mut self, token: PickToken) {
        if self
            .picking
            .as_ref()
            .is_some_and(|held| held.token == token.0)
        {
            self.picking = None;
        }
    }

    /// What a picker was opened for went away, such as the page it changes:
    /// whatever a picker's press authorized goes, so its answer, when it
    /// comes, spends nothing.
    pub fn drop_pick(&mut self) {
        self.picking = None;
    }

    /// A press that may make a paired computer ask this desktop for the
    /// person's presence, such as Approve on a card that needs them or a
    /// confirmed change to an Alfonso that computer holds: the press is used
    /// for `operation`, as [`Gate::press`] does, and waits, for
    /// [`PRESENCE_EXPIRY`], for the one presence request that computer sends
    /// about it under this pairing, to be approved without another press
    /// ([`Gate::spend_presence`]). The system's own check of the person still
    /// comes before anything is signed; only the app's dialog is skipped.
    ///
    /// Presses on other pairings keep their own waits. A press on a pairing
    /// where another press here is still unanswered lets no request through,
    /// and neither does that other press from now on: a request names its
    /// pairing, not the press it follows, so which of the two it answers
    /// can't be told by when it comes. A press again for what an earlier
    /// press here on the same pairing waits for, such as the same card in
    /// the same round, takes that one's place.
    pub fn press_expecting_presence(
        &mut self,
        operation: &Operation,
        press: Press,
        facts: PresenceFacts,
        awaiting: Awaiting,
        now: Instant,
    ) -> Result<(), Refusal> {
        self.press(operation, press, now)?;
        self.expecting
            .retain(|held| held.awaiting != awaiting || held.facts != facts);
        let overlaps = self.awaiting_presence(&facts) > 0;
        if overlaps {
            self.overlap_presence(&facts);
        }
        self.expecting.push(Expecting {
            facts,
            awaiting,
            issued: now,
            open: !overlaps,
        });
        Ok(())
    }

    /// A presence request naming `facts` arrived on that computer's live
    /// watch: if exactly one press here is unanswered on that pairing and it
    /// still waits ([`Gate::awaited_presence`]), it is spent, once, as the
    /// authorization of `operation`, the approval of that request, which the
    /// caller uses at once; that press is then answered. A request for
    /// another computer or pairing spends nothing, one after the wait finds
    /// nothing, and one while two presses here are unanswered on its
    /// pairing leaves neither able to let a request through.
    pub fn spend_presence(
        &mut self,
        facts: &PresenceFacts,
        operation: Operation,
        now: Instant,
    ) -> Result<(), Refusal> {
        if self.awaiting_presence(facts) > 1 {
            self.overlap_presence(facts);
        }
        if self.looking_only || self.awaited_presence(facts, now).is_none() {
            return Err(Refusal::NotAuthorized);
        }
        self.expecting.retain(|held| !held.lets_through(facts, now));
        self.authorization = Some(Authorization {
            operation,
            issued: now,
            // A presence request is not a press on a window's grant review.
            pressed_in: None,
        });
        Ok(())
    }

    /// Whether a press here still waits for a presence request naming
    /// `facts`, without spending it.
    pub fn expects_presence(&self, facts: &PresenceFacts, now: Instant) -> bool {
        self.awaited_presence(facts, now).is_some()
    }

    /// What the press a presence request naming `facts` would spend now was
    /// for: none unless it is the one press here unanswered on that pairing
    /// and its wait lasts.
    pub fn awaited_presence(&self, facts: &PresenceFacts, now: Instant) -> Option<&Awaiting> {
        if self.awaiting_presence(facts) != 1 {
            return None;
        }
        self.expecting
            .iter()
            .find(|held| held.lets_through(facts, now))
            .map(|held| &held.awaiting)
    }

    /// How many presses here are unanswered on the pairing `facts` names,
    /// whether or not their wait lasts.
    pub fn awaiting_presence(&self, facts: &PresenceFacts) -> usize {
        self.expecting
            .iter()
            .filter(|held| held.facts == *facts)
            .count()
    }

    /// Another unanswered press on the pairing `facts` names, in this window
    /// or another, overlaps the ones here: none of them lets a request
    /// through any more, though each still counts as unanswered.
    pub fn overlap_presence(&mut self, facts: &PresenceFacts) {
        for held in &mut self.expecting {
            if held.facts == *facts {
                held.open = false;
            }
        }
    }

    /// The presses here that `closes` picks lost what made them a shortcut:
    /// the page of the dialog they were made on changed, or their answer
    /// came back but couldn't be read. None of them lets a request through
    /// any more, though each still counts as unanswered until it is over.
    pub fn close_presence(&mut self, mut closes: impl FnMut(&PresenceFacts, &Awaiting) -> bool) {
        for held in &mut self.expecting {
            if closes(&held.facts, &held.awaiting) {
                held.open = false;
            }
        }
    }

    /// Keeps the presses here that `keep` says may still be answered by a
    /// presence request, given their pairing and what each was for. The
    /// others are over: the card was answered or left its computer's list,
    /// the change came back, or the pairing or its watch went.
    pub fn keep_presence(&mut self, mut keep: impl FnMut(&PresenceFacts, &Awaiting) -> bool) {
        self.expecting
            .retain(|held| keep(&held.facts, &held.awaiting));
    }

    /// Whether any press here waits for a presence request or is still
    /// unanswered.
    pub fn holds_presence(&self) -> bool {
        !self.expecting.is_empty()
    }

    /// The window is closing: its presses can never let a request through,
    /// and are handed over, so that the app keeps counting each one still
    /// unanswered against its pairing.
    pub fn take_presence(&mut self) -> Vec<Unanswered> {
        self.expecting
            .drain(..)
            .map(|held| Unanswered {
                facts: held.facts,
                awaiting: held.awaiting,
            })
            .collect()
    }

    /// The dialog that showed the presses here changed or closed: none of
    /// them lets a request through any more. A request that arrives later
    /// is shown in the dialog, to be approved with a press. Each still
    /// counts as unanswered on its pairing until it is over
    /// ([`Gate::keep_presence`]), so a later press on that pairing can't
    /// take its request either.
    pub fn drop_presence(&mut self) {
        self.close_waits();
    }

    /// The window changed: no press here lets a request through any more.
    fn close_waits(&mut self) {
        for held in &mut self.expecting {
            held.open = false;
        }
    }

    /// A window that has been active and unmoved for longer than the dwell,
    /// and stays so, for tests that press controls.
    #[cfg(any(test, feature = "test-support"))]
    pub fn settled(now: Instant) -> Self {
        Self {
            stable: Some((0, now - DWELL * 2)),
            pinned: true,
            ..Self::default()
        }
    }

    /// A window that has just become active and stays inside the dwell for
    /// the whole test, for tests of the dwell. Its activation is placed an
    /// hour after `now`, which the gate reads as no time having passed, so a
    /// test slowed down by a busy machine cannot outlast the dwell.
    #[cfg(any(test, feature = "test-support"))]
    pub fn just_activated(now: Instant) -> Self {
        Self {
            stable: Some((0, now + Duration::from_secs(3600))),
            pinned: true,
            ..Self::default()
        }
    }
}

impl Operation {
    /// Restart in the dialog that asked about version `version`, in its
    /// opening numbered `opening`.
    pub fn restart_alfonso(version: &str, opening: u64) -> Self {
        Self {
            kind: "app.restart",
            target: version.to_owned(),
            choice: opening.to_string(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dropping_a_saved_reset_confirmation_preserves_other_operations() {
        let reset = Operation {
            kind: "usage.use_saved_reset",
            target: "codex/account".into(),
            choice: String::new(),
        };
        let other = Operation {
            target: "codex/other".into(),
            ..reset.clone()
        };
        let now = Instant::now();
        let mut gate = Gate::settled(now);
        gate.confirm_assistive(vec![other.clone()], now);
        gate.drop_single_confirmation(&reset);
        assert!(gate.confirms(&other, now));
        gate.confirm_assistive(vec![reset.clone()], now);
        gate.drop_single_confirmation(&reset);
        assert!(!gate.confirms(&reset, now));

        assert_eq!(
            gate.press(&other, Press::Assistive, now),
            Err(Refusal::Unconfirmed)
        );
        gate.drop_single_confirmation(&reset);
        assert_eq!(gate.take_unconfirmed(), [other]);
        assert_eq!(
            gate.press(&reset, Press::Assistive, now),
            Err(Refusal::Unconfirmed)
        );
        gate.drop_single_confirmation(&reset);
        assert!(!gate.wants_confirmation());
    }

    mod assistive;
    mod presence;
    mod verification;

    fn answer(choice: &str) -> Operation {
        Operation {
            kind: "ask.answer",
            target: "ask_1".into(),
            choice: choice.into(),
        }
    }

    #[test]
    fn done_on_a_voice_message_authorises_that_recording_once() {
        let start = Instant::now();
        let mut gate = Gate::settled(start);
        gate.authorize(Operation::transcribe(7), Press::Direct, start)
            .unwrap();
        assert_eq!(
            gate.consume(&Operation::transcribe(8), start),
            Err(Refusal::NotAuthorized),
            "another recording"
        );
        gate.authorize(Operation::transcribe(7), Press::Direct, start)
            .unwrap();
        assert_eq!(gate.consume(&Operation::transcribe(7), start), Ok(()));
        assert_eq!(
            gate.consume(&Operation::transcribe(7), start),
            Err(Refusal::NotAuthorized),
            "Try again needs its own press"
        );
        assert_eq!(
            gate.press(&Operation::transcribe(7), Press::Refused, start),
            Err(Refusal::NotAPress),
            "a held Return repeating"
        );
        assert_eq!(Operation::transcribe(7).kind, "voice.transcribe");
    }

    /// What was allowed in the workspace goes when a page hides it: an
    /// authorization, a picker's permission and a wait for a presence
    /// request. The window's dwell goes on, so the first press after counts.
    #[test]
    fn dropping_what_is_unused_leaves_the_dwell_running() {
        let start = Instant::now();
        let mut gate = Gate::default();
        gate.set_active(1, true, start);
        let pressed = start + DWELL;
        let facts = PresenceFacts {
            computer: "computer".into(),
            remote: "remote".into(),
            device_fingerprint: "device".into(),
            pairing_id: "pairing".into(),
        };
        gate.press_expecting_presence(
            &answer("Approve"),
            Press::Direct,
            facts.clone(),
            Awaiting::Details(1),
            pressed,
        )
        .unwrap();
        let picker = gate
            .authorize_pick("folder.set", "one".into(), Press::Direct, pressed)
            .unwrap();
        gate.authorize(answer("Yes"), Press::Direct, pressed)
            .unwrap();
        assert!(gate.expects_presence(&facts, pressed));

        gate.drop_unused();
        assert!(!gate.expects_presence(&facts, pressed));
        assert_eq!(
            gate.awaiting_presence(&facts),
            1,
            "a later press on that pairing can't take the request either"
        );
        let picked = Operation {
            kind: "folder.set",
            target: "one".into(),
            choice: "/work".into(),
        };
        assert_eq!(
            gate.consume_pick(picker, &picked, pressed),
            Err(Refusal::NotAuthorized)
        );
        assert_eq!(
            gate.consume(&answer("Yes"), pressed),
            Err(Refusal::NotAuthorized)
        );
        assert_eq!(gate.press(&answer("No"), Press::Direct, pressed), Ok(()));
    }

    /// An answer to a card that wasn't seen whole authorizes nothing, and
    /// neither uses up what the person confirmed nor asks them to confirm. The
    /// next press is judged on its own.
    #[test]
    fn an_answer_waits_until_the_end_of_its_card_was_in_sight() {
        let start = Instant::now();
        let mut gate = Gate::settled(start);
        for press in [Press::Direct, Press::Assistive] {
            gate.set_unread(true);
            assert_eq!(
                gate.press(&answer("Yes"), press, start),
                Err(Refusal::Unread)
            );
            assert!(!gate.wants_confirmation(), "{press:?}");
            assert_eq!(
                gate.consume(&answer("Yes"), start),
                Err(Refusal::NotAuthorized)
            );
        }
        gate.set_unread(false);
        assert_eq!(gate.press(&answer("Yes"), Press::Direct, start), Ok(()));
    }

    #[test]
    fn a_press_inside_the_dwell_does_not_act() {
        let start = Instant::now();
        let mut gate = Gate::default();
        gate.set_active(1, true, start);
        let early = start + DWELL / 2;
        assert_eq!(
            gate.press(&answer("Yes"), Press::Direct, early),
            Err(Refusal::TooSoon)
        );
        assert_eq!(
            gate.press(&answer("Yes"), Press::Direct, start + DWELL),
            Ok(())
        );
    }

    #[test]
    fn an_inactive_or_moved_window_starts_the_dwell_over() {
        let start = Instant::now();
        let mut gate = Gate::default();
        assert_eq!(
            gate.press(&answer("Yes"), Press::Direct, start),
            Err(Refusal::TooSoon),
            "never active"
        );
        gate.set_active(1, true, start);
        gate.moved(1, start + DWELL);
        assert_eq!(
            gate.press(&answer("Yes"), Press::Direct, start + DWELL + DWELL / 2),
            Err(Refusal::TooSoon)
        );
        gate.set_active(1, false, start + DWELL * 3);
        assert_eq!(
            gate.press(&answer("Yes"), Press::Direct, start + DWELL * 9),
            Err(Refusal::TooSoon)
        );
    }

    /// A window the app brought forward refuses presses until it has been
    /// active for the dwell, even one settled before, and loses an
    /// authorization it held.
    #[test]
    fn a_window_brought_forward_waits_out_the_dwell_again() {
        let start = Instant::now();
        let mut gate = Gate::settled(start);
        gate.authorize(answer("Yes"), Press::Direct, start).unwrap();
        gate.unsettle();
        assert_eq!(
            gate.consume(&answer("Yes"), start),
            Err(Refusal::NotAuthorized),
            "the authorization given before is gone"
        );
        assert_eq!(
            gate.press(&answer("Yes"), Press::Direct, start + DWELL * 4),
            Err(Refusal::TooSoon),
            "not active since it came forward"
        );
        gate.set_active(1, true, start + DWELL * 4);
        assert_eq!(
            gate.press(&answer("Yes"), Press::Direct, start + DWELL * 4 + DWELL / 2),
            Err(Refusal::TooSoon)
        );
        assert_eq!(
            gate.press(&answer("Yes"), Press::Direct, start + DWELL * 5),
            Ok(())
        );
    }

    #[test]
    fn another_windows_reports_do_not_reset_the_active_one() {
        let start = Instant::now();
        let mut gate = Gate::default();
        // Window 2 reports becoming active before window 1 reports going
        // inactive, as the platform may order them.
        gate.set_active(1, true, start);
        gate.set_active(2, true, start);
        gate.set_active(1, false, start);
        assert_eq!(
            gate.press(&answer("Yes"), Press::Direct, start + DWELL),
            Ok(()),
            "window 2 stays active"
        );
        // A window that is not active moving does not start the dwell over.
        gate.moved(1, start + DWELL);
        assert_eq!(
            gate.press(&answer("Yes"), Press::Direct, start + DWELL),
            Ok(())
        );
    }

    /// A window a script drives for pictures authorizes nothing, however
    /// settled it is and however direct the press looks, and loses an
    /// authorization a press gave just before.
    #[test]
    fn a_window_driven_for_pictures_authorizes_nothing() {
        let now = Instant::now();
        let mut gate = Gate::settled(now);
        assert_eq!(gate.authorize(answer("Yes"), Press::Direct, now), Ok(()));
        gate.look_only();
        assert_eq!(
            gate.consume(&answer("Yes"), now),
            Err(Refusal::NotAuthorized),
            "the authorization given before is gone"
        );
        for press in [Press::Direct, Press::Assistive] {
            assert_eq!(
                gate.press(&answer("Yes"), press, now),
                Err(Refusal::NotAPress)
            );
        }
    }

    #[test]
    fn a_direct_or_a_confirmed_assistive_press_authorizes_and_no_other() {
        let now = Instant::now();
        let mut gate = Gate::settled(now);
        assert_eq!(gate.press(&answer("Yes"), Press::Direct, now), Ok(()));
        gate.confirm_assistive(vec![answer("Yes")], now);
        assert_eq!(gate.press(&answer("Yes"), Press::Assistive, now), Ok(()));
        assert_eq!(
            gate.press(&answer("Yes"), Press::Assistive, now),
            Err(Refusal::Unconfirmed),
            "a confirmation counts once"
        );
        assert_eq!(
            gate.press(&answer("Yes"), Press::Refused, now),
            Err(Refusal::NotAPress)
        );
        // A screen reader's press waits out the dwell as a direct one does.
        let mut gate = Gate::just_activated(now);
        assert_eq!(
            gate.press(&answer("Yes"), Press::Assistive, now),
            Err(Refusal::TooSoon)
        );
    }

    #[test]
    fn checking_an_authorization_neither_spends_nor_extends_it() {
        let now = Instant::now();
        let mut gate = Gate::settled(now);
        gate.authorize(answer("Yes"), Press::Direct, now).unwrap();
        assert!(!gate.authorized(&answer("No"), now));
        assert!(gate.authorized(&answer("Yes"), now + EXPIRY));
        assert!(gate.consume(&answer("Yes"), now + EXPIRY).is_ok());
        assert!(!gate.authorized(&answer("Yes"), now + EXPIRY));
        gate.authorize(answer("Yes"), Press::Direct, now + EXPIRY)
            .unwrap();
        assert!(gate.authorized(&answer("Yes"), now + EXPIRY * 2));
        assert!(!gate.authorized(&answer("Yes"), now + EXPIRY * 2 + Duration::from_millis(1)));
    }

    #[test]
    fn an_authorization_acts_once_for_exactly_what_was_shown() {
        let now = Instant::now();
        let mut gate = Gate::settled(now);
        gate.authorize(answer("Yes"), Press::Direct, now).unwrap();
        assert_eq!(
            gate.consume(&answer("No"), now),
            Err(Refusal::NotAuthorized),
            "another choice"
        );
        // A refused consume spends the authorization too.
        assert_eq!(
            gate.consume(&answer("Yes"), now),
            Err(Refusal::NotAuthorized)
        );
        gate.authorize(answer("Yes"), Press::Direct, now).unwrap();
        assert_eq!(gate.consume(&answer("Yes"), now), Ok(()));
        assert_eq!(
            gate.consume(&answer("Yes"), now),
            Err(Refusal::NotAuthorized),
            "used twice"
        );
    }

    #[test]
    fn an_authorization_expires_and_is_dropped_when_the_window_changes() {
        let now = Instant::now();
        let mut gate = Gate::settled(now);
        gate.authorize(answer("Yes"), Press::Direct, now).unwrap();
        assert_eq!(
            gate.consume(&answer("Yes"), now + EXPIRY + Duration::from_millis(1)),
            Err(Refusal::NotAuthorized)
        );

        let start = Instant::now();
        let mut gate = Gate::default();
        gate.set_active(1, true, start);
        gate.authorize(answer("Yes"), Press::Direct, start + DWELL)
            .unwrap();
        gate.moved(1, start + DWELL);
        assert_eq!(
            gate.consume(&answer("Yes"), start + DWELL),
            Err(Refusal::NotAuthorized),
            "moved"
        );
        gate.set_active(1, true, start);
        gate.authorize(answer("Yes"), Press::Direct, start + DWELL)
            .unwrap();
        gate.set_active(1, false, start + DWELL);
        assert_eq!(
            gate.consume(&answer("Yes"), start + DWELL),
            Err(Refusal::NotAuthorized),
            "deactivated"
        );
    }

    fn presence_facts(computer: &str) -> PresenceFacts {
        PresenceFacts {
            computer: computer.into(),
            remote: "0101".into(),
            device_fingerprint: "34a3".into(),
            pairing_id: "pair:0".into(),
        }
    }

    fn approve(request: &str) -> Operation {
        Operation {
            kind: "presence.approve",
            target: request.into(),
            choice: "statement".into(),
        }
    }

    /// Approve on the card the tests press.
    fn card() -> Awaiting {
        Awaiting::Card {
            id: "card".into(),
            round: None,
        }
    }

    /// The press on a paired computer's card lets exactly one presence
    /// request from that computer through without another press, and the
    /// second request inside the wait finds nothing left.
    #[test]
    fn a_cards_press_lets_one_presence_request_through_once() {
        let now = Instant::now();
        let mut gate = Gate::settled(now);
        gate.press_expecting_presence(
            &answer("Allow"),
            Press::Direct,
            presence_facts("vm"),
            card(),
            now,
        )
        .unwrap();
        assert_eq!(
            gate.consume(&answer("Allow"), now),
            Err(Refusal::NotAuthorized),
            "the card's own answer is used by the press"
        );
        let later = now + Duration::from_secs(2);
        assert!(gate.expects_presence(&presence_facts("vm"), later));
        assert_eq!(
            gate.spend_presence(&presence_facts("vm"), approve("r1"), later),
            Ok(())
        );
        assert_eq!(gate.consume(&approve("r1"), later), Ok(()));
        assert_eq!(
            gate.spend_presence(&presence_facts("vm"), approve("r2"), later),
            Err(Refusal::NotAuthorized),
            "a second request inside the wait"
        );
        assert!(!gate.expects_presence(&presence_facts("vm"), later));
    }

    /// Only a request naming the same computer and pairing spends what the
    /// press left, and only within the wait; another computer's request
    /// leaves it for the right one.
    #[test]
    fn a_presence_wait_is_for_one_pairing_and_ten_seconds() {
        let now = Instant::now();
        let mut gate = Gate::settled(now);
        let press = |gate: &mut Gate| {
            gate.press_expecting_presence(
                &answer("Allow"),
                Press::Direct,
                presence_facts("vm"),
                card(),
                now,
            )
            .unwrap();
        };
        press(&mut gate);
        let other_pairing = PresenceFacts {
            pairing_id: "pair:1".into(),
            ..presence_facts("vm")
        };
        for facts in [presence_facts("studio"), other_pairing] {
            assert_eq!(
                gate.spend_presence(&facts, approve("r1"), now),
                Err(Refusal::NotAuthorized)
            );
        }
        assert_eq!(
            gate.spend_presence(&presence_facts("vm"), approve("r1"), now + PRESENCE_EXPIRY),
            Ok(()),
            "still the right one's at the end of the wait"
        );
        press(&mut gate);
        assert_eq!(
            gate.spend_presence(
                &presence_facts("vm"),
                approve("r1"),
                now + PRESENCE_EXPIRY + Duration::from_millis(1)
            ),
            Err(Refusal::NotAuthorized),
            "after the wait"
        );
    }

    /// A refused press leaves nothing to wait for, and the wait ends when the
    /// card's answer is final, the window changes, or a script drives it.
    #[test]
    fn a_presence_wait_ends_with_the_card_or_the_window() {
        let now = Instant::now();
        let mut gate = Gate::just_activated(now);
        assert_eq!(
            gate.press_expecting_presence(
                &answer("Allow"),
                Press::Direct,
                presence_facts("vm"),
                card(),
                now
            ),
            Err(Refusal::TooSoon)
        );
        assert!(!gate.expects_presence(&presence_facts("vm"), now));
        let ends: [fn(&mut Gate, Instant); 4] = [
            |gate, _| gate.drop_presence(),
            |gate, now| gate.set_active(0, false, now),
            |gate, now| gate.moved(0, now),
            |gate, _| gate.look_only(),
        ];
        for end in ends {
            let mut gate = Gate::default();
            gate.set_active(0, true, now);
            let at = now + DWELL;
            gate.press_expecting_presence(
                &answer("Allow"),
                Press::Direct,
                presence_facts("vm"),
                card(),
                at,
            )
            .unwrap();
            end(&mut gate, at);
            assert_eq!(
                gate.spend_presence(&presence_facts("vm"), approve("r1"), at),
                Err(Refusal::NotAuthorized)
            );
        }
    }

    fn folder(path: &str) -> Operation {
        Operation {
            kind: "set_workspace_root",
            target: "wk-studio".into(),
            choice: path.into(),
        }
    }

    /// The press that opens a picker authorizes what its answer does,
    /// whatever folder that is, and the window going inactive behind the
    /// system's picker and coming back, or moving, doesn't take it away.
    #[test]
    fn a_pickers_answer_spends_what_its_press_authorized_once() {
        let start = Instant::now();
        let mut gate = Gate::default();
        gate.set_active(1, true, start);
        let opened = start + DWELL;
        let token = gate
            .authorize_pick(
                "set_workspace_root",
                "wk-studio".into(),
                Press::Direct,
                opened,
            )
            .unwrap();
        let again = PickToken(token.0);
        gate.set_active(1, false, opened);
        gate.set_active(1, true, opened + EXPIRY * 2);
        gate.moved(1, opened + EXPIRY * 2);
        assert_eq!(
            gate.consume_pick(token, &folder("/a"), opened + EXPIRY * 3),
            Ok(())
        );
        assert_eq!(
            gate.consume_pick(again, &folder("/a"), opened + EXPIRY * 3),
            Err(Refusal::NotAuthorized),
            "a second answer"
        );
    }

    /// Only the answer of the picker the press opened spends what the press
    /// authorized: not a plain use, and not the token of another picker,
    /// neither of which takes it away from the picker it belongs to.
    #[test]
    fn a_pick_is_spent_only_with_its_own_token() {
        let now = Instant::now();
        let mut gate = Gate::settled(now);
        let token = gate
            .authorize_pick("set_workspace_root", "wk-studio".into(), Press::Direct, now)
            .unwrap();
        assert_eq!(
            gate.consume(&folder("/a"), now),
            Err(Refusal::NotAuthorized),
            "an answer without the picker's token"
        );
        assert_eq!(
            gate.consume_pick(PickToken(token.0 + 1), &folder("/a"), now),
            Err(Refusal::NotAuthorized),
            "another picker's token"
        );
        assert_eq!(gate.consume_pick(token, &folder("/a"), now), Ok(()));
    }

    /// A cancelled picker spends nothing, and neither does one whose page
    /// went away, one answering past its expiry, nor an answer for another
    /// target or kind.
    #[test]
    fn a_pick_cancelled_expired_or_elsewhere_spends_nothing() {
        let now = Instant::now();
        let mut gate = Gate::settled(now);
        let pick = |gate: &mut Gate| {
            gate.authorize_pick("set_workspace_root", "wk-studio".into(), Press::Direct, now)
                .unwrap()
        };
        let token = pick(&mut gate);
        gate.cancel_pick(PickToken(token.0));
        assert_eq!(
            gate.consume_pick(token, &folder("/a"), now),
            Err(Refusal::NotAuthorized),
            "an answer after cancel"
        );
        let token = pick(&mut gate);
        gate.drop_pick();
        assert_eq!(
            gate.consume_pick(token, &folder("/a"), now),
            Err(Refusal::NotAuthorized),
            "dropped"
        );
        let token = pick(&mut gate);
        assert_eq!(
            gate.consume_pick(
                token,
                &folder("/a"),
                now + PICK_EXPIRY + Duration::from_millis(1)
            ),
            Err(Refusal::NotAuthorized),
            "expired"
        );
        let token = pick(&mut gate);
        let elsewhere = Operation {
            target: "wk-annex".into(),
            ..folder("/a")
        };
        assert_eq!(
            gate.consume_pick(token, &elsewhere, now),
            Err(Refusal::NotAuthorized),
            "another workspace"
        );
        let token = pick(&mut gate);
        gate.look_only();
        assert_eq!(
            gate.consume_pick(token, &folder("/a"), now),
            Err(Refusal::NotAuthorized),
            "a window a script drives"
        );
        let mut gate = Gate::just_activated(now);
        assert_eq!(
            gate.authorize_pick("set_workspace_root", "wk-studio".into(), Press::Direct, now),
            Err(Refusal::TooSoon)
        );
    }
}
