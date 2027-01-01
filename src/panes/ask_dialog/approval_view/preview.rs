//! The temporary preview on an approval card, as the card draws it: the
//! text's label with where it is shown, then a box with the text itself or
//! what stands in its place while it opens, after it failed to open, or
//! once the card changed under it. The text is drawn as it is (monospace,
//! its line breaks and tabs kept, nothing read into it), can't be selected
//! or copied, and scrolls inside its own box, by wheel and, once the box
//! has the keyboard, by the arrow and page keys, apart from the card. A
//! screen reader reads it whole.
//!
//! Allow may go once the text was laid out whole for this opening
//! (`crate::panes::ask_dialog::preview::laid_out`) and its end was in sight,
//! as the end of the card itself must be (`crate::panes::ask_dialog::sight`).

use alfonso_core::panes::ask_dialog::approval::preview::{self as texts, Shown};
use rune::{El, ScrollSpec, Tx, col, row, text};
use sentences::Language;

use super::*;
use crate::panes::ask_dialog::preview as opening;
use crate::ui::action::{self, Size, Weight};
use crate::ui::scale::CODE;

/// The box that holds the text, or what stands in its place.
pub(in crate::panes) const BOX: &str = "approval-temporary-preview";
/// The text itself, keyed by the open it shows ([`text_key`]).
const TEXT: &str = "approval-temporary-preview-text";
/// What stands in the text's place while it opens, failed or changed.
pub(in crate::panes) const STATUS: &str = "approval-temporary-preview-status";
/// Try again on a text that failed to open.
pub(in crate::panes) const TRY_AGAIN: &str = "approval-temporary-preview-retry";

/// The height of the box while it has no text to show: about as tall as
/// a short text's box, so the card keeps its height as the text arrives.
const STATUS_HEIGHT: f32 = 118.;
/// The least height the box keeps when the card is short of room.
const LEAST_HEIGHT: f32 = 120.;
/// The box's place among the card's controls for Tab: after the card's
/// details.
const BOX_TAB: i32 = DETAILS_TAB + 8;

/// The key of the text of open `open` on the card opened as `opening`: a
/// new open is a new element, so its first layout says the whole of it was
/// laid out.
pub(in crate::panes) fn text_key(opening: u64, open: u64) -> String {
    format!("{TEXT}-{opening}-{open}")
}

/// The card's temporary preview section, for a card that carries a text
/// to open; `room` is the height the box may take before the card itself
/// has to scroll.
pub(super) fn section(s: &InWindow, opened: &Opened, card: &Card, room: f32) -> Option<El> {
    let shown = opening::shown(s, s.id(), opened, card)?;
    let label = match &card.transient_preview {
        Some(Ok(marker)) => marker.label.clone(),
        _ => return None,
    };
    let p = &s.palette;
    let heading = row()
        .w_full()
        .min_w(0.)
        .flex_wrap()
        .center_y()
        .gap(S4)
        .role("heading")
        .label(format!("{label}, {}", texts::SHOWN_HERE))
        .child(caption(s, &label).a11y_hidden())
        .child(
            words(s, &format!("\u{b7} {}", texts::SHOWN_HERE), SMALL, p.ink_3)
                .selectable(false)
                .a11y_hidden(),
        );
    let notes = if matches!(&shown, Shown::Text(_)) {
        notes(s, card, Language::English)
    } else {
        Vec::new()
    };
    let body = match shown {
        Shown::Text(text_shown) => text_box(s, opened, &label, text_shown.text(), room),
        Shown::Opening => status(
            s,
            &icons::LOADER_CIRCLE,
            p.ink_3,
            texts::OPENING,
            p.ink_2,
            false,
        ),
        Shown::Failed => status(
            s,
            &icons::CIRCLE_ALERT,
            p.danger,
            texts::FAILED,
            p.danger,
            true,
        ),
        Shown::Changed => status(
            s,
            &icons::CIRCLE_ALERT,
            p.warn,
            texts::CHANGED,
            p.ink,
            false,
        )
        .fill(p.warn.alpha(0.14))
        .border(1., p.warn.alpha(0.45))
        .border_layout(),
    };
    Some(
        col()
            .key("approval-temporary-preview-section")
            .w_full()
            .min_w(0.)
            .gap(crate::ui::scale::CLEAR)
            .child(heading)
            .children(notes)
            .child(body),
    )
}

pub(in crate::panes::ask_dialog) fn notes(s: &App, card: &Card, language: Language) -> Vec<El> {
    texts::notes(card, language)
        .iter()
        .enumerate()
        .map(|(index, note)| {
            words(s, note, BODY, s.palette.ink).key(format!("approval-preview-note-{index}"))
        })
        .collect()
}

/// The text in its own scrolling box, at most `room` tall.
fn text_box(s: &InWindow, opened: &Opened, label: &str, words: &str, room: f32) -> El {
    super::spoken::line(words);
    let p = &s.palette;
    let serial = opened.serial;
    let open = opened.preview.open_number();
    let scroller = col()
        .key(BOX)
        .role("document")
        .label(label.to_owned())
        .focusable(true)
        .tab_index(BOX_TAB)
        .w_full()
        .min_w(0.)
        .max_h(room.max(LEAST_HEIGHT))
        .radius(RADIUS)
        .fill(p.sheet)
        .border(1., p.rule)
        .border_layout()
        .scroll(ScrollSpec::default());
    let scroller = opened.sight.watch(s, scroller, Scrolled::Text).child(
        text(words.to_owned())
            .key(text_key(serial, open))
            .font(CODE)
            .color(p.ink)
            .wrap_anywhere()
            .min_w(0.)
            .w_full()
            .selectable(false)
            .px(INSET)
            .py(S12)
            .on_layout_tx(move |s: &mut App, _, tx: &mut Tx| {
                if !opening::laid_out(s, tx.window_key(), serial, open) {
                    tx.live_only();
                }
            }),
    );
    // The fade stays inside the box's border, and square in its rounded
    // corners, where the box is as light as the fade.
    let edge = opened.sight.edge(s, Scrolled::Text, p.sheet, 1.);
    col()
        .w_full()
        .min_w(0.)
        .child(scroller)
        .children(edge.map(|edge| edge.px(RADIUS)))
}

/// What stands in the text's place: an icon and a line, centred in a box
/// of the text box's resting height, with Try again after a failed open.
fn status(
    s: &InWindow,
    glyph: &'static rune::Icon,
    tone: rune::Color,
    line: &'static str,
    ink: rune::Color,
    retry: bool,
) -> El {
    let p = &s.palette;
    let window = s.id();
    let line = row()
        .key(STATUS)
        .role("status")
        .label_static(line)
        .min_w(0.)
        .grow(1.)
        .shrink()
        .center_y()
        .gap(S8)
        .child(icon(glyph, 14., tone).a11y_hidden())
        .child(words(s, line, SMALL, ink).selectable(false).a11y_hidden());
    row()
        .key(BOX)
        .w_full()
        .min_w(0.)
        .min_h(STATUS_HEIGHT)
        .center_y()
        .gap(S12)
        .px(INSET)
        .py(S12)
        .radius(RADIUS)
        .fill(p.sheet)
        .border(1., p.rule)
        .border_layout()
        .child(line)
        .children(retry.then(|| {
            action::button(p, texts::TRY_AGAIN, Weight::Plain, Size::Compact, true)
                .key(TRY_AGAIN)
                .tab_index(BOX_TAB)
                .on_press(move |s: &mut App| opening::retry(s, window))
        }))
}
