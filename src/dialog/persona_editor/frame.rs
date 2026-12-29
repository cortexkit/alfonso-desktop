//! The editor's frame: its title, the row of tabs, the open tab's content
//! and the foot that names the computer and holds Cancel and the main
//! button. Each tab's content comes from its own module.

use alfonso_core::panes::persona_editor::Tab;
use rune::{Cursor, El, ScrollSpec, TextStyle, Tx, col, el, row, text};

use super::{Opened, WIDTH, overview, pick_tab, tab_key};
use crate::dialog::{
    BODY_TAB, Foot, FootAction, Frame, Ground, Head, Hint, persona_instructions, persona_lists,
    persona_options,
};
use crate::state::{App, InWindow};
use crate::ui::action::{self, Size, Weight};
use crate::ui::scale::{S4, S6, S8, S10, S16, S24, pill};
use crate::ui::{REGULAR, SEMIBOLD};

const BODY_INSET: f32 = 24.;
const SECTION_GAP: f32 = 17.;
/// A tab's words, the room between tabs and the mark under the open one.
const TAB_SIZE: f32 = 13.;
const TAB_LINE: f32 = 17.;
const TAB_GAP: f32 = 28.;
const TAB_MARK: f32 = 2.;
const CANCEL: &str = "Cancel";
const CANCEL_KEY: &str = "persona-editor-cancel";
/// The main button's key: the control a save's press is told to the gate
/// by, and where the keyboard goes back to when a save's step closes.
pub(in crate::dialog) const ACTION_KEY: &str = "persona-editor-action";

/// The row of tabs, the open one underlined. Each is a control: Tab moves
/// between them and Return or Space opens one.
fn tabs(s: &InWindow, opened: &Opened) -> El {
    let p = &s.palette;
    let token = opened.token();
    let window = s.id();
    row()
        .role("tablist")
        .label(opened.entry.start.title())
        .w_full()
        .min_w(0.)
        .gap(TAB_GAP)
        .children(Tab::ALL.map(|tab| {
            let open = tab == opened.tab;
            let words = tab.words();
            let error = opened.problem().is_some_and(|p| p.tab == tab)
                || (tab == Tab::Persona && opened.duplicate_name(s));
            let changed = opened.changed(tab);
            let label = match (error, changed) {
                (true, _) => format!("{words}, needs attention"),
                (_, true) => format!("{words}, unsaved changes"),
                _ => words.to_owned(),
            };
            let control = col()
                .key(tab_key(token, tab))
                .role("tab")
                .label(label)
                .checked(open)
                .focusable(true)
                .tab_index(BODY_TAB)
                .press_on_return()
                .cursor(Cursor::Pointer)
                .gap(S4)
                .child(
                    row()
                        .gap(S4)
                        .center_y()
                        .child(
                            text(words)
                                .font(
                                    TextStyle::new(TAB_SIZE, if open { SEMIBOLD } else { REGULAR })
                                        .lh(TAB_LINE),
                                )
                                .color(if open { p.ink } else { p.ink_3 })
                                .a11y_hidden(),
                        )
                        .children((error || changed).then(|| {
                            el().w(S6)
                                .h(S6)
                                .radius(pill(S6))
                                .fill(if error { p.danger } else { p.ink_3 })
                                .a11y_hidden()
                        })),
                )
                .child(
                    el().w_full()
                        .h(TAB_MARK)
                        .fill(if open {
                            p.ink
                        } else {
                            rune::Color::TRANSPARENT
                        })
                        .a11y_hidden(),
                )
                .on_press(move |s: &mut App, _: &mut Tx| pick_tab(s, window, token, tab));
            if open && !(tab == Tab::Persona && opened.draft.copied().is_some()) {
                control.autofocus()
            } else {
                control
            }
        }))
}

/// The open tab's content, drawn by the module that owns that tab.
fn content(s: &InWindow, opened: &Opened) -> El {
    match opened.tab {
        Tab::Persona => overview::draw(s, opened),
        Tab::Tools | Tab::Skills | Tab::Flows => persona_lists::tab(s, opened, opened.tab),
        Tab::Advanced => {
            let rule = || el().w_full().h(1.).fill(s.palette.rule);
            col()
                .w_full()
                .min_w(0.)
                .gap(SECTION_GAP)
                .child(overview::base(s, opened))
                .child(rule())
                .child(options(s, opened))
                .child(rule())
                .child(persona_instructions::tab(s, opened))
        }
    }
}

fn options(s: &InWindow, opened: &Opened) -> El {
    let (token, window) = (opened.token(), s.id());
    let editable = opened.options.editable();
    let label = if opened.options_open {
        "Hide options"
    } else {
        "Edit options…"
    };
    let button = action::button(&s.palette, label, Weight::Plain, Size::Form, editable)
        .key(format!("persona-editor-{}-options", token.0))
        .tab_index(BODY_TAB);
    let button = if editable {
        crate::ui::pressable(button, move |s: &mut App, _: &mut Tx| {
            if let Some(editor) = super::held_mut(s, window, token) {
                editor.options_open = !editor.options_open;
            }
        })
    } else {
        button
    };
    col()
        .w_full()
        .min_w(0.)
        .gap(S8)
        .child(
            row()
                .w_full()
                .min_w(0.)
                .center_y()
                .justify_between()
                .gap(S10)
                .child(
                    col()
                        .min_w(0.)
                        .shrink()
                        .gap(S4)
                        .child(
                            text("Options")
                                .font(crate::ui::scale::TITLE)
                                .color(s.palette.ink)
                                .role("heading"),
                        )
                        .child(
                            text("Give people choices when they use this persona.")
                                .font(crate::ui::scale::BODY)
                                .color(s.palette.ink_3)
                                .min_w(0.)
                                .wrap(),
                        ),
                )
                .child(button),
        )
        .children(super::problem_at(s, opened, "options"))
        .children(opened.options_open.then(|| persona_options::tab(s, opened)))
}

/// The editor's main button: Create and Save copy send the save at once,
/// through the input gate; Review changes… opens the review of a new
/// version, which sends nothing until its own Save new version.
fn main_action(s: &InWindow, opened: &Opened) -> FootAction {
    let words = opened.entry.start.action();
    let (window, token) = (s.id(), opened.token());
    let (_, width) = action::draw(&s.palette, words, Weight::Primary, Size::Form, None, 240.);
    let enabled = !opened.duplicate_name(s);
    let button =
        action::button(&s.palette, words, Weight::Primary, Size::Form, enabled).key(ACTION_KEY);
    FootAction::fixed(
        if enabled {
            crate::ui::pressable(button, move |s: &mut App, tx: &mut Tx| {
                crate::dialog::persona_save::main_pressed(s, window, token, tx);
            })
        } else {
            button
        },
        width,
    )
}

/// Cancel, beside the main button, takes the same path as Esc and Close.
fn cancel(s: &App) -> FootAction {
    let (_, width) = action::draw(&s.palette, CANCEL, Weight::Plain, Size::Form, None, 240.);
    FootAction::fixed(
        action::button(&s.palette, CANCEL, Weight::Plain, Size::Form, true)
            .key(CANCEL_KEY)
            .press_on_return()
            .on_press(crate::dialog::close_pressed),
        width,
    )
}

pub(in crate::dialog) fn draw(s: &InWindow, opened: &Opened) -> Frame {
    let p = &s.palette;
    let title = opened.entry.start.title();
    let hints: [Hint; 0] = [];
    let mut foot = Foot::new(hints);
    foot.hide_escape_hint();
    foot.actions.push(cancel(s));
    foot.actions.push(main_action(s, opened));
    Frame {
        width: WIDTH,
        label: title.clone(),
        ground: Ground::Flat(p.sheet),
        focus_surface: false,
        scroll: false,
        head: Head::new(s, title),
        body: col()
            .w_full()
            .min_w(0.)
            .px(BODY_INSET)
            .pt(S16)
            .pb(S24)
            .gap(SECTION_GAP)
            .child(tabs(s, opened))
            .child(
                col()
                    .w_full()
                    .min_w(0.)
                    .max_h(400.)
                    .scroll(ScrollSpec::default())
                    .child(content(s, opened)),
            ),
        foot,
    }
}
