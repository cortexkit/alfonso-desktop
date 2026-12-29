//! The question that stands in front of a dialog before closing it throws
//! away what the person typed, picked or changed there. The dialog stays the
//! window's open one beneath it, only without the keyboard and the pointer:
//! its fields keep their text, selection and scroll, and what it is reading
//! still reaches it. The question sends and saves nothing.

use std::any::TypeId;
use std::mem::Discriminant;

use alfonso_core::panes::discard::{DISCARD as DISCARD_WORDS, KEEP as KEEP_WORDS, SKIP_WORDS};
use rune::Tx;

use super::forms::OnClosing;
use super::{Dialog, Foot, Frame, SURFACE, Weight, close_now, form_button, question_frame};
use crate::state::window::WindowState;
use crate::state::{App, Which, WindowId};

pub(crate) const KEEP: &str = "discard-keep";
pub(crate) const DISCARD: &str = "discard-discard";

pub struct Question {
    /// The dialog it was asked for: its kind, and how many dialogs that one
    /// covers. A question whose dialog went by itself meanwhile is over.
    of: Sort,
    depth: usize,
    title: &'static str,
    detail: &'static str,
    /// What the button that lets it go is called, and does.
    go: (&'static str, Go),
    /// What had the keyboard when it was asked, which gets it back.
    focus: Option<String>,
}

/// Which kind of dialog one is: the app's own by its variant, and an area's,
/// which all stand in one, by its type as well.
type Sort = (Discriminant<Dialog>, Option<TypeId>);

fn sort(dialog: &Dialog) -> Sort {
    let of_area = match dialog {
        Dialog::Of(dialog) => Some((**dialog).type_id()),
        _ => None,
    };
    (std::mem::discriminant(dialog), of_area)
}

/// What happens once the person says that what they filled in may go.
#[derive(Clone, Copy)]
enum Go {
    /// The dialog closes.
    Close,
    /// Setup goes on without its recovery words.
    SkipWords,
    /// The first step of New Fonso gives way to the list it came from.
    LeaveSteps,
}

impl Question {
    pub(super) fn draw(&self, s: &App) -> Frame {
        let mut foot = Foot::new([]);
        foot.cancel = true;
        foot.actions = vec![
            form_button(s, KEEP, KEEP_WORDS, Weight::Plain, |s, tx| {
                keep(s, tx);
            })
            .bind(|button| button.autofocus()),
            form_button(s, DISCARD, self.go.0, Weight::Danger, discard),
        ];
        question_frame(s, self.title, self.detail, foot, false)
    }
}

/// The question over the window's open dialog, if it asks one now.
pub(super) fn asked(window: &WindowState) -> Option<&Dialog> {
    let held = window.discard.as_ref()?;
    let Dialog::Discard(question) = held else {
        return None;
    };
    let open = window.dialog.as_ref()?;
    (question.of == sort(open) && question.depth == window.covered_dialogs.len()).then_some(held)
}

/// Whether the question stands in front of the window's open dialog, which
/// then takes no key.
pub(crate) fn asks(s: &App, which: impl Which) -> bool {
    asked(s.windows.get(which)).is_some()
}

/// Asks, where closing the open dialog now would lose something. Says
/// whether it did.
pub(crate) fn ask(s: &mut App, tx: &mut Tx) -> bool {
    ask_then(s, Go::Close, tx)
}

/// Asks before the first step of New Fonso gives way, as [`ask`] does.
pub(crate) fn ask_to_leave_steps(s: &mut App, tx: &mut Tx) -> bool {
    ask_then(s, Go::LeaveSteps, tx)
}

fn ask_then(s: &mut App, go: Go, tx: &mut Tx) -> bool {
    let window = s.windows.id_of(tx.window_key());
    let focus = tx.focused().map(str::to_owned);
    if !show_then(s, window, go, focus) {
        return false;
    }
    came_up(s, tx);
    true
}

/// Asks before setup goes on without the recovery words typed there. `label`
/// is what the button for that is called.
pub(super) fn ask_to_skip(s: &mut App, label: &'static str, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    let focus = tx.focused().map(str::to_owned);
    show_to_skip(s, window, label, focus);
    came_up(s, tx);
}

pub(super) fn show_to_skip(
    s: &mut App,
    window: WindowId,
    label: &'static str,
    focus: Option<String>,
) {
    put(s, window, SKIP_WORDS, (label, Go::SkipWords), focus);
}

fn came_up(s: &mut App, tx: &mut Tx) {
    // Discard can come to stand where this click was. Counting the click
    // lets the second one of a double click be told apart from an answer.
    s.press_kind(KEEP, tx);
    tx.instant();
}

pub(super) fn show(s: &mut App, which: WindowId, focus: Option<String>) -> bool {
    show_then(s, which, Go::Close, focus)
}

fn show_then(s: &mut App, which: WindowId, go: Go, focus: Option<String>) -> bool {
    let asks = match s.windows.get(which).dialog.as_ref() {
        Some(open) => open.on_closing(s),
        None => return false,
    };
    let OnClosing::Asks(words) = asks else {
        return false;
    };
    put(s, which, words, (DISCARD_WORDS, go), focus);
    true
}

fn put(
    s: &mut App,
    which: WindowId,
    (title, detail): (&'static str, &'static str),
    go: (&'static str, Go),
    focus: Option<String>,
) {
    let window = s.windows.get(which);
    let Some(open) = window.dialog.as_ref() else {
        return;
    };
    let question = Question {
        of: sort(open),
        depth: window.covered_dialogs.len(),
        title,
        detail,
        go,
        focus,
    };
    s.cancel_command_hold(which);
    let window = s.windows.get_mut(which);
    if window.menu.is_some() {
        *window.menu = None;
    }
    *window.discard = Some(Dialog::Discard(question));
}

/// Takes the question away with its dialog left as it is.
pub(super) fn end(s: &mut App, which: impl Which) -> Option<Dialog> {
    let window = s.windows.id_of(which);
    s.windows.get(window).discard.as_ref()?;
    s.windows.get_mut(window).discard.take()
}

/// Keep editing, from its button, with Escape, or by a press beside the
/// question. Says whether there was one.
pub(super) fn keep(s: &mut App, tx: &mut Tx) -> bool {
    let window = s.windows.id_of(tx.window_key());
    if !asks(s, window) {
        return false;
    }
    // The Escape or Return that asked is still held down.
    if tx.key_repeat() {
        return true;
    }
    let focus = match end(s, window) {
        Some(Dialog::Discard(question)) => question.focus,
        _ => None,
    };
    crate::ui::focus(tx, focus.unwrap_or_else(|| SURFACE.to_owned()));
    tx.instant();
    true
}

/// Lets what was filled in go. The second click of a double click on the
/// button that asked doesn't answer.
fn discard(s: &mut App, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    if tx.key_repeat() || crate::gate::strays(s, tx) || !asks(s, window) {
        return;
    }
    let Some(Dialog::Discard(question)) = end(s, window) else {
        return;
    };
    match question.go.1 {
        Go::Close => close_now(s, tx),
        Go::SkipWords => super::setup::skip_words(s, DISCARD, tx),
        Go::LeaveSteps => crate::panes::commands::new_alfonso::leave_first_step(s, tx),
    }
}

/// Presses Discard on the question, which has to be there.
#[cfg(test)]
#[track_caller]
pub(crate) fn let_go(rt: &mut rune::Runtime<App>) {
    use crate::screen_tests::{click, rect_of, settle};

    settle(rt, 2);
    let button = rect_of(rt, DISCARD).expect("the dialog asks before it closes");
    click(rt, button);
    settle(rt, 3);
}

/// The same where it depends on the case whether anything was filled in.
#[cfg(test)]
pub(crate) fn let_go_if_asked(rt: &mut rune::Runtime<App>) {
    crate::screen_tests::settle(rt, 2);
    if crate::screen_tests::rect_of(rt, DISCARD).is_some() {
        let_go(rt);
    }
}
