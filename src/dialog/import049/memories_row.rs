//! The row of a project's memories and notes on the chats' page, over the
//! project's chats (`alfonso_core::panes::import049::memories`), and the words
//! about those that have no row there.

use alfonso_core::panes::import049::counts;
use alfonso_core::panes::import049::memories::{self, Tick};
use rune::{Cursor, El, Tx, col, row};

use super::draw::{LINE, check};
use super::{chat_key, toggle_memories};
use crate::dialog::{BODY_TAB, words};
use crate::icons;
use crate::state::App;
use crate::ui::scale::{RADIUS_CARD, RADIUS_CHIP, S8, S12};
use crate::ui::{REGULAR, icon};

/// The sizes of a chat's row: its box, the check in it, its title and the
/// line under that.
const BOX: f32 = 16.;
const CHECK: f32 = 12.;
const NAME: f32 = 13.;
const UNDER: f32 = 12.;

/// A box that is ticked and that nothing here can change.
fn kept(s: &App) -> El {
    let p = &s.palette;
    row()
        .size(BOX, BOX)
        .center()
        .radius(RADIUS_CHIP)
        .fill(p.sheet_3)
        .border(1., p.rule)
        .border_layout()
        .child(icon(&icons::CHECK, CHECK, p.ink_2))
}

/// The row of a project's memories and notes, over its chats. It has nothing
/// for their three columns, so its words have the whole width. `at` is its
/// place among the rows the arrows move through; one that waits for the
/// person's choice has none.
pub(super) fn draw(s: &App, one: &memories::Row, at: Option<usize>) -> El {
    let p = &s.palette;
    let (ink, sub_ink) = match one.tick {
        Tick::Waits => (p.faint_words(), p.ink_3),
        _ => (p.ink, p.ink_3),
    };
    let line = row()
        .w_full()
        .min_w(0.)
        .h(LINE)
        .px(S12)
        .gap(S12)
        .center_y()
        .radius(RADIUS_CARD)
        .role("checkbox")
        .label(one.spoken.clone())
        .child(
            match one.tick {
                Tick::WithChats => kept(s),
                Tick::On => check(s, true, true),
                Tick::Off => check(s, false, true),
                Tick::Waits => check(s, false, false),
            }
            .a11y_hidden(),
        )
        .child(
            col()
                .grow(1.)
                .w(0.)
                .min_w(0.)
                .shrink()
                .a11y_hidden()
                .child(words(memories::TITLE, NAME, REGULAR, ink).nowrap())
                .child(
                    words(one.sub.clone(), UNDER, REGULAR, sub_ink)
                        .nowrap()
                        .min_w(0.)
                        .shrink()
                        .truncate(),
                ),
        );
    let Some(at) = at else {
        return line.disabled(true);
    };
    let line = line
        .key(chat_key(at))
        .focusable(true)
        .keyboard_focus_only()
        .tab_index(BODY_TAB);
    if one.tick == Tick::WithChats {
        // It keeps its place for the keyboard, which may stand on it as a
        // chat of the project is picked.
        return line.aria_disabled(true);
    }
    let key = one.key.clone();
    line.hover(p.sheet_2)
        .cursor(Cursor::Pointer)
        .on_press(move |s: &mut App, tx: &mut Tx| toggle_memories(s, &key, tx))
}

/// Where such a row would stand, for a project whose memories stand under
/// another of its folders: its words begin where a row's do, after the box.
pub(super) fn elsewhere(s: &App, says: &str) -> El {
    row()
        .w_full()
        .min_w(0.)
        .h(LINE)
        .px(S12)
        .gap(S12)
        .center_y()
        .child(row().w(BOX).a11y_hidden())
        .child(
            words(says.to_owned(), UNDER, REGULAR, s.palette.ink_3)
                .nowrap()
                .min_w(0.)
                .shrink()
                .truncate(),
        )
}

/// Under the list: what isn't in it, and why.
pub(super) fn notes(s: &App) -> Vec<El> {
    let held = &s.data.import049;
    let read = held.projects.as_ref().filter(|_| held.memories_alone);
    read.map_or_else(Vec::new, |read| counts::notes(read, held.old_projects))
        .into_iter()
        .enumerate()
        .map(|(at, note)| {
            words(note, UNDER, REGULAR, s.palette.ink_3)
                .key(format!("import049-note-{at}"))
                // The list's own padding and a row's, so it begins where they do.
                .px(S8 + S12)
        })
        .collect()
}
