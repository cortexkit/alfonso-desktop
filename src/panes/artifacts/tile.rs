use alfonso_core::wire::artifacts::Kind;
use rune::{El, Icon, row};

use crate::icons;
use crate::palette::Palette;
use crate::ui::icon;

/// The same file kind has the same glyph in a row or in a compact chip.
pub(in crate::panes) fn file_glyph(kind: Kind) -> &'static Icon {
    match kind {
        Kind::Markdown | Kind::Text | Kind::Pdf => &icons::FILE_TEXT,
        Kind::Page => &icons::APP_WINDOW,
        Kind::Image => &icons::IMAGE,
        Kind::Video => &icons::FILM,
        Kind::Diff => &icons::FILE_DIFF,
        Kind::Link => &icons::GLOBE,
        Kind::Code => &icons::CODE_XML,
        Kind::Other => &icons::FILE,
    }
}

/// The icon and tint identify the file kind.
pub(in crate::panes) fn file_tile(kind: Kind, p: &Palette) -> El {
    sized_file_tile(kind, p, 30., 30. * 0.26, 16.)
}

pub(in crate::panes) fn sized_file_tile(
    kind: Kind,
    p: &Palette,
    size: f32,
    radius: f32,
    glyph: f32,
) -> El {
    let (fill, ink) = p.file_tile(kind);
    let symbol = file_glyph(kind);
    row()
        .size(size, size)
        .radius(radius)
        .fill(fill)
        .center()
        .child(icon(symbol, glyph, ink).key(symbol.name))
}
