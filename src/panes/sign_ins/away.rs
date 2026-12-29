//! A sign-in belongs to the app, not to the page or the window it was begun
//! in. The person finishes it in the browser, and while they wait for it they
//! may look at another page, close the dialog it was begun in or close its
//! window: it goes on, and Sign-ins & keys shows where it stands. Only
//! cancelling it, its own end, a lost connection to the vault, and closing
//! the last window end it.
//!
//! What isn't in the browser yet goes with its place. A dialog closed before
//! its sign-in's page was opened lets it go, and a key typed into a form is
//! never kept behind.
//!
//! How a sign-in ended waits too. A failed one keeps its reason, holding up no
//! other, until the person closes it or starts another. One that ended well
//! keeps its row open until the list is in sight.

use alfonso_core::sign_ins::state::{Panel, WriteId};
use rune::Tx;

use super::{TITLE, actions, add, connect, row_key, secrets, session, viewport_key};
use crate::dialog::one_holder::Held;
use crate::shown::Shown;
use crate::state::{App, WindowId};
use crate::views::Component;

/// What the route keeps to tell what may go on without its place.
#[derive(Default)]
pub(super) struct Away {
    /// The sign-in a dialog shows, or showed until it closed before the
    /// sign-in was in the browser: it goes with that dialog.
    in_dialog: Option<WriteId>,
    /// The page's own forms and rows were let go of since it was last in
    /// sight, and only its sign-in is left.
    let_go: bool,
}

/// Whether the list of Sign-ins & keys, not its Secrets tab, is the page of
/// `window`.
fn lists(s: &App, window: WindowId) -> bool {
    !s.panes.sign_ins.secrets.selected && s.view_of(window).template_name() == TITLE
}

fn in_sight(s: &App) -> bool {
    s.windows.ids().into_iter().any(|window| lists(s, window))
}

/// Whether a dialog over `window` shows the sign-in `panel`.
fn dialog_shows(s: &App, panel: &Panel, window: WindowId) -> bool {
    if add::is_add(panel) {
        return s.window_holds(&Held::AddSignIn, window);
    }
    panel
        .connect()
        .is_some_and(|need| connect::needs_over(s, window).contains(need))
}

/// Whether a window other than `gone` shows the sign-in `panel`.
pub(super) fn shown(s: &App, panel: &Panel, gone: Option<WindowId>) -> bool {
    s.windows
        .ids()
        .into_iter()
        .filter(|window| Some(*window) != gone)
        .any(|window| lists(s, window) || dialog_shows(s, panel, window))
}

/// Whether the open sign-in goes on, or how the last one ended still waits
/// for the person, once the page and the window `gone`, if one closes, are
/// gone.
pub(super) fn goes_on(s: &App, gone: Option<WindowId>) -> bool {
    let state = Shown::peek(&s.panes.sign_ins);
    let Some(panel) = state.vault.panel() else {
        return state.vault.unseen();
    };
    panel.in_browser()
        || (!panel.types_key() && state.away.in_dialog != Some(panel.id()))
        || shown(s, panel, gone)
}

/// Notes on every poll whether the open sign-in stands in a dialog, before
/// anything the vault answered is taken: one in the browser when its dialog
/// closed is on its own from then on, however it ends.
pub(super) fn follow(s: &mut App) {
    let state = Shown::peek(&s.panes.sign_ins);
    let held = state.away.in_dialog;
    let now = state.vault.panel().and_then(|panel| {
        let id = panel.id();
        let dialog = s
            .windows
            .ids()
            .into_iter()
            .any(|window| dialog_shows(s, panel, window));
        (dialog || (held == Some(id) && !panel.in_browser())).then_some(id)
    });
    if now != held {
        Shown::quiet(&mut s.panes.sign_ins).away.in_dialog = now;
    }
}

/// Whether the page's forms still have to be let go of, now that only its
/// sign-in keeps the route open. `wanted` says that something in sight does.
pub(super) fn to_let_go(s: &mut App, wanted: bool) -> bool {
    let away = &mut Shown::quiet(&mut s.panes.sign_ins).away;
    if wanted {
        away.let_go = false;
    }
    !wanted && !away.let_go
}

/// The page was let go of and its sign-in goes on. `shown` says that another
/// window still shows it: there it stands as it did, with a key it is
/// sending, and only what a press had readied is gone.
pub(super) fn left(state: &mut super::State, shown: bool) {
    if shown {
        state.vault.drop_confirmations();
        return;
    }
    state.vault.step_away();
    state.away.let_go = true;
    state.away.in_dialog = None;
}

/// The list was in sight when the vault's answer came, so nothing of it waits.
pub(super) fn answered(s: &mut App) {
    if Shown::peek(&s.panes.sign_ins).vault.unseen() && in_sight(s) {
        Shown::quiet(&mut s.panes.sign_ins).vault.seen();
    }
}

/// Shows the person who came back to the list how the sign-in ended: its row,
/// opened by the vault's answer, is picked and brought into sight. It waits
/// until the list has that row.
pub(super) fn settle(s: &mut App, tx: &mut Tx) -> bool {
    let state = Shown::peek(&s.panes.sign_ins);
    let window = s.windows.id_of(tx.window_key());
    if !state.vault.unseen() || !lists(s, window) {
        return false;
    }
    let at = actions::opened(state);
    if at.is_none() && state.vault.raw_opened_row().is_some() {
        return false;
    }
    let state = &mut s.panes.sign_ins;
    state.vault.seen();
    if let Some(at) = at {
        state.picked = Some(at.clone());
        if let Some(pane) = pane(s, tx) {
            tx.scroll_into_view_in(viewport_key(pane), row_key(pane, &at));
        }
    }
    true
}

/// The pane of the list in the window `tx` runs in.
fn pane(s: &App, tx: &Tx) -> Option<u64> {
    s.shown_panes(tx.window_key())
        .into_iter()
        .find(|(_, component)| *component == Component::SignIns)
        .map(|(pane, _)| pane)
}

/// The sign-in the page shows above its list: one begun elsewhere, or one
/// begun with Add while no window has Add's dialog open.
pub(super) fn boxed(s: &App) -> Option<&Panel> {
    s.panes.sign_ins.vault.panel().filter(|panel| {
        panel.connect().is_some()
            || panel.restores_lost_login()
            || (add::is_add(panel)
                && !panel.types_key()
                && !s
                    .windows
                    .ids()
                    .into_iter()
                    .any(|window| s.window_holds(&Held::AddSignIn, window)))
    })
}

/// A press on `control`, which starts a sign-in, while another is open: it
/// shows that one instead. False while none is, and nothing happened. A press
/// the input gate refuses shows nothing either.
pub(super) fn lead(s: &mut App, control: &str, tx: &mut Tx) -> bool {
    if !s.panes.sign_ins.vault.sign_in_open() {
        return false;
    }
    let press = actions::pressed(s, control, tx);
    let now = crate::gate::now(s);
    let gate = &s.windows.get(tx.window_key()).gate;
    if tx.window_visible() && gate.check_press(press, now).is_ok() {
        show(s, tx);
    }
    true
}

/// Shows the open sign-in where it stands: in Add's dialog in the window that
/// has it, else in Sign-ins & keys here, in its row or above the list.
fn show(s: &mut App, tx: &mut Tx) {
    let Some(panel) = s.panes.sign_ins.vault.panel() else {
        return;
    };
    let (id, row) = (panel.id(), panel.row_id().map(str::to_owned));
    if add::is_add(panel) && s.forward_to_holder(&Held::AddSignIn, tx) {
        return;
    }
    secrets::select(s, false, tx);
    if let Some(row) = row {
        actions::open_key(s, Some(&row), tx);
        return;
    }
    s.press_view(TITLE, tx);
    if let Some(pane) = pane(s, tx) {
        tx.scroll_into_view_in(viewport_key(pane), session::step_key(pane, Some(id)));
    }
}
