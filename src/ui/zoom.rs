use alfonso_core::panes::viewport::View;
use rune::{Cursor, El, Icon, TextStyle, Tx, row, text};

use super::{REGULAR, icon};
use crate::ui::scale::S2;
use crate::{icons, palette::Palette, state::App};

#[derive(Clone, Copy)]
pub(crate) enum Zoom {
    Out,
    In,
    Fit,
}

pub(crate) fn tools(
    key: &str,
    view: View,
    fit_label: &str,
    p: &Palette,
    zoom: impl Fn(&mut App, Zoom, &mut Tx) + Copy + 'static,
) -> El {
    let tool = |suffix, label, shape, action| {
        button(format!("{key}-{suffix}"), label, shape, p)
            .on_press(move |s: &mut App, tx: &mut Tx| zoom(s, action, tx))
    };
    row()
        .key(format!("{key}-zoom-tools"))
        .pin(Some(12.), None, None, Some(12.))
        .center_y()
        .padding(3.)
        .gap(S2)
        .radius(8.)
        .fill(p.sheet)
        .border(1., p.rule)
        .border_layout()
        .child(tool("zoom-out", "Zoom out", &icons::MINUS, Zoom::Out))
        .child(
            row().w(40.).center().child(
                text(view.zoom_label())
                    .font(TextStyle::new(11., REGULAR).lh(11. * crate::panes::LINE_HEIGHT))
                    .color(p.ink_3)
                    .nowrap(),
            ),
        )
        .child(tool("zoom-in", "Zoom in", &icons::PLUS, Zoom::In))
        .child(tool("fit", fit_label, &icons::MAXIMIZE_2, Zoom::Fit))
}

pub(crate) fn button(key: impl Into<String>, label: &str, shape: &'static Icon, p: &Palette) -> El {
    row()
        .key(key.into())
        .size(24., 24.)
        .center()
        .radius(4.)
        .role("button")
        .label(label)
        .help(label)
        .focusable(true)
        .keyboard_focus_only()
        .cursor(Cursor::Pointer)
        .hover_fill(p.sheet_3)
        .child(icon(shape, 14., p.ink_2))
}
