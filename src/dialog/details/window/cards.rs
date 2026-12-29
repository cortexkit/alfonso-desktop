//! The white cards the pages are made of, and the rows on them.

use alfonso_core::panes::details_dialog::window::NOT_SAVED;
use rune::{El, Icon, col, el, row, text};

use crate::icons;
use crate::state::App;
use crate::ui::icon;
use crate::ui::scale::{
    DETAILS_ROW, DETAILS_ROW_GAP, DETAILS_ROW_PAD, RADIUS_CARD, RADIUS_PANEL, S12, S16, TEXT,
};

/// The side of the picture a row starts with, and of the sign in it.
pub(in crate::dialog) const ART: f32 = 36.;
const SIGN: f32 = 18.;
const DOT: f32 = 6.;

pub(in crate::dialog) fn card(s: &App) -> El {
    let p = &s.palette;
    col()
        .w_full()
        .min_w(0.)
        .shrink_by(0.)
        .radius(RADIUS_PANEL)
        .clip_rounded(RADIUS_PANEL)
        .fill(p.sheet)
        .border(1., p.rule)
        .border_layout()
}

/// Rows on one card, with a line between each two.
pub(in crate::dialog::details) fn listed(s: &App, rows: impl IntoIterator<Item = El>) -> El {
    let mut list = card(s);
    for (at, one) in rows.into_iter().enumerate() {
        if at > 0 {
            list = list.child(line(s));
        }
        list = list.child(one);
    }
    list
}

pub(in crate::dialog) fn line(s: &App) -> El {
    el().h(1.).mx(S16).fill(s.palette.rule).a11y_hidden()
}

/// What marks a row the person changed, and its page in the list, until the
/// change is saved.
pub(in crate::dialog) fn dot(s: &App) -> El {
    el().size(DOT, DOT)
        .shrink_by(0.)
        .radius(DOT / 2.)
        .fill(s.palette.picked_mark)
        .role("img")
        .label(NOT_SAVED)
        .help(NOT_SAVED)
}

/// `row` with that dot in the room before its words, where it moves nothing:
/// `line` is the middle of the row's first line, from its top.
pub(in crate::dialog) fn marked(s: &App, row: El, line: f32) -> El {
    row.child(dot(s).pin(Some((S16 - DOT) / 2.), Some(line - DOT / 2.), None, None))
}

/// The middle of the title of a row that starts `S12` under its top, as the
/// rows of tools, skills and automations do.
pub(in crate::dialog) const TITLE_LINE: f32 = S12 + 9.;

/// The sign a row starts with, on its quiet square.
pub(in crate::dialog) fn glyph(s: &App, sign: &'static Icon) -> El {
    row()
        .size(ART, ART)
        .shrink_by(0.)
        .center()
        .radius(RADIUS_CARD + 2.)
        .fill(s.palette.sheet_2)
        .child(icon(sign, SIGN, s.palette.ink_2))
        .a11y_hidden()
}

pub(in crate::dialog) fn picture(s: &App, mark: El) -> El {
    row()
        .size(ART, ART)
        .shrink_by(0.)
        .center()
        .radius(crate::ui::scale::RADIUS_CONTROL)
        .fill(s.palette.sheet_2)
        .child(mark)
        .a11y_hidden()
}

/// The mark of a harness, or a terminal for one without a mark.
pub(in crate::dialog::details) fn harness_mark(harness: &str) -> &'static Icon {
    let provider = match harness {
        "opencode" | "opencode2" => "opencode",
        "claude-code" | "claude_code" | "claude" => "anthropic",
        "codex" => "openai",
        "gemini" | "antigravity" => "google",
        other => other,
    };
    crate::provider_marks::mark(provider).unwrap_or(&icons::SQUARE_TERMINAL)
}

pub(in crate::dialog) fn title(s: &App, words: impl Into<String>) -> El {
    text(words.into())
        .font(DETAILS_ROW)
        .color(s.palette.ink)
        .min_w(0.)
        .shrink()
        .truncate()
}

/// The quieter words under a row's title.
pub(in crate::dialog) fn under(s: &App, words: impl Into<String>) -> El {
    text(words.into())
        .font(TEXT)
        .color(s.palette.ink_3)
        .min_w(0.)
        .wrap()
        .wrap_anywhere()
}

/// One row: its picture, its title over the words `under` it, and the one
/// thing to do about it at its end.
pub(in crate::dialog::details) fn fact(
    s: &App,
    key: &'static str,
    art: El,
    name: impl Into<String>,
    under: impl IntoIterator<Item = El>,
    action: Option<El>,
) -> El {
    fact_of(key, art, title(s, name), under, action)
}

/// [`fact`] with its name already drawn.
pub(in crate::dialog::details) fn fact_of(
    key: &'static str,
    art: El,
    name: El,
    under: impl IntoIterator<Item = El>,
    action: Option<El>,
) -> El {
    row()
        .key(key)
        .w_full()
        .min_w(0.)
        .px(S16)
        .py(DETAILS_ROW_PAD)
        .gap(DETAILS_ROW_GAP)
        .center_y()
        .child(art)
        .child(
            col()
                .grow(1.)
                .min_w(0.)
                .shrink()
                .gap(1.)
                .child(name)
                .children(under),
        )
        .children(action)
}
