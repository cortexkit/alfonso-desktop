//! Open Alfonso again, the page's button where Subconscious can open the
//! installed copy. A press quits this copy in the ordinary way, and once this
//! one has let go of what only one copy may hold, Subconscious is asked to
//! open the other ([`crate::placement::last_step`]). Before it quits, `ck` is
//! asked whether a version waits for this copy to close
//! ([`super::restarted::for_a_press`]).
//!
//! A press counts only for what the person saw when they made it: the window
//! as it stood, and the check whose answer the page showed. A press of the
//! pointer takes time, so what it went down on is kept and compared when it
//! comes up. A press can also wait for the frame that takes in a newer answer,
//! and Rune then runs it on the button drawn for that answer, so none counts
//! in the frame that first draws it. From the moment the input gate lets the
//! press through, nothing that happens in the app takes it back, except the
//! quit not happening.
//!
//! A press on Start CortexKit, or on its Try again, can stand for this one:
//! the person wanted a working Alfonso, and a second press would add nothing.
//! It does so once, when Subconscious's first answer about this copy after
//! that press is that the installed one can open ([`follow_start`]).

use std::time::{Duration, Instant};

use alfonso_core::gate::Operation;
use alfonso_core::service_restart;
use alfonso_core::wire::Link;
use alfonso_core::wire::recognition::Recovery;
use rune::{El, Tx};

use super::PRIMARY;
use crate::placement::last_step::Next;
use crate::shown::Shown;
use crate::source::connection::Hold;
use crate::state::{App, WindowId};
use crate::ui::pressable;

/// How long a press on Start CortexKit also stands for this button's.
const AFTER_START: Duration = Duration::from_secs(2 * 60);

/// The presses on the button in every window, and the one that was let
/// through.
#[derive(Default)]
pub(crate) struct Reopening {
    drawn: Vec<Drawn>,
    presses: Vec<Pressing>,
    /// Keeps a new check from starting while `ck` is asked for a version that
    /// waits, after a press that was let through.
    asking: Option<Hold>,
    admitted: Option<Admitted>,
    /// Until when the press that started CortexKit also stands for one on
    /// the button. None once that press was used or given up.
    after_start: Option<Instant>,
}

/// What a window has drawn the button for, once that frame is over.
struct Drawn {
    window: WindowId,
    check: Option<u64>,
    said: u64,
}

/// What a press is made on.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Target {
    pub(super) window: WindowId,
    /// The number of the check whose answer the button was drawn for.
    check: Option<u64>,
    /// What the page said of an attempt to have this build trusted
    /// ([`Approval::changes`](alfonso_core::wire::recognition::trust::Approval::changes)),
    /// which changes between two checks.
    said: u64,
    /// These change with each report that the window moved, and that it
    /// became the active one or stopped being it.
    placed: u64,
    active: u64,
}

impl Target {
    pub(super) fn now(s: &App, check: Option<u64>, tx: &Tx) -> Option<Self> {
        let window = tx.window_key();
        s.windows.has(window).then(|| {
            let at = s.windows.get(window);
            Self {
                window: s.windows.id_of(window),
                check,
                said: s.data.trust.changes(),
                placed: Shown::version(&at.placed),
                active: Shown::version(&at.window_active),
            }
        })
    }
}

/// A press of the pointer, from when it goes down.
struct Pressing {
    target: Target,
    /// The pointer is up. Rune says so just before it runs the press.
    up: bool,
    /// It can't count: the person hadn't seen this check yet as the pointer
    /// went down, or the button was pressed in another window meanwhile. Of
    /// two such presses only one could be meant, and nothing says which.
    lost: bool,
}

/// What quits this copy, until its quit begins: the press the gate let
/// through, on the button or on Start CortexKit, or this copy itself after the
/// service restarted.
struct Admitted {
    /// Keeps a new check from starting.
    hold: Option<Hold>,
    /// Subconscious is asked for the installed copy, once this one has quit.
    /// Otherwise a helper of `ck` waits for that quit and opens it.
    asks: bool,
    /// The clock of the first frame seen since in each window.
    frames: Vec<(WindowId, f64)>,
}

fn reopening(s: &mut App) -> &mut Reopening {
    // Nothing drawn reads it.
    &mut Shown::quiet(&mut s.window_place).reopening
}

/// Notes that the window has drawn the button for the check numbered `check`
/// with the page saying `said` ([`Target`]). The key makes it a new element
/// with each change of either, and Rune runs a mount after the input of the
/// frame that brought the element.
pub(super) fn drawn_mark(check: Option<u64>, said: u64) -> El {
    super::mark(format!("recovery-drawn-{check:?}-{said}")).on_mount(
        move |s: &mut App, tx: &mut Tx| {
            tx.live_only();
            if !s.windows.has(tx.window_key()) {
                return;
            }
            let window = s.windows.id_of(tx.window_key());
            let mut drawn = std::mem::take(&mut reopening(s).drawn);
            drawn.retain(|held| held.window != window && s.windows.has(held.window));
            drawn.push(Drawn {
                window,
                check,
                said,
            });
            reopening(s).drawn = drawn;
        },
    )
}

/// Whether the window had drawn the button as it is now before the frame
/// that now runs a press on it.
fn seen(s: &App, target: Target) -> bool {
    Shown::peek(&s.window_place)
        .reopening
        .drawn
        .iter()
        .any(|held| {
            held.window == target.window && held.check == target.check && held.said == target.said
        })
}

/// The button, with its press bound to the check numbered `check`. A picture
/// of the page has no check behind it, and its button does nothing.
pub(super) fn button(control: El, check: Option<u64>) -> El {
    pressing(control, check, move |s, tx| press(s, check, tx))
}

/// `control` as the page's first button for the check numbered `check`, with
/// the pointer's press followed from when it goes down, for [`still_meant`].
pub(super) fn pressing(
    control: El,
    check: Option<u64>,
    press: impl Fn(&mut App, &mut Tx) + Clone + 'static,
) -> El {
    let control = control.on_pressing_change(move |s: &mut App, down, tx: &mut Tx| {
        tx.live_only();
        if down {
            pointer_down(s, check, tx);
        } else {
            pointer_up(s, tx);
        }
    });
    pressable(control, press)
}

fn pointer_down(s: &mut App, check: Option<u64>, tx: &Tx) {
    let Some(target) = Target::now(s, check, tx) else {
        return;
    };
    let mut presses = std::mem::take(&mut reopening(s).presses);
    // A window that closed under a press never reports the pointer up.
    presses.retain(|held| {
        !held.up && held.target.window != target.window && s.windows.has(held.target.window)
    });
    let lost = !presses.is_empty() || !seen(s, target);
    for held in &mut presses {
        held.lost = true;
    }
    presses.push(Pressing {
        target,
        up: false,
        lost,
    });
    reopening(s).presses = presses;
}

fn pointer_up(s: &mut App, tx: &Tx) {
    if !s.windows.has(tx.window_key()) {
        return;
    }
    let window = s.windows.id_of(tx.window_key());
    for held in &mut reopening(s).presses {
        held.up |= held.target.window == window;
    }
}

/// Whether the press `tx` handles is still one on what the window shows. A
/// key and a screen reader press at once. A pointer's press counts only if
/// nothing changed since it went down.
pub(super) fn still_meant(s: &mut App, target: Target, tx: &Tx) -> bool {
    let mut presses = std::mem::take(&mut reopening(s).presses);
    let own = presses
        .iter()
        .position(|held| held.target.window == target.window)
        .map(|at| presses.remove(at));
    presses.retain(|held| !held.up && s.windows.has(held.target.window));
    let alone = presses.is_empty();
    for held in &mut presses {
        held.lost = true;
    }
    reopening(s).presses = presses;
    let from_the_start = match own {
        Some(held) if tx.press_point().is_some() => !held.lost && held.target == target,
        _ => tx.press_point().is_none() && seen(s, target),
    };
    alone && from_the_start && *s.data.link_try == target.check
}

fn press(s: &mut App, check: Option<u64>, tx: &mut Tx) {
    #[cfg(test)]
    super::tests::pressed(super::Button::OpenAgain);
    let Some(target) = Target::now(s, check, tx) else {
        return;
    };
    // Asked for every press, since it also counts the clicks of a double one.
    let kind = s.press_kind(PRIMARY, tx);
    let meant = still_meant(s, target, tx) && matches!(super::shows(s), Some(Recovery::Installed));
    if rune::quitting() || leaving(s) || s.windows.get(target.window).gate.looks_only() {
        return;
    }
    // A newer check can have started or ended before the window heard of it,
    // and then this gives no hold.
    let hold = check
        .filter(|_| meant)
        .and_then(|check| s.live.as_ref()?.hold_tries(check));
    let Some(hold) = hold else {
        alfonso_core::log_line!(
            "recovery: the press on {PRIMARY} did nothing: something changed since it began"
        );
        return;
    };
    // Refused, the press lets go of the hold and the checks go on.
    if !s.allows_press(target.window, PRIMARY, &Operation::open_installed(), kind) {
        return;
    }
    go(s, hold);
}

/// A service can refuse this copy even when the daemon connection itself works.
/// That refusal can offer the same installed-copy action without a failed link check.
pub(crate) fn for_refused_device_removal(s: &mut App, control: &str, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    if rune::quitting() || leaving(s) || s.windows.get(window).gate.looks_only() {
        return;
    }
    if s.allows(control, &Operation::open_installed(), tx) {
        leave_by_itself(s, service_restart::Next::Ask, tx);
    }
}

/// Has the installed copy opened for a press that was let through: `ck` is
/// asked for a version that waits, and this copy quits on its answer.
fn go(s: &mut App, hold: Hold) {
    let reopening = reopening(s);
    reopening.presses.clear();
    reopening.after_start = None;
    reopening.asking = Some(hold);
    super::restarted::for_a_press(s);
}

/// Quits this copy after the service restarted or for a press, to have the
/// installed one opened the way `next` says.
pub(super) fn leave_by_itself(s: &mut App, next: service_restart::Next, tx: &mut Tx) {
    // The try that opened the workspace is the last one, since its connection
    // is kept, so there is nothing left to hold off when this gives none.
    let hold = reopening(s).asking.take().or_else(|| {
        let check = (*s.data.link_try)?;
        s.live.as_ref()?.hold_tries(check)
    });
    let window = s.windows.id_of(tx.window_key());
    leave(s, window, hold, next == service_restart::Next::Ask, tx);
}

/// Quits this copy for a press that was let through, or by itself, in the frame
/// `tx` belongs to, whose window is `window`.
fn leave(s: &mut App, window: WindowId, hold: Option<Hold>, asks: bool, tx: &mut Tx) {
    let frames = vec![(window, tx.clock())];
    let reopening = reopening(s);
    reopening.presses.clear();
    reopening.after_start = None;
    reopening.admitted = Some(Admitted { hold, asks, frames });
    tx.quit();
    // The next poll comes even in a window at rest, so a quit that didn't
    // happen is noticed.
    s.wake_for_poll();
}

/// Whether a press that was let through, or this copy itself, is about to quit
/// the app. The page can still be drawn for a frame then, and no button on it
/// takes a press.
pub(crate) fn leaving(s: &App) -> bool {
    Shown::peek(&s.window_place).reopening.admitted.is_some()
}

/// The input gate let a press on Start CortexKit or its Try again through, and
/// the start is under way: that press now also covers opening the installed
/// copy.
pub(crate) fn allow_after_start(s: &mut App) {
    let until = crate::gate::now(s) + AFTER_START;
    reopening(s).after_start = Some(until);
}

/// The start failed or was refused, or the person pressed Cancel: opening the
/// installed copy needs a press of its own again.
pub(crate) fn forget_start(s: &mut App) {
    reopening(s).after_start = None;
}

/// Quits this copy to open the installed one, without a press on the button,
/// if the press that started CortexKit still covers it and this is what
/// Subconscious's first answer about this copy asks for. Any other answer uses
/// that press up. While there is none, a lost connection among the reasons,
/// the service may still be coming up, and the press keeps until its time is
/// over.
///
/// A copy that has shown the workspace never closes itself: the person may
/// have work in its windows. Neither does one with an open dialog, such as the
/// doctor, which the person may be reading or answering, or one with a window
/// that a script drives, which sends nothing.
pub(crate) fn follow_start(s: &mut App) {
    let Some(until) = Shown::peek(&s.window_place).reopening.after_start else {
        return;
    };
    let can_open = match &*s.data.link {
        Link::Connecting | Link::Unavailable(_) => return,
        Link::Recovery(Recovery::Installed) => true,
        Link::Connected { .. } | Link::Recovery(_) => false,
    };
    let showed_workspace = s.live.as_ref().is_some_and(|live| live.has_opened());
    if !can_open
        || showed_workspace
        || rune::quitting()
        || crate::gate::now(s) >= until
        || s.windows
            .iter()
            .any(|window| window.dialog.is_some() || window.gate.looks_only())
    {
        forget_start(s);
        return;
    }
    // A newer check can have started before the window heard of it. Then this
    // gives no hold, and the answer to that check decides.
    let hold = s
        .data
        .link_try
        .and_then(|check| s.live.as_ref()?.hold_tries(check));
    let Some(hold) = hold else { return };
    alfonso_core::log_line!(
        "recovery: the press that started CortexKit also opens the installed copy"
    );
    go(s, hold);
}

/// Forgets a press whose quit didn't happen, so that a later quit opens
/// nothing, and lets the checks go on. Rune begins a quit right after the
/// frame that asked for it, so a later frame in an app that isn't quitting
/// means that this one was taken back.
pub(crate) fn poll(s: &mut App, tx: &Tx) {
    if Shown::peek(&s.window_place).reopening.admitted.is_none()
        || rune::quitting()
        || !s.windows.has(tx.window_key())
    {
        return;
    }
    let (window, now) = (s.windows.id_of(tx.window_key()), tx.clock());
    let Some(admitted) = &mut reopening(s).admitted else {
        return;
    };
    // Each window counts its frames on a clock of its own.
    match admitted.frames.iter().find(|(seen, _)| *seen == window) {
        Some((_, first)) if now > *first => {
            reopening(s).admitted = None;
            super::restarted::stayed_open(s);
            alfonso_core::log_line!(
                "recovery: the app didn't quit, so the installed copy isn't opened"
            );
        }
        Some(_) => {}
        None => {
            admitted.frames.push((window, now));
            s.wake_for_poll();
        }
    }
}

/// The app's quit has begun: the press that asked for it, if one did, or this
/// copy itself, has the installed one opened once this one is gone. Returns
/// whether either did. A
/// press on Start CortexKit that asked for no quit yet covers nothing more.
pub(crate) fn quit_began(s: &mut App) -> bool {
    forget_start(s);
    let file = Shown::quiet(&mut s.window_place);
    let Some(admitted) = file.reopening.admitted.take() else {
        return false;
    };
    // The hold lasts until the process ends. Letting go of it would start a
    // check that came due meanwhile.
    std::mem::forget(admitted.hold);
    if admitted.asks {
        file.last_step.follow_with(Next::OpenInstalled);
    }
    true
}
