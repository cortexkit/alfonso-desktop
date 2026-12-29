//! The version and outside links above the list of open-source licenses.

use alfonso_core::panes::settings::about::{self, SitePage};
use alfonso_core::panes::settings::licenses;
use rune::{Cursor, El, Tx, col, row};

use super::{Edge, frame, pick_key, row_room, toolbar::styled, views};
use crate::state::{App, InWindow};
use crate::ui::icon;
use crate::ui::scale::{HEADING, S2, S8, S16, S24, SETTINGS_ROW_MIN, SETTINGS_ROW_TITLE, TEXT};

pub(super) fn version(s: &InWindow) -> El {
    styled(
        format!("Alfonso {}", crate::BUILD_VERSION),
        TEXT,
        s.palette.ink_3,
    )
    .min_w(0.)
    .wrap_anywhere()
}

pub(crate) fn open(s: &mut App, page: SitePage, tx: &mut Tx) {
    crate::panes::document::web(s, page.address().to_owned(), tx);
}

pub(super) fn page(s: &InWindow, pane: u64, projects: El) -> El {
    let p = &s.palette;
    let links = col()
        .w_full()
        .min_w(0.)
        .children(SitePage::ALL.into_iter().enumerate().map(|(at, page)| {
            frame(
                link(s, pane, page, at),
                Edge::at(at, SitePage::ALL.len()),
                p,
            )
        }));
    let heading = about::LICENSES_HEADING;
    col().w_full().min_w(0.).gap(S24).child(links).child(
        col()
            .w_full()
            .min_w(0.)
            .gap(S16)
            .child(
                col()
                    .w_full()
                    .min_w(0.)
                    .gap(S8)
                    .child(
                        styled(heading, HEADING, p.ink)
                            .role("heading")
                            .label(heading)
                            .min_w(0.)
                            .wrap_anywhere(),
                    )
                    .child(super::licenses_page::plain_line(s, licenses::ABOUT)),
            )
            .child(projects),
    )
}

fn link(s: &InWindow, pane: u64, page: SitePage, at: usize) -> El {
    let p = &s.palette;
    let picked = views(s, s.id()).anchor.as_ref() == Some(&page.anchor());
    let (across, down) = row_room(pane);
    row()
        .key(pick_key(pane, at))
        .role("link")
        .label(page.spoken())
        .help(page.tooltip())
        .cursor(Cursor::Pointer)
        .w_full()
        .min_w(0.)
        .min_h(SETTINGS_ROW_MIN)
        .px(across)
        .py(down)
        .gap(S16)
        .center_y()
        .hover_fill(p.sheet_2)
        .child(
            col()
                .min_w(0.)
                .grow(1.)
                .shrink()
                .gap(S2)
                .child(
                    styled(page.title(), SETTINGS_ROW_TITLE, p.ink)
                        .min_w(0.)
                        .wrap_anywhere(),
                )
                .child(super::licenses_page::plain_line(s, page.description())),
        )
        .child(icon(&crate::icons::EXTERNAL_LINK, 15., p.ink_4).a11y_hidden())
        .on_press(move |s: &mut App, tx: &mut Tx| super::licenses_page::activate(s, pane, at, tx))
        .focus_selected(picked)
}
