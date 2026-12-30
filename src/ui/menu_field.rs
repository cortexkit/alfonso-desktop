//! The face of a field that holds one choice and opens the others in a menu
//! or a dialog, such as the program a chat runs in. Every form draws it the
//! same: as high as a text field, with a text field's border, and the
//! up-and-down mark at its end. The caller gives it a key, a spoken label
//! and what a press does.

use rune::{Color, El, col, row, text};

use super::scale::{BODY, CONTROL_FIELD, RADIUS_CONTROL, S10, TEXT};
use super::{hand_if, icon};
use crate::icons;
use crate::palette::Palette;

/// The room between the parts of a field.
pub(crate) const GAP: f32 = 7.;
/// The mark at a field's end.
const MARK: f32 = 12.;
/// The room over a field's first line, which makes a field of one line as
/// high as a text field. A field with a second line keeps it, so that the
/// first lines of two fields side by side stand level.
const ABOVE: f32 = (CONTROL_FIELD - 2. - BODY.line_height) / 2.;

/// How high a field stands that has a second line.
pub(crate) const TWO_LINES: f32 = CONTROL_FIELD + TEXT.line_height;

/// The colour of a field's words: quieter while there is nothing to choose.
pub(crate) fn ink(p: &Palette, on: bool) -> Color {
    if on { p.ink } else { p.ink_3 }
}

/// A field around `holds`. Turned off (`on` false) it takes no press and no
/// keyboard.
pub(crate) fn face(p: &Palette, on: bool, holds: El) -> El {
    row()
        .role("button")
        .w_full()
        .min_w(0.)
        .min_h(CONTROL_FIELD)
        .px(S10)
        .gap(GAP)
        .center_y()
        .radius(RADIUS_CONTROL)
        .fill(p.sheet)
        .border(1., p.control_rule)
        .border_layout()
        .focusable(on)
        .disabled(!on)
        .cursor(hand_if(on))
        .child(holds.grow(1.).shrink().min_w(0.))
        .child(icon(&icons::CHEVRONS_UP_DOWN, MARK, ink(p, on)).a11y_hidden())
}

/// A field that says `name`, and `detail` in quieter words on a line under
/// it, such as the provider and the billing that tell a model apart. That
/// line wraps rather than being cut, so the field can grow; the caller speaks
/// it in the label.
pub(crate) fn choice(p: &Palette, name: &str, detail: Option<&str>, on: bool) -> El {
    choice_with_note(p, name, None, detail, on)
}

/// A quiet note can follow the name on the first line without taking the
/// place of the provider or billing detail below it.
pub(crate) fn choice_with_note(
    p: &Palette,
    name: &str,
    note: Option<&str>,
    detail: Option<&str>,
    on: bool,
) -> El {
    let name = text(name.to_owned())
        .font(BODY)
        .color(ink(p, on))
        .min_w(0.)
        .shrink()
        .truncate()
        .a11y_hidden();
    let first = if let Some(note) = note {
        row()
            .gap(GAP)
            .min_w(0.)
            .shrink()
            .center_y()
            .child(name)
            .child(
                text(note.to_owned())
                    .font(BODY)
                    .color(p.ink_3)
                    .min_w(0.)
                    .shrink()
                    .truncate()
                    .a11y_hidden(),
            )
    } else {
        name
    };
    face(
        p,
        on,
        col().py(ABOVE).child(first).children(detail.map(|detail| {
            text(detail.to_owned())
                .font(TEXT)
                .color(p.ink_2)
                .min_w(0.)
                .wrap()
                .a11y_hidden()
        })),
    )
}
