//! Room cards stay in list order even when only a windowful is mounted.

use std::hash::{DefaultHasher, Hash, Hasher};
use std::rc::Rc;

use alfonso_core::panes::rooms::{EndedSwitch, Section};
use rune::{Cursor, El, GrowthSpec, TextStyle, Tx, col, el, row};

use super::{App, Card, DETAIL, GUTTER, InWindow, LINE_HEIGHT, caption, card_key, draw_card};
use crate::icons;
use crate::palette::Palette;
use crate::ui::scale::{S2, S6, S8, S10, S12};
use crate::ui::{SEMIBOLD, focus, icon};

pub(super) const TITLE_SIZE: f32 = 13.;
const BADGE: f32 = 32.;
const CAPTION_HEIGHT: f32 = 10.5 * LINE_HEIGHT + S10 + S2;

#[derive(Hash)]
enum Entry {
    Heading(String, Option<EndedSwitch>),
    Room(Card),
}

impl Entry {
    fn key(&self, pane: u64) -> String {
        match self {
            Self::Heading(_, Some(_)) => format!("ended-rooms-{pane}"),
            Self::Heading(title, None) => format!("room-section-{pane}-{title}"),
            Self::Room(card) => card_key(pane, &card.id),
        }
    }

    fn draw(&self, pane: u64, p: &Palette, reached: Option<&str>) -> El {
        match self {
            Self::Heading(title, toggle) => heading(pane, p, title, toggle.as_ref()),
            Self::Room(card) => draw_card(pane, card.clone(), p, None, reached == Some(&card.id)),
        }
    }

    fn height(&self, pane_width: f32) -> f32 {
        match self {
            Self::Heading(..) => CAPTION_HEIGHT,
            Self::Room(card) => {
                // Remove the pane and card borders, the gutters, and the badge
                // and its gap to measure the title's own column.
                let width = pane_width - 4. - 2. * (GUTTER + S12) - BADGE - S10;
                let style = TextStyle::new(TITLE_SIZE, SEMIBOLD).lh(TITLE_SIZE * LINE_HEIGHT);
                let title = rune::text::measure(&card.title, &[], style, None);
                let lines = if title.0 > width || card.title.contains('\n') {
                    2.
                } else {
                    1.
                };
                let words = (lines * TITLE_SIZE + DETAIL) * LINE_HEIGHT + S2;
                BADGE.max(words) + 2. * S10 + 2.
            }
        }
    }
}

pub(super) fn list(s: &InWindow, pane: u64, sections: Vec<Section>, pane_width: f32) -> El {
    let rows: Vec<_> = sections
        .into_iter()
        .flat_map(|section| {
            std::iter::once(Entry::Heading(section.caption, section.toggle))
                .chain(section.cards.into_iter().map(Entry::Room))
        })
        .collect();
    let search = s.window().panes.room_list.searches.get(&pane);
    let reached = search
        .filter(|search| !search.focused)
        .and_then(|search| search.cursor.as_deref());
    let reached = super::super::ringed(s, pane, reached);
    let list = col().w_full().min_w(0.).gap(S8);
    if rows.len() <= 24 {
        return list.children(rows.iter().map(|row| row.draw(pane, &s.palette, reached)));
    }

    let keys: Rc<[String]> = rows.iter().map(|row| row.key(pane)).collect();
    let heights: Rc<[f32]> = rows.iter().map(|row| row.height(pane_width)).collect();
    let order = keys.clone();
    let sizes = heights.clone();
    let mut version = DefaultHasher::new();
    (&rows, reached).hash(&mut version);
    let reached = reached.map(str::to_owned);
    list.key(format!("room-list-rows-{pane}"))
        .growth(GrowthSpec::default())
        .virtual_rows(
            rows.len(),
            BADGE + 2. * S10 + 2.,
            move |_: &App, at| order[at].clone().into(),
            move |s: &App, at| rows[at].draw(pane, &s.palette, reached.as_deref()),
        )
        .virtual_rows_version(version.finish())
        .virtual_row_heights(move |_: &App, at| sizes[at])
        .virtual_row_heights_version(heights.iter().map(|h| h.to_bits()).collect::<Vec<_>>())
        .virtual_overscan(0.5, 0.25)
}

fn heading(pane: u64, p: &Palette, title: &str, toggle: Option<&EndedSwitch>) -> El {
    let head = row()
        .w_full()
        .gap(S6)
        .pt(S10)
        .pb(S2)
        .center_y()
        .child(caption(title, p));
    let Some(toggle) = toggle else { return head };
    head.key(format!("ended-rooms-{pane}"))
        .role("button")
        .label(toggle.label)
        .cursor(Cursor::Pointer)
        .child(el().grow(1.))
        .child(icon(
            if toggle.expanded {
                &icons::CHEVRON_UP
            } else {
                &icons::CHEVRON_DOWN
            },
            12.,
            p.ink_3,
        ))
        .on_press(move |s: &mut App, tx: &mut Tx| {
            s.windows
                .get_mut(tx.window_key())
                .panes
                .room_list
                .toggle_ended();
            focus(tx, crate::holder::pane_key(pane));
        })
}
