//! What this app reports to the input gate, which every write passes before
//! it is sent ([`alfonso_core::gate`]). The rules are the gate's. This file
//! only tells it what Rune says of the window and of each press:
//!
//! - **The window became active, or stopped being:** [`focus`].
//! - **The window moved or changed size:** [`placed`]. Rune has no event
//!   for either. It does tell an element where it is on the screen whenever
//!   that changes, a window's move included, so the window's root listens.
//! - **What kind of press reached a control:** [`Presses::kind`]. Rune
//!   calls a control's press handler for the second click of a double
//!   click too, and gives it no count, so the count is kept here by Rune's
//!   own rule for a run of clicks. A held key's repeats never reach a press
//!   handler, so there is nothing to refuse there.
//! - **The click that only brings the window forward:** on macOS it never
//!   reaches a control, because the window is made that way
//!   (`accepts_first_mouse(false)`, where the app is built). On other
//!   systems it arrives just after the window became active, inside the
//!   gate's wait, and is refused there.
//!
//! A press is the person's own when a pointer's place or a physical key is
//! behind it and Rune doesn't say it came through the accessibility
//! interface ([`crate::source::screen_reader::persons_own`]). Every other
//! press is assistive: a screen reader makes such presses, and so can any
//! program that may steer the screen. [`App::press_kind`] tells the gate
//! which it is, and the gate refuses an assistive press for anything the
//! person hasn't just confirmed to the computer. So a control that asks the
//! gate, in whichever way, needs nothing of its own for this: the check
//! opens by itself, and the control is pressed again after it.

use std::time::{Duration, Instant};

use alfonso_core::gate::{
    Awaiting, Gate, ModelPick, ModelPickAnswer, ModelPickToken, Operation, PickToken,
    PresenceFacts, Press,
};
use alfonso_core::wire::consent::{Card, DeclineOnce, transient_preview::Opened as PreviewText};
use alfonso_core::wire::model_change::Moment;
use rune::Tx;

use crate::source::screen_reader;
use crate::state::{App, Which, WindowId};

/// A prepared answer to an already-read preview. Moving it through the gate
/// consumes the read proof; it cannot be used with a different request body.
pub(crate) struct ReadPreview<T> {
    window: WindowId,
    opening: u64,
    card: Box<Card>,
    operation: Operation,
    answer: T,
}

pub(crate) enum PreviewPress {
    Answer,
    Authorize,
    ExpectPresence(PresenceFacts, Awaiting),
}

/// Gate decisions and holds must agree on how much time has elapsed.
pub fn now(_s: &App) -> Instant {
    #[cfg(not(any(test, feature = "test-support")))]
    {
        Instant::now()
    }
    #[cfg(any(test, feature = "test-support"))]
    {
        _s.gate_epoch + Duration::from_secs_f64(_s.gate_clock)
    }
}

#[cfg(any(test, feature = "test-support"))]
thread_local! {
    /// Every operation the gate passed in `App::admit` on this thread, in
    /// order, so a window test can check that what went out is exactly what
    /// a press authorized. Only tests compile it.
    static AUTHORIZED: std::cell::RefCell<Vec<Operation>> =
        const { std::cell::RefCell::new(Vec::new()) };
    /// Every operation App::admit was asked about, even on a refusal.
    static ATTEMPTED: std::cell::RefCell<Vec<Operation>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

#[cfg(any(test, feature = "test-support"))]
pub fn take_attempted() -> Vec<Operation> {
    ATTEMPTED.with_borrow_mut(std::mem::take)
}

/// Records `operation` as passed by the gate (`AUTHORIZED`): called where a
/// press is let through, and where a hold starts, which authorizes the
/// operation the hold's end then uses.
#[cfg(any(test, feature = "test-support"))]
pub(crate) fn passed(operation: Operation) {
    AUTHORIZED.with_borrow_mut(|passed| passed.push(operation));
}

/// Takes the operations the gate passed since the last call (`AUTHORIZED`).
#[cfg(any(test, feature = "test-support"))]
pub fn take_authorized() -> Vec<Operation> {
    AUTHORIZED.with_borrow_mut(std::mem::take)
}

/// Rune counts two clicks as one run when the second comes within this
/// long of the first…
const RUN: Duration = Duration::from_millis(500);
/// …and this near it on each axis, in points.
const NEAR: f32 = 4.;

/// The run of clicks under way: the control clicked last, when and where,
/// and how many clicks the run has.
#[derive(Default)]
pub struct Presses {
    last: Option<(String, Instant, [f32; 2])>,
    run: usize,
}

impl Presses {
    /// What kind of press this one on `control` is. `at` is where the
    /// pointer pressed, in window points; none for a key or a screen
    /// reader, which make no run. Whose press it is, [`App::press_kind`]
    /// adds.
    pub fn kind(&mut self, control: &str, at: Option<[f32; 2]>, now: Instant) -> Press {
        let Some(point) = at else {
            self.last = None;
            return Press::Direct;
        };
        let follows = self.last.as_ref().is_some_and(|(held, when, was)| {
            held == control
                && now.duration_since(*when) <= RUN
                && (point[0] - was[0]).abs() <= NEAR
                && (point[1] - was[1]).abs() <= NEAR
        });
        self.run = if follows { self.run + 1 } else { 1 };
        self.last = Some((control.to_string(), now, point));
        Press::of_pointer(false, self.run)
    }

    /// Whether a click at `at` is the second of a double click whose first
    /// went to another control, which its press took away: that control stood
    /// in the same place a moment ago.
    fn strays(&self, at: [f32; 2], now: Instant) -> bool {
        self.last.as_ref().is_some_and(|(_, when, was)| {
            now.duration_since(*when) <= RUN
                && (at[0] - was[0]).abs() <= NEAR
                && (at[1] - was[1]).abs() <= NEAR
        })
    }
}

/// Whether the click `tx` is handling was meant for a control that has just
/// gone from this place. For a button that asks the gate nothing, such as
/// one that closes a dialog: the gate's own controls count their clicks.
pub(crate) fn strays(s: &App, tx: &Tx) -> bool {
    let Some(at) = tx.press_point() else {
        return false;
    };
    s.windows
        .get(tx.window_key())
        .presses
        .strays([at.window_x, at.window_y], now(s))
}

/// `App::on_focus`: the window became active, or stopped being.
pub fn focus(s: &mut App, active: bool, tx: &mut Tx) {
    let at = now(s);
    let window = s.windows.id_of(tx.window_key());
    s.screen_reader.focus(window, active, at, tx);
    // The gate and any review that outlives its press must name the same
    // opening of this window, even if Rune later reuses its key.
    let number = s.windows.number(window);
    s.windows
        .get_mut(window)
        .gate
        .set_active(number, active, at);
    *s.windows.get_mut(tx.window_key()).window_active = active;
    let front = s.windows.iter().any(|window| *window.window_active);
    s.panes.computers.account.front(front, at);
    if !active {
        s.cancel_stop_everything(tx.window_key());
        s.cancel_command_hold(tx.window_key());
        s.cancel_reset(tx);
        crate::source::quick_sessions::chats::stop::release(s, tx.window_key(), None);
        crate::layout_mode::leave_session_panes(s, window);
        crate::source::settings_reads::Driver::window_unsettled(s, tx.window_key());
        crate::source::settings_reads::shared::window_unsettled(s, window);
    }
}

/// The root's place on the screen in the window `window`, which Rune
/// reports when it changes. The first report says where the window opened.
/// Any later one means the window moved or changed size, and its gate's
/// wait starts over; another window's gate is its own and waits on.
pub fn placed(s: &mut App, window: impl Which, rect: [f32; 4]) {
    // A window that has just closed can still lay out its last frame.
    if !s.windows.has(window) {
        return;
    }
    if s.windows.get(window).placed.is_some_and(|was| was != rect) {
        rest_again(s, s.windows.id_of(window));
    }
    *s.windows.get_mut(window).placed = Some(rect);
}

/// The window's gate starts its wait over, and what was pressed or held
/// there and nothing has used yet is dropped: the window moved, or its
/// controls now send over another link than the one they were pressed for.
pub(crate) fn rest_again(s: &mut App, window: WindowId) {
    let at = now(s);
    s.screen_reader.moved(window);
    let number = s.windows.number(window);
    s.windows.get_mut(window).gate.moved(number, at);
    s.cancel_stop_everything(window);
    s.cancel_command_hold(window);
    crate::source::quick_sessions::chats::stop::release(s, window, None);
    crate::source::settings_reads::Driver::window_unsettled(s, window);
    crate::source::settings_reads::shared::window_unsettled(s, window);
    crate::source::approval_key::first_allow::window_unsettled(s, window);
}

/// A page that takes the whole window ([`crate::module_health::page`]) hides
/// the workspace in the window `window`: what the person pressed there and
/// nothing has used yet is dropped, with whatever still waits to use it.
/// Otherwise an answer that comes after the page has gone could send a write
/// the person can no longer see, or use up a press they have made since. What
/// was already sent goes on. A doctor open over the page isn't part of the
/// workspace, and keeps a hold on one of its fixes.
pub(crate) fn workspace_hidden(s: &mut App, window: WindowId) {
    if !s.windows.has(window) {
        return;
    }
    s.screen_reader.moved(window);
    if s.end_workspace_hold(window) {
        s.windows.get_mut(window).gate.drop_unused();
    } else {
        // The authorization is the doctor's. The dialogs that wait for a
        // presence request ended their waits when the doctor opened.
        s.windows.get_mut(window).gate.drop_pick();
    }
    crate::dialog::hire::window_unsettled(s, window);
    crate::source::settings_reads::Driver::window_unsettled(s, window);
    crate::source::settings_reads::shared::window_unsettled(s, window);
}

impl App {
    pub(crate) fn authorizes_model_pick(
        &mut self,
        control: &str,
        pick: ModelPick,
        tx: &Tx,
    ) -> Option<ModelPickToken> {
        let window = self.windows.id_of(tx.window_key());
        let press = self.press_kind(control, tx);
        self.authorizes_model_pick_press(window, pick, press)
    }

    pub(crate) fn authorizes_model_pick_press(
        &mut self,
        window: WindowId,
        pick: ModelPick,
        press: Press,
    ) -> Option<ModelPickToken> {
        let now = now(self);
        let operation = pick.operation(&Moment::Unspecified);
        crate::source::settings_reads::shared::window_unsettled(self, window);
        #[cfg(any(test, feature = "test-support"))]
        ATTEMPTED.with_borrow_mut(|attempted| attempted.push(operation.clone()));
        let token = self
            .gate_for(window, &operation)
            .authorize_model_pick(pick, press, now)
            .ok()?;
        crate::source::approval_key::first_allow::window_unsettled(self, window);
        Some(token)
    }

    pub(crate) fn consumes_model_pick(
        &mut self,
        which: WindowId,
        token: ModelPickToken,
        pick: &ModelPick,
        moment: &Moment,
        answer: ModelPickAnswer<'_>,
    ) -> bool {
        let now = now(self);
        match self
            .windows
            .get_mut(which)
            .gate
            .consume_model_pick(token, pick, moment, answer, now)
        {
            Ok(operation) => {
                #[cfg(any(test, feature = "test-support"))]
                passed(operation);
                #[cfg(not(any(test, feature = "test-support")))]
                let _ = operation;
                true
            }
            Err(_) => false,
        }
    }

    /// Whether the press or the key that `tx` is handling, on `control`,
    /// may do `operation` now. A press the gate lets through is used up by
    /// this call, so the caller does the operation at once or not at all.
    pub fn allows(&mut self, control: &str, operation: &Operation, tx: &Tx) -> bool {
        let press = self.press_kind(control, tx);
        self.allows_press(tx.window_key(), control, operation, press)
    }

    /// What kind of press the one `tx` is handling, on `control`, is. Ask
    /// once for each press: asking counts it into the run of clicks, so a
    /// second asking would read one click as a double click.
    ///
    /// For a control whose first press only readies it and whose second
    /// press acts, as an ask's option does: the first press spends nothing
    /// at the gate, but must still be a press that counts, or the two clicks
    /// of a double click would ready the control and act on it. Such a
    /// control takes the kind here, readies itself unless it is
    /// [`Press::Refused`], and gives the second press's kind to
    /// [`App::allows_press`].
    pub fn press_kind(&mut self, control: &str, tx: &Tx) -> Press {
        screen_reader::settle(self, tx.window_key());
        // Only a person's direct pointer press can count toward a double
        // click. Keep accessibility activations out of that sequence.
        let own = screen_reader::persons_own(self, tx);
        let at = if own {
            tx.press_point().map(|at| [at.window_x, at.window_y])
        } else {
            None
        };
        let when = now(self);
        let window = self.windows.id_of(tx.window_key());
        let kind = self
            .windows
            .get_mut(tx.window_key())
            .presses
            .kind(control, at, when);
        match kind {
            Press::Direct if own => Press::Direct,
            Press::Direct if !tx.key_repeat() => {
                let focus = if tx.assistive_press() {
                    control
                } else {
                    tx.focused().unwrap_or(control)
                };
                self.screen_reader.pressed(window, focus);
                Press::Assistive
            }
            _ => Press::Refused,
        }
    }

    /// What kind of press the key `tx` is handling is, for a handler of keys
    /// alone, which has no clicks to count: refused for a held key's repeat,
    /// and assistive for a key with no physical code.
    pub(crate) fn key_press(&mut self, tx: &Tx) -> Press {
        screen_reader::settle(self, tx.window_key());
        match Press::of_key(tx.key_repeat()) {
            Press::Direct if !screen_reader::persons_own(self, tx) => {
                if let Some(key) = tx.focused() {
                    self.screen_reader
                        .pressed(self.windows.id_of(tx.window_key()), key);
                }
                Press::Assistive
            }
            press => press,
        }
    }

    /// Whether `press`, the kind [`App::press_kind`] gave for the press
    /// being handled on `control` in the window `which`, may do `operation`
    /// now. Only that window's gate decides: a window settles on its own,
    /// and a press in one window never lets anything through in another. A
    /// press the gate lets through is used up by this call, so the caller
    /// does the operation at once or not at all.
    pub fn allows_press(
        &mut self,
        which: impl Which,
        control: &str,
        operation: &Operation,
        press: Press,
    ) -> bool {
        let now = now(self);
        self.admit(which, control, operation, press, now)
    }

    pub(crate) fn allows_decline_once(
        &mut self,
        which: WindowId,
        control: &str,
        decline: &DeclineOnce,
        press: Press,
    ) -> bool {
        let now = now(self);
        let operation = decline.operation();
        crate::source::settings_reads::shared::window_unsettled(self, which);
        #[cfg(any(test, feature = "test-support"))]
        ATTEMPTED.with_borrow_mut(|attempted| attempted.push(operation.clone()));
        let result = self
            .gate_for(which, operation)
            .press_decline_once(decline, press, now);
        self.admitted(which, control, operation, result)
    }

    /// Whether `press` is the one the person made again after confirming
    /// `operation` to the computer. A control that readies itself with one
    /// press and acts with the next takes it as the one that acts: they were
    /// told to press once more, not twice.
    pub(crate) fn confirmed(&self, which: impl Which, operation: &Operation, press: Press) -> bool {
        press == Press::Assistive && self.windows.get(which).gate.confirms(operation, now(self))
    }

    /// Whether `press`, which makes all of `operations` one after the other,
    /// may go on to ask [`App::allows_press`] for each: an assistive press
    /// may once the person has confirmed exactly this list, in one question.
    pub(crate) fn allows_list(
        &mut self,
        which: impl Which,
        control: &str,
        operations: &[Operation],
        press: Press,
    ) -> bool {
        let now = now(self);
        self.windows
            .get_mut(which)
            .gate
            .check_all(operations, press, now)
            .inspect_err(|refusal| {
                alfonso_core::log_line!("gate: the press on {control} did nothing: {refusal:?}");
            })
            .is_ok()
    }

    /// The gate of the window `which`, for a press that makes `operation`. It
    /// is told first whether the press answers an approval card whose end the
    /// person hasn't had in sight there, which it then refuses. Every press
    /// on a fresh answer comes here. Only a kept answer with a read receipt
    /// can use the layout it was originally pressed on instead.
    pub(crate) fn gate_for(&mut self, which: impl Which, operation: &Operation) -> &mut Gate {
        let window = self.windows.id_of(which);
        let unread = crate::panes::ask_dialog::sight::withholds(self, window, operation);
        let gate = &mut self.windows.get_mut(window).gate;
        gate.set_unread(unread);
        gate
    }

    /// Capture the read-to-end proof and prepare its answer while the exact
    /// temporary text is still present. The password prompt may hide that
    /// text; it cannot change the challenge already built into the answer.
    pub(crate) fn read_preview<T>(
        &self,
        window: WindowId,
        operation: &Operation,
        choice: &str,
        prepare: impl FnOnce(&Card, &PreviewText) -> Result<T, String>,
    ) -> Result<ReadPreview<T>, String> {
        use crate::panes::ask_dialog::{preview, sight};
        let changed = || "This request changed. Read it again.".to_owned();
        let owner = self.windows.get(window);
        let Some(crate::dialog::Dialog::Ask(opened)) = &*owner.dialog else {
            return Err(changed());
        };
        let card = self
            .data
            .approvals
            .cards
            .get(&opened.id)
            .ok_or_else(changed)?;
        if !operation.answers_card()
            || !card
                .options
                .iter()
                .any(|option| option.id == choice && option.effect == "grant")
            || sight::unread(self, window)
            || owner.gate.check_press(Press::Assistive, now(self)).is_err()
        {
            return Err(changed());
        }
        let text = preview::allows(self, window, opened, card).ok_or_else(changed)?;
        let answer = prepare(card, text)?;
        Ok(ReadPreview {
            window,
            opening: opened.serial(),
            card: Box::new(card.clone()),
            operation: operation.clone(),
            answer,
        })
    }

    /// This proof substitutes only for measuring the preview again. The gate
    /// still has to take a live, unused confirmation for the same operation.
    pub(crate) fn admit_read_preview<T>(
        &mut self,
        window: WindowId,
        control: &str,
        operation: &Operation,
        how: PreviewPress,
        read: ReadPreview<T>,
    ) -> Option<T> {
        let ReadPreview {
            window: owner,
            opening,
            card,
            operation: reviewed,
            answer,
        } = read;
        if window != owner
            || *operation != reviewed
            || !matches!(&*self.windows.get(window).dialog,
                Some(crate::dialog::Dialog::Ask(opened)) if opened.serial() == opening && opened.id == card.id)
            || self.data.approvals.cards.get(&card.id) != Some(&*card)
            || !self.confirmed(window, operation, Press::Assistive)
        {
            return None;
        }
        crate::source::settings_reads::shared::window_unsettled(self, window);
        let now = now(self);
        #[cfg(any(test, feature = "test-support"))]
        ATTEMPTED.with_borrow_mut(|attempted| attempted.push(operation.clone()));
        let gate = &mut self.windows.get_mut(window).gate;
        gate.set_unread(false);
        let press = Press::Assistive;
        let result = match how {
            PreviewPress::Answer => gate.press(operation, press, now),
            PreviewPress::Authorize => gate.authorize(operation.clone(), press, now),
            PreviewPress::ExpectPresence(facts, awaiting) => {
                gate.press_expecting_presence(operation, press, facts, awaiting, now)
            }
        };
        self.admitted(window, control, operation, result)
            .then_some(answer)
    }

    /// [`App::allows_press`] for Approve on a full review, whose answer
    /// opens the system's check of the person: the window's gate lets the
    /// press through and, in the same step, it takes the app's one check
    /// ([`alfonso_core::gate::Gate::press_verifying`]). While another
    /// review's check is open, in any window, the press does nothing. The
    /// ticket goes with the check and alone gives it back.
    pub(crate) fn allows_verifying(
        &mut self,
        which: impl Which,
        control: &str,
        operation: &Operation,
        press: Press,
    ) -> Option<alfonso_core::gate::Verifying> {
        let window = self.windows.id_of(which);
        crate::source::settings_reads::shared::window_unsettled(self, window);
        #[cfg(any(test, feature = "test-support"))]
        ATTEMPTED.with_borrow_mut(|attempted| attempted.push(operation.clone()));
        let now = now(self);
        let checks = self.data.approval_keys.verification();
        match self
            .windows
            .get_mut(window)
            .gate
            .press_verifying(operation, press, now, checks)
        {
            Ok(ticket) => {
                #[cfg(any(test, feature = "test-support"))]
                passed(operation.clone());
                crate::source::approval_key::first_allow::window_unsettled(self, window);
                Some(ticket)
            }
            Err(refusal) => {
                alfonso_core::log_line!("gate: the press on {control} did nothing: {refusal:?}");
                None
            }
        }
    }

    fn admit(
        &mut self,
        which: impl Which,
        control: &str,
        operation: &Operation,
        press: Press,
        now: Instant,
    ) -> bool {
        let window = self.windows.id_of(which);
        crate::source::settings_reads::shared::window_unsettled(self, window);
        #[cfg(any(test, feature = "test-support"))]
        ATTEMPTED.with_borrow_mut(|attempted| attempted.push(operation.clone()));
        let result = self.gate_for(which, operation).press(operation, press, now);
        self.admitted(window, control, operation, result)
    }

    fn admitted(
        &mut self,
        window: WindowId,
        control: &str,
        operation: &Operation,
        result: Result<(), alfonso_core::gate::Refusal>,
    ) -> bool {
        // Only the tests keep a record of what passed.
        #[cfg(not(any(test, feature = "test-support")))]
        let _ = operation;
        match result {
            Ok(()) => {
                #[cfg(any(test, feature = "test-support"))]
                passed(operation.clone());
                // The person did something else in the window since a first
                // Allow there: that one answers nothing any more.
                crate::source::approval_key::first_allow::window_unsettled(self, window);
                true
            }
            Err(refusal) => {
                // Said where a person who wonders why nothing happened can
                // find it; the window does not show a refusal.
                alfonso_core::log_line!("gate: the press on {control} did nothing: {refusal:?}");
                false
            }
        }
    }

    /// Whether the press `tx` is handling, on `control`, authorizes
    /// `operation` without using it, for a write that may go only once
    /// something the press asked for has answered. The window's gate holds
    /// the authorization until [`App::consumes`] uses it, within the gate's
    /// expiry; whatever drops an authorization there (the window moving or
    /// changing whether it is active, another press's authorization, a
    /// script driving the window) drops it first.
    pub fn authorizes(&mut self, control: &str, operation: &Operation, tx: &Tx) -> bool {
        let press = self.press_kind(control, tx);
        self.authorizes_press(tx.window_key(), control, operation, press)
    }

    /// Whether `press`, the kind [`App::press_kind`] gave for the press
    /// being handled on `control` in the window `which`, authorizes
    /// `operation` without using it, as [`App::authorizes`] does for the
    /// press a `Tx` is handling.
    pub fn authorizes_press(
        &mut self,
        which: impl Which,
        control: &str,
        operation: &Operation,
        press: Press,
    ) -> bool {
        let window = self.windows.id_of(which);
        crate::source::settings_reads::shared::window_unsettled(self, window);
        let now = now(self);
        #[cfg(any(test, feature = "test-support"))]
        ATTEMPTED.with_borrow_mut(|attempted| attempted.push(operation.clone()));
        let authorized = self
            .gate_for(which, operation)
            .authorize(operation.clone(), press, now)
            .inspect_err(|refusal| {
                alfonso_core::log_line!("gate: the press on {control} did nothing: {refusal:?}");
            })
            .is_ok();
        if authorized {
            crate::source::approval_key::first_allow::window_unsettled(self, window);
        }
        authorized
    }

    /// Uses the authorization a press in the window `which` gave for
    /// exactly `operation` ([`App::authorizes`]), once. Whether it was
    /// still there to use: the caller sends the write at once or not at
    /// all.
    pub fn consumes(&mut self, which: impl Which, operation: &Operation) -> bool {
        let now = now(self);
        match self.windows.get_mut(which).gate.consume(operation, now) {
            Ok(()) => {
                #[cfg(any(test, feature = "test-support"))]
                passed(operation.clone());
                true
            }
            Err(refusal) => {
                alfonso_core::log_line!(
                    "gate: the press for {} no longer counted: {refusal:?}",
                    operation.kind
                );
                false
            }
        }
    }

    /// Whether the press `tx` is handling, on `control`, may open the
    /// system's picker for one operation of `kind` on `target`, whose
    /// choice is what the picker answers. The token it gives goes with the
    /// picker's answer, which alone can spend it ([`App::spends_pick`]).
    pub fn allows_pick(
        &mut self,
        control: &str,
        kind: &'static str,
        target: &str,
        tx: &Tx,
    ) -> Option<PickToken> {
        let window = self.windows.id_of(tx.window_key());
        crate::source::settings_reads::shared::window_unsettled(self, window);
        let press = self.press_kind(control, tx);
        let now = now(self);
        let token = self
            .windows
            .get_mut(tx.window_key())
            .gate
            .authorize_pick(kind, target.into(), press, now)
            .inspect_err(|refusal| {
                alfonso_core::log_line!("gate: the press on {control} did nothing: {refusal:?}");
            })
            .ok();
        if token.is_some() {
            crate::source::approval_key::first_allow::window_unsettled(self, window);
        }
        token
    }

    /// Whether the answer of the picker holding `token`, opened in the
    /// window `which`, may do `operation`. The token is used up either way.
    pub fn spends_pick(
        &mut self,
        which: impl Which,
        token: PickToken,
        operation: &Operation,
    ) -> bool {
        let window = self.windows.id_of(which);
        crate::source::settings_reads::shared::window_unsettled(self, window);
        #[cfg(any(test, feature = "test-support"))]
        ATTEMPTED.with_borrow_mut(|attempted| attempted.push(operation.clone()));
        let now = now(self);
        match self
            .windows
            .get_mut(which)
            .gate
            .consume_pick(token, operation, now)
        {
            Ok(()) => {
                #[cfg(any(test, feature = "test-support"))]
                passed(operation.clone());
                true
            }
            Err(refusal) => {
                alfonso_core::log_line!(
                    "gate: the picker's answer for {} did nothing: {refusal:?}",
                    operation.kind
                );
                false
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // The second click of a double click is not a press, and neither is the
    // third. A click elsewhere, later, or after a key starts a new run.
    #[test]
    fn only_the_first_click_of_a_run_is_a_press() {
        let mut presses = Presses::default();
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        assert_eq!(presses.kind("send", Some([10., 10.]), at(0)), Press::Direct);
        assert_eq!(
            presses.kind("send", Some([12., 9.]), at(200)),
            Press::Refused
        );
        assert_eq!(
            presses.kind("send", Some([12., 9.]), at(400)),
            Press::Refused
        );
        // Later than a run allows.
        assert_eq!(
            presses.kind("send", Some([12., 9.]), at(1000)),
            Press::Direct
        );
        // Too far to be the same run.
        assert_eq!(
            presses.kind("send", Some([30., 9.]), at(1100)),
            Press::Direct
        );
        // Another control.
        assert_eq!(
            presses.kind("stop", Some([30., 9.]), at(1200)),
            Press::Direct
        );
        // A key makes no run, and ends the one under way.
        assert_eq!(presses.kind("stop", None, at(1250)), Press::Direct);
        assert_eq!(
            presses.kind("stop", Some([30., 9.]), at(1300)),
            Press::Direct
        );
    }
}
