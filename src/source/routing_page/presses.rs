//! What the person does on the page's four tabs. Each press is passed to
//! the draft or its save and what follows from it is sent at once. A press
//! counts only from a window that shows the page, and never from one that
//! only looks.
//!
//! None of it writes anything but a save, so only Save changes passes the
//! input gate.

use alfonso_core::gate::Operation;
use alfonso_core::panes::settings::routing_page::draft::{By, DragId, HeldId, RequestId, Slider};
use alfonso_core::panes::settings::routing_page::save::NotYet;
use alfonso_core::wire::routing_page::{AskedChange, Number};

use super::{Inbox, Window, key, sends, settings, travel};
use crate::shown::Shown;
use crate::source::Data;
use crate::state::{App, Which, WindowId};

/// Whether Settings' own draft of these settings, which the Advanced tab
/// shows, holds anything: an edit, a value still to be fixed, or a review.
/// The four tabs change nothing then, so that no setting is changed in two
/// drafts at once. Drafts for a workspace or a project don't count.
pub(crate) fn advanced_in_use(data: &Data) -> bool {
    let (_, review) = data.settings_reads.checks();
    let key = key();
    let drafts = &data.settings.drafts;
    drafts.get(&key).is_some_and(|draft| !draft.is_empty())
        || review.locked(&key)
        || review.unsent().is_some_and(|plan| plan.key == key)
}

/// Whether a press in window `which` is the person's and the window shows
/// the page.
fn from_person(s: &App, which: impl Which) -> Option<WindowId> {
    if !s.windows.has(which) || s.windows.get(which).gate.looks_only() || !sends(s) {
        return None;
    }
    let window = s.windows.id_of(which);
    let inbox = Shown::peek(&s.data.routing_page);
    let shows = inbox.windows.iter().any(|each| each.id == window);
    shows.then_some(window)
}

/// Does `act` for a press in window `which`, and sends what it made due.
/// None when the press doesn't count or did nothing.
fn act<R>(
    s: &mut App,
    which: impl Which,
    act: impl FnOnce(&mut Inbox, usize) -> Option<R>,
) -> Option<R> {
    let window = from_person(s, which)?;
    let mut result = None;
    Shown::apply(&mut s.data.routing_page, |inbox| {
        // What the last save said stands until the next press.
        let cleared = inbox.save.pressed();
        let at = inbox.windows.iter().position(|each| each.id == window);
        result = at.and_then(|at| act(inbox, at));
        cleared || result.is_some()
    });
    travel(s);
    result
}

/// [`act`] for a control that changes the draft.
fn change<R>(
    s: &mut App,
    which: impl Which,
    act: impl FnOnce(&mut Inbox, usize) -> Option<R>,
) -> Option<R> {
    let locked = advanced_in_use(&s.data);
    self::act(s, which, |inbox, at| {
        (!locked).then(|| act(inbox, at)).flatten()
    })
}

/// A press on the page that asks for nothing, such as one that opens a
/// task.
pub(crate) fn pressed(s: &mut App, which: impl Which) {
    act(s, which, |_, _| Some(()));
}

/// A press that needs no release, such as a key's or a screen reader's.
/// Returns whether it was taken.
pub(crate) fn press(s: &mut App, which: impl Which, change: &AskedChange, by: By) -> bool {
    self::change(s, which, |inbox, _| inbox.draft.press(change, by).ok()).is_some()
}

/// The pointer went down on a control that asks for `change`. The press
/// must end in [`release`] or [`let_go`]. It also ends when its window no
/// longer shows the page.
pub(crate) fn hold(s: &mut App, which: impl Which, change: &AskedChange) -> Option<HeldId> {
    self::change(s, which, |inbox, at| {
        let held = inbox.draft.hold(change).ok()?;
        inbox.windows[at].held.push(held);
        Some(held)
    })
}

/// The pointer went up on the control, which asks for `now` at this moment.
/// Returns whether the press was taken.
pub(crate) fn release(s: &mut App, which: impl Which, held: HeldId, now: &AskedChange) -> bool {
    let locked = advanced_in_use(&s.data);
    act(s, which, |inbox, at| {
        inbox.windows[at].held.retain(|each| *each != held);
        if locked {
            inbox.draft.let_go(held);
            return None;
        }
        inbox.draft.release(held, now).then_some(())
    })
    .is_some()
}

/// The pointer left the control or was lost before it went up. Returns
/// whether the press was still held: whatever ends a held press on its own,
/// such as a page read again or a save, may have come before.
pub(crate) fn let_go(s: &mut App, which: impl Which, held: HeldId) -> bool {
    act(s, which, |inbox, at| {
        inbox.windows[at].held.retain(|each| *each != held);
        inbox.draft.let_go(held).then_some(())
    })
    .is_some()
}

/// A drag of `slider` begins. It must end in [`end_drag`] or
/// [`undo_drag`], and is undone when its window no longer shows the page.
pub(crate) fn start_drag(s: &mut App, which: impl Which, slider: Slider) -> Option<DragId> {
    change(s, which, |inbox, at| {
        let drag = inbox.draft.start_drag(slider)?;
        inbox.windows[at].drag = Some(drag);
        Some(drag)
    })
}

/// The value under the pointer while it drags.
pub(crate) fn drag_to(s: &mut App, which: impl Which, drag: DragId, value: Number) {
    change(s, which, |inbox, _| {
        inbox.draft.drag_to(drag, value).then_some(())
    });
}

/// The pointer went up at `value`, which stays.
pub(crate) fn end_drag(s: &mut App, which: impl Which, drag: DragId, value: Number) {
    let locked = advanced_in_use(&s.data);
    ended(s, which, drag, |inbox| {
        if locked {
            return inbox.draft.undo_drag(drag);
        }
        inbox.draft.end_drag(drag, value)
    });
}

/// Escape, or a lost pointer: what the drag did is taken back.
pub(crate) fn undo_drag(s: &mut App, which: impl Which, drag: DragId) {
    ended(s, which, drag, |inbox| inbox.draft.undo_drag(drag));
}

fn ended(s: &mut App, which: impl Which, drag: DragId, end: impl FnOnce(&mut Inbox) -> bool) {
    act(s, which, |inbox, at| {
        let Window { drag: active, .. } = &mut inbox.windows[at];
        active.take_if(|active| *active == drag);
        end(inbox).then_some(())
    });
}

/// Try again on the bar, or where the page couldn't be read, for the
/// request that failed.
pub(crate) fn try_again(s: &mut App, which: impl Which, failed: RequestId) {
    // Not by way of a press on a tab: what a save said stays beside a page
    // that is read again after it.
    if from_person(s, which).is_none() {
        return;
    }
    Shown::apply(&mut s.data.routing_page, |inbox| {
        inbox.draft.try_again(failed)
    });
    travel(s);
}

/// Try again beside who would get a job.
pub(crate) fn try_job_again(s: &mut App, which: impl Which) {
    act(s, which, |inbox, at| {
        let again = inbox.windows[at].trial.try_again();
        again.then_some(())
    });
}

/// Try again where the models for the order of `task` couldn't be read.
pub(crate) fn read_choices_again(s: &mut App, which: impl Which, task: &str) {
    act(s, which, |inbox, _| {
        inbox.orders.read_again(task).then_some(())
    });
}

/// Discard on the bar. It empties the draft in every window and asks
/// nothing of the person.
pub(crate) fn discard(s: &mut App, which: impl Which) {
    act(s, which, |inbox, _| inbox.discard().then_some(()));
}

/// What Save changes would do now, or why it is off.
pub(crate) fn save_operation(data: &Data) -> Result<Operation, NotYet> {
    let inbox = &data.routing_page;
    let now = settings(&data.settings, &data.settings_reads, &data.module_names);
    inbox.save.operation(&inbox.draft, now)
}

/// A press of Save changes: starts the one save of exactly the draft shown,
/// if the input gate lets this press through.
pub(crate) fn press_save(s: &mut App, control: &str, tx: &rune::Tx) {
    if tx.key_repeat() || from_person(s, tx.window_key()).is_none() {
        return;
    }
    let Ok(operation) = save_operation(&s.data) else {
        return;
    };
    if !s.allows(control, &operation, tx) {
        return;
    }
    let data = &mut *s.data;
    Shown::quiet(&mut data.settings_reads).list_projects_again();
    let now = settings(&data.settings, &data.settings_reads, &data.module_names);
    Shown::apply(&mut data.routing_page, |inbox| {
        let Inbox { save, draft, .. } = inbox;
        save.press(draft, &operation, now)
    });
    travel(s);
}
