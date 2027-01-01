//! The computer's check before a press that isn't the person's own pointer
//! or keyboard may change anything: a screen reader's press, another
//! program's, or a key with no physical code behind it. The window keeps the
//! original action; only a short description crosses the connection, never
//! the draft or the choice.
//!
//! The input gate refuses every such press unless the person has just
//! confirmed exactly what it does ([`alfonso_core::gate`]). There are two
//! ways to that confirmation, with one check between them:
//!
//! - **Any control:** the gate notes what the refused press was for. The
//!   window's next poll, in the same frame, opens the check for it
//!   ([`ask_about_refused`]). Once the person has confirmed, the window says
//!   so and the gate lets the same press through, once, within ten seconds.
//!   Nothing is pressed for the person: the control they press again looks
//!   at everything anew, as for any press.
//! - **A control that calls [`perform`]** keeps what it would do, and does
//!   it when the answer comes, without a second press. It passes the same
//!   gate with the same confirmation, given and used in one step.
//!
//! The check waits for its answer in the window that was pressed. Only that
//! window takes the answer, and only once it has been active and unmoved for
//! the gate's dwell again.
//!
//! Anything that changes what was reviewed ends the wait silently: the page
//! or a dialog or menu changing in that window, the target changing as the
//! window or the connection's arrivals show it, another window becoming
//! active, that window moving, closing or being driven by a script, and the
//! connection going or being replaced. Nothing is ever sent for an ended
//! check, and nothing it did is undone or redone: opening, waiting for or
//! ending a check never touches the gate's authorization. The same changes
//! end a confirmation that waits for its second press ([`settle`]).

use std::mem::Discriminant;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use alfonso_core::gate::{DWELL, EXPIRY, Operation, Press};
use alfonso_core::gate_words;
use alfonso_core::model::Model;
use rune::{Tx, WakeKey, Waker};
use subc_client_rs::AppConfirmScreenReaderOutcome as Outcome;
use tokio::sync::oneshot::{self, error::TryRecvError};
use tokio::task::AbortHandle;

use super::{Data, Link};
use crate::{
    dialog::Dialog,
    gate,
    shown::Shown,
    source::approval_key::grant::{self, GrantPress},
    state::{App, Which, WindowId},
};

use crate::panes::ask_dialog::sight;
use crate::source::approval_key::owner::GrantControl;

pub(crate) mod feedback;
#[cfg(test)]
pub(crate) mod played;
#[cfg(test)]
tests_in! { source: mod tests; }

const UNAVAILABLE: &str = "This computer can’t confirm the action right now. Nothing was sent.";
const NOT_SENT: &str = "Message not sent. The computer didn’t confirm the request.";
const CANCELLED: &str = "Action cancelled.";
const CONFIRMED: &str = "Confirmed. Press it again.";
const ALREADY_OPEN: &str = alfonso_core::panes::computer_check::ALREADY_OPEN;
/// How long a check waits for the system's answer.
const WAIT: Duration = Duration::from_secs(290);
/// Every check asks afresh: no answer may stand for a later action.
const REUSE: bool = false;
/// Whether a key press with no physical code counts as the person's own in a
/// window that plays no computer check. Rune's tests press keys that way.
/// Never outside this crate's own tests: a build with the `tooling` or
/// `test-support` feature is one that people can run. There only a window
/// of a test's own has it ([`Checks::codeless_test_window`]).
const CODELESS_KEYS_COUNT: bool = cfg!(test);
#[cfg(not(test))]
const _: () = assert!(!CODELESS_KEYS_COUNT);
/// The name of the check that any control's refused press opens. Such a
/// control has no name of its own in [`CONTROLS`].
const AGAIN: &str = "press-again";
/// The names a checked action gives the gate, which logs the name of a
/// press it refuses; so a name never carries an id or anything else of the
/// target.
const CONTROLS: &[&str] = &[
    "flow-uninstall",
    "flow-persona-switch",
    "permission-revoke",
    "permission-shared-revoke",
    "permissions-dismiss",
    "history-delete-confirm",
    "change-model",
    "plan-apply",
    "plan-apply-next-view",
    "create-room",
    "room-member-invite",
    "room-member-remove",
    "room-join",
    "room-leave",
    "room-adjourn",
    "room-post",
    "agent-dnd-set",
    "agent-dnd-clear",
    "agent-sleep",
    "agent-wake",
    "room-repair",
    "room-dismiss-rejection",
    "room-edit-rejection",
    "room-delete-rejection",
    "room-agree",
    "room-retry-post",
    "room-retry-agreement",
    "keep-for-later-send",
    "stop-keeping",
    "ask-open-again",
    "chat-send",
    "chat-retry",
    "chat-words-again",
    "chat-promote",
    "chat-take-back",
    "worker-control",
    "ask-answer",
    CARD_ANSWER,
    "ask-clarify",
    "ask-dismiss",
    "ask-form",
    "send-notes",
    "grant-answer",
    "review-setup-begin",
    "review-setup-confirm",
    "save-key-cost",
    crate::module_health::machine::START,
    crate::module_health::machine::CONTINUE,
    crate::module_health::machine::NO_KEY,
];

/// The first of the keys of a check's timers in its window. Each check has
/// its own pair, so a timer left from an ended check can neither replace
/// nor cancel the timers of the check after it.
const WAKES: u64 = 0x5352_4348_4b00_0000;

fn deadline_key(serial: u64) -> WakeKey {
    WakeKey::new(WAKES + serial * 2)
}

/// The timer that brings the pressed window back to write: at the end of
/// the gate's dwell, or in the frame after one whose input the write gave
/// way to.
fn dwell_key(serial: u64) -> WakeKey {
    WakeKey::new(WAKES + serial * 2 + 1)
}

/// The app's one outstanding computer check.
#[derive(Default)]
pub(crate) struct Checks {
    feedback: feedback::Feedback,
    pending: Option<Box<Pending>>,
    /// What a confirmation that waits for its second press depends on.
    confirmed: Option<Confirmed>,
    /// The refused press of this window came from a row of a menu, which has
    /// closed since ([`picked_from_menu`]).
    from_menu: Option<WindowId>,
    /// The control that received the assistive activation. A Click from
    /// accessibility need not give the clicked control keyboard focus.
    pressed: Option<(WindowId, String)>,
    /// Only the notice waits for the window to come back, never permission
    /// to send. A password prompt can still have focus when the check ends.
    owed: Option<(WindowId, Missed)>,
    /// How many checks have opened, which numbers each one's timers.
    opened: u64,
    #[cfg(test)]
    pub(crate) recorded: Option<Recorder>,
    /// The person confirms every question at once, in a test about what an
    /// assistive press does after that.
    #[cfg(test)]
    pub(crate) agrees: bool,
    /// This is a test's own window, whose keys carry no code: Rune plays a
    /// key into a window with no screen without one. Only
    /// [`crate::test_support`] sets it, on the windows it makes with no
    /// screen, and script/source-checks refuses any other place that does. So
    /// even a program built with `test-support` takes no such key for the
    /// person's.
    #[cfg(all(feature = "test-support", not(test)))]
    pub(crate) codeless_test_window: bool,
}

/// A confirmation held by the gate of `window`, and what that window showed
/// when it was given. The gate knows only the operations and the time.
struct Confirmed {
    window: WindowId,
    /// The connection the check went over.
    epoch: Option<u64>,
    shows: Shows,
    /// Set when the press came from a menu's row. The person must open that
    /// menu again to press the row again, so a menu opening ends nothing.
    from_menu: bool,
}

/// What a window shows, as far as a confirmation depends on it: its page,
/// how often it left one or opened a dialog, which kind of dialog is open,
/// and the version of its menu.
#[derive(PartialEq)]
struct Shows {
    view: String,
    departures: u64,
    dialog: Option<Discriminant<Dialog>>,
    menu: Option<u64>,
}

impl Shows {
    fn now(s: &App, window: WindowId, with_menu: bool) -> Self {
        let shown = s.windows.get(window);
        Self {
            view: s.view_of(window).id.clone(),
            departures: shown.departures,
            dialog: open_dialog(s, window),
            menu: with_menu.then(|| Shown::version(&shown.menu)),
        }
    }
}

fn open_dialog(s: &App, window: WindowId) -> Option<Discriminant<Dialog>> {
    Shown::peek(&s.windows.get(window).dialog)
        .as_ref()
        .map(std::mem::discriminant)
}

type Current = Box<dyn Fn(&App, WindowId) -> Option<Operation>>;
type Arrival = Box<dyn FnMut(&Data, &Model) -> bool>;

/// What a checked press acts on, as two tests of whether it still holds.
pub(crate) struct Target {
    current: Current,
    arrival: Arrival,
}

impl Target {
    /// `current` gives the exact operation the pressed control would offer
    /// now in the window that was pressed, or None once it no longer offers
    /// it. `arrival` says whether what the press reviewed still holds just
    /// after one change from the connection reached `Data`, before the model
    /// is built again from it; it should look past a change to anything
    /// else at little cost.
    pub(crate) fn new(
        current: impl Fn(&App, WindowId) -> Option<Operation> + 'static,
        arrival: impl FnMut(&Data, &Model) -> bool + 'static,
    ) -> Self {
        Self {
            current: Box::new(current),
            arrival: Box::new(arrival),
        }
    }
}

type Commit = Box<dyn FnOnce(&mut App, &mut Tx)>;
type PickModelCommit = Box<dyn FnOnce(&mut App, &mut Tx, alfonso_core::gate::ModelPickToken)>;

/// What a checked press does once it is admitted. Permission answers and
/// registration controls continue through the owners that use their gate
/// authorization, not through an ordinary control's write callback.
enum Continuation {
    /// Any control: the gate may let the next press for exactly these
    /// operations through, once. Nothing is done for the person.
    Again {
        operations: Vec<Operation>,
        from_menu: bool,
        focus: Option<String>,
    },
    Commit(Commit),
    CardAnswer(u64, Commit),
    ModelPick(alfonso_core::gate::ModelPick, PickModelCommit),
    Grant(GrantPress),
    GrantSetup(Box<GrantControl>),
}

/// Has the app poll once when a check for a permission review's answer
/// ends, however it ends, so the grant driver sees that the review is no
/// longer waiting for it. A check can end where nothing polls after it: in
/// another window's focus, a move, or this window's own last poll step.
struct WakeOnEnd(Option<Waker>);

impl Drop for WakeOnEnd {
    fn drop(&mut self) {
        if let Some(wake) = self.0.take() {
            wake();
        }
    }
}

/// The system's answer and when it reached the app, on the gate's clock.
pub(crate) struct Answer {
    outcome: Outcome,
    at: Instant,
}

struct Pending {
    serial: u64,
    window: WindowId,
    control: &'static str,
    epoch: u64,
    /// When the wait for the system's answer ends.
    until: Instant,
    /// The page the window showed, and how many times it had left a page
    /// or opened a dialog, at the press.
    view: String,
    departures: u64,
    /// The version of the window's menu, absent at the press. Any menu
    /// opening since changes it, even one closed again.
    menu: u64,
    /// When a confirmed answer stops counting: the gate's expiry after it
    /// arrived, or the end of the wait if that is sooner.
    return_by: Option<Instant>,
    /// When the timer the window set for the end of the gate's dwell fires.
    dwell_due: Option<Instant>,
    /// The clock of the frame whose queued input the write gave way to,
    /// once ([`poll`]).
    deferred: Option<f64>,
    /// An arrival from the connection changed the target, or the link went,
    /// since the press, even if a later arrival put it back.
    stale: bool,
    operation: Operation,
    target: Target,
    commit: Continuation,
    /// Set for a permission review's answer only.
    _ended: Option<WakeOnEnd>,
    answer: oneshot::Receiver<Answer>,
    delivered: Arc<AtomicBool>,
    prompt: Prompt,
}

/// The task that waits for the system's answer.
struct Prompt {
    task: Option<AbortHandle>,
    #[cfg(test)]
    cancelled: Option<Arc<AtomicBool>>,
}

impl Prompt {
    /// The answer came: there is nothing left to stop.
    fn answered(&mut self) {
        self.task = None;
        #[cfg(test)]
        {
            self.cancelled = None;
        }
    }
}

impl Drop for Prompt {
    /// Stops waiting for an answer to a check that ended. That stops the
    /// app's task only; the system's own check is the system's to close.
    fn drop(&mut self) {
        if let Some(task) = self.task.take() {
            task.abort();
        }
        #[cfg(test)]
        if let Some(cancelled) = self.cancelled.take() {
            cancelled.store(true, Ordering::Release);
        }
    }
}

impl Checks {
    pub(crate) fn pressed(&mut self, window: WindowId, control: &str) {
        self.pressed = Some((window, control.to_owned()));
    }

    fn take_pressed(&mut self, window: WindowId) -> Option<String> {
        if self
            .pressed
            .as_ref()
            .is_some_and(|(owner, _)| *owner == window)
        {
            self.pressed.take().map(|(_, key)| key)
        } else {
            None
        }
    }

    fn cancel_changed(&mut self) {
        if let Some(pending) = self.pending.take()
            && matches!(
                pending.commit,
                Continuation::CardAnswer(..) | Continuation::Grant(_)
            )
        {
            self.owed = Some((pending.window, Missed::RequestChanged));
        }
    }

    /// The window `window` became active at `at`, or stopped being. Another
    /// window becoming active ends the check. The window that was pressed
    /// coming back sets one timer, for when the gate's dwell ends, never
    /// past the check's deadline; while that window is away it keeps none.
    pub(crate) fn focus(&mut self, window: WindowId, active: bool, at: Instant, tx: &mut Tx) {
        // The gate of a window that goes inactive drops its confirmation
        // itself; another window becoming active may be reported first.
        if self
            .confirmed
            .as_ref()
            .is_some_and(|held| (held.window == window) != active)
        {
            self.confirmed = None;
        }
        let Some(pending) = self.pending.as_deref_mut() else {
            return;
        };
        if pending.window != window {
            if active {
                self.cancel_changed();
            }
            return;
        }
        let key = dwell_key(pending.serial);
        if !active {
            pending.dwell_due = None;
            tx.cancel_wake(key);
            return;
        }
        let deadline = pending.return_by.unwrap_or(pending.until);
        let wait = DWELL.min(deadline.saturating_duration_since(at));
        pending.dwell_due = Some(at + wait);
        tx.wake_after_key(key, wait);
        #[cfg(test)]
        if let Some(recorder) = &mut self.recorded {
            recorder.dwell_wakes += 1;
        }
    }

    /// Whether the check that opened as number `serial` still waits.
    pub(crate) fn waiting(&self, serial: u64) -> bool {
        self.pending.as_ref().is_some_and(|p| p.serial == serial)
    }

    pub(crate) fn moved(&mut self, window: WindowId) {
        if self
            .confirmed
            .as_ref()
            .is_some_and(|held| held.window == window)
        {
            self.confirmed = None;
        }
        if self.pending.as_ref().is_some_and(|p| p.window == window) {
            self.cancel_changed();
        }
    }

    /// One change from the connection reached `data`, before the model is
    /// built again. A change that makes the target differ, or that takes
    /// the link away, ends the check even if a later change in the same
    /// batch puts it back. Costs nothing while no check waits.
    pub(crate) fn arrived(&mut self, data: &Data, model: &Model) {
        let Some(pending) = self.pending.as_deref_mut().filter(|p| !p.stale) else {
            return;
        };
        if !data.link.is_connected()
            || data.sign_ins_transport_epoch != Some(pending.epoch)
            || !(pending.target.arrival)(data, model)
        {
            pending.stale = true;
        }
    }
}

/// Whether a press came from the person's own pointer or keyboard: a
/// direct press, not marked as a screen reader's, with a real pointer
/// location or an identified physical key behind it. A screen reader's
/// press needs the computer check even when a pointer or key comes with it,
/// and so does a key whose physical code is unknown.
pub(crate) fn hardware(press: Press, assistive: bool, point: bool, key: bool) -> bool {
    press == Press::Direct && !assistive && (point || key)
}

/// Whether the press `tx` is handling is the person's own ([`hardware`]).
pub(crate) fn persons_own(_s: &App, tx: &Tx) -> bool {
    let assistive = tx.assistive_press();
    let key = tx.physical_key().is_some();
    #[cfg(test)]
    let key = key || (CODELESS_KEYS_COUNT && _s.screen_reader.recorded.is_none());
    #[cfg(all(feature = "test-support", not(test)))]
    let key = key || _s.screen_reader.codeless_test_window;
    hardware(Press::Direct, assistive, tx.press_point().is_some(), key)
}

/// A press is about to be weighed in `window`: its gate learns whether the
/// app has its connection now, and drops a confirmation given for what the
/// window no longer shows.
pub(crate) fn settle(s: &mut App, which: impl Which) {
    let window = s.windows.id_of(which);
    let connected = s.data.link.is_connected();
    s.windows.get_mut(window).gate.set_connected(connected);
    drop_stale_confirmation(s, window);
    crate::pages::take_notice_down(s, window, CONFIRMED);
}

/// A reset that can only refresh the limits must not leave an earlier
/// assistive confirmation able to grant another activation after the read.
pub(super) fn drop_reset_confirmation(s: &mut App, operation: &Operation) {
    if s.screen_reader.pending.as_ref().is_some_and(|pending| {
        matches!(&pending.commit, Continuation::Again { operations, .. }
            if operations.as_slice() == std::slice::from_ref(operation))
    }) {
        s.screen_reader.pending = None;
    }
    for window in s.windows.iter_mut() {
        window.gate.drop_single_confirmation(operation);
    }
}

/// Ends the confirmation that `window`'s gate holds once the window shows
/// another page, dialog or menu than when it was given, once another window
/// has become active, or once the connection it came over has gone.
fn drop_stale_confirmation(s: &mut App, window: WindowId) {
    if !s.windows.get(window).gate.holds_confirmation() {
        return;
    }
    let stands = s.screen_reader.confirmed.as_ref().is_some_and(|held| {
        held.window == window
            && epoch(s) == held.epoch
            && held.shows == Shows::now(s, window, !held.from_menu)
    });
    if !stands {
        s.windows.get_mut(window).gate.drop_confirmation();
        s.screen_reader.confirmed = None;
    }
}

/// A row of a menu in `window` was picked and the menu has closed. If the
/// gate refused the row's press for want of a confirmation, the person will
/// have to open the menu again to press it again.
pub(crate) fn picked_from_menu(s: &mut App, window: WindowId) {
    if s.windows.has(window) && s.windows.get(window).gate.wants_confirmation() {
        s.screen_reader.from_menu = Some(window);
    }
}

fn epoch(s: &App) -> Option<u64> {
    if !matches!(*s.data.link, Link::Connected { .. }) {
        return None;
    }
    // A test plays the connection's part, saying only which epoch it is on.
    #[cfg(test)]
    let active = match &s.screen_reader.recorded {
        Some(recorder) => recorder.epoch,
        None => s.live.as_ref()?.consumer.get()?.current_epoch(),
    };
    #[cfg(not(test))]
    let active = s.live.as_ref()?.consumer.get()?.current_epoch();
    s.data
        .sign_ins_transport_epoch
        .filter(|e| *e != 0 && *e == active)
}

fn operation_epoch(s: &App, operation: &Operation) -> Option<u64> {
    if matches!(
        operation.kind,
        super::machine::REPLACE | super::machine::ANSWER
    ) {
        s.data.machine.scope_for(operation)?.status_epoch()
    } else {
        epoch(s)
    }
}

/// Hands the window the answer, or ends the wait without one, then raises
/// the flag that has a window other than the one pressed pass the wake on.
fn deliver(send: oneshot::Sender<Answer>, delivered: &AtomicBool, answer: Option<Answer>) {
    if let Some(answer) = answer {
        let _ = send.send(answer);
    }
    delivered.store(true, Ordering::Release);
}

fn ask(
    s: &mut App,
    operation: &Operation,
    summary: String,
    send: oneshot::Sender<Answer>,
    delivered: Arc<AtomicBool>,
) -> Option<Prompt> {
    #[cfg(test)]
    if let Some(recorder) = &mut s.screen_reader.recorded {
        let cancelled = Arc::new(AtomicBool::new(false));
        recorder.asks.push(Asked {
            summary,
            reuse: REUSE,
            reply: Some(send),
            delivered,
            cancelled: cancelled.clone(),
        });
        return Some(Prompt {
            task: None,
            cancelled: Some(cancelled),
        });
    }
    let live = s.live.as_ref()?;
    let machine = s.data.machine.scope_for(operation);
    let ordinary = if matches!(
        operation.kind,
        super::machine::REPLACE | super::machine::ANSWER
    ) {
        None
    } else {
        Some(live.consumer.get()?.clone())
    };
    let wake = live.out.waker.clone();
    let task = live.runtime.spawn(async move {
        let reply = if let Some(machine) = machine {
            machine.confirm(&summary, REUSE).await
        } else if let Some(consumer) = ordinary {
            consumer
                .app_confirm_screen_reader(&summary, REUSE)
                .await
                .ok()
        } else {
            None
        };
        // When the answer arrived, on the gate's clock, so an answer the
        // window takes late gets no fresh time to be used in.
        let answer = reply.map(|outcome| Answer {
            outcome,
            at: Instant::now(),
        });
        deliver(send, &delivered, answer);
        wake();
    });
    Some(Prompt {
        task: Some(task.abort_handle()),
        #[cfg(test)]
        cancelled: None,
    })
}

/// Says `words` in the window `tx` runs in, on its line that goes by itself
/// and to a screen reader. Not everyone who presses this way has one: the
/// keys of a remote desktop or an on-screen keyboard come without a physical
/// code as well, and that person would wait for what a second press does.
fn speak(s: &mut App, tx: &mut Tx, words: &'static str) {
    #[cfg(test)]
    if let Some(recorder) = &mut s.screen_reader.recorded {
        recorder
            .spoken
            .push((s.windows.id_of(tx.window_key()), words));
    }
    if words == CONFIRMED {
        // As long as the press it asks for counts.
        crate::pages::notify_for(s, words.into(), EXPIRY.as_secs_f64(), tx);
    } else {
        crate::pages::notify(s, words.into(), tx);
    }
}

/// A live-region line that does not change anything on screen.
pub(crate) fn announce(s: &mut App, tx: &mut Tx, words: &str) {
    #[cfg(test)]
    if let Some(recorder) = &mut s.screen_reader.recorded {
        recorder.announced.push(words.to_owned());
    }
    let _ = s;
    tx.announce(words, rune::LiveRegion::Polite);
}

enum Validity {
    Holds,
    /// Something changed what was reviewed: the check ends silently.
    Stale,
    /// The check ran out of time: its window hears so.
    Expired,
}

fn validity(s: &App, pending: &Pending, now: Instant) -> Validity {
    let Some(owner) = s.windows.find(pending.window) else {
        return Validity::Stale;
    };
    if pending.stale
        || owner.gate.looks_only()
        || operation_epoch(s, &pending.operation) != Some(pending.epoch)
        || owner.departures != pending.departures
        || Shown::version(&owner.menu) != pending.menu
        || s.view_of(pending.window).id != pending.view
        || (pending.target.current)(s, pending.window).as_ref() != Some(&pending.operation)
    {
        return Validity::Stale;
    }
    if now >= pending.return_by.unwrap_or(pending.until) {
        return Validity::Expired;
    }
    Validity::Holds
}

/// Ends the outstanding check if it no longer holds: silently when
/// something changed, or owing its window the unavailable line when it
/// ran out of time.
fn sweep(s: &mut App, now: Instant) {
    let verdict = match &s.screen_reader.pending {
        Some(pending) => validity(s, pending, now),
        None => return,
    };
    match verdict {
        Validity::Holds => {}
        Validity::Stale => s.screen_reader.cancel_changed(),
        Validity::Expired => {
            if let Some(pending) = s.screen_reader.pending.take() {
                s.screen_reader.owed = Some((pending.window, Missed::for_check(&pending)));
            }
        }
    }
}

/// A control calls this only on its final press, with the kind of that
/// press, counted once. A press from the person's own pointer or keyboard
/// passes the gate and runs `commit` at once; any other press asks the
/// computer check first, describing the action in `summary`, and `commit`
/// runs only after a confirmed answer, in the window that was pressed. The
/// continuation runs at most once and is never a second button press.
pub(crate) fn perform(
    s: &mut App,
    tx: &mut Tx,
    control: &'static str,
    summary: String,
    press: Press,
    target: Target,
    commit: impl FnOnce(&mut App, &mut Tx) + 'static,
) {
    checked(
        s,
        tx,
        control,
        summary,
        press,
        target,
        Continuation::Commit(Box::new(commit)),
    );
}

const CARD_ANSWER: &str = "approval-answer";

/// Keeps the final press on a card's answer. The answer handler spends the
/// confirmation by its own route, which can include waiting for a paired
/// computer's request to verify the person.
pub(crate) fn card_answer(
    s: &mut App,
    tx: &mut Tx,
    opening: u64,
    target: Target,
    answer: impl FnOnce(&mut App, &mut Tx) + 'static,
) {
    let window = s.windows.id_of(tx.window_key());
    let Some(operation) = (target.current)(s, window) else {
        return;
    };
    if sight::withholds(s, window, &operation) {
        return;
    }
    let Some(summary) = gate_words::sentence(&[operation], &super::gate_names::Names(s)) else {
        return;
    };
    checked(
        s,
        tx,
        CARD_ANSWER,
        summary,
        Press::Assistive,
        target,
        Continuation::CardAnswer(opening, Box::new(answer)),
    );
}

pub(crate) fn answering_card(s: &App, window: WindowId, opening: u64) -> bool {
    s.screen_reader.pending.as_ref().is_some_and(|pending| {
        pending.window == window
            && matches!(&pending.commit, Continuation::CardAnswer(held, _) if *held == opening)
    })
}

/// Names the Fonso and selection without describing the internal destination.
pub(crate) fn fonso_model_summary(
    s: &App,
    agent: &str,
    model: &alfonso_core::wire::head_model::Selection,
) -> String {
    gate_words::fonso_model(agent, model, &super::gate_names::Names(s))
}

/// A checked Fonso picker press can hold its selection while the costs are read.
pub(crate) fn pick_model(
    s: &mut App,
    tx: &mut Tx,
    control: &'static str,
    summary: String,
    target: Target,
    pick: alfonso_core::gate::ModelPick,
    commit: impl FnOnce(&mut App, &mut Tx, alfonso_core::gate::ModelPickToken) + 'static,
) {
    let press = s.press_kind(control, tx);
    checked(
        s,
        tx,
        control,
        summary,
        press,
        target,
        Continuation::ModelPick(pick, Box::new(commit)),
    );
}

/// The computer check shared by all checked presses.
fn checked(
    s: &mut App,
    tx: &mut Tx,
    control: &'static str,
    summary: String,
    press: Press,
    target: Target,
    commit: Continuation,
) {
    debug_assert!(
        CONTROLS.contains(&control),
        "{control} is not a check's name"
    );
    let window = s.windows.id_of(tx.window_key());
    let now = gate::now(s);
    let Some(operation) = (target.current)(s, window) else {
        return;
    };
    if !counts(s, tx, window, press, now) {
        return;
    }
    if s.confirmed(window, &operation, press)
        || hardware(
            press,
            tx.assistive_press(),
            tx.press_point().is_some(),
            tx.physical_key().is_some(),
        )
    {
        // The person's own press ends any check still waiting, so a later
        // answer to it can neither pass the gate nor send.
        s.screen_reader.pending = None;
        if control == "chat-send" && s.screen_reader.owed == Some((window, Missed::Send)) {
            s.screen_reader.owed = None;
        }
        admit_and_continue(s, tx, window, control, &operation, press, commit);
        return;
    }
    open(s, tx, window, control, summary, operation, target, commit);
}

/// Opens the check for a press in `window` that counts and isn't the
/// person's own, or says why none opens.
#[allow(clippy::too_many_arguments)]
fn open(
    s: &mut App,
    tx: &mut Tx,
    window: WindowId,
    control: &'static str,
    summary: String,
    operation: Operation,
    target: Target,
    commit: Continuation,
) {
    let now = gate::now(s);
    if s.screen_reader.pending.is_some() {
        // The check already open goes on as it was, a permission review's
        // too: this press changes nothing.
        speak(s, tx, ALREADY_OPEN);
        return;
    }
    let until = now + WAIT;
    let summary = summary.split_whitespace().collect::<Vec<_>>().join(" ");
    let (send, answer) = oneshot::channel();
    let delivered = Arc::new(AtomicBool::new(false));
    let Some((epoch, prompt)) = operation_epoch(s, &operation)
        .filter(|_| (1..=200).contains(&summary.chars().count()))
        .and_then(|epoch| ask(s, &operation, summary, send, delivered.clone()).map(|p| (epoch, p)))
    else {
        speak(s, tx, UNAVAILABLE);
        if let Continuation::Grant(grant) = commit {
            grant::check_refused(s, &grant);
        }
        return;
    };
    s.screen_reader.opened += 1;
    s.screen_reader.owed = None;
    let serial = s.screen_reader.opened;
    let ended = match &commit {
        Continuation::Grant(grant) => {
            grant::check_opened(s, grant, serial);
            Some(WakeOnEnd(s.poll_waker()))
        }
        Continuation::Again { .. }
        | Continuation::Commit(_)
        | Continuation::CardAnswer(..)
        | Continuation::ModelPick(..)
        | Continuation::GrantSetup(_) => None,
    };
    let pressed = s.windows.get(window);
    let pending = Pending {
        serial,
        window,
        control,
        epoch,
        until,
        view: s.view_of(window).id.clone(),
        departures: pressed.departures,
        menu: Shown::version(&pressed.menu),
        return_by: None,
        dwell_due: None,
        deferred: None,
        stale: false,
        operation,
        target,
        commit,
        _ended: ended,
        answer,
        delivered,
        prompt,
    };
    s.screen_reader.pending = Some(Box::new(pending));
    tx.wake_after_key(deadline_key(serial), WAIT);
}

/// Passes the press through the gate of `window` and continues: an
/// ordinary control's write runs if the gate used the press up for it; a
/// permission review's answer is authorized at the gate and handed to the
/// grant driver in the same call, whose rules use the authorization once.
fn admit_and_continue(
    s: &mut App,
    tx: &mut Tx,
    window: WindowId,
    control: &'static str,
    operation: &Operation,
    press: Press,
    commit: Continuation,
) {
    if press == Press::Assistive && !matches!(commit, Continuation::Again { .. }) {
        // The person confirmed this very operation just now, and it is used
        // below in this same call.
        let now = gate::now(s);
        s.screen_reader.confirmed = None;
        s.windows
            .get_mut(window)
            .gate
            .confirm_assistive(vec![operation.clone()], now);
    }
    match commit {
        Continuation::Again {
            operations,
            from_menu,
            focus,
        } => return press_again(s, tx, window, operations, from_menu, focus),
        Continuation::Commit(commit) => {
            if admit(s, window, control, operation, press) {
                commit(s, tx);
            }
        }
        Continuation::CardAnswer(_, answer) => answer(s, tx),
        Continuation::ModelPick(pick, commit) => {
            if let Some(token) = s.authorizes_model_pick_press(window, pick, press) {
                #[cfg(test)]
                if let Some(recorder) = &mut s.screen_reader.recorded {
                    recorder.admitted.push(press);
                }
                commit(s, tx, token);
            }
        }
        Continuation::Grant(grant) => admit_grant(s, window, operation, press, grant, None),
        Continuation::GrantSetup(setup) => setup.admit(s, window, operation, press),
    }
    if press == Press::Assistive && s.windows.has(window) {
        // Where a rule let the write go before it came to the gate, the
        // confirmation ends unused, and nothing is asked a second time.
        s.windows.get_mut(window).gate.drop_confirmation();
    }
}

/// The person confirmed `operations`: the gate of `window` lets the next
/// press for exactly them through, and the window says to press again.
fn press_again(
    s: &mut App,
    tx: &mut Tx,
    window: WindowId,
    operations: Vec<Operation>,
    from_menu: bool,
    focus: Option<String>,
) {
    let epoch = epoch(s);
    let now = gate::now(s);
    s.windows
        .get_mut(window)
        .gate
        .confirm_assistive(operations, now);
    s.screen_reader.confirmed = Some(Confirmed {
        window,
        epoch,
        shows: Shows::now(s, window, !from_menu),
        from_menu,
    });
    if let Some(focus) = focus {
        tx.focus(focus, true);
    }
    speak(s, tx, CONFIRMED);
}

/// Opens the check for what the gate of `window` refused an assistive press
/// since the last poll, if anything. Whether it did or said something.
fn ask_about_refused(s: &mut App, tx: &mut Tx, window: WindowId) -> bool {
    #[cfg(debug_assertions)]
    check_words(s, window);
    let from_menu = s.screen_reader.from_menu.take() == Some(window);
    let pressed = s.screen_reader.take_pressed(window);
    if !s.windows.get(window).gate.wants_confirmation() {
        return false;
    }
    let operations = s.windows.get_mut(window).gate.take_unconfirmed();
    let focus = if from_menu {
        None
    } else {
        pressed.or_else(|| tx.focused().map(str::to_owned))
    };
    let (Some(first), Some(summary)) = (
        operations.first().cloned(),
        gate_words::sentence(&operations, &super::gate_names::Names(s)),
    ) else {
        speak(s, tx, UNAVAILABLE);
        return true;
    };
    #[cfg(test)]
    if s.screen_reader.agrees {
        press_again(s, tx, window, operations, from_menu, focus);
        return true;
    }
    let (dialog, asked) = (open_dialog(s, window), first.clone());
    open(
        s,
        tx,
        window,
        AGAIN,
        summary,
        first,
        // The press that follows looks at everything the control acts on, so
        // the wait depends only on the window still showing the same.
        Target::new(
            move |s, which| (open_dialog(s, which) == dialog).then(|| asked.clone()),
            |_, _| true,
        ),
        Continuation::Again {
            operations,
            from_menu,
            focus,
        },
    );
    true
}

/// A development build stops at the first press of a control whose kind of
/// operation has no words for the check's question, whoever pressed it, so
/// that a new control can't be left without them.
#[cfg(debug_assertions)]
fn check_words(s: &mut App, window: WindowId) {
    if s.windows.get(window).gate.heard().is_empty() {
        return;
    }
    for kind in s.windows.get_mut(window).gate.take_heard() {
        // A test may name an operation nothing in the app has.
        #[cfg(test)]
        if kind.starts_with("test.") {
            continue;
        }
        assert!(
            gate_words::covers(kind),
            "{kind} has no words for the computer's question (alfonso_core::gate_words)"
        );
    }
}

/// Whether the press `tx` is handling in `window` counts at all: not a held
/// key's repeat, not under an open menu, and one the window's gate would
/// take. Ends the outstanding check first if it no longer holds.
fn counts(s: &mut App, tx: &Tx, window: WindowId, press: Press, now: Instant) -> bool {
    let pressed = s.windows.get(window);
    if tx.key_repeat() || pressed.menu.is_some() || pressed.gate.check_press(press, now).is_err() {
        return false;
    }
    sweep(s, now);
    true
}

/// The control a permission review's answer is checked and gated under,
/// for both decisions.
pub(crate) const GRANT_ANSWER: &str = "grant-answer";

/// A press on a permission review's answer row, as [`perform`] takes an
/// ordinary control's: the same gate, the same rules for what counts as a
/// press, the same computer check. What it acts on is the row `grant`
/// names, which the grant driver holds; nothing but the window and the
/// row's binding crosses here.
///
/// A press from the person's own pointer or keyboard is authorized at the
/// window's gate without using it up, and in the same call the driver hands
/// that gate to the grant answer rules, which use it once. Any other press
/// first asks the computer check, for either answer, and the same happens
/// once the check is confirmed, if the row and what it was for still hold.
pub(crate) fn perform_grant(s: &mut App, tx: &mut Tx, press: Press, grant: GrantPress) {
    let window = s.windows.id_of(tx.window_key());
    // Nobody is asked to confirm an Allow whose review they haven't seen to
    // its end; a Decline never waits.
    if grant::allows(s, window, &grant) && sight::unread(s, window) {
        return;
    }
    let Some((summary, target)) = grant::checked(s, window, &grant) else {
        return;
    };
    checked(
        s,
        tx,
        GRANT_ANSWER,
        summary,
        press,
        target,
        Continuation::Grant(grant),
    );
}

pub(crate) fn perform_grant_decline_once(
    s: &mut App,
    tx: &mut Tx,
    grant: GrantPress,
    decline: &alfonso_core::wire::consent::DeclineOnce,
) {
    let window = s.windows.id_of(tx.window_key());
    let now = gate::now(s);
    if counts(s, tx, window, Press::Assistive, now)
        && let Some(operation) = grant::operation(s, window, &grant)
    {
        admit_grant(
            s,
            window,
            &operation,
            Press::Assistive,
            grant,
            Some(decline),
        );
    }
}

/// A checked registration press leaves the gate spend with the shared
/// registration rules. It never uses the permission answer's continuation.
pub(crate) fn perform_grant_setup(s: &mut App, tx: &mut Tx, press: Press, setup: GrantControl) {
    let window = s.windows.id_of(tx.window_key());
    let Some((summary, target)) = setup.check_target(s, window) else {
        return;
    };
    checked(
        s,
        tx,
        setup.control(),
        summary,
        press,
        target,
        Continuation::GrantSetup(Box::new(setup)),
    );
}

/// Authorizes `operation` at the gate of `window` for the press, without
/// using the authorization, then has the grant driver spend it through the
/// rules in the same call. Everything that spending needs is checked first,
/// so an authorization is never left behind for a later press.
fn admit_grant(
    s: &mut App,
    window: WindowId,
    operation: &Operation,
    press: Press,
    grant: GrantPress,
    decline: Option<&alfonso_core::wire::consent::DeclineOnce>,
) {
    if !grant::ready(s, window, &grant, operation) {
        return;
    }
    crate::source::settings_reads::shared::window_unsettled(s, window);
    let now = gate::now(s);
    // The operation itself doesn't say which answer it is.
    let unread = grant::allows(s, window, &grant) && sight::unread(s, window);
    s.windows.get_mut(window).gate.set_unread(unread);
    let authorized = match decline {
        Some(decline) => grant::authorize_decline_once(s, window, &grant, decline, now),
        None => s
            .windows
            .get_mut(window)
            .gate
            .authorize(operation.clone(), press, now),
    };
    if let Err(refusal) = authorized {
        alfonso_core::log_line!("gate: the press on {GRANT_ANSWER} did nothing: {refusal:?}");
        return;
    }
    crate::source::approval_key::first_allow::window_unsettled(s, window);
    #[cfg(test)]
    {
        gate::passed(operation.clone());
        if let Some(recorder) = &mut s.screen_reader.recorded {
            recorder.admitted.push(press);
        }
    }
    grant::start(s, window, grant, operation, now);
}

/// Each window's poll: says a line owed to this window, ends a check that
/// no longer holds, and in the window that was pressed takes the answer and
/// writes once it may.
pub(crate) fn poll(s: &mut App, tx: &mut Tx) -> bool {
    let here = s.windows.id(tx.window_key());
    let now = gate::now(s);
    sweep(s, now);
    let mut spoke = false;
    if let Some(window) = here {
        drop_stale_confirmation(s, window);
        spoke = ask_about_refused(s, tx, window);
    }
    if let Some((owner, missed)) = s.screen_reader.owed {
        if !s.windows.has(owner) {
            s.screen_reader.owed = None;
        } else if here == Some(owner) && missed.can_speak(s, owner) {
            s.screen_reader.owed = None;
            missed.speak(s, tx);
            spoke = true;
        }
    }
    let Some(mut pending) = s.screen_reader.pending.take() else {
        return spoke;
    };
    if here != Some(pending.window) {
        // Only the window that was pressed takes the answer. The
        // connection's wake reaches the app's first window, and while that
        // window is open its own poll would drop the wake: passing it on
        // once has every window poll, the pressed one too.
        let woke = pending.delivered.swap(false, Ordering::AcqRel);
        s.screen_reader.pending = Some(pending);
        return spoke || woke;
    }
    pending.delivered.store(false, Ordering::Release);
    if pending.return_by.is_none() {
        let answer = match pending.answer.try_recv() {
            Err(TryRecvError::Empty) => {
                s.screen_reader.pending = Some(pending);
                return spoke;
            }
            Err(TryRecvError::Closed) => None,
            Ok(answer) => Some(answer),
        };
        pending.prompt.answered();
        match answer {
            Some(Answer {
                outcome: Outcome::Confirmed { window_ms: 0 },
                at,
            }) if at < pending.until => {
                let return_by = (at + EXPIRY).min(pending.until);
                pending.return_by = Some(return_by);
                tx.wake_after_key(
                    deadline_key(pending.serial),
                    return_by.saturating_duration_since(now),
                );
            }
            Some(Answer {
                outcome: Outcome::Declined { .. },
                ..
            }) => return finish(s, tx, &pending, Missed::Cancelled),
            _ => return finish(s, tx, &pending, Missed::for_check(&pending)),
        }
    }
    let return_by = pending.return_by.unwrap_or(pending.until);
    if now >= return_by {
        return finish(s, tx, &pending, Missed::for_check(&pending));
    }
    // The computer check may have taken the window's focus. The write waits
    // until the window has been active and unmoved for the gate's dwell.
    let owner = s.windows.get(pending.window);
    if owner.gate.check_press(Press::Assistive, now).is_err() {
        if *owner.window_active && pending.dwell_due.is_none_or(|due| due <= now) {
            let wait = DWELL.min(return_by.saturating_duration_since(now));
            pending.dwell_due = Some(now + wait);
            tx.wake_after_key(dwell_key(pending.serial), wait);
            #[cfg(test)]
            if let Some(recorder) = &mut s.screen_reader.recorded {
                recorder.dwell_wakes += 1;
            }
        }
        s.screen_reader.pending = Some(pending);
        return spoke;
    }
    // The person's own input queued in this frame goes first, so that their
    // direct press on the same action ends the check rather than finding
    // the write already under way. This waits for one later frame, once:
    // a held key or a moving pointer can't keep the write waiting. Rune
    // says input is waiting to every poll of the frame that has it, the one
    // after the input's handlers too, and a later frame of the window has a
    // later clock.
    match pending.deferred {
        None if tx.input_waiting() => {
            pending.deferred = Some(tx.clock());
            tx.wake_after_key(dwell_key(pending.serial), Duration::ZERO);
            s.screen_reader.pending = Some(pending);
            return spoke;
        }
        Some(at) if tx.clock() <= at => {
            s.screen_reader.pending = Some(pending);
            return spoke;
        }
        _ => {}
    }
    stop_timers(tx, pending.serial);
    let Pending {
        window,
        control,
        operation,
        commit,
        ..
    } = *pending;
    admit_and_continue(s, tx, window, control, &operation, Press::Assistive, commit);
    true
}

/// Passes `operation` through the gate of the window `window`, once.
fn admit(
    s: &mut App,
    window: WindowId,
    control: &'static str,
    operation: &Operation,
    press: Press,
) -> bool {
    let passed = s.allows_press(window, control, operation, press);
    #[cfg(test)]
    if passed && let Some(recorder) = &mut s.screen_reader.recorded {
        recorder.admitted.push(press);
    }
    passed
}

fn stop_timers(tx: &mut Tx, serial: u64) {
    tx.cancel_wake(deadline_key(serial));
    tx.cancel_wake(dwell_key(serial));
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Missed {
    Cancelled,
    Unavailable,
    Send,
    RequestChanged,
}

impl Missed {
    fn for_check(pending: &Pending) -> Self {
        if pending.control == "chat-send" {
            Self::Send
        } else {
            Self::Unavailable
        }
    }

    fn can_speak(self, s: &App, owner: WindowId) -> bool {
        !matches!(self, Self::Send | Self::RequestChanged) || *s.windows.get(owner).window_active
    }

    fn speak(self, s: &mut App, tx: &mut Tx) {
        if self == Self::RequestChanged {
            let window = s.windows.id_of(tx.window_key());
            return feedback::queue(s, window, self.words());
        }
        speak(s, tx, self.words());
    }

    fn words(self) -> &'static str {
        match self {
            Self::Send => NOT_SENT,
            Self::Cancelled => CANCELLED,
            Self::Unavailable => UNAVAILABLE,
            Self::RequestChanged => "This request changed. Read it again.",
        }
    }
}

/// A request that didn't get confirmed ends immediately. The screen reader
/// can miss an announcement made while the password prompt still has focus.
fn finish(s: &mut App, tx: &mut Tx, pending: &Pending, missed: Missed) -> bool {
    stop_timers(tx, pending.serial);
    if missed.can_speak(s, pending.window) {
        missed.speak(s, tx);
    } else {
        s.screen_reader.owed = Some((pending.window, missed));
    }
    true
}

/// The connection's part in a test: each check asked, the lines said, the
/// dwell timers set, and the kind of each press that passed the gate.
#[cfg(test)]
pub(crate) struct Recorder {
    /// The epoch the connection says it is on.
    pub(crate) epoch: u64,
    pub(crate) asks: Vec<Asked>,
    pub(crate) spoken: Vec<(WindowId, &'static str)>,
    pub(crate) announced: Vec<String>,
    pub(crate) dwell_wakes: usize,
    pub(crate) admitted: Vec<Press>,
}

#[cfg(test)]
impl Recorder {
    pub(crate) fn new(epoch: u64) -> Self {
        Self {
            epoch,
            asks: Vec::new(),
            spoken: Vec::new(),
            announced: Vec::new(),
            dwell_wakes: 0,
            admitted: Vec::new(),
        }
    }
}

/// One check asked of the computer, with what the connection was given.
#[cfg(test)]
pub(crate) struct Asked {
    pub(crate) summary: String,
    pub(crate) reuse: bool,
    reply: Option<oneshot::Sender<Answer>>,
    delivered: Arc<AtomicBool>,
    cancelled: Arc<AtomicBool>,
}

#[cfg(test)]
impl Asked {
    /// Answers as the connection's task does, `at` being the gate's time on
    /// the window's thread. False when the window no longer waits for it.
    pub(crate) fn answer(&mut self, outcome: Outcome, at: Instant) -> bool {
        let send = self.reply.take().expect("one answer");
        let waiting = !send.is_closed();
        deliver(send, &self.delivered, Some(Answer { outcome, at }));
        waiting
    }

    /// The connection ended without an answer.
    pub(crate) fn lose(&mut self) {
        let send = self.reply.take().expect("one answer");
        deliver(send, &self.delivered, None);
    }

    /// Whether the app stopped waiting for the answer by ending the check
    /// before it came, as opposed to dropping it once taken.
    pub(crate) fn cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Acquire)
    }

    /// Whether the window has stopped waiting for this answer, for any
    /// reason.
    pub(crate) fn closed(&self) -> bool {
        self.reply.as_ref().is_none_or(oneshot::Sender::is_closed)
    }
}
