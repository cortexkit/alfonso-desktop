//! Letting another of the person's computers keep a sign-in, on the page: the
//! line of an open row that says which computer keeps it, with "Move…" or,
//! while it is on its way, "Stop", and what both say afterwards. The dialog
//! "Move…" opens is in [`dialog`]; the rules and all words are core's
//! (`alfonso_core::sign_ins::moving`).
//!
//! All of it shows only while the vault on this computer says that it can
//! move a sign-in ([`shown`]).

use alfonso_core::panes::computers::{not_connected, platform};
use alfonso_core::sign_ins::moving::{self as rules, Computer, Reach};
use alfonso_core::sign_ins::state::{MoveSaid, RowKey};
use alfonso_core::sign_ins::uses::Listing;
use alfonso_core::spoken;
use alfonso_core::wire::computers::Device;
use alfonso_core::wire::connectors::{Connector, Kind};
use rune::{El, IntoPressHandler, Tx, col, row, text};

use super::{
    TITLE, actions, detail,
    list::{called, command, home_name},
    note, route, row_key,
    secrets::fleet::computer_name,
};
use crate::shown::Shown;
use crate::state::App;
use crate::ui::action::{Size, Weight};
use crate::ui::scale::{S4, TEXT};

pub(crate) mod dialog;

/// Whether the vault here says that it can let another computer keep a
/// sign-in: what it last declared, so that nothing goes from the page while a
/// connection comes back. Sample scenes use `pictures_move` instead of a vault.
pub(super) fn shown(s: &App) -> bool {
    s.panes.sign_ins.pictures_move || s.data.local_vault.moved_sign_ins()
}

/// Whether it says so on the connection in use. Nothing is sent without that.
pub(super) fn offered(s: &App) -> bool {
    s.panes.sign_ins.pictures_move || s.data.local_vault.moves_sign_ins(route::open_link(s))
}

/// Whether Connected Devices has to be followed for the page: a window shows
/// the list, and a sign-in in it can be moved or is on its way. Asked before a
/// row is open, so that its line is complete when it opens.
pub(crate) fn wants_computers(s: &App) -> bool {
    let view = Shown::peek(&s.panes.sign_ins);
    let link = route::open_link(s);
    !view.secrets.selected
        && Shown::peek(&s.data.local_vault).moves_sign_ins(link)
        && view.vault.rows().is_some_and(|rows| {
            rows.iter()
                .any(|row| row.moving.is_some() || rules::movable(row))
        })
        && s.windows
            .ids()
            .into_iter()
            .any(|window| s.view_of(window).template_name() == TITLE)
}

/// Registers what the lines read with the list, whose rows are built later.
pub(super) fn register(s: &App) {
    let _ = (shown(s), &*s.data.computers, s.data.computer_names());
}

/// The person's other computers that this one is paired with, as the dialog
/// lists them. One without a name is left out: no button could say which it
/// is.
fn computers(s: &App) -> Vec<Computer> {
    let Some(inventory) = s.data.computers.inventory.as_ref() else {
        return Vec::new();
    };
    let paired = |device: &&Device| {
        !matches!(device.class.as_str(), "phone" | "app" | "sim")
            && device
                .trust
                .as_deref()
                .is_none_or(|trust| trust == "verified")
    };
    let computers = inventory
        .devices
        .iter()
        .filter(paired)
        .filter_map(|device| {
            Some(Computer {
                member: format!("fed-computer:{}", device.fingerprint),
                name: s.data.computer_label(&device.fingerprint)?.to_owned(),
                system: device.platform.as_deref().map(platform),
                reach: reach(device),
            })
        })
        .collect();
    rules::in_order(computers)
}

fn reach(device: &Device) -> Reach {
    // Only the words count here, so no time is worked out.
    match not_connected(Some(device), 0, Default::default()) {
        Some((words, _)) => Reach::Off(words),
        None if alfonso_core::panes::computers::connected(Some(device)) => Reach::Connected,
        None => Reach::Unknown,
    }
}

/// What a row says beside its name.
pub(super) struct Line {
    pub(super) shown: String,
    /// The same with a long name whole, for a screen reader.
    pub(super) spoken: String,
}

/// The row's line while its sign-in is on its way to another computer, or
/// while the vault makes the move.
pub(super) fn line(s: &App, r: &Connector) -> Option<Line> {
    let step = s.panes.sign_ins.vault.move_under_way(&r.id);
    let (to, words): (_, fn(Option<&str>) -> String) = match (&r.moving, step) {
        (Some(moving), _) => (&moving.to, rules::on_its_way),
        (None, Some(step)) => (&step.to, rules::moving_to),
        (None, None) => return None,
    };
    let name = computer_name(s, to);
    shown(s).then(|| Line {
        shown: words(name.map(rules::row_name).as_deref()),
        spoken: words(name),
    })
}

/// Why the vault didn't move the row's sign-in or didn't stop its move, for
/// the row while no dialog says it.
pub(super) fn notice(s: &App, r: &Connector) -> Option<String> {
    (shown(s) && !dialog::open_for(s, &r.id))
        .then(|| refused(s, r))
        .flatten()
}

fn refused(s: &App, r: &Connector) -> Option<String> {
    Some(match s.panes.sign_ins.vault.move_said(&r.id)? {
        MoveSaid::Refused { to, refusal } => {
            rules::refusal(refusal, computer_name(s, to), home_name(s, r).as_deref()).into_owned()
        }
        MoveSaid::Unanswered(words) => words.clone(),
        MoveSaid::Moved { .. } | MoveSaid::NotStopped => return None,
    })
}

/// The line of the open row `r`, which this computer keeps: that it does, and
/// the button that changes it. None where there is nothing to change.
pub(super) fn fact(s: &App, pane: u64, at: &Listing, r: &Connector, drawn: &RowKey) -> Option<El> {
    let vault = &s.panes.sign_ins.vault;
    let step = vault.move_under_way(&r.id);
    let (action, under) = if let Some(moving) = &r.moving {
        let to = computer_name(s, &moving.to);
        let under = match vault.move_said(&r.id) {
            Some(MoveSaid::NotStopped) => rules::not_stopped(to),
            _ => rules::waits(to),
        };
        let stop = (!vault.unrecognised()).then(|| stop(s, pane, at, r, drawn, step.is_none()));
        (stop, Some(under))
    } else if step.is_some()
        || rules::movable(r) && !vault.unrecognised() && !computers(s).is_empty()
    {
        // The button keeps its place while the vault makes the move, which
        // the row's own line says.
        (Some(open(s, pane, at, r, step.is_none())), None)
    } else {
        return None;
    };
    shown(s).then(|| kept_on(s, pane, at, rules::THIS_COMPUTER, action, under))
}

/// A copy already names its computer in the header. Only a recent move or
/// a move that has to start there needs a line of its own.
pub(super) fn copy_note(s: &App, r: &Connector) -> Option<El> {
    (r.kind == Kind::Account && shown(s)).then(|| {
        let name = home_name(s, r);
        let line = match s.panes.sign_ins.vault.move_said(&r.id) {
            Some(MoveSaid::Moved { .. }) => rules::moved(name.as_deref()),
            _ => rules::move_from(name.as_deref()),
        };
        note(s, &line).role("status")
    })
}

fn kept_on(
    s: &App,
    pane: u64,
    at: &Listing,
    home: &str,
    action: Option<El>,
    under: Option<String>,
) -> El {
    let key = format!("{}-kept-on", row_key(pane, at));
    let value = text(home.to_owned())
        .font(TEXT)
        .color(s.palette.ink_2)
        .wrap_anywhere();
    col()
        .min_w(0.)
        .gap(S4)
        .child(detail::fact_row(s, rules::KEPT_ON, value, action))
        .children(under.map(|under| {
            col()
                .w_full()
                .min_w(0.)
                .pl(detail::FACT_VALUE)
                .child(note(s, &under).key(format!("{key}-note")).role("status"))
        }))
        .key(key)
}

pub(super) fn move_key(pane: u64, at: &Listing) -> String {
    format!("{}-move", row_key(pane, at))
}

pub(super) fn stop_key(pane: u64, at: &Listing) -> String {
    format!("{}-stop-move", row_key(pane, at))
}

fn button<M>(
    s: &App,
    at: &Listing,
    r: &Connector,
    words: &str,
    enabled: bool,
    press: impl IntoPressHandler<M>,
) -> El {
    command(s, words, Weight::Plain, Size::Compact, enabled, press).label(spoken::about(
        words,
        &called(s, r, at),
        sentences::Language::English,
    ))
}

/// "Move…", which only opens the dialog and sends nothing.
fn open(s: &App, pane: u64, at: &Listing, r: &Connector, enabled: bool) -> El {
    let key = move_key(pane, at);
    let listing = at.clone();
    button(
        s,
        at,
        r,
        rules::MOVE,
        enabled,
        move |s: &mut App, tx: &mut Tx| dialog::open(s, pane, &listing, tx),
    )
    .key(key)
}

/// "Stop", for the move it is drawn for: a pointer held on it while that
/// changes is released on no button.
fn stop(s: &App, pane: u64, at: &Listing, r: &Connector, drawn: &RowKey, enabled: bool) -> El {
    let key = stop_key(pane, at);
    let (target, control) = (drawn.clone(), key.clone());
    let press = move |s: &mut App, tx: &mut Tx| {
        if !tx.key_repeat() && offered(s) {
            actions::control(s, &control, tx, |state, input| {
                state.vault.press_stop_move(&target, input)
            });
        }
    };
    row()
        .key(super::this_computer_only::held_key(&key, drawn))
        .min_w(0.)
        .child(button(s, at, r, rules::STOP, enabled, press).key(key))
}
