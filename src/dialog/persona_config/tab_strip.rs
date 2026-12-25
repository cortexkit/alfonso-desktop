//! The strip of tabs between the configuration page's head and its panel:
//! each tab's name, the shown one in full ink and a stronger weight over a
//! rule. A press shows a tab. Tab reaches only the shown tab, then the
//! shown panel's controls; while a tab holds the keyboard, the arrows, Home
//! and End move along the strip ([`super::strip_key`]).

use alfonso_core::panes::persona_config::Tab;
use rune::{El, TextStyle, el, row, text};

use super::draw::tab_place;
use super::{Opened, TABS, pick_tab, strip_key, tab_key};
use crate::state::App;
use crate::ui::MEDIUM;
use crate::ui::scale::{BODY, CONTROL_LARGE, S24};

/// The rule under the shown tab's name.
const MARK: f32 = 2.;
/// The shown tab's name: the body's type in a stronger weight.
const SHOWN: TextStyle = TextStyle {
    weight: MEDIUM,
    ..BODY
};

/// The strip, which a screen reader calls by the page's title `label`.
pub(super) fn strip(s: &App, opened: &Opened, label: &str) -> El {
    let p = &s.palette;
    row()
        .key(TABS)
        .role("tablist")
        .label(label)
        .w_full()
        .min_w(0.)
        .px(S24)
        .gap(S24)
        .fill(p.sheet)
        .border_sides([0., 0., 1., 0.], p.rule)
        .border_layout()
        .on_key(strip_key)
        .children(
            opened
                .tabs()
                .iter()
                .map(|&tab| tab_control(s, tab, tab == opened.tab, tab_place(opened))),
        )
}

fn tab_control(s: &App, tab: Tab, shown: bool, at: i32) -> El {
    let p = &s.palette;
    let name = text(tab.words())
        .font(if shown { SHOWN } else { BODY })
        .color(if shown { p.ink } else { p.ink_3 })
        .nowrap()
        .a11y_hidden();
    let control = row()
        .key(tab_key(tab))
        .role("tab")
        .label(tab.words())
        .focus_selected(shown)
        .focusable(true)
        // The shown tab is the strip's one stop for Tab; the arrows reach
        // the others.
        .tab_index(if shown { at } else { -1 })
        .keyboard_focus_only()
        .h(CONTROL_LARGE)
        .center_y()
        .child(name)
        .children(shown.then(|| {
            el().pin(Some(0.), None, Some(0.), Some(0.))
                .h(MARK)
                .radius(1.)
                .fill(p.ink)
                .a11y_hidden()
        }));
    crate::ui::pressable(control, move |s, tx| pick_tab(s, tab, tx))
}
