//! The switch above the Catalog's own list. A missing setting isn't Off.

use alfonso_core::panes::catalog::update::auto_updates::Token;
use alfonso_core::panes::catalog::update::automatic as rules;
use alfonso_core::panes::catalog::update::service::Choice;
use rune::{El, Tx, col, row};

use super::super::{Edge, Page, fields, frame, views};
use super::{App, drawn_updates, styled};
use crate::source::catalog_reads::automatic;
use crate::ui::scale::{
    AUTOMATIC_NOTE_NARROW, S4, S8, S12, SETTINGS_ROW_TITLE, UPDATES_DETAIL, UPDATES_DETAIL_LINE,
    UPDATES_ROW_START,
};
use crate::ui::{more_info::Info, setup_offer};

pub(in crate::panes::settings) fn info(pane: u64) -> Info {
    Info {
        id: format!("automatic-{pane}-about"),
        label: rules::ABOUT,
        paragraphs: rules::DETAILS
            .iter()
            .map(|words| (*words).to_owned())
            .collect(),
    }
}

pub(super) fn card(s: &crate::state::InWindow, pane: u64, width: f32, reading: bool) -> El {
    let p = &s.palette;
    let info = info(pane);
    let notice = automatic::message(s);
    // While a change is out, or its answer waits for the read sent after
    // it, the answer's words (if any) take the note's place.
    let waiting = |control| {
        (
            control,
            notice.unwrap_or(alfonso_core::panes::computer_check::waiting_with(
                "Waiting for you to verify it\u{2019}s you.",
            )),
            notice.is_some(),
        )
    };
    let (control, note, warning) = if let Some(state) = automatic::waiting(s) {
        waiting(match state {
            automatic::Waiting::Saving => styled("Saving…", UPDATES_DETAIL, p.ink_3),
            automatic::Waiting::Nothing => row(),
        })
    } else if let Some((on, serial)) = automatic::drawn(s) {
        // The switch keeps its own key, so the keyboard stays on it while the
        // value is read again. What it stands in names the value it was
        // drawn for: a press held while that changed lands on another
        // control and does nothing.
        let switch = fields::switch(on, p).label(rules::TITLE).focusable(true);
        let switch = match automatic::token(s) {
            Some(token) => fields::activate(switch, switch_key(pane), press(pane, token)),
            None => fields::activate(switch, switch_key(pane), |_, _| {}),
        };
        let control = row().key(drawn_key(pane, serial)).child(switch);
        (control, notice.unwrap_or(rules::SUMMARY), notice.is_some())
    } else if reading {
        (row(), alfonso_core::panes::settings::MODULE_READING, false)
    } else {
        (
            styled("Unavailable", UPDATES_DETAIL, p.ink_3),
            notice.unwrap_or(rules::UNAVAILABLE),
            true,
        )
    };
    let offer = if automatic::cannot_ask(s) {
        use alfonso_core::wire::projects::{PRESENCE_UNAVAILABLE, presence_words};
        setup_offer::cannot_ask(s, presence_words(PRESENCE_UNAVAILABLE).unwrap_or(""), note)
    } else {
        setup_offer::OfferedLine::unchanged(note)
    };
    let title = info.heading(
        s,
        styled(rules::TITLE, SETTINGS_ROW_TITLE, p.ink)
            .role("heading")
            .label(rules::TITLE)
            .focusable(true)
            .truncate(),
    );
    let note_height = UPDATES_DETAIL_LINE
        * if cfg!(target_os = "linux") || width <= AUTOMATIC_NOTE_NARROW {
            2.
        } else {
            1.
        };
    let note = setup_offer::element(
        s,
        &format!("automatic-{pane}-setup-operator-prompt"),
        &offer,
        |note| {
            row()
                .w_full()
                .min_w(0.)
                .min_h(note_height)
                .items_start()
                .child(
                    crate::ui::refusal_text(
                        note,
                        !s.windows.get(s.id()).gate.looks_only(),
                        |words| {
                            styled(
                                words,
                                UPDATES_DETAIL,
                                if warning { p.page_warning } else { p.ink_3 },
                            )
                        },
                    )
                    .key(info.line_key())
                    .min_w(0.)
                    .shrink()
                    .wrap(),
                )
        },
    );
    let body = row()
        .w_full()
        .min_w(0.)
        .px(UPDATES_ROW_START)
        .py(S12)
        .gap(S8)
        .center_y()
        .child(
            col()
                .grow(1.)
                .min_w(0.)
                .shrink()
                .gap(S4)
                .child(title)
                .child(note),
        )
        .child(row().key(info.control_key()).child(control));
    col()
        .key(format!("automatic-{pane}-card"))
        .w_full()
        .min_w(0.)
        .child(frame(body, Edge::at(0, 1), p))
}

/// The switch's own key in `pane`.
fn switch_key(pane: u64) -> String {
    format!("automatic-{pane}")
}

/// The key of what the switch stands in, drawn for the value at `serial`.
fn drawn_key(pane: u64, serial: u64) -> String {
    format!("automatic-{pane}-{serial}")
}

/// What a press on the switch does, for the value `token` stands for.
fn press(pane: u64, token: Token) -> impl Fn(&mut App, &mut Tx) + 'static {
    let control = drawn_key(pane, token.serial());
    move |s: &mut App, tx: &mut Tx| {
        if s.windows.has(tx.window_key()) && views(s, tx.window_key()).page == Page::Updates {
            automatic::toggle(s, &control, &token, tx);
        }
    }
}

/// A press a test keeps to make later.
#[cfg(test)]
pub(crate) type KeptPress = Box<dyn Fn(&mut App, &mut Tx)>;

/// The key the switch is drawn under in `pane` and its press exactly as the card would draw
/// them now, for a test to press later, after the value has changed under
/// it. None while the setting is unavailable.
#[cfg(test)]
pub(crate) fn press_as_drawn(s: &App, pane: u64) -> Option<(String, KeptPress)> {
    let token = automatic::token(s)?;
    let key = drawn_key(pane, token.serial());
    Some((key, Box::new(press(pane, token))))
}

/// Only offers that were current when they were read have a choice. Index
/// them once per list, not once per row, and don't attach a reason to a
/// different version of a package.
pub(super) fn reasons(s: &App) -> std::collections::HashMap<&str, (&Choice, String)> {
    let on = automatic::drawn(s).is_some_and(|(on, _)| on);
    drawn_updates(s)
        .into_iter()
        .flat_map(|projection| projection.rows())
        .filter_map(|row| {
            let offer = row.choice()?;
            let words = rules::offer_reason(row.inventory.eligibility?, on, s.zone())?;
            Some((offer.package.as_str(), (offer, words)))
        })
        .collect()
}
