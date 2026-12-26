//! The editor's frame: its title, the row of tabs, the open tab's content
//! and the foot that names the computer and holds Cancel and the main
//! button. Each tab's content comes from its own module.

use alfonso_core::panes::persona_editor::{self as persona, Tab};
use rune::{Cursor, El, TextStyle, Tx, col, el, row, text};

use super::{Opened, WIDTH, overview, pick_tab, tab_key};
use crate::dialog::{
    BODY_TAB, Foot, FootAction, Frame, Ground, Head, Hint, frame_text, persona_instructions,
    persona_lists, persona_options,
};
use crate::state::{App, InWindow};
use crate::ui::action::{self, Size, Weight};
use crate::ui::scale::{S4, S16};
use crate::ui::{REGULAR, SEMIBOLD};

/// The height the tabs' content takes, so the editor keeps its size whichever
/// tab is open, and the room either side of it.
const BODY_HEIGHT: f32 = 451.;
const BODY_INSET: f32 = 22.;
/// A tab's words, the room between tabs and the mark under the open one.
const TAB_SIZE: f32 = 13.;
const TAB_LINE: f32 = 17.;
const TAB_GAP: f32 = 28.;
const TAB_MARK: f32 = 2.;
/// Where the persona is kept, at the foot's start.
const NOTE_SIZE: f32 = 12.;
const NOTE_LINE: f32 = 16.;
const NOTE_NUDGE: f32 = 3.;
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
            let control = col()
                .key(tab_key(token, tab))
                .role("tab")
                .label(words)
                .checked(open)
                .focusable(true)
                .tab_index(BODY_TAB)
                .press_on_return()
                .cursor(Cursor::Pointer)
                .gap(S4)
                .child(
                    text(words)
                        .font(
                            TextStyle::new(TAB_SIZE, if open { SEMIBOLD } else { REGULAR })
                                .lh(TAB_LINE),
                        )
                        .color(if open { p.ink } else { p.ink_3 })
                        .a11y_hidden(),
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
            if open { control.autofocus() } else { control }
        }))
}

/// The open tab's content, drawn by the module that owns that tab.
fn content(s: &InWindow, opened: &Opened) -> El {
    match opened.tab {
        Tab::Overview => overview::draw(s, opened),
        Tab::Instructions => persona_instructions::tab(s, opened),
        Tab::Tools | Tab::Skills | Tab::Flows => persona_lists::tab(s, opened, opened.tab),
        Tab::Options => persona_options::tab(s, opened),
    }
}

/// The editor's main button: Create and Save copy send the save at once,
/// through the input gate; Review changes… opens the review of a new
/// version, which sends nothing until its own Save new version.
fn main_action(s: &InWindow, opened: &Opened) -> FootAction {
    let words = opened.entry.start.action();
    let (window, token) = (s.id(), opened.token());
    let (_, width) = action::draw(&s.palette, words, Weight::Primary, Size::Form, None, 240.);
    FootAction::fixed(
        crate::ui::pressable(
            action::button(&s.palette, words, Weight::Primary, Size::Form, true).key(ACTION_KEY),
            move |s: &mut App, tx: &mut Tx| {
                crate::dialog::persona_save::main_pressed(s, window, token, tx);
            },
        ),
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
    // Where the persona is kept stands at the foot's start and Cancel is a button.
    foot.hide_escape_hint();
    foot.leading = Some(FootAction::fixed(
        // The foot's own left inset, and the extra room above its note.
        row().min_w(0.).shrink().pl(S4).pt(NOTE_NUDGE).child(
            frame_text(
                persona::private_on(opened.computer.as_deref()),
                NOTE_SIZE,
                NOTE_LINE,
                REGULAR,
                p.ink_3,
            )
            .min_w(0.)
            .shrink()
            .truncate(),
        ),
        0.,
    ));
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
            .h(BODY_HEIGHT)
            .px(BODY_INSET)
            .pt(S16)
            .child(tabs(s, opened))
            .child(content(s, opened)),
        foot,
    }
}
