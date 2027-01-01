//! The setup program's one window: the same build as the regular app, packed
//! under its own name with CortexKit's `ck`
//! ([`alfonso_core::instance::is_setup_program`]). It shows the welcome and
//! the setup that opens from it, and where CortexKit is set up already, a
//! page that opens Alfonso or installs it. It never shows the regular app's
//! frame, whatever the computer's state.

use alfonso_core::panes::setup::open_app::{self, Page};
use alfonso_core::panes::setup::{Act, CLOSE};
use alfonso_core::panes::welcome as words;
use alfonso_core::setup::inputs::Entry;
use alfonso_core::setup::open_app::Next;
use alfonso_core::setup::program as rules;
use rune::{Cx, El, Key, KeyEvent, Mods, Tx};

use crate::module_health::welcome;
use crate::shown::Shown;
use crate::state::{App, InWindow, WindowId};
use crate::ui::action::{self, Size, Weight};
use crate::ui::pressable;

#[cfg(test)]
tests_in! { dialogs: mod tests; }

/// The page on a computer that already has CortexKit.
pub(crate) const ALREADY: &str = "setup-program-already";
const CLOSE_BUTTON: &str = "setup-program-close";
const MAIN_BUTTON: &str = "setup-program-main";

/// The whole window in the setup program, always; none in the regular app.
pub(crate) fn window(s: &InWindow, cx: &mut Cx<App>, layer: &mut Vec<El>) -> Option<El> {
    if !s.run().is_setup() {
        return None;
    }
    Some(welcome::window(s, cx, layer).unwrap_or_else(|| welcome::stand_alone(s, already(s))))
}

/// What the page's main button does: open the Alfonso installed here, or add
/// it when CortexKit was set up without it. None when opening it failed in a
/// way no button here helps.
fn main(s: &App) -> Option<(&'static str, Act)> {
    if *s.data.app_installed {
        s.data.open_installed.main()
    } else {
        Some((rules::INSTALL_ALFONSO, Act::Start(Entry::Alfonso)))
    }
}

fn opening(s: &App) -> bool {
    *s.data.open_installed == Page::Opening
}

pub(super) fn can_resume(s: &App, which: WindowId) -> bool {
    s.run().is_setup()
        && s.windows.get(which).dialog.is_none()
        && crate::module_health::page(s).is_none()
        && *Shown::peek(&s.data.open_installed) == Page::Ready
}

/// File checks tell us what is installed without waiting for account status.
fn already(s: &InWindow) -> El {
    let p = &s.palette;
    let opening = opening(s);
    let main = main(s);
    let mut trouble = None;
    let (title, reason) = match &*s.data.open_installed {
        _ if !*s.data.app_installed => (rules::ALREADY, rules::NO_ALFONSO),
        // The `ck` that opens Alfonso is gone, so this is no computer with
        // CortexKit set up after all, and the page doesn't call it one.
        Page::NotOpened {
            sentence,
            next: Next::SetUpCortexKit,
        } => (words::TITLE, sentence.as_str()),
        page => {
            trouble = page.sentence().map(|line| welcome::trouble(s, line));
            (rules::ALREADY, rules::REVIEW_SETUP)
        }
    };
    let close =
        action::pointer_focus(p, CLOSE, Weight::Plain, Size::Form, None, true).key(CLOSE_BUTTON);
    let mut buttons = vec![pressable(close, |_, tx| tx.quit())];
    let mut hints: Vec<(&'static [&'static str], &'static str)> = Vec::new();
    if let Some((label, _)) = main {
        let control = action::pointer_focus(p, label, Weight::Primary, Size::Form, None, !opening)
            .key(MAIN_BUTTON);
        if opening {
            buttons.push(control);
        } else {
            buttons.push(pressable(control, press));
            hints.push((&["Return"], label));
        }
    }
    hints.push((&["Esc"], CLOSE));
    welcome::page(
        s,
        welcome::Page {
            key: ALREADY,
            title,
            reason: welcome::reason(s, reason),
            trouble,
            buttons,
            note: None,
            first: Some(MAIN_BUTTON),
            hints,
        },
    )
}

/// The main button, by its press or by Return anywhere on the page.
fn press(s: &mut App, tx: &mut Tx) {
    let which = s.windows.id_of(tx.window_key());
    if s.windows.get(which).dialog.is_some() || welcome::shows(s).is_some() {
        return;
    }
    crate::source::setup::enrollment::resume::cancel(s);
    match main(s) {
        Some((label, Act::OpenApp)) if !opening(s) => {
            if tx.key_repeat() || !s.allows(MAIN_BUTTON, &open_app::installed_operation(label), tx)
            {
                return;
            }
            let mode = s.run();
            if s.setup_run
                .start_open(&mut s.data, s.live.as_ref(), mode, which)
            {
                welcome::hold_keyboard(tx, ALREADY);
            }
        }
        Some((_, Act::Start(entry))) => {
            super::start_full(s, entry, MAIN_BUTTON, tx);
            // What the last try to open Alfonso came to is no longer so once
            // a setup has run.
            if s.windows.get(which).dialog.is_some()
                && *Shown::peek(&s.data.open_installed) != Page::Ready
            {
                *s.data.open_installed = Page::Ready;
            }
        }
        _ => {}
    }
}

/// The setup program's keys outside its setup: Return and Escape press the
/// buttons of the page shown, as the hints under them say. The regular app's
/// own keys do nothing here.
pub(crate) fn key(s: &mut App, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if s.windows.get(tx.window_key()).dialog.is_some() {
        return false;
    }
    if welcome::shows(s).is_some() {
        return welcome::key(s, ev, tx);
    }
    if ev.mods != Mods::default() || !matches!(ev.key, Key::Enter | Key::Escape) {
        return false;
    }
    if !tx.key_repeat() {
        if ev.key == Key::Escape {
            tx.quit();
        } else {
            press(s, tx);
        }
    }
    true
}
