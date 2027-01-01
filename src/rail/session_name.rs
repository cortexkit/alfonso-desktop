//! The same inline title field in the sidebar and the session header.

use std::rc::Rc;

use alfonso_core::panes::quick_sessions::RowKey;
use rune::{El, Key, KeyEvent, Mods, TextEdit, TextStyle, Tx, text_input};

use crate::shown::Shown;
use crate::source::quick_sessions::deletes::Asked;
use crate::source::quick_sessions::rename::{self, Draft};
use crate::state::{App, InWindow, WindowId};
use crate::ui::scale::{RADIUS_CONTROL, S2, S6};

mod title;

pub(crate) const WORDS: &str = "Rename…";
pub(crate) const AUTOMATIC: &str = "Use automatic name";
const FIELD: &str = "quick-session-name";
const LABEL: &str = "Session name";

/// A window's unsaved words cannot be overwritten by a newer list page.
pub(crate) struct Editing {
    opening: Rc<()>,
    draft: Draft,
    title: TextEdit,
    pending: bool,
}

pub(crate) fn rail_version(s: &InWindow) -> u64 {
    let editor = &s.window().quick_title_edit;
    if editor
        .as_ref()
        .is_some_and(|edit| edit.draft.asked.is_list_request())
    {
        Shown::version(editor)
    } else {
        0
    }
}

pub(crate) fn start(s: &mut App, asked: &Asked, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    let Some(draft) = rename::review(s, window, asked) else {
        return;
    };
    let mut title = TextEdit::new(&draft.initial);
    title.set_input_budget(Some(rune::InputBudget::chars(title::MAX_CHARS)));
    title.anchor = 0;
    title.focus = title.text.len();
    *s.windows.get_mut(window).quick_title_edit = Some(Editing {
        opening: Rc::new(()),
        draft,
        title,
        pending: false,
    });
    crate::ui::focus_when_shown(tx, FIELD);
    tx.instant();
}

pub(crate) fn field(s: &InWindow, row: &RowKey, sidebar: bool, style: TextStyle) -> Option<El> {
    let editing = s.window().quick_title_edit.as_ref()?;
    if editing.draft.asked.is_list_request() != sidebar || &editing.draft.asked.shown.row != row {
        return None;
    }
    let window = s.id();
    let p = &s.palette;
    let access = editing.opening.clone();
    let pasted = editing.opening.clone();
    let changed = editing.opening.clone();
    let blurred = editing.opening.clone();
    let field = text_input(&editing.title, style)
        .key(FIELD)
        .label(LABEL)
        .single_line()
        .max_len(title::MAX_CHARS)
        .placeholder(editing.draft.automatic.clone(), p.ink_3)
        .color(if editing.pending { p.ink_3 } else { p.ink })
        .read_only(editing.pending)
        .caret(p.ink, p.text_selection)
        .fill(p.sheet)
        .radius(RADIUS_CONTROL)
        .border(1., p.control_ring)
        // The box reaches past the title on every side, so its words have
        // room and stay exactly where the title stood.
        .px(S6)
        .py(S2)
        .ml(-S6)
        .mr(-S6)
        .mt(-S2)
        .mb(-S2)
        .min_w(0.)
        .shrink()
        .on_edit(move |s: &mut App| {
            s.editor_or_spare(|s| edit(s, window, &access).map(|edit| &mut edit.title))
        })
        .on_input_paste(move |s: &mut App, content, _| {
            if let Some(edit) = edit(s, window, &pasted) {
                edit.title.paste(&title::one_line(content.text()));
            }
            true
        })
        .on_input_change(move |s: &mut App, _| {
            if let Some(edit) = edit(s, window, &changed) {
                let clean = title::one_line(&edit.title.text);
                if clean != edit.title.text {
                    edit.title.amend_text(clean);
                }
            }
        })
        .on_focus_change(move |s: &mut App, on, tx| {
            let current = Shown::peek(&s.windows.get(window).quick_title_edit).as_ref();
            if !on && current.is_some_and(|edit| Rc::ptr_eq(&edit.opening, &blurred)) {
                *s.windows.get_mut(window).quick_title_edit = None;
                tx.instant();
            }
        });
    if sidebar {
        Some(field)
    } else {
        let prior = editing
            .draft
            .before
            .as_deref()
            .unwrap_or(&editing.draft.initial);
        let title = rune::text::measure(prior, &[], style, None).0.max(1.);
        Some(field.w(title + 2. * S6))
    }
}

fn edit<'a>(s: &'a mut App, window: WindowId, opening: &Rc<()>) -> Option<&'a mut Editing> {
    s.windows
        .find_mut(window)?
        .quick_title_edit
        .as_mut()
        .filter(|edit| Rc::ptr_eq(&edit.opening, opening))
}

fn focus_back(draft: &Draft, tx: &mut Tx) {
    if draft.asked.is_list_request() {
        crate::ui::focus_when_shown(tx, super::sessions::row_key(&draft.asked.shown.row));
    } else {
        crate::ui::focus_when_shown(tx, crate::chat::quick::NAME_BUTTON);
    }
}

/// Keep the words if the press was not accepted or the request is still out.
/// The answer decides whether to close the editor or let the person try again.
fn finish(s: &mut App, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    let Some(edit) = Shown::peek(&s.windows.get(window).quick_title_edit).as_ref() else {
        return;
    };
    if edit.pending {
        return;
    }
    let draft = edit.draft.clone();
    let title = title::request_title(&edit.title.text);
    let changed = edit.title.text != draft.initial || draft.retrying;
    if changed && title != draft.before {
        if rename::press(s, window, &draft, title, tx)
            && let Some(edit) = s.windows.get_mut(window).quick_title_edit.as_mut()
        {
            edit.pending = true;
        }
    } else {
        *s.windows.get_mut(window).quick_title_edit = None;
        focus_back(&draft, tx);
    }
    tx.instant();
}

pub(crate) fn key(s: &mut App, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if tx.focused() != Some(FIELD) || ev.mods != Mods::default() {
        return false;
    }
    match ev.key {
        Key::Escape => {
            if let Some(edit) = s.windows.get_mut(tx.window_key()).quick_title_edit.take() {
                focus_back(&edit.draft, tx);
                tx.instant();
            }
            true
        }
        Key::Enter => {
            if !tx.key_repeat() {
                finish(s, tx);
            }
            true
        }
        _ => false,
    }
}

/// Closing a row, moving away from a visit, or losing its link never saves.
pub(crate) fn follow(s: &mut App, tx: &mut Tx) -> bool {
    let window = s.windows.id_of(tx.window_key());
    let own = s.windows.get(window);
    let Some(edit) = Shown::peek(&own.quick_title_edit).as_ref() else {
        return false;
    };
    let row = &edit.draft.asked.shown.row;
    let state = rename::state(s, row);
    if Shown::peek(&own.dialog).is_some()
        || !rename::stands(s, window, &edit.draft)
        || edit.draft.asked.is_list_request() && !super::sessions::is_listed(s, window, row)
        || edit.pending && state.is_none()
    {
        if edit.pending && state.is_none() && tx.focused() == Some(FIELD) {
            focus_back(&edit.draft, tx);
        }
        *s.windows.get_mut(window).quick_title_edit = None;
        return true;
    }
    if edit.pending
        && state.is_some_and(|state| !state.pending())
        && let Some(edit) = s.windows.get_mut(window).quick_title_edit.as_mut()
    {
        edit.pending = false;
        edit.draft.retrying = true;
        return true;
    }
    false
}
