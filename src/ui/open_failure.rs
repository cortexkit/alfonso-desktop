//! What a place shows when the computer could not open a file or show a
//! folder, and the background thread that asked the system.
//!
//! Asking the system to open something can take a moment, so it runs off the
//! window's thread. Its answer comes back over a channel and is applied on
//! the window's thread by [`poll`], only while the place still waits on that
//! press. A failure that isn't dangerous shows the whole path so the person
//! can select it or copy it, instead of leaving the failure in the log only.

use std::{
    cell::Cell,
    path::{Path, PathBuf},
    sync::mpsc,
    thread,
};

#[cfg(any(test, feature = "test-support"))]
use std::sync::Arc;

use rune::{El, Tx, col, row, text};

use crate::dialog::Dialog;
use crate::icons;
use crate::shown::Shown;
use crate::state::window::WindowState;
use crate::state::{App, InWindow, WindowId};
use crate::ui::action::{self, Size, Weight};
use crate::ui::scale::{BODY, CODE, S6, S8};

#[cfg(test)]
mod tests;

/// Which native call asks the system to open or show the path.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    /// Open a file in its default application.
    OpenFile,
    /// Open a folder in the computer's file manager.
    OpenFolder,
    /// Show a file in its folder in the computer's file manager.
    RevealFile,
}

impl Action {
    /// Whether the person asked to open a folder rather than a file. Showing
    /// a file in its folder fails for want of a file app or file manager,
    /// and the path the person asked to reach is still the file's.
    fn folder(self) -> bool {
        self == Self::OpenFolder
    }
}

/// Where an answer belongs in a window. Each target keeps a [`Slot`] inside
/// a `Shown` cell, so writing it redraws only the place that shows it.
#[derive(Clone, Copy)]
pub enum Target {
    SetupLog,
    UpdateLog,
    /// The page of an area, whose state this library doesn't know: the
    /// function makes the change to its slot, through the cell around that,
    /// and says whether anything shown changed.
    Area(fn(&mut WindowState, &mut SlotChange<'_>) -> bool),
    PasskeyFile,
    RecoveryChoice,
    /// The folder of its own a quick session has, from the question that
    /// deletes both.
    QuickFolder,
}

/// A change to a [`Slot`], which says whether anything a reader sees changed.
pub type SlotChange<'a> = dyn FnMut(&mut Slot) -> bool + 'a;

/// The line and whole path one failed press shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Failure {
    head: &'static str,
    path: String,
}

impl Failure {
    /// The whole path as drawn and copied.
    pub fn path(&self) -> &str {
        &self.path
    }

    pub(crate) fn for_error(action: Action, error: &alfonso_open_with::Error, path: &Path) -> Self {
        let head = match (
            action.folder(),
            matches!(error, alfonso_open_with::Error::NoApplication),
        ) {
            (false, true) => "Nothing on this computer opens this file. It’s here:",
            (true, true) => "Nothing on this computer shows folders. It’s here:",
            (false, false) => "The file couldn’t be opened. It’s here:",
            (true, false) => "The folder couldn’t be opened. It’s here:",
        };
        Self {
            head,
            // Whole, as the system writes it: no "~" for the home folder and no
            // shortening, so what Copy puts on the clipboard is the path itself.
            path: path.to_string_lossy().into_owned(),
        }
    }
}

/// One place's open attempts: which press is newest, and the failure that
/// press left, if any. Kept in the dialog's `Opened` or the pane's `State`, so
/// closing the dialog or leaving the page drops it with everything else.
#[derive(Default)]
pub struct Slot {
    attempt: u64,
    failure: Option<Failure>,
}

impl Slot {
    pub fn failure(&self) -> Option<&Failure> {
        self.failure.as_ref()
    }

    /// A new press: forgets the earlier failure before this press's answer.
    /// Returns whether anything a reader sees changed.
    fn begin(&mut self, attempt: u64) -> bool {
        self.attempt = attempt;
        self.failure.take().is_some()
    }

    /// An answer from a background thread: ignored unless it is for the press
    /// the place still waits on (not an earlier press, and not an opening of
    /// the dialog before it closed). `None` is a press that worked.
    fn answered(&mut self, attempt: u64, failure: Option<Failure>) -> bool {
        if self.attempt != attempt || self.failure == failure {
            return false;
        }
        self.failure = failure;
        true
    }

    /// The place no longer shows it: also stops waiting on any press still out.
    pub fn clear(&mut self) -> bool {
        self.attempt += 1;
        self.failure.take().is_some()
    }

    /// A picture puts a failure straight on the slot, so drawing a scene asks
    /// the system to open nothing.
    #[cfg(any(feature = "tooling", test))]
    pub(crate) fn set_for_scene(&mut self, failure: Failure) {
        self.attempt = 0;
        self.failure = Some(failure);
    }
}

#[cfg(any(test, feature = "test-support"))]
pub type TestOpener =
    Arc<dyn Fn(&Path, Action) -> Result<(), alfonso_open_with::Error> + Send + Sync>;

struct Answer {
    window: WindowId,
    target: Target,
    attempt: u64,
    failure: Option<Failure>,
}

/// Bookkeeping only the press handlers and the window's poll touch; no draw
/// reads it. `App::open_failures` holds one for the whole app.
pub(crate) struct Driver {
    next: u64,
    in_flight: usize,
    sender: mpsc::Sender<Answer>,
    receiver: mpsc::Receiver<Answer>,
    /// Stands in for the system's opener in a test, called on the worker thread
    /// just like the real one.
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) test_opener: Option<TestOpener>,
}

#[cfg(any(test, feature = "test-support"))]
impl Driver {
    pub(crate) fn in_flight(&self) -> usize {
        self.in_flight
    }
}

impl Default for Driver {
    fn default() -> Self {
        let (sender, receiver) = mpsc::channel();
        Self {
            next: 1,
            in_flight: 0,
            sender,
            receiver,
            #[cfg(any(test, feature = "test-support"))]
            test_opener: None,
        }
    }
}

fn run_native(path: &Path, action: Action) -> Result<(), alfonso_open_with::Error> {
    match action {
        Action::OpenFile => alfonso_open_with::Opener::default().open(path, None),
        Action::OpenFolder => alfonso_open_with::open_folder(path),
        Action::RevealFile => alfonso_open_with::reveal(path),
    }
}

/// Starts `action` on `path` for a press in window `window`. Clears the place's
/// earlier failure at once, asks the system off the window's thread, and logs
/// the system's reason there when it fails. A look-only window opens nothing.
/// `log` is the log line's prefix naming what the person asked for.
pub fn start(
    s: &mut App,
    window: WindowId,
    target: Target,
    action: Action,
    path: PathBuf,
    log: &'static str,
) {
    if !s.windows.has(window) || s.windows.get(window).gate.looks_only() {
        return;
    }
    let attempt = s.open_failures.next;
    s.open_failures.next += 1;
    s.open_failures.in_flight += 1;
    with_slot(s, window, target, |slot| slot.begin(attempt));

    let sender = s.open_failures.sender.clone();
    let wake = s.poll_waker();
    #[cfg(any(test, feature = "test-support"))]
    let test_opener = s.open_failures.test_opener.clone();

    let thread_path = path.clone();
    let spawned = thread::Builder::new()
        .name("open-with".into())
        .spawn(move || {
            #[cfg(any(test, feature = "test-support"))]
            let result = match &test_opener {
                Some(open) => open(&thread_path, action),
                None => run_native(&thread_path, action),
            };
            #[cfg(not(any(test, feature = "test-support")))]
            let result = run_native(&thread_path, action);
            let failure = match &result {
                Ok(()) => None,
                Err(error) => {
                    alfonso_core::log_line!("{log}: {error}");
                    Some(Failure::for_error(action, error, &thread_path))
                }
            };
            let answer = Answer {
                window,
                target,
                attempt,
                failure,
            };
            if sender.send(answer).is_ok()
                && let Some(wake) = wake
            {
                wake();
            }
        });
    if let Err(error) = spawned {
        // The thread couldn't even start: the person still gets the path.
        s.open_failures.in_flight = s.open_failures.in_flight.saturating_sub(1);
        alfonso_core::log_line!("{log}: {error}");
        let error = alfonso_open_with::Error::Other(error.to_string());
        let failure = Failure::for_error(action, &error, &path);
        with_slot(s, window, target, |slot| {
            slot.answered(attempt, Some(failure))
        });
    }
}

/// Takes the answers that arrived since the last poll, on the window's thread,
/// and puts each on its place. Returns whether anything shown changed.
pub(crate) fn poll(s: &mut App) -> bool {
    let mut answers = Vec::new();
    while let Ok(answer) = s.open_failures.receiver.try_recv() {
        answers.push(answer);
    }
    s.open_failures.in_flight = s.open_failures.in_flight.saturating_sub(answers.len());
    let mut changed = false;
    for answer in answers {
        let Answer {
            window,
            target,
            attempt,
            failure,
        } = answer;
        changed |= with_slot(s, window, target, |slot| slot.answered(attempt, failure));
    }
    changed
}

fn dialog_slot(dialog: &mut Option<Dialog>, target: Target) -> Option<&mut Slot> {
    match (target, dialog.as_mut()?) {
        (Target::SetupLog, Dialog::Setup(opened)) => Some(&mut opened.open_failure),
        (Target::UpdateLog, Dialog::Update(opened)) => Some(&mut opened.open_failure),
        (Target::PasskeyFile, Dialog::PasskeyFile(opened)) => Some(&mut opened.open_failure),
        (Target::RecoveryChoice, Dialog::RecoveryChoice(opened)) => Some(&mut opened.open_failure),
        (Target::QuickFolder, Dialog::QuickDelete(opened)) => Some(&mut opened.open_failure),
        _ => None,
    }
}

fn with_slot(
    s: &mut App,
    window: WindowId,
    target: Target,
    apply: impl FnOnce(&mut Slot) -> bool,
) -> bool {
    if !s.windows.has(window) {
        return false;
    }
    let w = s.windows.get_mut(window);
    let flag = Cell::new(false);
    if let Target::Area(change) = target {
        let mut apply = Some(apply);
        return change(w, &mut |slot| apply.take().is_some_and(|apply| apply(slot)));
    }
    Shown::apply(&mut w.dialog, |dialog| {
        let did = dialog_slot(dialog, target).is_some_and(apply);
        flag.set(did);
        did
    });
    flag.get()
}

/// The words and the whole path under a failed button's other answers.
/// Drawn in `ink_2`, the quiet ink those places give a failure that isn't
/// dangerous, with no box of its own so it can sit inside a card as well as
/// a dialog. Copy comes after the path in tree order, and `tab_index` is the
/// one the dialog's body controls take (`0`, or `dialog::BODY_TAB` where the
/// foot's buttons take `BODY_TAB`), so Tab reaches Copy in reading order.
pub fn draw(s: &InWindow, failure: &Failure, key: &str, tab_index: i32) -> El {
    let p = &s.palette;
    let copy_path = failure.path.clone();
    let copy = action::with_icon(
        p,
        "Copy",
        Weight::Plain,
        Size::Compact,
        Some(&icons::COPY),
        true,
    )
    .key(format!("{key}-copy"))
    .tab_index(tab_index)
    .focus_on_press()
    .press_on_return()
    .on_press(move |s: &mut App, tx: &mut Tx| {
        if tx.key_repeat() {
            return;
        }
        crate::panes::document::copy_text(s, copy_path.clone(), tx);
    });
    col()
        .key(key.to_owned())
        .w_full()
        .min_w(0.)
        .gap(S6)
        .child(
            text(failure.head)
                .font(BODY)
                .color(p.ink_2)
                .w_full()
                .min_w(0.)
                .wrap(),
        )
        .child(
            row()
                .w_full()
                .min_w(0.)
                .items_start()
                .gap(S8)
                .child(
                    text(failure.path.clone())
                        .font(CODE)
                        .color(p.ink)
                        .key(format!("{key}-path"))
                        .min_w(0.)
                        .grow(1.)
                        .shrink()
                        .wrap_anywhere()
                        // As with the app's other text: selectable, except in
                        // a window a script drives.
                        .selectable(!s.window().gate.looks_only()),
                )
                .child(copy),
        )
}
