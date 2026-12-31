//! What the app asks right after its own Add dialog saved a key: how the key
//! is paid, when the vault doesn't know, and then whether Fonsos may use a
//! key with a price per use by themselves, when AI Model Routing asks it.
//!
//! A dialog that comes up under a press meant for something else is worse
//! than none. So one opens by itself only within a few seconds of the save,
//! and only while the window that saved the key is still the active one,
//! still shows this place and has nothing else open. The first time that
//! isn't so ends it for good. The line under the key's row
//! ([`undecided`]) keeps the second question.

use std::time::Instant;

use alfonso_core::panes::settings::routing_page::paid_choice::{OPENS_WITHIN, account_of, words};
use alfonso_core::sign_ins::state::{Panel, PanelPhase};
use alfonso_core::wire::connectors::cost::Metadata;
use alfonso_core::wire::connectors::{Connector, Kind};
use alfonso_core::wire::login::{self, Event, Mode};
use rune::{El, IntoPressHandler, Tx, row};

use super::list::command;
use super::{TITLE, add, cost_edit, note, row_key};
use crate::dialog::{Dialog, paid_choice};
use crate::shown::Shown;
use crate::source::routing_page::paid;
use crate::state::{App, WindowId};
use crate::ui::action::{Size, Weight};
use crate::ui::scale::{S6, S8, S12};
use alfonso_core::sign_ins::uses::Listing;

/// A key that was just saved, while a dialog may still open for it.
pub(super) struct Saved {
    window: WindowId,
    /// The page the window showed at the save.
    view: String,
    /// The vault's id of the key.
    key: String,
    at: Instant,
    /// Whether the person just said that the key is paid per use, in the
    /// dialog that is still open and goes on to the next question.
    goes_on: bool,
}

/// Whether the sign-in `panel` is Add's, waiting for a key. What it saves is
/// a key and no account.
pub(super) fn takes_key(panel: &Panel) -> bool {
    add::is_add(panel) && matches!(panel.phase(), PanelPhase::Live(Mode::Key))
}

/// The entry an ended sign-in saved: its id, and the account the provider
/// gave it, if any.
pub(super) fn saved_by(event: &[u8]) -> Option<(String, Option<String>)> {
    match login::decode_event(event) {
        Ok(Event::Done { id, identity, .. }) => Some((id, identity.account_id)),
        _ => None,
    }
}

/// Add saved the key `key`. Its dialog is still open in the window that did
/// it; without one, nobody waits for a question.
pub(super) fn saved(s: &mut App, key: &str, account_id: Option<&str>) {
    let Some(window) = s
        .windows
        .ids()
        .into_iter()
        .find(|&window| add::shown_in(s, window))
    else {
        alfonso_core::log_line!("sign-ins: a key was saved with Add's dialog gone; nothing asks");
        return;
    };
    start(s, window, key, account_id, false);
}

fn start(s: &mut App, window: WindowId, key: &str, account_id: Option<&str>, goes_on: bool) {
    let saved = Saved {
        window,
        view: s.view_of(window).id.clone(),
        key: key.to_owned(),
        at: crate::gate::now(s),
        goes_on,
    };
    Shown::quiet(&mut s.panes.sign_ins).after_save = Some(saved);
    paid::key_saved(s, account_of(account_id, key).to_owned());
}

/// The person said in the dialog over `window` that the key `key` is paid
/// per use, and the vault saved it. The dialog stays until routing has said
/// whether there is more to ask.
pub(super) fn paid_per_use(s: &mut App, window: WindowId, key: &str) {
    let account_id = listed(s, key).and_then(|row| row.account_id.clone());
    start(s, window, key, account_id.as_deref(), true);
}

fn listed<'a>(s: &'a App, key: &str) -> Option<&'a Connector> {
    let rows = Shown::peek(&s.panes.sign_ins).vault.rows()?;
    rows.iter().find(|row| row.id == key)
}

/// Opens the dialog that is due, once the vault lists the key and routing
/// has said what there is to ask. Returns whether a dialog opened or closed.
pub(super) fn poll(s: &mut App) -> bool {
    let shown = !super::windows_showing(s).is_empty();
    let before = std::mem::replace(&mut Shown::quiet(&mut s.panes.sign_ins).in_sight, shown);
    if shown && !before {
        // The place reads the question once each time it comes into sight.
        paid::read_again(s);
    }
    let Some(saved) = &Shown::peek(&s.panes.sign_ins).after_save else {
        return false;
    };
    let (window, key, goes_on) = (saved.window, saved.key.clone(), saved.goes_on);
    let in_time = crate::gate::now(s).saturating_duration_since(saved.at) < OPENS_WITHIN;
    if !in_time {
        alfonso_core::log_line!("sign-ins: no dialog about the saved key came in time");
        return end(s, window, goes_on);
    }
    if let Some(changed) = moved_on(s, saved) {
        alfonso_core::log_line!("sign-ins: no dialog about the saved key, because {changed}");
        return end(s, window, goes_on);
    }
    let Some(row) = listed(s, &key) else {
        return false;
    };
    if !goes_on && unknown_cost(row) {
        let company = company(s, row);
        if cost_edit::ask(s, window, &key, company) {
            // The next question waits for this one's answer.
            end(s, window, false);
            return true;
        }
        // The list may be on its way still.
        return false;
    }
    match paid::opens(s) {
        Some(plan) => {
            Shown::quiet(&mut s.panes.sign_ins).after_save = None;
            paid_choice::open_by_itself(s, window, &plan);
            true
        }
        None if paid::may_open(s) => false,
        None => end(s, window, goes_on),
    }
}

/// No dialog opens for the key any more. One that waited for the next
/// question closes: what it asked is saved.
fn end(s: &mut App, window: WindowId, goes_on: bool) -> bool {
    Shown::quiet(&mut s.panes.sign_ins).after_save = None;
    paid::moved_on(s);
    let waits = goes_on && s.windows.has(window) && asks_cost(s, window);
    if waits {
        s.close_dialog(window);
    }
    waits
}

fn asks_cost(s: &App, window: WindowId) -> bool {
    matches!(&*s.windows.get(window).dialog, Some(Dialog::KeyCost(opened)) if opened.asks())
}

/// What changed about the window since the save, in words for the log; none
/// while it still is as the person left it.
fn moved_on(s: &App, saved: &Saved) -> Option<&'static str> {
    if !s.windows.has(saved.window) {
        return Some("its window is closed");
    }
    let (window, view) = (s.windows.get(saved.window), s.view_of(saved.window));
    let nothing_open = match &*window.dialog {
        None => !saved.goes_on,
        Some(_) => saved.goes_on && asks_cost(s, saved.window),
    };
    let as_it_was = [
        (*window.window_active, "its window isn’t active"),
        (!window.gate.looks_only(), "a script drives its window"),
        (
            view.id == saved.view && view.template_name() == TITLE,
            "its window shows another page",
        ),
        (nothing_open, "a dialog is open"),
        (
            window.menu.is_none() && window.pending_command.is_none(),
            "a menu or a command is open",
        ),
    ];
    as_it_was
        .into_iter()
        .find_map(|(holds, changed)| (!holds).then_some(changed))
}

/// Whether the vault doesn't know how the key is paid and the person can
/// say it here: not of another computer's key, nor of one with two values
/// before one of them is chosen.
fn unknown_cost(row: &Connector) -> bool {
    row.cost == Metadata::Unknown
        && row.kind == Kind::ApiKey
        && row.home_computer.is_none()
        && row.sync_conflict.is_none()
}

/// Who charges for the key, as its row names it.
fn company(s: &App, row: &Connector) -> String {
    let vault = &Shown::peek(&s.panes.sign_ins).vault;
    let served = row
        .fusiform_provider_id
        .as_deref()
        .and_then(|id| vault.catalog_name(id));
    alfonso_core::sign_ins::provider_name(row, served).to_owned()
}

/// The quiet line under a key's row while nobody has said whether Fonsos may
/// use it by themselves, with the button that asks it. A plan set for all
/// computers can't be answered here, so its line has no button.
pub(super) fn undecided(s: &App, pane: u64, at: &Listing, row_of: &Connector) -> Option<El> {
    let account = account_of(row_of.account_id.as_deref(), &row_of.id);
    let plan = paid::question(s).about(account)?;
    let decide = plan.locked.is_none().then(|| {
        let plan = plan.id.clone();
        decide_button(s, move |s: &mut App, tx: &mut Tx| {
            paid_choice::open(s, &plan, tx)
        })
        .key(decide_key(pane, at))
    });
    Some(
        row()
            .w_full()
            .min_w(0.)
            .flex_wrap()
            .center_y()
            .gap(S8)
            .px(S12)
            .pb(S6)
            .child(note(s, words::NOT_YET).key(format!("{}-undecided", row_key(pane, at))))
            .children(decide),
    )
}

fn decide_button<M>(s: &App, press: impl IntoPressHandler<M>) -> El {
    command(s, words::DECIDE, Weight::Plain, Size::Compact, true, press)
}

pub(super) fn decide_key(pane: u64, at: &Listing) -> String {
    format!("{}-decide", row_key(pane, at))
}
