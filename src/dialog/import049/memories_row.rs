//! The row of a project's memories and notes on the chats' page, over the
//! project's chats (`alfonso_core::panes::import049::memories`), and the words
//! about those that have no row there.

use alfonso_core::panes::import049::counts;
use alfonso_core::panes::import049::memories::{self, Tick};
use rune::{Cursor, El, Tx, row, text};

use super::draw::check;
use super::{chat_key, toggle_memories};
use crate::dialog::{BODY_TAB, words};
use crate::state::App;
use crate::ui::REGULAR;
use crate::ui::scale::{META, S6, S8, S12};

const UNDER: f32 = crate::ui::scale::META.size;

/// The heading's tick keeps its place for the keyboard even when a chat
/// brings the memories along and nothing about them can be changed here.
pub(super) fn draw(s: &App, one: &memories::Row, at: usize, focused: bool) -> El {
    let p = &s.palette;
    let tick = match one.tick {
        Tick::WithChats => crate::ui::tick::tick_box(p, true, false),
        Tick::On => check(s, true, true),
        Tick::Off => check(s, false, true),
        Tick::Waits => check(s, false, false),
    };
    let line = row()
        .min_w(0.)
        .shrink()
        .gap(S6)
        .center_y()
        .role("checkbox")
        .label(one.spoken.clone())
        .help(one.sub.clone())
        .key(chat_key(at))
        .focusable(true)
        .focus_selected(focused)
        .keyboard_focus_only()
        .tab_index(BODY_TAB)
        .child(tick.a11y_hidden())
        .child(
            text(memories::TITLE)
                .font(META)
                .color(p.ink_3)
                .nowrap()
                .min_w(0.)
                .shrink()
                .truncate(),
        );
    if matches!(one.tick, Tick::WithChats | Tick::Waits) {
        return line.aria_disabled(true);
    }
    let key = one.key.clone();
    line.cursor(Cursor::Pointer)
        .on_press(move |s: &mut App, tx: &mut Tx| toggle_memories(s, &key, tx))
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
