//! The mark on Settings' bar while Subconscious says this installation has
//! no release stamp, so a change written straight into a settings file is
//! used without asking, and the explanation the mark opens. The mark shows
//! only while Subconscious's modules reply confirms it; before that reply,
//! or once a reply says otherwise, there is no mark. The explanation says
//! only what is known: it names no remedy, and it never says a stamped
//! installation keeps files sealed.
//!
//! Where the Settings protection page is listed (`super::approval_page`), the
//! mark leads there instead: that page says the same and has the remedy.

use alfonso_core::panes::settings::{self as rules, Page, words};
use rune::{Cursor, El, HasPopup, Tx, col, row};

use super::toolbar::styled;
use crate::dialog::{BODY_TAB, Dialog, Foot, Frame, Ground, Head, Weight, foot_action};
use crate::icons;
use crate::state::{App, InWindow, WindowId};
use crate::ui::icon;
use crate::ui::scale::{
    BODY, CONTROL_REGULAR, META, RADIUS_CONTROL, S8, S16, S24, SETTINGS_DIALOG_WIDTH, TEXT,
};

/// The explanation's Done button.
pub(crate) const DONE: &str = "settings-protection-done";

/// Whether Subconscious's last modules reply says the installation has no
/// release stamp. Not yet read, or unreadable, is not confirmed.
pub(crate) fn unstamped(s: &App) -> bool {
    rules::module_list(&s.data.settings).is_ok_and(|list| !list.stamped)
}

/// Whether window `window`'s bar has the mark. The Settings protection page
/// says what the mark says, and the mark would lead only to that page, so
/// there the bar has none.
pub(super) fn marked(s: &App, window: WindowId) -> bool {
    unstamped(s) && !(super::approval_page::listed(s) && super::approval_page::shown(s, window))
}

/// The mark's key in pane `pane`, where the keyboard goes back to when its
/// explanation closes.
pub(super) fn key(pane: u64) -> String {
    format!("settings-protection-{pane}")
}

/// The mark at the bar's end: an open lock, and while the pane has room,
/// what it means in a few words. None unless confirmed.
pub(super) fn indicator(s: &InWindow, pane: u64, folded: bool) -> Option<El> {
    if !marked(s, s.id()) {
        return None;
    }
    let p = &s.palette;
    let leads = super::approval_page::listed(s);
    let face = row()
        .role("button")
        .label(words::FILE_CHANGES_APPLY)
        .focusable(true)
        .cursor(Cursor::Pointer)
        .h(CONTROL_REGULAR)
        .min_w(0.)
        .shrink()
        // No room before the lock or after the words.
        .gap(S8)
        .center_y()
        .radius(RADIUS_CONTROL)
        .hover_fill(p.sheet_2)
        .child(icon(&icons::LOCK_OPEN, 15., p.ask_ink).a11y_hidden())
        .children((!folded).then(|| {
            styled(words::FILE_CHANGES_APPLY, META, p.ask_ink)
                .min_w(0.)
                .shrink()
                .truncate()
                .a11y_hidden()
        }));
    let face = if leads {
        face
    } else {
        face.has_popup(HasPopup::Dialog)
    };
    Some(super::fields::activate(face, key(pane), move |s, tx| {
        if super::approval_page::listed(s) {
            super::go(s, pane, Page::Approval, tx);
        } else {
            open(s, pane, tx);
        }
    }))
}

/// Opens the explanation over the window, while the installation is
/// confirmed unstamped and nothing else is open over it. It changes and
/// sends nothing.
fn open(s: &mut App, pane: u64, tx: &mut Tx) {
    let window = tx.window_key();
    if s.windows.get(window).dialog.is_some() || !unstamped(s) {
        return;
    }
    s.open_dialog(window, Dialog::SettingsProtection(key(pane)));
    crate::ui::focus(tx, crate::dialog::SURFACE);
    tx.instant();
}

/// The explanation, from Subconscious's reply as it is now: once the reply
/// no longer confirms the installation is unstamped, it says only that this
/// isn't known.
pub(crate) fn draw(s: &InWindow) -> Frame {
    let p = &s.palette;
    let confirmed = unstamped(s);
    let title = if confirmed {
        words::FILE_CHANGES_TITLE
    } else {
        words::FILE_CHANGES_HEAD
    };
    let mut head = Head::new(s, title);
    head.fill = Some(p.raised);
    let body = col()
        .key("settings-protection-body")
        .w_full()
        .min_w(0.)
        .px(S24)
        .py(S16)
        .gap(S8);
    let body = if confirmed {
        body.child(
            styled(words::FILE_CHANGES_ABOUT, BODY, p.ink)
                .min_w(0.)
                .wrap(),
        )
        .child(
            styled(words::FILE_CHANGES_REVIEW, TEXT, p.ink_2)
                .min_w(0.)
                .wrap(),
        )
    } else {
        body.child(
            styled(words::FILE_CHANGES_UNKNOWN, BODY, p.ink)
                .min_w(0.)
                .wrap(),
        )
    };
    let mut foot = Foot::new([]);
    foot.fill = Some(p.raised);
    foot.actions.push(
        foot_action(s, DONE, words::DONE, Weight::Primary).bind(|control| {
            crate::ui::pressable(
                control
                    .focusable(true)
                    .cursor(Cursor::Pointer)
                    .tab_index(BODY_TAB),
                crate::dialog::close_pressed,
            )
        }),
    );
    Frame {
        width: SETTINGS_DIALOG_WIDTH,
        label: title.to_owned(),
        ground: Ground::Flat(p.paper),
        focus_surface: true,
        scroll: true,
        head,
        body,
        foot,
    }
}
