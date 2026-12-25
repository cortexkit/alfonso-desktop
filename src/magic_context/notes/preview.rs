//! A pointer-only card under a note's row, with the note's first lines.

use std::time::Duration;

use alfonso_core::panes::notes;
use rune::{Cx, El, Side, row};

use crate::dialog::line_width;
use crate::panes::LINE_HEIGHT;
use crate::panes::step_log::draw::words;
use crate::panes::step_log::preview::{Card, REST, WIDTH, excerpt};
use crate::shown::Shown;
use crate::state::{App, Which};
use crate::ui::scale::S8;
use crate::ui::{REGULAR, SEMIBOLD};

/// The card's words for what a click on the row does.
pub(crate) const OPEN: &str = "Click to open the note";

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct Target {
    pane: u64,
    id: u64,
}

fn hovered(s: &App, which: impl Which) -> &Shown<Option<Target>> {
    &s.windows.get(which).panes.notes_hover
}

fn set(s: &mut App, which: impl Which, target: Option<Target>) {
    if Shown::peek(hovered(s, which)) != &target {
        *s.windows.get_mut(which).panes.notes_hover = target;
    }
}

pub(super) fn clear(s: &mut App, which: impl Which) {
    set(s, which, None);
}

pub(super) fn watch(head: El, pane: u64, id: u64) -> El {
    let target = Target { pane, id };
    head.hover_delays(REST, Duration::ZERO)
        .on_hover_change(move |s: &mut App, inside, tx| {
            let Some(window) = s.windows.id(tx.window_key()) else {
                return;
            };
            let held = *Shown::peek(hovered(s, window));
            if inside && held != Some(target) {
                set(s, window, Some(target));
            } else if !inside && held == Some(target) {
                clear(s, window);
            } else {
                tx.live_only();
            }
        })
}

/// Shows the card over a row without a pointer, for the pictures.
pub(crate) fn stage(s: &mut App, which: impl Which, pane: u64, id: u64) {
    set(s, which, Some(Target { pane, id }));
}

/// Draws the card into the window `which`, over a row of a pane that
/// window shows.
pub(crate) fn draw(s: &App, which: impl Which, cx: &Cx<App>, layer: &mut Vec<El>) {
    let Some(&Target { pane, id }) = hovered(s, which).as_ref() else {
        return;
    };
    let window = s.windows.get(which);
    if window.dialog.is_some() {
        return;
    }
    let anchor = super::head_key(pane, id);
    if cx.layout(&anchor).is_none() {
        return;
    }
    let Some(note) = window
        .panes
        .notes
        .for_pane(&window.view.id, pane)
        .and_then(|view| s.panes.notes.lists.get(&view.home))
        .and_then(|list| list.rows().iter().find(|note| note.id == id))
    else {
        return;
    };
    let p = &s.palette;
    let title = notes::title(note);
    let kind = notes::kind(note);
    // The card's room for the title: its width less its padding, the gap,
    // and the kind beside the title.
    let room = WIDTH - 2. * 14. - 8. - line_width(&kind, 12., 12. * LINE_HEIGHT, REGULAR);
    let whole = super::fits(&title, 13., SEMIBOLD, 13. * LINE_HEIGHT, room, 1);
    let head = row()
        .w_full()
        .min_w(0.)
        .shrink()
        .gap(S8)
        .center_y()
        .child(
            words(
                if title.is_empty() { "Note" } else { &title },
                13.,
                SEMIBOLD,
                p.ink,
            )
            .min_w(0.)
            .shrink()
            .grow(1.)
            .truncate(),
        )
        .child(words(kind, 12., REGULAR, p.ink_3).nowrap());
    // The head shows the title whole, so the card goes on after it; a title
    // the head cuts comes first, whole, in the card's lines. The lines are
    // plain text, so Markdown's marks are left out rather than shown.
    let lines = notes::preview_lines(note, whole).join("\n");
    let card = Card {
        key: "notes-preview",
        anchor,
        side: Side::Bottom,
        gap: 4.,
        width: WIDTH,
        head,
        body: (!lines.is_empty())
            .then(|| excerpt(&lines, p.ink_2))
            .into_iter()
            .collect(),
        more: String::new(),
        open: OPEN,
    };
    layer.push(card.draw(p));
}
