//! Where the person types, while Alfonso may have to close and open again.
//!
//! After CortexKit restarted, and for a new version, one copy of Alfonso
//! closes and another opens in its place. Somebody who types meanwhile
//! doesn't look at that: their words must go into the box they were in, or
//! nowhere, and never act as the window's single-letter commands. So the copy
//! that closes notes which field of which window had the keyboard ([`left`]),
//! and the next one gives it back there ([`follow`]). Until some control has
//! the keyboard, that next copy takes no letter ([`takes_no_letter`]).

use alfonso_core::placement::{FieldLeft, KeyboardLeft};
use rune::{Key, KeyEvent, TextEdit, Tx};

use crate::dialog::Dialog;
use crate::shown::Shown;
use crate::state::{App, WindowId};

/// The text field that has a window's keyboard, by its path in what is drawn.
#[derive(Default, PartialEq, Eq)]
pub(crate) struct Writing {
    /// Anywhere in the window, also in a dialog.
    pub(crate) field: Option<String>,
    /// On the page. While a dialog or a menu has the keyboard, or a page that
    /// takes the whole window, this is the field that gets it back after them.
    on_page: Option<String>,
}

/// A window of a copy that opened in place of another, until something in it
/// has the keyboard or the person decides where it goes.
pub(crate) struct Reopened {
    /// The field that had it.
    field: Option<FieldLeft>,
    /// Rune was asked to give it the keyboard once it is drawn.
    asked: bool,
}

impl Reopened {
    pub(crate) fn from(left: KeyboardLeft) -> Self {
        Self {
            field: left.field,
            asked: false,
        }
    }
}

/// Notes which text field has the keyboard of the window `tx` runs in, and
/// gives it to the one that had it before this copy opened. Returns whether
/// the window has to draw something else.
pub(crate) fn follow(s: &mut App, tx: &mut Tx) -> bool {
    let hidden = crate::module_health::takes_window(s);
    let window = s.windows.get(tx.window_key());
    let covered = hidden || window.dialog.is_some() || window.menu.is_some();
    let field = tx.focused_path().filter(|_| tx.text_focused());
    let held = Shown::peek(&window.writing);
    let on_page = if covered {
        held.on_page.as_deref()
    } else {
        field
    };
    let changed = held.field.as_deref() != field || held.on_page.as_deref() != on_page;
    if changed {
        let next = Writing {
            field: field.map(str::to_owned),
            on_page: on_page.map(str::to_owned),
        };
        *s.windows.get_mut(tx.window_key()).writing = next;
    }
    give_back(s, hidden, tx) || changed
}

fn give_back(s: &mut App, hidden: bool, tx: &mut Tx) -> bool {
    let window = s.windows.id_of(tx.window_key());
    let Some(reopened) = &mut s.windows.get_mut(window).reopened else {
        return false;
    };
    if hidden {
        // The page has the keyboard for its buttons, which ends the request.
        reopened.asked = false;
        return false;
    }
    if tx.focused().is_none() {
        if let Some(field) = &reopened.field
            && !std::mem::replace(&mut reopened.asked, true)
        {
            tx.focus_when_shown(field.key.clone(), false);
        }
        return false;
    }
    let field = reopened.field.take();
    let field = field.filter(|field| tx.focus_within(&field.key));
    s.windows.get_mut(window).reopened = None;
    let Some((field, (anchor, focus))) =
        field.and_then(|field| field.selection.map(|selection| (field, selection)))
    else {
        return false;
    };
    let Some(edit) = message_field(s, window, &field.key) else {
        return false;
    };
    edit.set_selection(anchor, focus);
    true
}

/// The field keyed `key` of a message box on the page `window` shows. The
/// words of these fields outlast a restart, so a caret in them does as well.
fn message_field<'a>(s: &'a mut App, window: WindowId, key: &str) -> Option<&'a mut TextEdit> {
    if crate::chat::composer::field_keyed(s, window, key).is_some() {
        return crate::chat::composer::field_keyed(s, window, key);
    }
    crate::panes::room_posts::field_keyed(s, window, key)
}

/// What to ask for the field at `path` by after a restart. A message box has
/// a name of its own round its field. Of any other the field itself must have
/// one: a name further out is that of a pane, which would take the keyboard and
/// act on letters.
fn name_of(s: &mut App, window: WindowId, path: &str) -> Option<FieldLeft> {
    for key in path.rsplit('/') {
        if let Some(edit) = message_field(s, window, key) {
            return Some(FieldLeft {
                key: key.to_owned(),
                selection: Some((edit.anchor, edit.focus)),
            });
        }
    }
    let key = path.rsplit('/').next()?;
    // Rune numbers an element without a name, and a text area's own field is
    // the "scroll" of its frame.
    (!key.starts_with('#') && key != "scroll").then(|| FieldLeft {
        key: key.to_owned(),
        selection: None,
    })
}

/// Whether `ev` is a letter, or a key that acts on written words, typed into a
/// window that just opened in place of another and in which nothing has the
/// keyboard yet. The person means the box they were in, so it does nothing.
pub(crate) fn takes_no_letter(s: &mut App, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if s.windows.get(tx.window_key()).reopened.is_none() || crate::module_health::takes_window(s) {
        return false;
    }
    let window = s.windows.get_mut(tx.window_key());
    if tx.focused().is_some() || crate::ui::navigates(ev) {
        window.reopened = None;
        return false;
    }
    // Rune forgets with every key what waits for the keyboard.
    if let Some(field) = window
        .reopened
        .as_ref()
        .and_then(|held| held.field.as_ref())
    {
        tx.focus_when_shown(field.key.clone(), false);
    }
    !ev.mods.cmd
        && !ev.mods.logo
        && matches!(
            ev.key,
            Key::Text(_) | Key::Enter | Key::Backspace | Key::Delete
        )
}

/// The pointer went down in the window `tx` runs in: from now on the person
/// decides where its keyboard is.
pub(crate) fn pressed(s: &mut App, tx: &Tx) {
    s.pointer_leads(tx.window_key(), true);
    crate::module_health::recovery::restarted::heard(s);
    if let Some(window) = s.windows.live_mut(tx.window_key()) {
        window.reopened = None;
    }
}

/// Where each window's keyboard is as this copy closes to be opened again, by
/// the window's number.
pub(crate) fn left(s: &mut App) -> Vec<(u64, KeyboardLeft)> {
    let hidden = crate::module_health::takes_window(s);
    let windows: Vec<_> = (s.windows.numbered())
        .map(|(number, window)| {
            let active = *Shown::peek(&window.window_active);
            let writing = Shown::peek(&window.writing);
            let path = match Shown::peek(&window.dialog) {
                // Nobody typed in what asked for the restart, so the keyboard
                // goes back to where it was before.
                Some(Dialog::RestartAlfonso(_) | Dialog::Update(_)) => &writing.on_page,
                _ if hidden => &writing.on_page,
                // Its field is gone after the restart.
                Some(_) => &None,
                None => &writing.field,
            };
            // In a window behind another program's nobody was typing.
            (number, active, path.clone().filter(|_| active))
        })
        .collect();
    windows
        .into_iter()
        .map(|(number, active, path)| {
            let window = s.windows.numbered_id(number);
            let field = window.zip(path);
            let field = field.and_then(|(window, path)| name_of(s, window, &path));
            (number, KeyboardLeft { active, field })
        })
        .collect()
}
