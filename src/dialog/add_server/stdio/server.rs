//! Change sandbox… of a program that is installed already: the same page that
//! picks a sandbox for a new one, over the program's entry in the settings,
//! and then the review of the change with Apply and restart.
//!
//! Core holds what is picked, what the review shows, what a press approves
//! and what became of it, once for the whole app
//! (`alfonso_core::panes::catalog::add_server::stdio::side::Sides`), and the
//! app sends the reads and writes (`source::connections::add_server::stdio::
//! side`). This file opens the dialog, takes each press, and holds only what
//! belongs to the window: the folder being typed, and the review on show.
//!
//! What is picked goes to core at once, so its rules say beside the sandboxes
//! what stops the change. Cancel closes the dialog, and nothing was changed.

use alfonso_core::panes::catalog::add_server::stdio::choices::{Offered, Sandbox};
use alfonso_core::panes::catalog::add_server::stdio::side::{
    Approval, Blocked, Progress, Review, Sides,
};
use alfonso_core::wire::mcp_adapter::Access;
use rune::Tx;

use super::super::{Opened, keys, opened, opened_mut};
use super::{Typed, add_typed};
use crate::dialog::Dialog;
use crate::dialog::one_holder::{By, Handed, Held};
use crate::source::connections::add_server::stdio::side as runtime;
use crate::source::settings_safety;
use crate::state::{App, WindowId};
use crate::ui::focus_when_shown;

/// The dialog while it changes an installed server's sandbox.
pub(crate) struct Server {
    /// The server's name, as the Catalog shows it.
    pub(super) name: String,
    /// The change the review shows, none on the page that picks the sandbox.
    /// It follows core's own while nothing is on its way, and then stays what
    /// the person pressed for.
    pub(super) review: Option<Review>,
    pub(super) typed: Typed,
}

impl Server {
    pub(crate) fn new(name: &str) -> Self {
        Self {
            name: name.to_owned(),
            review: None,
            typed: Typed::default(),
        }
    }

    /// The same in another window, where the folder typed starts empty.
    pub(in super::super) fn moved(&self) -> Self {
        Self {
            review: self.review.clone(),
            ..Self::new(&self.name)
        }
    }

    /// Goes on to the review, as Done does, for a picture.
    pub(crate) fn review_for_scene(&mut self, sides: &Sides) {
        self.review = sides.review().ok();
    }

    #[cfg(test)]
    pub(crate) fn reviewing(&self) -> bool {
        self.review.is_some()
    }
}

/// Change sandbox…, or Review sandbox… beside a server that didn't start, on
/// the side of the program whose connection is `id`: opens the dialog in this
/// window, or brings forward the window that shows it. A press after the
/// button could no longer be pressed opens nothing, and neither does a window
/// a script drives, since opening it reads the settings.
pub(crate) fn open(s: &mut App, id: &str, tx: &mut Tx) {
    if tx.key_repeat() || s.windows.get(tx.window_key()).gate.looks_only() {
        return;
    }
    let Some(local) = crate::panes::catalog::local_server(s, id) else {
        return;
    };
    let changeable = runtime::sides(s)
        .side(local.row(), true, None)
        .and_then(|side| side.change)
        .is_some_and(|button| button.enabled);
    if !changeable {
        return;
    }
    let (server, name) = (local.server.to_owned(), local.name.to_owned());
    let now = crate::gate::now(s);
    let here = match s.hand_over(&Held::AddMcpServer, By::Press(tx)) {
        Handed::Here(here) => here,
        Handed::Moved(here, dialog) => {
            if let Dialog::AddServer(old) = &dialog
                && old.server.is_some()
                && runtime::sides(s).server() == Some(server.as_str())
            {
                let mut moved = old.moved(now);
                drop(dialog);
                runtime::sides_mut(s).moved();
                // A press made in the other window is no longer this one's.
                if runtime::sides(s).progress() == Progress::Idle
                    && let Some(server) = &mut moved.server
                {
                    server.review = None;
                }
                s.place_dialog(here, Dialog::AddServer(Box::new(moved)));
                focus_when_shown(tx, keys::CANCEL);
                tx.instant();
                return;
            }
            // Any other opening ends here, with what was typed in it.
            here
        }
        Handed::There(_) => return,
    };
    let Some(read) = runtime::sides_mut(s).open(&server) else {
        return;
    };
    let mut opened = Opened::new(false, Default::default());
    opened.server = Some(Server::new(&name));
    s.place_dialog(here, Dialog::AddServer(Box::new(opened)));
    runtime::run(s, [read]);
    focus_when_shown(tx, keys::CANCEL);
    tx.instant();
}

/// The change open on top in the window `tx` runs in.
fn shown<'a>(s: &'a mut App, tx: &Tx) -> Option<&'a mut Server> {
    opened_mut(s, tx.window_key())?.server.as_mut()
}

/// Changes the sandbox picked for the server as `edit` says.
pub(super) fn edit_sandbox(s: &mut App, edit: impl FnOnce(&mut Sandbox, &Offered)) {
    let sides = runtime::sides_mut(s);
    if let Some(mut sandbox) = sides.sandbox().cloned() {
        edit(&mut sandbox, sides.offered());
        sides.set_sandbox(sandbox);
    }
}

/// Whether Done leads on to the review: core lets the change be reviewed, or
/// a folder is typed that Done adds first.
pub(super) fn may_review(sides: &Sides, typed: &Typed) -> bool {
    let limited = sides
        .sandbox()
        .and_then(Sandbox::picked)
        .is_some_and(Access::limited);
    (limited && !typed.edit.text.is_empty()) || sides.review().is_ok()
}

/// Done on the page that picks the sandbox: on to the review. A folder typed
/// and not added yet is added first; one that can't be a folder keeps the
/// page open, and so does a sandbox that core doesn't let be reviewed, each
/// with the reason on it. The keyboard goes to Back, the first control of the
/// review, so that a second Return doesn't apply.
pub(super) fn done(s: &mut App, tx: &mut Tx) {
    if tx.key_repeat() {
        return;
    }
    let window = s.windows.id_of(tx.window_key());
    let Some(server) = shown(s, tx).filter(|server| server.review.is_none()) else {
        return;
    };
    let typed = !server.typed.edit.text.is_empty();
    let limited = runtime::sides(s)
        .sandbox()
        .and_then(Sandbox::picked)
        .is_some_and(Access::limited);
    if limited && typed && !add_typed(s, window) {
        focus_when_shown(tx, keys::FOLDER_PATH);
        tx.instant();
        return;
    }
    if let Ok(review) = runtime::sides(s).review()
        && let Some(opened) = opened_mut(s, window)
        && let Some(server) = &mut opened.server
    {
        server.review = Some(review);
        opened.stdio.visit += 1;
        focus_when_shown(tx, keys::BACK);
    } else if limited {
        focus_when_shown(tx, keys::FOLDER_PATH);
    }
    tx.instant();
}

/// Back on the review: the page that picks the sandbox, with the pick as it
/// was. False when the dialog on top in `window` is open for anything else. A
/// review whose press is on its way has no Back.
pub(in super::super) fn back(s: &mut App, window: WindowId, tx: &mut Tx) -> bool {
    let idle = runtime::sides(s).progress() == Progress::Idle;
    let Some(opened) = opened_mut(s, window) else {
        return false;
    };
    let Some(server) = &mut opened.server else {
        return false;
    };
    if idle && server.review.take().is_some() {
        opened.stdio.visit += 1;
        // The page gives the keyboard to its own first control.
        focus_when_shown(tx, keys::CANCEL);
    }
    true
}

/// The review on show follows core's, while nothing is on its way: after a
/// newer read it may be of another entry, which only a new press approves.
pub(crate) fn follow(s: &mut App) {
    let sides = runtime::sides(s);
    if sides.server().is_none() || sides.progress() != Progress::Idle {
        return;
    }
    let Ok(review) = sides.review() else {
        return;
    };
    super::super::each_mut(s, |opened| {
        if let Some(server) = &mut opened.server
            && server.review.is_some()
        {
            server.review = Some(review.clone());
        }
    });
}

/// What Apply and restart approves now, or why it can't be pressed.
pub(super) fn approval(s: &App) -> Result<Approval, Blocked> {
    let approval = runtime::sides(s).approval()?;
    if settings_safety::level_changing(s) {
        return Err(Blocked::LevelChanging);
    }
    Ok(approval)
}

/// Apply and restart: the gate lets the press through once, for exactly the
/// server, the settings entry and the sandbox the review shows, and one plan
/// is asked for. A press drawn for anything else sends nothing.
pub(super) fn apply(s: &mut App, drawn: &Approval, tx: &mut Tx) {
    if tx.key_repeat() {
        return;
    }
    let reviewing = opened(s, tx.window_key())
        .and_then(|opened| opened.server.as_ref())
        .is_some_and(|server| server.review.is_some());
    // A read or a reconnect can precede the frame that replaces the button.
    let Ok(approval) = approval(s) else {
        return;
    };
    if !reviewing || &approval != drawn || !s.allows(keys::APPLY_SANDBOX, &approval.operation, tx) {
        return;
    }
    runtime::press(s, &approval);
    tx.instant();
}

/// Check again on a change there is no telling of, or one that still waits:
/// one more read, never a write. A window a script drives reads nothing.
pub(super) fn check_again(s: &mut App, tx: &mut Tx) {
    if tx.key_repeat() || s.windows.get(tx.window_key()).gate.looks_only() {
        return;
    }
    if shown(s, tx).is_some() {
        let read = runtime::sides_mut(s).check_again();
        runtime::run(s, read);
    }
    tx.instant();
}

/// Try again: the adapter's list, its settings or both are read once more.
/// False when the dialog is open for anything else.
pub(super) fn read_again(s: &mut App, tx: &mut Tx, list: bool, settings: bool) -> bool {
    if shown(s, tx).is_none() {
        return false;
    }
    runtime::read_again(s, list, settings);
    tx.instant();
    true
}

/// Apply and restart exactly as the dialog draws it now, for a test to press
/// later, after what it names changed. None while it can't be pressed.
#[cfg(test)]
pub(crate) fn as_drawn(s: &App) -> Option<super::super::KeptPress> {
    let approval = approval(s).ok()?;
    Some(Box::new(move |s: &mut App, tx: &mut Tx| {
        apply(s, &approval, tx)
    }))
}
