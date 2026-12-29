//! Tables in Markdown that are wider than the words around them.
//!
//! Their widest columns narrow first ([`super::markdown_style`]), down to the longest
//! word of each. What doesn't fit then scrolls sideways inside the table's own
//! outline, so a message is never wider than its column and no column is cut off
//! without a sign. The bar under the rows stands there for as long as columns are
//! hidden: one that comes only with the pointer says nothing to somebody who reads.
//!
//! Rune narrows columns for a width that it is told. So the words that hold a table
//! are measured, and drawn for that width.

use std::hash::{DefaultHasher, Hash, Hasher};

use rune::{Color, El, Key, KeyEvent, Mods, Tx, col};
use rune_kit::markdown::{Markdown, MarkdownStyle, TableFrame};
use rune_kit::{ScrollBar, ScrollBarStyle};

use crate::state::App;
use crate::views::Component;

/// What the keys of measured words and of their tables begin with.
const KEY: &str = "tables-";

/// How far a press of an arrow key moves a table.
const STEP: f32 = 60.;
/// More than any table is wide, for its two ends.
const TO_THE_END: f32 = 1e6;
/// The room under the rows for the bar, which would cover the last row's words.
const BAR_ROOM: f32 = 10.;
const BAR: f32 = 5.;
/// How wide the line of the table's frame is. The head has a fill, which would cover
/// the line where the rows go on past it.
const LINE: f32 = 0.5;
/// The ring around the table that has the keyboard: how thick it is, how far it stands
/// off, and how round it is.
const RING: (f32, f32, f32) = (2., 1., 8.);
const BAR_HELD: f32 = 7.;

/// What a screen reader calls a table that scrolls.
const LABEL: &str = "Table with more columns";

/// Builds the Markdown that `draw` makes of `source` with the style it is given, and
/// has each table that is too wide scroll sideways. `id` names these words among
/// all that the window shows, and stays the same while more of them comes.
pub(crate) fn with_tables(
    s: &App,
    source: &str,
    id: impl FnOnce() -> String,
    style: MarkdownStyle,
    draw: impl FnOnce(MarkdownStyle) -> Markdown,
) -> El {
    build(s, source, id, None, style, false, draw)
}

/// [`with_tables`], with `root` as the key of the Markdown's own element. Rune looks
/// for it there to say which part of the source a selection covers
/// ([`rune_kit::markdown::selection_source`]).
pub(crate) fn with_tables_in_root(
    s: &App,
    source: &str,
    id: impl FnOnce() -> String,
    root: Option<String>,
    style: MarkdownStyle,
    draw: impl FnOnce(MarkdownStyle) -> Markdown,
) -> El {
    build(s, source, id, root, style, false, draw)
}

/// [`with_tables`], where a long line of code scrolls sideways, too, and isn't
/// wrapped.
pub(crate) fn with_tables_and_wide_code(
    s: &App,
    source: &str,
    id: impl FnOnce() -> String,
    style: MarkdownStyle,
    draw: impl FnOnce(MarkdownStyle) -> Markdown,
) -> El {
    build(s, source, id, None, style, true, draw)
}

fn build(
    s: &App,
    source: &str,
    id: impl FnOnce() -> String,
    root: Option<String>,
    style: MarkdownStyle,
    wide_code: bool,
    draw: impl FnOnce(MarkdownStyle) -> Markdown,
) -> El {
    let built = |words: Markdown| {
        let words = words.build(&s.kit);
        match root {
            Some(root) => words.key(root),
            None => words,
        }
    };
    // Words without a table need no width, and are laid out once.
    if !may_have_table(source) {
        return built(draw(style).scroll_wide(wide_code));
    }
    let id = format!("{KEY}{}", id());
    let words = match rune::memo::layout_size(&id) {
        None => draw(style),
        Some([width, _]) => {
            let bar = ScrollBarStyle::from_kit(&s.kit)
                .horizontal()
                .always_visible()
                .width(BAR)
                .hover_width(BAR_HELD);
            let (of, ring) = (id.clone(), s.palette.control_ring);
            draw(style.text_width(width).table_fade(0.))
                .scroll_wide(true)
                .wrap_code(!wide_code)
                .table_frame_with(move |rows, table| frame(rows, table, &of, (bar, ring)))
        }
    };
    // The caller may give what this returns a key of its own. The measured element
    // keeps its key all the same, because it stands one level further in.
    let measured = col()
        .key(id)
        .w_full()
        .min_w(0.)
        .child(built(words).w_full().min_w(0.));
    col().w_full().min_w(0.).child(measured)
}

/// The rows of one table, which scroll sideways if they are too wide. A table that
/// outgrows its room while it is written keeps its place, so the elements are the
/// same for one that fits.
fn frame(rows: El, table: &TableFrame, of: &str, (bar, ring): (ScrollBarStyle, Color)) -> El {
    let key = format!("{of}-{}", table.index);
    let rows = rows
        .key(key.clone())
        .focusable(table.overflows)
        .keyboard_focus_only()
        .no_focus_ring();
    // Rune tells a screen reader of an area that clips, and of one with a key, as a
    // group, and a table with a group in it has no rows. So the area is a group of rows
    // while it scrolls, and nothing otherwise, as the one that holds the bar always is.
    let rows = if table.overflows {
        rows.role("rowgroup").label(LABEL).pb(BAR_ROOM)
    } else {
        rows.role("none")
    };
    let moved = key.clone();
    let rows = rows.on_key(move |_: &mut App, event: &KeyEvent, tx: &mut Tx| {
        let by = match &event.key {
            _ if event.mods != Mods::default() => return false,
            Key::Left => -STEP,
            Key::Right => STEP,
            Key::Home => -TO_THE_END,
            Key::End => TO_THE_END,
            _ => return false,
        };
        tx.scroll_by(moved.clone(), by, 0.);
        true
    });
    // The rows clip what they draw at their edge, a ring as well. So what stands around
    // them draws it.
    let (thick, off, round) = RING;
    col()
        .w_full()
        .min_w(0.)
        .px(if table.overflows { LINE } else { 0. })
        .focus_ring_for(key, thick, off, ring)
        .focus_ring_radius(round)
        .child(rows.scroll_bar_styled(bar).role("none"))
}

/// Tab in the pane `pane`, backwards when `back`: from the pane to the first table in
/// sight that scrolls sideways, on through the others, and then to what `goes_on`
/// says. Returns whether it took the key.
///
/// The window takes Tab before Rune does, so Rune's own way from one control to the
/// next leads to a table only in a dialog and in a quick session.
pub(crate) fn tab(
    component: Component,
    pane: u64,
    back: bool,
    tx: &mut Tx,
    goes_on: impl FnOnce(&mut App, &mut Tx) + 'static,
) -> bool {
    let shows_words = matches!(
        component,
        Component::Chat | Component::Room | Component::Reader
    );
    let pane = crate::holder::pane_key(pane);
    let focused = tx.focused().unwrap_or_default().to_owned();
    // From a button inside the pane the keyboard goes on to the next button.
    if !shows_words || focused != pane && !focused.starts_with(KEY) {
        return false;
    }
    tx.read_elements(move |s: &mut App, elements, tx| {
        let mut drawn = elements.iter().filter(|one| !one.exiting);
        let within = drawn.find(|one| one.key.as_deref() == Some(&pane));
        let within = within.map(|one| format!("{}/", one.path));
        let tables: Vec<&str> = elements
            .iter()
            .filter(|one| !one.exiting && one.focusable && one.visible[3] > 0.)
            .filter(|one| {
                within
                    .as_ref()
                    .is_some_and(|pane| one.path.starts_with(pane))
            })
            .filter_map(|one| one.key.as_deref().filter(|key| key.starts_with(KEY)))
            .collect();
        let at = tables.iter().position(|table| *table == focused);
        let next = match at {
            Some(0) if back => return super::finish_key(|| super::focus(tx, pane)),
            Some(at) if back => Some(at - 1),
            Some(at) => Some(at + 1),
            None => (!back).then_some(0),
        };
        super::finish_key(|| match next.and_then(|next| tables.get(next)) {
            Some(table) => super::focus(tx, *table),
            None => goes_on(s, tx),
        });
    });
    true
}

/// A name for words that stand in one place of the window alone and don't change
/// while they are there.
pub(crate) fn id_of(source: &str) -> String {
    let mut hasher = DefaultHasher::new();
    source.hash(&mut hasher);
    format!("{:x}", hasher.finish())
}

/// Whether a line of `source` can be the one under a table's head: dashes between
/// bars, in a quote or a list or by itself.
fn may_have_table(source: &str) -> bool {
    source.lines().any(|line| {
        let line = line.trim_start_matches([' ', '\t', '>']);
        let is_rule = |byte: u8| matches!(byte, b'|' | b':' | b'-' | b' ' | b'\t' | b'\r');
        line.contains('|') && line.contains('-') && line.bytes().all(is_rule)
    })
}

pub(crate) mod scenes;
#[cfg(test)]
tests_in! { screens_chat: mod tests; }
