//! The question before a window closes, or the whole app, when that would
//! lose or cut off something that nothing keeps ([`crate::unfinished`]). It
//! names each thing. Keep open, Escape and the close button leave everything
//! as it is.
//!
//! It isn't asked when the system ends the person's session, which must not
//! be held up, nor when the app closes itself: after the question before a
//! restart, or once nothing is unfinished after a restart of CortexKit.

use alfonso_core::app_update::{self as rules, Unfinished};
use rune::{Tx, col};

use super::restart::{button, paragraph};
use super::{Dialog, Foot, Frame, Ground, Head, one_holder};
use crate::shown::Shown;
use crate::state::{App, WindowId};
use crate::ui::action::Weight;
use crate::ui::scale::{S4, S16};

pub(crate) mod scenes;

pub(crate) const KEEP_OPEN: &str = "closing-keep-open";
pub(crate) const CLOSE_ANYWAY: &str = "closing-close-anyway";

/// What is about to close.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum What {
    /// One window, while others stay open.
    Window,
    /// The app, with its last window or by Quit.
    App,
}

pub struct Opened {
    what: What,
    /// The person quit the app rather than closing its last window.
    quits: bool,
    unfinished: Vec<Unfinished>,
}

/// The person closes window `window`. Whether the question stands over it now,
/// so that it must stay.
pub(crate) fn window(s: &mut App, window: WindowId, tx: &mut Tx) -> bool {
    let what = if s.windows.iter().count() > 1 {
        What::Window
    } else {
        What::App
    };
    ask(s, window, what, false, tx)
}

/// The person quits the app. The question comes over the window they used
/// last.
pub(crate) fn app(s: &mut App, tx: &mut Tx) -> bool {
    let window = s.last_used_window();
    ask(s, window, What::App, true, tx)
}

fn ask(s: &mut App, window: WindowId, what: What, quits: bool, tx: &mut Tx) -> bool {
    // A window that a script drives has nothing of the person's in it.
    if rune::quitting()
        || rune::session_ending()
        || crate::module_health::recovery::reopen::leaving(s)
        || s.windows.get(window).gate.looks_only()
    {
        return false;
    }
    let of = (what == What::Window).then_some(window);
    let mut unfinished = crate::unfinished::before_closing(s, of);
    if what == What::App {
        // The disk gets one more try, whatever it said before.
        unfinished.retain(|one| !matches!(one, Unfinished::Unsaved(_)));
        s.keep_chat_files();
        if crate::drafts::lost_by_closing(s) {
            crate::unfinished::unsaved(s, &mut unfinished);
            unfinished.sort();
        }
    }
    if unfinished.is_empty() {
        return false;
    }
    let opened = Opened {
        what,
        quits,
        unfinished,
    };
    let here = s.windows.id(tx.window_key()) == Some(window);
    let dialog = &mut s.windows.get_mut(window).dialog;
    if let Some(Dialog::CloseAlfonso(asked)) = Shown::peek(dialog) {
        // Asked already: a second press only brings its words up to date.
        if asked.what != opened.what || asked.unfinished != opened.unfinished || quits {
            **dialog = Some(Dialog::CloseAlfonso(Box::new(opened)));
        }
    } else {
        let focus = here.then(|| tx.focused().map(str::to_owned)).flatten();
        s.cover_with_reader(window, Dialog::CloseAlfonso(Box::new(opened)), focus);
    }
    if !here || quits {
        // Quit can reach the front window. It won't get another activation
        // until the person switches apps, so restart the half-second wait without
        // treating that window as inactive. A window we bring forward still
        // needs a real focus event before a press can count.
        if *s.windows.get(window).window_active {
            crate::gate::rest_again(s, window);
        } else {
            one_holder::raise(tx, s.windows.key(window));
            s.windows.get_mut(window).gate.unsettle();
        }
        s.wake_for_poll();
    }
    tx.instant();
    true
}

/// Close anyway. The second click of a double click doesn't answer.
fn close_anyway(s: &mut App, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    let Some(Dialog::CloseAlfonso(opened)) = s.windows.get(window).dialog.as_ref() else {
        return;
    };
    let (what, quits) = (opened.what, opened.quits);
    if tx.key_repeat() || crate::gate::strays(s, tx) {
        return;
    }
    s.close_dialog(window);
    // The other windows closed meanwhile: this one now takes the app along,
    // and with it more than the person was told.
    if what == What::Window && s.windows.iter().count() == 1 && ask(s, window, What::App, false, tx)
    {
        return;
    }
    if quits {
        tx.quit();
    } else {
        crate::placement::window_leaves(s, tx);
        tx.close_window();
    }
}

pub(super) fn draw(s: &App, opened: &Opened) -> Frame {
    let p = &s.palette;
    let app = opened.what == What::App;
    let title = if app {
        rules::CLOSE_ALFONSO
    } else {
        rules::CLOSE_WINDOW
    };
    let mut foot = Foot::new([]);
    foot.escape_action(rules::KEEP_OPEN);
    foot.actions = vec![
        button(
            s,
            KEEP_OPEN,
            rules::KEEP_OPEN,
            Weight::Plain,
            Some(super::close),
        ),
        button(
            s,
            CLOSE_ANYWAY,
            rules::CLOSE_ANYWAY,
            Weight::Danger,
            Some(close_anyway),
        ),
    ];
    let lines = rules::before_closing(app, &opened.unfinished);
    Frame {
        width: 400.,
        label: title.into(),
        ground: Ground::Flat(p.sheet),
        focus_surface: true,
        scroll: true,
        head: Head::new(s, title),
        body: (col().w_full().padding(S16).gap(S4))
            .children(lines.into_iter().map(|line| paragraph(line, p.ink_2))),
        foot,
    }
}
