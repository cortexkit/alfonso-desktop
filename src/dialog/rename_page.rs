//! The local page-title field, kept apart from the page until confirmed.

use alfonso_core::views::{PageInfo, RENAME_BUTTON, RENAME_FIELD, RENAME_TITLE};
use rune::{Key, Mods, TextEdit, TextStyle, Tx, col, text_input};

use crate::panes::LINE_HEIGHT;
use crate::state::{App, InWindow, Which};
use crate::ui::REGULAR;

use super::{BODY_TAB, Dialog, Foot, Frame, Ground, Head, Hint, Weight, form_button};
use crate::ui::scale::{RADIUS_CONTROL, S10, S16};

pub const FIELD: &str = "rename-page-title";

/// The page the dialog opened on, and the title being edited.
pub struct Opened {
    id: String,
    title: TextEdit,
}

impl Opened {
    /// Whether the title typed isn't `now`, the page's own.
    pub(super) fn holds_changes(&self, now: &str) -> bool {
        self.title.text != now
    }

    /// The page the dialog renames.
    pub(crate) fn page(&self) -> &str {
        &self.id
    }
}

pub fn open(s: &mut App, which: impl Which) {
    let page = s.view_of(which);
    if !page.is_page() {
        return;
    }
    let mut title = TextEdit::new(page.title());
    title.anchor = 0;
    title.focus = title.text.len();
    s.open_dialog(
        which,
        Dialog::RenamePage(Box::new(Opened {
            id: page.id.clone(),
            title,
        })),
    );
}

fn keep(s: &mut App, tx: &mut Tx) {
    if let Some(Dialog::RenamePage(opened)) = s.windows.get_mut(tx.window_key()).dialog.take() {
        crate::pages::rename(s, tx.window_key(), &opened.id, &opened.title.text);
        tx.instant();
    }
}

pub(super) fn draw(s: &InWindow, opened: &Opened) -> Frame {
    let window = s.id();
    let p = &s.palette;
    let field = text_input(
        &opened.title,
        TextStyle::new(13., REGULAR).lh(13. * LINE_HEIGHT),
    )
    .key(FIELD)
    .label(RENAME_FIELD)
    .single_line()
    .placeholder(RENAME_FIELD, p.ink_3)
    .color(p.ink)
    .caret(p.ink, p.text_selection)
    .h(36.)
    .align_y(rune::Align::Center)
    .w_full()
    .min_w(0.)
    .px(S10)
    .radius(RADIUS_CONTROL)
    .border(1., p.rule)
    .border_layout()
    .focus_visible_within_ring(2., 0., p.ink_4)
    .tab_index(BODY_TAB)
    .autofocus()
    .on_edit(move |s: &mut App| {
        s.editor_or_spare(|s| match &mut *s.windows.get_mut(window).dialog {
            Some(Dialog::RenamePage(opened)) => Some(&mut opened.title),
            _ => None,
        })
    })
    .on_input_key(move |s: &mut App, ev, tx| {
        if ev.key != Key::Enter || ev.mods != Mods::default() {
            return false;
        }
        if !tx.key_repeat() {
            keep(s, tx);
        }
        true
    });
    let hints: [Hint; 1] = [(&["Return"], RENAME_BUTTON)];
    let mut foot = Foot::new(hints);
    foot.cancel = true;
    foot.actions.push(form_button(
        s,
        "rename-page",
        RENAME_BUTTON,
        Weight::Primary,
        keep,
    ));
    Frame {
        width: 380.,
        label: RENAME_TITLE.into(),
        ground: Ground::Flat(p.sheet),
        focus_surface: false,
        scroll: false,
        head: Head::new(s, RENAME_TITLE),
        body: col().w_full().min_w(0.).padding(S16).child(field),
        foot,
    }
}
