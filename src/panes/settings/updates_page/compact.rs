//! One-line update rows and their controls. Only status messages and the
//! restart question keep the larger cards used by the rest of Settings.

use rune::{El, col, row};

use super::{Action, App, Drawn, Edge, InWindow, Part, Pending, Row, changes, styled};
use crate::icons::{CHEVRON_DOWN, CHEVRON_RIGHT};
use crate::source::catalog_reads::{discovered_updates, drawn_updates};
use crate::ui::scale::{
    CONTROL_SMALL, S2, S4, S8, S12, S16, SETTINGS_ROW_TITLE, UPDATES_CHEVRON, UPDATES_DETAIL,
    UPDATES_DIVIDER, UPDATES_NARROW, UPDATES_ROW, UPDATES_ROW_END, UPDATES_ROW_START,
};
use crate::ui::{hand_if, icon, pressable};

pub(super) fn computer(
    s: &InWindow,
    width: f32,
    edge: Edge,
    (line, update): (Row, &Pending),
    key: String,
) -> El {
    let spoken = versions(&update.name, update.from.as_deref(), &update.to);
    let detail = super::detail(&line);
    if let Some(notes) = &update.changes {
        let open = changes::open(s, update);
        let face = face(
            s,
            width,
            edge,
            &update.name,
            Some(&detail),
            None,
            Some(chevron(s, open)),
        )
        .key(key);
        let control = button(s, face, spoken, true).expanded(open);
        let body = open.then(|| changes::body(s, update, notes));
        let update = update.clone();
        return col()
            .w_full()
            .min_w(0.)
            .child(pressable(control, move |s: &mut App, tx| {
                changes::toggle(s, &update, tx)
            }))
            .children(body);
    }
    let drawn = Drawn::Row(Part::Computer, line.clone());
    let link = line.action.map(|(label, action)| {
        let control = quiet_link(s, label, &format!("{label}: {spoken}")).key(key);
        pressable(control, move |s: &mut App, tx| {
            if super::still_offered(s, &drawn) {
                super::act(s, action.clone(), tx);
            }
        })
    });
    face(s, width, edge, &update.name, Some(&detail), None, link)
}

pub(super) fn catalog(
    s: &App,
    pane: u64,
    width: f32,
    edge: Edge,
    (line, reason): (Row, Option<String>),
    key: String,
) -> El {
    let drawn = Drawn::Row(Part::Catalog, line.clone());
    let detail = super::detail(&line);
    let (label, action) = line.action.expect("the Catalog row offers review");
    let Action::ReviewUpdate { package, from, to } = &action else {
        unreachable!()
    };
    let name = line.title.as_deref().unwrap_or_default();
    let live = s.live.is_some() || drawn_updates(s).is_some();
    let stamp = if live {
        drawn_updates(s).map(|offers| offers.stamp().clone())
    } else {
        None
    };
    let face = face(
        s,
        width,
        edge,
        name,
        Some(&detail),
        reason.as_deref(),
        Some(chevron(s, false)),
    )
    .key(key.clone());
    let control = button(
        s,
        face,
        format!(
            "{}: {}",
            label.trim_end_matches('…'),
            versions(name, Some(from), to)
        ),
        !live || stamp.is_some(),
    );
    if !live {
        return pressable(control, move |s: &mut App, tx| {
            if super::still_offered(s, &drawn) {
                super::act(s, action.clone(), tx);
            }
        });
    }
    // The row may keep its words across a reconnection, but the press must
    // still name the same offer from the read that drew it.
    let Some(stamp) = stamp else { return control };
    let container = super::review::offer_row(&stamp, package);
    let (package, from, to) = (package.clone(), from.clone(), to.clone());
    container
        .w_full()
        .min_w(0.)
        .child(pressable(control, move |s: &mut App, tx| {
            if super::still_offered(s, &drawn)
                && let Some(offers) = discovered_updates(s)
                && offers.stamp() == &stamp
                && let Some(choice) = offers
                    .rows()
                    .iter()
                    .filter_map(|row| row.choice())
                    .find(|choice| {
                        choice.package == package && choice.from == from && choice.to == to
                    })
                    .cloned()
            {
                super::review::open_update(s, pane, key.clone(), &choice, tx);
            }
        }))
}

pub(super) fn skipped(s: &App, width: f32, edge: Edge, line: Row, note: Option<&str>) -> El {
    face(
        s,
        width,
        edge,
        line.title.as_deref().unwrap_or_default(),
        None,
        Some(&super::detail(&line)),
        None,
    )
    .children(note.map(|note| {
        styled(note, UPDATES_DETAIL, s.palette.ink_3)
            .min_w(0.)
            .wrap_anywhere()
    }))
}

fn versions(name: &str, from: Option<&str>, to: &str) -> String {
    match from {
        Some(from) => format!("{name}, {from} to {to}"),
        None => format!("{name}, {to}"),
    }
}

fn button(s: &App, face: El, label: String, enabled: bool) -> El {
    let face = face
        .label(label)
        .role("button")
        .focusable(enabled)
        .disabled(!enabled)
        .cursor(hand_if(enabled))
        .focus_on_press();
    if enabled {
        face.hover_fill(s.palette.sheet_2)
    } else {
        face
    }
}

pub(super) fn quiet_link(s: &App, words: &str, label: &str) -> El {
    row()
        .min_w(0.)
        .min_h(CONTROL_SMALL)
        .center_y()
        .px(S4)
        .role("link")
        .label(label)
        .focusable(true)
        .focus_on_press()
        .cursor(hand_if(true))
        .hover_fill(s.palette.sheet_2)
        .child(styled(words, UPDATES_DETAIL, s.palette.ink_3).a11y_hidden())
}

fn chevron(s: &App, open: bool) -> El {
    icon(
        if open { &CHEVRON_DOWN } else { &CHEVRON_RIGHT },
        UPDATES_CHEVRON,
        s.palette.ink_3,
    )
    .a11y_hidden()
}

fn face(
    s: &App,
    width: f32,
    edge: Edge,
    name: &str,
    version: Option<&str>,
    reason: Option<&str>,
    end: Option<El>,
) -> El {
    let p = &s.palette;
    let narrow = width < UPDATES_NARROW;
    let title = styled(name, SETTINGS_ROW_TITLE, p.ink)
        .min_w(0.)
        .shrink()
        .truncate();
    let version = version.map(|words| {
        styled(words, UPDATES_DETAIL, p.ink_3)
            .min_w(0.)
            .shrink()
            .truncate()
    });
    let across = if narrow {
        col()
            .min_w(0.)
            .grow(1.)
            .shrink()
            .child(title)
            .children(version)
    } else {
        row()
            .min_w(0.)
            .grow(1.)
            .shrink()
            .center_y()
            .gap(S16)
            .child(title.grow(1.))
            .children(version)
    };
    let least = UPDATES_ROW - if edge.first { UPDATES_DIVIDER } else { 0. } - UPDATES_DIVIDER;
    col()
        .w_full()
        .min_w(0.)
        .min_h(least)
        .justify_center()
        .pl(UPDATES_ROW_START)
        .pr(UPDATES_ROW_END)
        // One line stands in the middle of the least height. A second one makes
        // the row taller than that, so it brings its own room.
        .py(if reason.is_some() { S12 } else { 0. })
        .gap(S2)
        .child(
            row()
                .w_full()
                .min_w(0.)
                .gap(S8)
                .center_y()
                .child(across)
                .children(end),
        )
        .children(reason.map(|words| {
            styled(words, UPDATES_DETAIL, p.ink_3)
                .min_w(0.)
                .wrap_anywhere()
        }))
}
