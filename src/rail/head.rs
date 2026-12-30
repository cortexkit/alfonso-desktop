//! The top of the rail. Open, it shows the list switch, the Filter and sort
//! button and New on one line. A dot marks an applied Fonso filter, and
//! turns amber if a Fonso hidden by it is waiting for the person.
//! Collapsed, it is one button that opens a menu of Filter and sort, and
//! New ([`crate::rail::panel`]).
//!
//! Its height is known before anything is laid out ([`height`]), so the
//! rail shares the rest between its Alfonsos and its places from the first
//! frame, and again on every resize.

use alfonso_core::panes::rail::Tree;
use rune::{Color, El, HasPopup, Icon, Tx, col, el, row, text};

use crate::icons;
use crate::palette::Palette;
use crate::rail::panel::{self, FILTER_BUTTON, LISTS_BUTTON, NEW_BUTTON, PANEL};
use crate::shown::Shown;
use crate::state::{App, InWindow, Which};
use crate::ui::icon;
use crate::ui::scale::{
    CONTROL_FILTER, CONTROL_LARGE, LABEL, RADIUS_RAIL_CONTROL, RAIL_HEAD, RAIL_HEAD_COLLAPSED,
    RAIL_INSET, RAIL_LIST_BUTTON, RAIL_SORT, S2, S4,
};

/// The header, open or collapsed.
pub(crate) const HEAD: &str = "rail-head";
/// The icons of Filter and sort and of the collapsed rail's button.
pub(crate) const FILTER_GLYPH: &str = "rail-filter-glyph";
pub(crate) const LISTS_GLYPH: &str = "rail-lists-glyph";
pub(crate) const FILTER_DOT: &str = "rail-filter-dot";
/// The first list's name, also spoken for the collapsed button.
pub(crate) const TITLE_WORDS: &str = "Fonsos";
/// The sizes of the header's icons and the mark for an applied filter.
const GLYPH: f32 = 16.;
const LIST_GLYPH: f32 = 17.;
const CHEVRON: f32 = 13.;
const DOT: f32 = 6.;
const DOT_GAP: f32 = 1.;

fn showing(s: &InWindow) -> Option<String> {
    let list = &s.window().rail_list;
    if list.is_all() {
        return None;
    }
    let tree = Tree::new(&s.model, s.data.projects.registry.as_ref(), &list.choices);
    list.showing(&tree)
}

fn button_words(title: &str, showing: Option<&str>, waiting: usize) -> String {
    let Some(showing) = showing else {
        return title.to_owned();
    };
    let mut words = format!("{title}. Showing {showing}.");
    match waiting {
        0 => (),
        1 => words.push_str(" 1 hidden Fonso waits for you."),
        n => words.push_str(&format!(" {n} hidden Fonsos wait for you.")),
    }
    words
}

fn filter_dot(p: &Palette, applied: bool, waiting: usize) -> Option<Color> {
    applied.then_some(if waiting > 0 {
        p.ask_ink
    } else {
        p.picked_mark
    })
}

/// A gap in the header's color separates the dot from the icon, even when
/// both are graphite. The dot does not take up room in the button.
fn filter_icon(
    p: &Palette,
    glyph: &'static Icon,
    key: &'static str,
    size: f32,
    dot: Option<Color>,
) -> El {
    el().size(size, size)
        .a11y_hidden()
        .child(icon(glyph, size, p.ink_2).key(key))
        .children(dot.map(|color| {
            el().key(FILTER_DOT)
                .absolute(size - DOT / 2., -DOT / 2.)
                .size(DOT, DOT)
                .radius(DOT / 2.)
                .fill(color)
                .outline(DOT_GAP, 0., p.paper)
        }))
}

/// How high the header of window `which` stands. The filter doesn't move it.
pub(crate) fn height(s: &App, which: impl Which) -> f32 {
    if *s.windows.get(which).rail_open {
        RAIL_HEAD
    } else {
        RAIL_HEAD_COLLAPSED
    }
}

/// The header for the window drawn.
pub(crate) fn draw(s: &InWindow, waiting: usize) -> El {
    if *s.window().rail_open {
        open(s, waiting)
    } else {
        collapsed(s, waiting)
    }
}

/// Both choices switch the rail's list without touching the page, its history
/// or the Fonso filter.
fn list_switch(s: &InWindow) -> El {
    let p = &s.palette;
    let sessions = s.window().quick_sessions.sessions;
    let segment = |key: &'static str, words: &'static str, selected: bool| {
        let choice = row()
            .key(key)
            .role("radio")
            .label(words)
            .checked(selected)
            .child(
                text(words)
                    .font(if selected { RAIL_SORT } else { LABEL })
                    .color(if selected { p.ink } else { p.ink_3 })
                    .nowrap()
                    .a11y_hidden(),
            );
        crate::ui::switch_segment(choice, selected, p)
            .px(S2)
            .w(0.)
            .grow(1.)
            .h(CONTROL_FILTER - S4)
            .focusable(true)
            .keyboard_focus_only()
            .preserve_focus_on_press(true)
            .on_press(move |s: &mut App, tx: &mut Tx| show_list(s, key == SESSIONS, tx))
    };
    crate::ui::switch(p)
        .key("rail-list-switch")
        .role("radiogroup")
        .label("Show in the sidebar")
        .h(CONTROL_FILTER)
        .grow(1.)
        .min_w(0.)
        .fill(p.neutral_wash)
        .child(segment(FONSOS, TITLE_WORDS, !sessions))
        .child(segment(SESSIONS, "Sessions", sessions))
}

/// The list switch's two choices.
pub(super) const FONSOS: &str = "rail-show-alfonsos";
pub(super) const SESSIONS: &str = "rail-show-sessions";

/// Shows the Sessions list, or the Fonsos, in the window the press came
/// from.
fn show_list(s: &mut App, sessions: bool, tx: &mut Tx) {
    let which = tx.window_key().map(str::to_owned);
    let window = s.windows.get_mut(which.as_deref());
    let choice = Shown::peek(&window.quick_sessions);
    if choice.sessions == sessions {
        return;
    }
    tx.instant();
    window.quick_sessions.sessions = sessions;
    // The keyboard stays on the switch, on the choice now shown.
    crate::ui::focus(tx, if sessions { SESSIONS } else { FONSOS });
}

/// The open rail's header: the list switch, Filter and sort (Sort sessions
/// by, on the Sessions list), and New.
fn open(s: &InWindow, waiting: usize) -> El {
    let p = &s.palette;
    let sessions = s.window().quick_sessions.sessions;
    let showing = (!sessions).then(|| showing(s)).flatten();
    let waiting = if sessions { 0 } else { waiting };
    let window = s.id();
    let filter_open = s.window().rail_panel.opened_by(FILTER_BUTTON);
    let (filter_words, popup) = if sessions {
        (panel::SORT_WORDS, HasPopup::Menu)
    } else {
        (crate::rail::panel::filter::TITLE_WORDS, HasPopup::Dialog)
    };
    let filter_words = button_words(filter_words, showing.as_deref(), waiting);
    let filter = row()
        .key(FILTER_BUTTON)
        .role("button")
        .label(filter_words.clone())
        .help(filter_words)
        .has_popup(popup)
        .expanded(filter_open)
        .controls(PANEL)
        .focusable(true)
        .keyboard_focus_only()
        .preserve_focus_on_press(true)
        .size(CONTROL_FILTER, CONTROL_FILTER)
        .center()
        .radius(RADIUS_RAIL_CONTROL)
        .fill(panel::pressed_fill(s, window, FILTER_BUTTON))
        .hover_fill(p.sheet_2)
        .child(filter_icon(
            p,
            &icons::SLIDERS_HORIZONTAL,
            FILTER_GLYPH,
            GLYPH,
            filter_dot(p, showing.is_some(), waiting),
        ))
        .on_press(move |s: &mut App, tx: &mut Tx| {
            if sessions {
                panel::toggle_sort(s, FILTER_BUTTON, tx);
            } else {
                panel::toggle_filter(s, FILTER_BUTTON, tx);
            }
        });
    let filter = if s.window().rail_panel.scene_focus_filter {
        filter.on_layout_tx(|s: &mut App, _, tx| {
            let panel = &mut s.windows.get_mut(tx.window_key()).rail_panel;
            if std::mem::take(&mut panel.scene_focus_filter) {
                tx.focus(FILTER_BUTTON, true);
            }
        })
    } else {
        filter
    };
    let new_open = s.window().rail_panel.opened_by(NEW_BUTTON);
    let new = row()
        .key(NEW_BUTTON)
        .role("button")
        .label("New")
        .help("New")
        .has_popup(HasPopup::Menu)
        .expanded(new_open)
        .controls(PANEL)
        .focusable(true)
        .keyboard_focus_only()
        .preserve_focus_on_press(true)
        .size(CONTROL_FILTER, CONTROL_FILTER)
        .center()
        .radius(RADIUS_RAIL_CONTROL)
        .fill(p.raised)
        .hover_fill(p.sheet_2)
        .box_shadow(rune::Shadow {
            spread: 1.,
            color: p.ink.alpha(0.07),
            ..Default::default()
        })
        .box_shadow(rune::Shadow {
            y: 1.,
            blur: 2.,
            color: p.shadow.alpha(0.07),
            ..Default::default()
        })
        .child(icon(&icons::PLUS, GLYPH, p.ink).a11y_hidden())
        .on_press(|s: &mut App, tx: &mut Tx| panel::toggle_new(s, NEW_BUTTON, tx));
    let tools = row()
        .key("rail-tools")
        .w_full()
        .h(CONTROL_LARGE)
        .gap(S4)
        .center_y()
        .child(list_switch(s))
        .child(filter)
        .child(new);
    col()
        .key(HEAD)
        .w_full()
        .h(RAIL_HEAD)
        .pt(S4)
        .px(RAIL_INSET)
        .child(tools)
}

/// The collapsed rail's header: one button, named for the list and any
/// filter applied, which opens the menu of Filter and sort, and New.
fn collapsed(s: &InWindow, waiting: usize) -> El {
    let p = &s.palette;
    let showing = showing(s);
    let spoken = button_words(TITLE_WORDS, showing.as_deref(), waiting);
    let pressed = s.window().rail_panel.opened_by(LISTS_BUTTON);
    let button = row()
        .key(LISTS_BUTTON)
        .role("button")
        .label(spoken.clone())
        .help(spoken)
        .has_popup(HasPopup::Menu)
        .expanded(pressed)
        .controls(PANEL)
        .focusable(true)
        .keyboard_focus_only()
        .preserve_focus_on_press(true)
        .w(RAIL_LIST_BUTTON)
        .h(CONTROL_LARGE)
        .gap(S4)
        .center()
        .radius(RADIUS_RAIL_CONTROL)
        .fill(panel::pressed_fill(s, s.id(), LISTS_BUTTON))
        .hover_fill(p.sheet_2)
        .border(
            1.,
            if pressed {
                p.ink.alpha(0.02)
            } else {
                Color::TRANSPARENT
            },
        )
        .border_layout()
        .child(filter_icon(
            p,
            &icons::USERS,
            LISTS_GLYPH,
            LIST_GLYPH,
            filter_dot(p, showing.is_some(), waiting),
        ))
        .child(icon(&icons::CHEVRON_DOWN, CHEVRON, p.ink_3).a11y_hidden())
        .on_press(panel::toggle_lists);
    col()
        .key(HEAD)
        .w_full()
        .h(RAIL_HEAD_COLLAPSED)
        .pt(S4)
        .items_center()
        .child(button)
}
