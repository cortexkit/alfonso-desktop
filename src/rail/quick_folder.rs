//! The folders of a paired computer, looked through to pick the one a quick
//! session without a project works in. It is the app's shared folder browser
//! (`dialog/folder_browser.rs`) in a dialog over the form.
//!
//! Browsing and choosing write nothing. Each read goes over the link the
//! browser opened on, and only while the form that opened it still shows,
//! stands on that computer and has No project chosen. "Choose this folder"
//! gives the form the open folder's path byte for byte as that computer gave
//! it.

use alfonso_core::panes::details_dialog::folder_browser::Browser;
use alfonso_core::panes::details_dialog::remote_actions::Offer;
use alfonso_core::panes::quick_sessions::{OpenDraftId, OwnerKey};
use alfonso_core::wire::Op;
use rune::{KeyEvent, Tx};

use super::quick_form::{ANY_FOLDER, OWN_FOLDER, words_key};
use crate::dialog::folder_browser::sheet::{self, Buttons, Sheet};
use crate::dialog::folder_browser::{self as shared, Host, Move, Seen};
use crate::dialog::{Dialog, Frame};
use crate::source::agent_dialogs::details::Browsed;
use crate::source::projects::paired::{self as source, Destination};
use crate::source::quick_sessions::area::{Showing, showing};
use crate::source::quick_sessions::forms::{self, AnyFolder};
use crate::state::{App, InWindow, WindowId};

/// What the folder is for, under the dialog's title.
pub(crate) const PURPOSE: &str = "New quick session";
const CANCEL: &str = "quick-folder-cancel";
pub(crate) const CHOOSE: &str = "quick-folder-choose";
const AGAIN: &str = "quick-folder-again";

/// A folder browser open over a form.
pub struct Opened {
    /// Tells this browser from every other, so an answer finds its own.
    number: u64,
    form: OpenDraftId,
    owner: OwnerKey,
    fingerprint: String,
    to: Destination,
    computer: String,
    browser: Browser,
}

enum InForm {}

impl Host for InForm {
    const KEY: &'static str = "quick-folder";

    fn seen(s: &App, which: WindowId) -> Option<Seen<'_>> {
        Some(Seen {
            browser: &opened(s, which)?.browser,
            lead: None,
            roots: &[],
        })
    }

    fn current(s: &App, which: WindowId) -> bool {
        opened(s, which).is_some_and(|opened| stands(s, which, opened))
    }

    fn act(s: &mut App, which: WindowId, step: Move<'_>) -> bool {
        opened_mut(s, which).is_some_and(|opened| sheet::take(&mut opened.browser, step))
    }
}

fn opened(s: &App, which: WindowId) -> Option<&Opened> {
    match &*s.windows.get(which).dialog {
        Some(Dialog::QuickFolder(opened)) => Some(opened),
        _ => None,
    }
}

fn opened_mut(s: &mut App, which: WindowId) -> Option<&mut Opened> {
    match &mut *s.windows.get_mut(which).dialog {
        Some(Dialog::QuickFolder(opened)) => Some(opened),
        _ => None,
    }
}

/// The browser open in the window `which`, for a picture to answer its
/// reads.
pub(super) fn browser_mut(s: &mut App, which: WindowId) -> Option<&mut Browser> {
    opened_mut(s, which).map(|opened| &mut opened.browser)
}

/// Whether the form that opened the browser still waits for a folder of the
/// same computer, over the link and offers the browser opened on.
fn stands(s: &App, which: WindowId, opened: &Opened) -> bool {
    !opened.browser.lost()
        && showing(s, which) == Some(Showing::Form(opened.form))
        && !forms::sending(s, opened.form)
        && forms::form(s, opened.form)
            .is_some_and(|form| form.picks().owner.as_ref() == Some(&opened.owner))
        && forms::any_folder(s, opened.form) == Some(AnyFolder::On(opened.fingerprint.clone()))
        && s.data
            .computer_bindings
            .get(&opened.fingerprint)
            .is_some_and(|binding| {
                binding.number == opened.to.binding.number
                    && opened.to.catalog.offer(binding, Op::CoreFolderBrowse) == Offer::Shared
            })
}

/// Opens the folders of the paired computer with `fingerprint`, which form
/// `id` is on, at that computer's home folder and drives.
pub(super) fn open(s: &mut App, id: OpenDraftId, fingerprint: String, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    let Some(owner) = forms::form(s, id).and_then(|form| form.picks().owner.clone()) else {
        return;
    };
    let Some(to) = source::destination(s, &fingerprint) else {
        return;
    };
    let opened = Opened {
        number: forms::next_browser(s),
        form: id,
        computer: forms::computer_label(s, &owner),
        owner,
        fingerprint,
        to,
        browser: Browser::default(),
    };
    s.open_dialog(window, Dialog::QuickFolder(Box::new(opened)));
    crate::ui::focus_when_shown(tx, crate::dialog::SURFACE);
    tx.instant();
    s.wake_for_poll();
}

/// Takes the answers that came, sends each open browser's next read, and
/// closes a browser whose form no longer waits for a folder from it. Whether
/// any changed.
pub(crate) fn poll(s: &mut App, tx: &mut Tx) -> bool {
    let mut changed = false;
    for (number, request, answer) in forms::take_browsed(s) {
        changed |= browsed(s, number, request, answer, tx);
    }
    for which in s.windows.ids() {
        let Some(held) = opened(s, which) else {
            continue;
        };
        if !stands(s, which, held) {
            let form = held.form;
            s.close_dialog(which);
            if s.windows.id(tx.window_key()) == Some(which) {
                crate::ui::focus_when_shown(tx, words_key(form));
            }
            changed = true;
            continue;
        }
        let (number, to) = (held.number, held.to.clone());
        if let Some((request, read)) = opened_mut(s, which).and_then(|held| held.browser.start()) {
            source::read_folders(s, &read, &to, move |data, answer| {
                forms::browsed(data, number, request, answer);
            });
            changed = true;
        }
    }
    changed
}

/// Hands `answer` to the browser numbered `number`, if it is still open and
/// waits for the read numbered `request`.
fn browsed(s: &mut App, number: u64, request: u64, answer: Browsed, tx: &mut Tx) -> bool {
    let is =
        |dialog: &Dialog| matches!(dialog, Dialog::QuickFolder(opened) if opened.number == number);
    let Some(which) = s.window_holding_dialog(is) else {
        return false;
    };
    // Another dialog can stand over the browser, which then keeps the
    // keyboard.
    let on_top = opened(s, which).is_some();
    if !matches!(s.dialog_in(which, is), Some(Dialog::QuickFolder(held)) if stands(s, which, held))
    {
        return false;
    }
    let Some(Dialog::QuickFolder(opened)) = s.dialog_in_mut(which, is) else {
        return false;
    };
    let moved = match answer {
        Browsed::Places(result) => {
            opened.browser.finish_places(request, result);
            false
        }
        Browsed::Page(result) => opened.browser.finish_page(request, result) == Some(true),
    };
    if moved && on_top && s.windows.id(tx.window_key()) == Some(which) {
        shared::show_highlight::<InForm>(s, which, tx);
    }
    true
}

/// The browser's keys, ahead of whatever holds the keyboard in it.
pub(crate) fn key(s: &mut App, ev: &KeyEvent, tx: &mut Tx) -> bool {
    shared::key::<InForm>(s, ev, tx)
}

/// Choose this folder: the open folder, once the computer listed all of it,
/// goes to the form.
fn choose(s: &mut App, tx: &mut Tx) {
    let which = s.windows.id_of(tx.window_key());
    let Some(held) = opened(s, which).filter(|held| stands(s, which, held)) else {
        return;
    };
    let Some(path) = held.browser.complete().map(|listed| listed.path.clone()) else {
        return;
    };
    let form = held.form;
    s.close_dialog(which);
    forms::pick_any_folder(s, form, path);
    crate::ui::focus_when_shown(tx, OWN_FOLDER);
    tx.instant();
}

/// Try again under a read that failed: the same folder is read once more.
fn retry(s: &mut App, tx: &mut Tx) {
    let which = s.windows.id_of(tx.window_key());
    if InForm::current(s, which) && opened_mut(s, which).is_some_and(|held| held.browser.retry()) {
        s.wake_for_poll();
        tx.instant();
    }
}

/// Where the keyboard goes once the browser closes with nothing chosen.
pub(crate) fn return_focus() -> String {
    ANY_FOLDER.to_owned()
}

pub(crate) fn draw(s: &InWindow, opened: &Opened) -> Frame {
    let sheet = Sheet {
        browser: &opened.browser,
        computer: &opened.computer,
        purpose: PURPOSE.to_owned(),
        current: stands(s, s.id(), opened),
        refusal: None,
    };
    let buttons = Buttons {
        cancel: (CANCEL, crate::dialog::close_pressed),
        choose: (CHOOSE, choose),
        again: (AGAIN, retry),
    };
    sheet::frame::<InForm>(s, sheet, buttons)
}
