//! What waits in an Alfonso's newer plan, and Apply now. The dialog opens
//! from the mark in the message box or the line in the Alfonso pane while a
//! newer plan waits, reads what changed from Prefrontal, and schedules the
//! reviewed plan with a single press: Apply now, or, while the runner can,
//! the button beside it that applies the plan at its next context reduction.

use std::cell::RefCell;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::rc::Weak;
use std::time::Duration;

use alfonso_core::context_parts::Row as Part;
use alfonso_core::gate::Operation;
use alfonso_core::model::Model;
use alfonso_core::panes::plan_change::{self as rules, Apply, Rows, Shown};
use alfonso_core::wire::agent_details::Request;
use alfonso_core::wire::outbox;
use alfonso_core::wire::plan_change::{self as wire, Applies, ApplyMode, Pending, When};
use rune::{Key, KeyEvent, Mods, Tx};

use super::Dialog;
use crate::shown::ShownBy;
use crate::source::Data;
use crate::source::agent_dialogs::plan_change::{self as calls, Answer, Call, Reply};
use crate::source::reach::{Away, WritePlace};
use crate::source::screen_reader::{self, Target};
use crate::state::{App, Which, WindowId};
use crate::ui::action::Painted;

mod draw;
pub(super) use draw::draw;
pub(crate) mod scenes;
#[cfg(test)]
mod tests;

/// The foot's button: Apply now, and Close once it is answered.
pub(crate) const APPLY: &str = "plan-apply";
/// The button beside Apply now that applies the plan at the runner's next
/// context reduction, drawn only while the runner can.
pub(crate) const NEXT_VIEW: &str = "plan-apply-next-view";
/// The head's button that opens what the model sees now.
pub(crate) const SEE_NOW: &str = "plan-see-now";
/// The scrolled list of what changed.
pub(crate) const LIST: &str = "plan-changes";
/// The system confirmation prompt omits the Fonso's name and the plan contents.
const SUMMARY: &str = "Apply the selected Fonso’s pending plan";
/// The same prompt for the next-view button.
const SUMMARY_NEXT_VIEW: &str =
    "Apply the selected Fonso’s pending plan at its next context reduction";

/// Where the read of what waits stands.
pub(crate) enum Read {
    Reading,
    Failed(String),
    Shown { pending: Box<Pending>, shown: Shown },
}

/// One opening of the dialog, for one Alfonso.
pub struct Opened {
    opening: String,
    agent: String,
    /// The computer and binding the Alfonso was read through when the
    /// dialog opened, which its read and Apply now go to. The dialog closes
    /// once the Alfonso is read through another.
    at: WritePlace,
    original: wire::Waiting,
    read: Read,
    rows: Rows,
    apply: Apply,
    /// The foot button as last drawn, which a press acts for.
    button: RefCell<FootButton>,
    /// The next-view button as last drawn, which a press on it acts for.
    next_button: RefCell<FootButton<NextViewPressed>>,
}

/// What the foot button was drawn to do in one opening: Apply now for the
/// reviewed plan, Close, or a state that takes no press. A press, by
/// pointer or key, acts only for the button as it was drawn, and only while
/// the dialog would draw that same button now. A paired Fonso's report can
/// be lost and come back while the pointer is down, turning Close into
/// Apply now under it; that is a new button, so the press does nothing.
#[derive(PartialEq)]
struct Pressed {
    opening: String,
    action: Apply,
}

/// What the next-view button was drawn to do: in one opening, from one
/// state, for one generation of the waiting plan. A press sends only while
/// the dialog would draw that same button now, so a press drawn for an
/// earlier opening, reply or generation sends nothing.
#[derive(Debug, PartialEq)]
struct NextViewPressed {
    opening: String,
    action: Apply,
    generation: u64,
}

impl NextViewPressed {
    /// The next-view button `opened` offers in the state `action`, or none
    /// when it offers none.
    fn of(opened: &Opened, pending: &Pending, action: &Apply) -> Option<Self> {
        if !action.offers(When::NextView, pending) {
            return None;
        }
        Some(Self {
            opening: opened.opening.clone(),
            action: action.clone(),
            generation: pending.pending_generation?,
        })
    }
}

/// The last button of one kind drawn, and the number the next new one
/// takes.
struct FootButton<T = Pressed> {
    last: Weak<Painted<T>>,
    revision: u64,
}

impl<T> Default for FootButton<T> {
    fn default() -> Self {
        Self {
            last: Weak::new(),
            revision: 0,
        }
    }
}

/// A number for the opening `opening`, which keys the foot button's parent
/// with its revision, so a button drawn in one opening is never taken for
/// one drawn in another.
fn opening_number(opening: &str) -> u64 {
    let mut hasher = DefaultHasher::new();
    opening.hash(&mut hasher);
    hasher.finish()
}

/// What the New plan mark or the Alfonso pane's line was drawn for: the
/// place the Alfonso was read through and the plan offered then. A press
/// held while either changed opens nothing.
#[derive(Clone)]
pub(crate) struct Drawn {
    at: WritePlace,
    plan: wire::Waiting,
}

impl Drawn {
    pub(crate) fn of(s: &App, agent: &str, plan: &wire::Waiting) -> Self {
        Self {
            at: s.data.write_place(agent),
            plan: plan.clone(),
        }
    }
}

/// Opens what waits for `agent` from a press on what `drawn` says was
/// drawn, if the Alfonso is still read through the same place and the same
/// plan is still offered.
pub(crate) fn open_drawn(s: &mut App, agent: &str, drawn: &Drawn, tx: &mut Tx) {
    let offered = s.agent(agent).and_then(|a| s.data.plan_offered(a));
    if s.data.write_place(agent) != drawn.at || offered != Some(&drawn.plan) {
        return;
    }
    open(s, agent, tx);
}

/// Opens what waits for `agent`, and reads it from the computer the
/// Alfonso is read from: this one, or the paired computer that holds it.
/// Nothing opens while it waits for that computer's link.
pub(crate) fn open(s: &mut App, agent: &str, tx: &mut Tx) {
    let Some(original) = s.agent(agent).and_then(|a| s.data.plan_offered(a)).cloned() else {
        return;
    };
    let at = s.data.write_place(agent);
    let opening = outbox::new_id();
    s.open_dialog(
        tx.window_key(),
        Dialog::PlanChange(Box::new(Opened {
            opening: opening.clone(),
            agent: agent.to_owned(),
            at: at.clone(),
            original,
            read: Read::Reading,
            rows: Rows::default(),
            apply: Apply::default(),
            button: RefCell::default(),
            next_button: RefCell::default(),
        })),
    );
    calls::send(
        s,
        tx.window_key(),
        Call::Read(wire::pending_request(agent)),
        opening,
        at,
    );
    crate::ui::focus(tx, super::SURFACE);
    if !s.data.agent_dialogs.replies.is_empty() {
        tx.wake_after(Duration::ZERO);
    }
    tx.instant();
}

fn opened_mut(s: &mut App, which: impl Which) -> Option<&mut Opened> {
    match s.windows.get_mut(which).dialog.as_mut()? {
        Dialog::PlanChange(opened) => Some(opened),
        _ => None,
    }
}

impl Opened {
    /// Whether the Alfonso is read through another computer or binding
    /// than when the dialog opened: nothing it shows may then be acted on.
    pub(super) fn left(&self, s: &App) -> bool {
        self.at != s.data.write_place(&self.agent)
    }

    /// Ask again at dispatch: a different window can have scheduled the
    /// same plan since this button was drawn.
    fn action(&self, s: &App) -> Option<Apply> {
        let Read::Shown { pending, .. } = &self.read else {
            return None;
        };
        if !self.apply.takes_press() {
            return Some(self.apply.clone());
        }
        if self.left(s) {
            return Some(Apply::Failed(wire::NotApplied::Changed));
        }
        let agent = s.agent(&self.agent);
        let state = rules::reviewed(
            &self.original,
            agent.and_then(|a| s.data.waiting_plan(a)),
            pending,
            s.data.plan_submission(&self.agent),
            agent.is_some_and(|a| a.state == alfonso_core::model::AgentState::Working),
        );
        Some(if state == Apply::Ready {
            self.apply.clone()
        } else {
            state
        })
    }

    /// How history shows the dialog again: by its Alfonso alone, since what
    /// waits is read again when it reopens.
    pub(super) fn reading(&self) -> alfonso_core::history::Shown {
        alfonso_core::history::Shown::PlanChange {
            agent: self.agent.clone(),
        }
    }
}

/// Opens what waits for `agent` again as going back or forward reaches it,
/// and reads it again. Returns whether it opened: once no newer plan waits
/// for the Alfonso there is nothing to show, and it opens nothing.
pub(crate) fn reopen(s: &mut App, agent: &str, tx: &mut Tx) -> bool {
    open(s, agent, tx);
    matches!(
        &*s.windows.get(tx.window_key()).dialog,
        Some(Dialog::PlanChange(opened)) if opened.agent == agent
    )
}

/// Whether `dialog` is the plan-change dialog that opened as `opening`,
/// which a reply goes back to.
pub(super) fn sent(dialog: &Dialog, opening: &str) -> bool {
    matches!(dialog, Dialog::PlanChange(opened) if opened.opening == opening)
}

/// The Alfonsos a plan-change dialog is open for in any window, on top or
/// covered: their computer's fleet is followed while one is, so the
/// dialog's Apply now knows whether its plan still waits.
pub(crate) fn agents_open(s: &App) -> Vec<String> {
    s.windows
        .iter()
        .flat_map(|window| {
            window
                .dialog
                .as_ref()
                .into_iter()
                .chain(window.covered_dialogs.iter().map(|(dialog, _)| dialog))
        })
        .filter_map(|dialog| match dialog {
            Dialog::PlanChange(opened) => Some(opened.agent.clone()),
            _ => None,
        })
        .collect()
}

/// The opening `opening` in the window `which`, whether it is on top or
/// under what it opened (What it sees now covers it).
fn opening_mut<'a>(s: &'a mut App, which: WindowId, opening: &str) -> Option<&'a mut Opened> {
    let window = s.windows.get_mut(which);
    let covered = window.covered_dialogs.iter_mut().map(|(dialog, _)| dialog);
    window
        .dialog
        .as_mut()
        .into_iter()
        .chain(covered)
        .find_map(|dialog| match dialog {
            Dialog::PlanChange(opened) if opened.opening == opening => Some(&mut **opened),
            _ => None,
        })
}

/// An answer for the dialog that opened as `reply.opening`. It goes to the
/// window holding that opening, on top or covered. All windows need the
/// receipt even when the sender has closed its dialog.
pub(super) fn answered(s: &mut App, here: WindowId, reply: Reply) -> bool {
    let holder = s.windows.ids().into_iter().find(|&window| {
        let held = s.windows.get(window);
        held.dialog
            .as_ref()
            .into_iter()
            .chain(held.covered_dialogs.iter().map(|(dialog, _)| dialog))
            .any(|dialog| sent(dialog, &reply.opening))
    });
    let which = holder.unwrap_or(here);
    let read = match reply.answer {
        Answer::Flushed(when, result) => {
            let generation = result.as_ref().ok().and_then(|r| r.generation);
            let mut state = Apply::default();
            state.finish_for(when, result);
            s.data
                .finish_plan_submission(&reply.agent, &reply.at, &state, generation);
            if let Some(opened) =
                opening_mut(s, which, &reply.opening).filter(|opened| opened.at == reply.at)
            {
                opened.apply = state;
            }
            return true;
        }
        // A read through a binding since replaced says nothing of the
        // Alfonso now; its dialog closes.
        Answer::Read(_) if reply.at != s.data.write_place(&reply.agent) => return false,
        Answer::Read(Ok(pending)) => {
            let shown = rules::shown(&pending, &s.data.module_names, &s.data.model_names);
            Read::Shown { pending, shown }
        }
        Answer::Read(Err(reason)) => Read::Failed(reason),
    };
    let current = s
        .agent(&reply.agent)
        .and_then(|agent| s.data.plan_offered(agent))
        .cloned();
    let Some(opened) = opening_mut(s, which, &reply.opening).filter(|opened| opened.at == reply.at)
    else {
        return false;
    };
    opened.read = read;
    if let Read::Shown { pending, shown } = &opened.read {
        opened.rows = Rows::new(shown);
        if let Some(current) = current
            && let Some(scheduled) = rules::scheduled_read(&opened.original, &current, pending)
        {
            s.data
                .keep_plan_submission(&reply.agent, &reply.at, scheduled);
        }
    }
    true
}

/// Apply now. The person's own pointer or keyboard sends the flush at once,
/// if the input gate lets the press through; any other press first asks the
/// system's computer check, and the flush goes once that is confirmed, if
/// the dialog still offers exactly what was pressed
/// ([`screen_reader::perform`]). Once answered, the same button closes the
/// dialog, which never asks for a check.
/// The shortcut acts on the last button drawn but never closes the dialog.
fn apply(s: &mut App, tx: &mut Tx, drawn: &Painted<Pressed>, button: bool) {
    let Some(Dialog::PlanChange(opened)) = &*s.windows.get(tx.window_key()).dialog else {
        return;
    };
    if !drawn.painted() || drawn.action.opening != opened.opening {
        return;
    }
    let Some(action) = opened.action(s) else {
        return;
    };
    if action != drawn.action.action {
        return;
    }
    if button && action.button() == rules::CLOSE {
        super::close(s, tx);
        return;
    }
    if !action.takes_press() {
        return;
    }
    let Read::Shown { pending, .. } = &opened.read else {
        return;
    };
    let (request, operation) = wire::flush(&opened.agent, pending.pending_generation);
    // The check and the write must name the same computer and binding.
    let operation = opened.at.operation(None, operation);
    let pressed = Review::new(s, opened, pending, action, When::Now, operation);
    let at = opened.at.clone();
    let press = s.press_kind(APPLY, tx);
    let current = {
        let pressed = pressed.clone();
        move |s: &App, window: WindowId| match &*s.windows.get(window).dialog {
            Some(Dialog::PlanChange(opened)) if pressed.holds(s, opened) => {
                Some(pressed.operation.clone())
            }
            _ => None,
        }
    };
    let (agent, raw) = (pressed.agent.clone(), pressed.raw.clone());
    let arrival = move |data: &Data, _: &Model| raw.holds(data, &agent);
    let Review {
        opening, original, ..
    } = pressed;
    screen_reader::perform(
        s,
        tx,
        APPLY,
        SUMMARY.to_owned(),
        press,
        Target::new(current, arrival),
        move |s, tx| send_flush(s, tx, request, When::Now, original, opening, at),
    );
}

/// The next-view button: applies the reviewed plan at the runner's next
/// context reduction, by the same rules as Apply now. A press sends
/// `runner_head.flush` with `when: "next_view"` and the reviewed generation,
/// once, as its own operation through the input gate, and only for the
/// button as `drawn`: one drawn in another opening, from another state or
/// for another generation sends nothing. It has no shortcut.
fn apply_next_view(s: &mut App, tx: &mut Tx, drawn: &Painted<NextViewPressed>) {
    let Some(Dialog::PlanChange(opened)) = &*s.windows.get(tx.window_key()).dialog else {
        return;
    };
    let Read::Shown { pending, .. } = &opened.read else {
        return;
    };
    let Some(action) = opened.action(s) else {
        return;
    };
    let Some(current) = NextViewPressed::of(opened, pending, &action) else {
        return;
    };
    if !drawn.painted() || drawn.action != current {
        return;
    }
    let (request, operation) = wire::flush_next_view(&opened.agent, current.generation);
    let operation = opened.at.operation(None, operation);
    let pressed = Review::new(s, opened, pending, action, When::NextView, operation);
    let at = opened.at.clone();
    let press = s.press_kind(NEXT_VIEW, tx);
    let current = {
        let pressed = pressed.clone();
        move |s: &App, window: WindowId| match &*s.windows.get(window).dialog {
            Some(Dialog::PlanChange(opened)) if pressed.holds(s, opened) => {
                Some(pressed.operation.clone())
            }
            _ => None,
        }
    };
    let (agent, raw) = (pressed.agent.clone(), pressed.raw.clone());
    let arrival = move |data: &Data, _: &Model| raw.holds(data, &agent);
    let Review {
        opening, original, ..
    } = pressed;
    screen_reader::perform(
        s,
        tx,
        NEXT_VIEW,
        SUMMARY_NEXT_VIEW.to_owned(),
        press,
        Target::new(current, arrival),
        move |s, tx| send_flush(s, tx, request, When::NextView, original, opening, at),
    );
}

/// Sends the flush a press was let through for, once: the dialog that
/// opened as `opening` shows it under way, and every window knows `plan`
/// was sent, so none offers it again before the answer.
fn send_flush(
    s: &mut App,
    tx: &mut Tx,
    request: Request,
    when: When,
    plan: wire::Waiting,
    opening: String,
    at: WritePlace,
) {
    let Some(opened) =
        opened_mut(s, tx.window_key()).filter(|o| o.opening == opening && o.at == at)
    else {
        return;
    };
    match when {
        When::Now => opened.apply.start(),
        When::NextView => opened.apply.start_next_view(),
    }
    let state = opened.apply.clone();
    s.data.keep_plan_submission(
        request.agent(),
        &at,
        rules::Submission {
            plan,
            state,
            through: None,
        },
    );
    calls::send(s, tx.window_key(), Call::Flush(request, when), opening, at);
    if !s.data.agent_dialogs.replies.is_empty() {
        tx.wake_after(Duration::ZERO);
    }
    tx.instant();
}

/// What Apply now, or the next-view button, was pressed on: the opening,
/// the plan the fleet row showed when it opened, what the read said waits,
/// where the dialog stood (ready, or a retry the person may make after a
/// failure), which button, the Alfonso's name as the dialog shows it, and
/// the exact flush the press sends. A press that waits for the computer
/// check sends only while all of these still hold.
#[derive(Clone)]
struct Review {
    opening: String,
    agent: String,
    original: wire::Waiting,
    generation: Option<u64>,
    mode: (Option<ApplyMode>, Option<Applies>),
    action: Apply,
    when: When,
    name: Option<String>,
    raw: Raw,
    operation: Operation,
}

impl Review {
    fn new(
        s: &App,
        opened: &Opened,
        pending: &Pending,
        action: Apply,
        when: When,
        operation: Operation,
    ) -> Self {
        Self {
            opening: opened.opening.clone(),
            agent: opened.agent.clone(),
            original: opened.original.clone(),
            generation: pending.pending_generation,
            mode: (pending.apply_mode, pending.applies.clone()),
            action,
            when,
            name: s.agent(&opened.agent).map(|agent| agent.name.clone()),
            raw: Raw::of(&s.data, &opened.agent),
            operation,
        }
    }

    /// Whether `opened`, on top of the window that was pressed, is still
    /// the opening that was pressed, for the same Alfonso, showing the same
    /// read, and offers the same button in the same state, with the Alfonso
    /// named, placed and bound as it was, both in the window's model and in
    /// what the connection last gave.
    fn holds(&self, s: &App, opened: &Opened) -> bool {
        let Read::Shown { pending, .. } = &opened.read else {
            return false;
        };
        opened.opening == self.opening
            && opened.agent == self.agent
            && opened.original == self.original
            && pending.pending_generation == self.generation
            && pending.apply_mode == self.mode.0
            && pending.applies == self.mode.1
            && opened
                .action(s)
                .is_some_and(|action| action.offers(self.when, pending) && action == self.action)
            && s.agent(&self.agent).map(|agent| agent.name.as_str()) == self.name.as_deref()
            && self.raw.holds(&s.data, &self.agent)
    }
}

/// The Alfonso's facts as the connection gave them, before the model is
/// built from them: the waiting plan on its fleet row, with no row at all
/// told apart from a row that names no plan; its name in the fleet; the
/// number of the binding it is read through; and whether it is read from
/// this computer or waits for, or is read through, a paired computer. An
/// Alfonso not decided yet and one waiting for a paired computer's link
/// both have no binding number; only where it is read from tells them
/// apart.
#[derive(Clone)]
struct Raw {
    row: Option<Option<wire::Waiting>>,
    // A paired plan can disappear and return in the same poll without
    // changing the binding or this computer's fleet row.
    holder_plan: Option<wire::Waiting>,
    fleet_name: Option<String>,
    binding: Option<u64>,
    away: Option<Away>,
}

impl Raw {
    fn of(data: &Data, agent: &str) -> Self {
        Self {
            row: ShownBy::peek(&data.residences)
                .rows
                .get(agent)
                .map(|row| row.plan.clone()),
            holder_plan: data.row_plan(agent).cloned(),
            fleet_name: data.fleet.name(agent).map(str::to_owned),
            binding: data.binding_number(agent),
            away: data.away(agent),
        }
    }

    /// Whether `data` still holds these facts for `agent`, compared where
    /// they are held, so the many arrivals about other things cost little.
    fn holds(&self, data: &Data, agent: &str) -> bool {
        let row = ShownBy::peek(&data.residences)
            .rows
            .get(agent)
            .map(|row| row.plan.as_ref());
        row == self.row.as_ref().map(Option::as_ref)
            && data.row_plan(agent) == self.holder_plan.as_ref()
            && data.fleet.name(agent) == self.fleet_name.as_deref()
            && data.binding_number(agent) == self.binding
            && data.away(agent) == self.away
    }
}

/// The session whose plan in force "What it sees now" opens, when the
/// Alfonso's chat is on a runner the app can read its context from.
fn session(s: &App, agent: &str) -> Option<alfonso_core::wire::context::SessionRef> {
    s.data.runners.context_ref(s.data.chat_of(agent)?)
}

/// Opens the context reader on the system prompt the model is given now,
/// over this dialog, which stays beneath it.
fn see_now(s: &mut App, tx: &mut Tx) {
    let Some(agent) = opened_mut(s, tx.window_key()).map(|opened| opened.agent.clone()) else {
        return;
    };
    let Some(session) = session(s, &agent) else {
        return;
    };
    let name = s
        .agent(&agent)
        .map_or_else(|| agent.clone(), |a| a.name.clone());
    super::context_part::open(s, name, session, Part::SystemPrompt, tx);
}

fn row_key(at: usize) -> String {
    format!("plan-row-{at}")
}

/// Opens or folds the instruction group at `group`.
fn toggle(s: &mut App, which: WindowId, group: usize) {
    if let Some(opened) = opened_mut(s, which)
        && let Read::Shown { shown, .. } = &opened.read
    {
        opened.rows.toggle(shown, group);
    }
}

/// Cmd+Return (Ctrl+Return elsewhere) is Apply now from anywhere in the
/// dialog, before whatever holds the keyboard inside it. It acts for the
/// foot button as last drawn, by the same rule as a press on it.
pub(super) fn before_key(s: &mut App, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let chord = ev.key == Key::Enter && ev.mods.cmd && !ev.mods.alt && !ev.mods.shift;
    if !chord {
        return false;
    }
    let Some(Dialog::PlanChange(opened)) = &*s.windows.get(tx.window_key()).dialog else {
        return false;
    };
    let drawn = opened.button.borrow().last.upgrade();
    if !tx.key_repeat()
        && let Some(drawn) = drawn
    {
        apply(s, tx, &drawn, false);
    }
    true
}

/// The dialog's keys: the arrows move the ring through the rows, and Return
/// opens or folds the ringed module's instructions.
pub(super) fn key(s: &mut App, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let Some(opened) = opened_mut(s, tx.window_key()) else {
        return false;
    };
    if ev.mods != Mods::default() {
        return false;
    }
    let Read::Shown { shown, .. } = &opened.read else {
        return false;
    };
    match ev.key {
        Key::Up | Key::Down => {
            let by = if ev.key == Key::Up { -1 } else { 1 };
            if let Some(at) = opened.rows.step(by, shown.rows()) {
                tx.scroll_into_view_in(LIST, row_key(at));
                tx.instant();
            }
            true
        }
        Key::Enter if !tx.key_repeat() && opened.rows.picked.is_some() => {
            if opened.rows.open_picked(shown) {
                tx.instant();
            }
            true
        }
        _ => false,
    }
}
