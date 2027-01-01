//! The drawing of a page that takes the whole window while nothing else in it
//! could work: a mark, a title, a line, a command where there is one, and the
//! buttons, in the middle of an otherwise empty window. Which page that is,
//! [`super::page`] says. The welcome (`welcome.rs`) has a drawing of its own.

use alfonso_core::phrases::Sentences as _;
use rune::{Cx, El, Tx, col, el, row};

use super::welcome::{REASON_SIZE, centered, drag_bar};
use super::{Page, stands_over};
use crate::dialog::Dialog;
use crate::palette::Palette;
use crate::state::{App, InWindow, WindowId};
use crate::ui::action::{self, Size, Weight};
use crate::ui::scale::{S8, S16, S24};
use crate::ui::{REGULAR, SEMIBOLD, pressable};

const TITLE_SIZE: f32 = 24.;
pub(super) const NOTE_SIZE: f32 = 13.;
/// The most the title takes across: room for the longest on one line.
const TITLE_WIDTH: f32 = 560.;
/// The most every other part takes.
const WIDTH: f32 = 492.;

/// What stands on a page.
pub(super) struct Sheet {
    /// Alfonso's own icon, or a glyph in its [`super::welcome::tile`].
    pub(super) mark: El,
    pub(super) title: &'static str,
    pub(super) line: String,
    /// The command's words, and the row they stand in with Copy.
    pub(super) command: Option<(String, El)>,
    /// The muted line above the buttons.
    pub(super) note: Option<String>,
    /// Side by side, the main one first.
    pub(super) buttons: Vec<El>,
    /// A temporary control below the row, without moving the centered sheet.
    pub(super) below_buttons: Option<El>,
    /// The key of the button the keyboard starts on.
    pub(super) first: Option<&'static str>,
}

impl Sheet {
    pub(super) fn new(mark: El, title: &'static str, line: &str) -> Self {
        Self {
            mark,
            title,
            line: line.to_owned(),
            command: None,
            note: None,
            buttons: Vec::new(),
            below_buttons: None,
            first: None,
        }
    }

    /// What a screen reader is told once the page comes or changes.
    fn spoken(&self) -> String {
        let said = [self.title, &self.line].sentences();
        match &self.command {
            Some((words, _)) => format!("{said} {words}"),
            None => said,
        }
    }
}

/// The page `key` as the whole window, empty where it has no `sheet`. Its rows
/// are keyed, so the keyboard stays on a control when a part above it comes or
/// goes. `marks` are the page's own elements that take no room.
///
/// A `notice` can come and change while the person does something else, so a
/// screen reader is told what it says, and a dialog that closes over it gives
/// the keyboard back to the button it was opened with. Any other page is found
/// by its heading, and has the keyboard on its first button then.
pub(super) fn draw(
    s: &InWindow,
    key: &'static str,
    sheet: Option<Sheet>,
    marks: Vec<El>,
    notice: bool,
) -> El {
    let p = &s.palette;
    let first = sheet.as_ref().and_then(|sheet| sheet.first);
    let covered = super::dialog_stands_over(s, s.id());
    let page = match &sheet {
        Some(sheet) if notice => col().role("status").label(sheet.spoken()),
        _ => col(),
    };
    page.key(key)
        .w_full()
        .h_full()
        .center()
        .fill(p.paper)
        .child(drag_bar(format!("{key}-bar")))
        // The page is up in this window. The poll that brought it has dropped
        // what was pressed before; a press that came in with the same answer
        // reached the workspace after the poll, and one in setup kept what it
        // allowed for as long as setup stood in front.
        .child(
            mark(format!("{key}-workspace")).on_mount(|s: &mut App, tx: &mut Tx| {
                let window = s.windows.id_of(tx.window_key());
                if !setup_in_front(s, window) {
                    crate::gate::workspace_hidden(s, window);
                }
            }),
        )
        .children(marks)
        // It leaves while a dialog stands over the page, or while the page has
        // no button, so it comes back, and the keyboard with it, when that is
        // over. The same goes for a page whose first button is another one.
        .children(first.filter(|_| !covered).map(|first| {
            mark(format!("{key}-keyboard-{first}")).on_mount(move |s: &mut App, tx: &mut Tx| {
                // Where the button before was another one, its place in the
                // page's order gave the keyboard to the next.
                let on_first = crate::shown::Shown::peek(&s.outage).on_first;
                if on_first || !(notice && tx.focus_within(key)) {
                    crate::ui::focus_when_shown(tx, first);
                }
            })
        }))
        .children(sheet.map(|sheet| column(p, key, sheet, notice)))
}

fn column(p: &Palette, key: &'static str, sheet: Sheet, notice: bool) -> El {
    let title = centered(sheet.title, TITLE_SIZE, SEMIBOLD, p.ink);
    let line = centered(&sheet.line, REASON_SIZE, REGULAR, p.ink_2);
    let (title, line) = if notice {
        // The page itself says them.
        (title.a11y_hidden(), line.a11y_hidden())
    } else {
        (title.role("heading").label(sheet.title), line)
    };
    col()
        .key(format!("{key}-column"))
        .w_full()
        .max_w(TITLE_WIDTH + 2. * S24)
        .px(S24)
        .items_center()
        .gap(S16)
        .child(sheet.mark)
        .child(title)
        .child(line.key(format!("{key}-reason")).max_w(WIDTH))
        .children(sheet.command.map(|(_, row)| row.max_w(WIDTH)))
        .children(
            sheet
                .note
                .map(|words| centered(&words, NOTE_SIZE, REGULAR, p.ink_3).max_w(WIDTH)),
        )
        .children((!sheet.buttons.is_empty()).then(|| {
            row()
                .key(format!("{key}-buttons"))
                .gap(S8)
                .center_y()
                .children(sheet.buttons)
                .children(sheet.below_buttons)
        }))
}

/// Setup stands over the page in `window` and keeps what was pressed in it.
fn setup_in_front(s: &App, window: WindowId) -> bool {
    let dialog = s.windows.get(window).dialog.as_ref();
    dialog.is_some_and(|dialog| {
        matches!(dialog, Dialog::Setup(_))
            && super::page(s).is_some_and(|page| stands_over(&page, dialog))
    })
}

/// The window's dialog into `layer`, if it stands over `page`: alone, since the
/// ones it covers belong to the workspace and wait with it.
pub(super) fn dialog(s: &InWindow, cx: &mut Cx<App>, page: &Page<'_>, layer: &mut Vec<El>) {
    if (s.window().dialog.as_ref()).is_some_and(|dialog| stands_over(page, dialog)) {
        crate::dialog::draw_alone(s, cx, layer);
    }
}

/// An element that takes no room and is there for what it does as it mounts.
pub(super) fn mark(key: String) -> El {
    el().key(key).absolute(0., 0.).size(0., 0.).a11y_hidden()
}

type Press = fn(&mut App, &mut Tx);

/// The page's first button.
pub(super) fn main(p: &Palette, words: &str, key: &'static str, press: Press) -> El {
    let control = action::pointer_focus(p, words, Weight::Primary, Size::Form, None, true);
    pressable(control.key(key), press)
}

/// Any other button.
pub(super) fn plain(p: &Palette, words: &str, key: &'static str, press: Press) -> El {
    let control = action::pointer_focus(p, words, Weight::Plain, Size::Form, None, true);
    pressable(control.key(key), press)
}

/// The first button while its last press is under way. It takes no other, but
/// keeps the keyboard, so Return works on it again once that is over. Rune
/// takes the keyboard off a disabled control, so this one is only said to be
/// unavailable.
pub(super) fn busy(p: &Palette, words: &str, key: &'static str) -> El {
    action::pointer_focus(p, words, Weight::Primary, Size::Form, None, false)
        .key(key)
        .disabled(false)
        .focusable(true)
        .aria_disabled(true)
}

/// A first button that only says what goes on, and never takes a press.
pub(super) fn waiting(p: &Palette, words: &str) -> El {
    action::pointer_focus(p, words, Weight::Primary, Size::Form, None, false)
}
