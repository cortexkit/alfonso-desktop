//! The quiet line over the limits that says at which midnight their day
//! starts, and the list of time zones its button opens. Picking a zone writes
//! nothing: it opens the review that a limit for all computers has.

use alfonso_core::panes::{
    flows::zone_name,
    spending::{
        day_start::{self, Line, ZoneEdit, Zones},
        settings as limits,
        shared::SharedEdit,
    },
};
use alfonso_core::wire::spend_limits::Status;
use std::collections::BTreeSet;

use rune::{El, Tx, col, row};

use super::{gated, in_pane, open_review, restore, selected};
use crate::{
    panes::analytics::budgets::{self, caption, styled},
    source::settings_reads::{
        Driver,
        shared::{self, delivery},
    },
    state::{App, WindowId},
    ui::{
        picker::{self, Lead, Opened, Row, Words},
        scale::{S4, S8, TEXT},
    },
};

const ZONES: Words = Words {
    list: "Time zones",
    find: "Find a time zone",
    none: "No time zone has that name",
};

/// Under this computer's own zone in the list.
const HERE: &str = "This computer";

fn status(s: &App) -> Option<&Status> {
    let read = s.data.spending.read.as_ref()?;
    read.as_ref().ok().map(|read| &read.status)
}

/// Whether the line in `pane` says in which zone the day starts whatever the
/// page's title says, so that the title needn't.
pub(in crate::panes::analytics) fn said(s: &App, window: WindowId, pane: u64) -> bool {
    let Some(zones) = shared::zones(s) else {
        return false;
    };
    if selected(s, window, pane) {
        matches!(Line::of(&zones, status(s)), Some(Line::In(_)))
    } else {
        zones.own().is_some()
    }
}

/// A quiet line over the limits, with what can be pressed beside it.
fn quiet(s: &App, words: String, button: Option<El>) -> El {
    row()
        .w_full()
        .min_w(0.)
        .flex_wrap()
        .center_y()
        .gaps(S4, S8)
        .child(styled(words, TEXT, s.palette.ink_3).min_w(0.).wrap())
        .children(button)
}

/// `words` as a link beside such a line.
fn link(s: &App, words: &'static str) -> El {
    row()
        .center_y()
        .role("button")
        .child(styled(words, TEXT, s.palette.link_ink))
}

/// The line on this computer's own page. A zone of its own has the way back
/// to the shared one, where a restore can start from this window.
pub(super) fn here(s: &App, window: WindowId, pane: u64, titled: bool) -> Option<El> {
    let zones = shared::zones(s)?;
    let (words, own) = day_start::here(&zones, status(s), titled)?;
    let button = (own && restore::available(s, window)).then(|| {
        gated(
            link(s, day_start::USE_SHARED),
            format!("budget-restore-{pane}-day-start"),
            move |s, tx| restore::zone_from_page(s, window, pane, &zones, tx),
        )
        .label(format!("{} {}", day_start::USE_SHARED, day_start::TITLE))
    });
    Some(quiet(s, words, button))
}

/// The line among the limits for all computers, with its button where this
/// window can change them.
pub(super) fn everywhere(s: &App, window: WindowId, pane: u64) -> Option<El> {
    let words = Line::of(&shared::zones(s)?, status(s))?.words();
    let change = (!Driver::read_only(s, window)).then(|| {
        let key = format!("budget-day-start-{pane}");
        zones_button(s, window, pane, key, day_start::CHANGE).label(format!(
            "{} {}",
            day_start::CHANGE,
            day_start::TITLE
        ))
    });
    Some(quiet(s, words, change))
}

/// What the page knows beyond the last report of the hour at which the other
/// computers' days start.
#[derive(Default)]
pub(in crate::panes::analytics) struct DayStarts {
    /// The computers, by id, with a time zone of their own in their settings.
    pub(in crate::panes::analytics) own: BTreeSet<String>,
    pub(in crate::panes::analytics) pending: BTreeSet<String>,
    /// Whether a zone for all computers can be picked here, and would help.
    pub(in crate::panes::analytics) offered: bool,
}

impl DayStarts {
    pub(in crate::panes::analytics) fn of(s: &App, window: WindowId) -> Self {
        let zones = shared::zones(s);
        Self {
            own: delivery::own_zones(s),
            pending: if zones.as_ref().is_some_and(|z| z.shared.is_some()) {
                delivery::pending_zones(s)
            } else {
                BTreeSet::new()
            },
            offered: !Driver::read_only(s, window) && zones.as_ref().is_some_and(day_start::helps),
        }
    }
}

/// `words` about a computer whose day starts at another hour, with the way to
/// one midnight. `key` is the line's own.
pub(in crate::panes::analytics) fn elsewhere(
    s: &App,
    window: WindowId,
    pane: u64,
    words: &str,
    key: &str,
) -> El {
    let button = zones_button(
        s,
        window,
        pane,
        format!("{key}-one-midnight"),
        day_start::USE_ONE,
    );
    col().w_full().min_w(0.).pt(S8).child(
        row()
            .w_full()
            .min_w(0.)
            .flex_wrap()
            .center_y()
            .gaps(S4, S8)
            .child(caption(words, &s.palette))
            .child(button.label(day_start::USE_ONE)),
    )
}

/// The other computers that go on in a time zone of their own when all
/// computers share `zone`, by the names Budgets gives them.
pub(crate) fn apart(s: &App, zone: &str) -> Vec<String> {
    let own = delivery::own_zones(s);
    let alfonso_core::panes::spending::Page::Shown(shown) = budgets::page(s) else {
        return Vec::new();
    };
    let rows = shown.budget.map(|budget| budget.computers.rows);
    rows.into_iter()
        .flatten()
        .filter(|machine| {
            machine.id.as_ref().is_some_and(|id| own.contains(id))
                && machine.time_zone().is_some_and(|its| its != zone)
        })
        .map(|machine| machine.name)
        .collect()
}

/// `words` as the button under `key` that opens the list of time zones.
fn zones_button(s: &App, window: WindowId, pane: u64, key: String, words: &'static str) -> El {
    let face = link(s, words);
    let anchor = key.clone();
    let open = picker::open_from(s, window, &key);
    picker::trigger(
        gated(face, key, move |s, tx| {
            offer(s, window, pane, &anchor, tx);
        }),
        open,
    )
}

/// This computer's own zone: the one its Spending Tracker counts in while the
/// settings name none, and otherwise the system's.
fn this_computers(s: &App, zones: &Zones) -> String {
    let counted = match (&zones.shared, &zones.local, status(s)) {
        (None, None, Some(status)) => day_start::counted_in(status),
        _ => None,
    };
    counted.map_or_else(|| zone_name(s.zone()), str::to_owned)
}

fn offer(s: &mut App, window: WindowId, pane: u64, anchor: &str, tx: &mut Tx) {
    if s.windows.id_of(tx.window_key()) != window
        || !in_pane(s, window, pane)
        || Driver::read_only(s, window)
        || s.windows.get(window).dialog.is_some()
    {
        return;
    }
    let Some(zones) = shared::zones(s) else {
        return;
    };
    let here = this_computers(s, &zones);
    let (names, picked) = day_start::choices(Some(&here), zones.shared.as_deref());
    let rows = names.iter().map(|zone| Row {
        label: zone.clone(),
        lead: Lead::Plain {
            also: day_start::found_by(zone),
        },
        mark: None,
        line: (*zone == here).then(|| HERE.to_owned()),
    });
    let opened = Opened::new(anchor, ZONES, rows.collect(), picked, move |s, at, tx| {
        if let Some(zone) = names.get(at) {
            review(s, window, pane, zone, tx);
        }
    });
    picker::open(s, opened.align_start(), tx);
}

/// Opens the review of `zone` for all computers. The one they share already
/// changes nothing.
fn review(s: &mut App, window: WindowId, pane: u64, zone: &str, tx: &Tx) {
    if s.windows.id_of(tx.window_key()) != window
        || !in_pane(s, window, pane)
        || Driver::read_only(s, window)
        || s.windows.get(window).dialog.is_some()
    {
        return;
    }
    let revision = s.data.budget_shared.next();
    let Some((schema, pair)) = shared::current_pair(&s.data, &limits::key()) else {
        return;
    };
    let Ok(Some(edit)) = ZoneEdit::stage(zone, revision, schema, pair) else {
        return;
    };
    // The review belongs to the limits for all computers, also when the list
    // was opened from this computer's page.
    if !selected(s, window, pane) {
        let views = &mut s.windows.get_mut(window).panes.budgets;
        views.shared.picked.insert(pane, true);
    }
    open_review(s, window, pane, SharedEdit::DayStart(Box::new(edit)));
}
