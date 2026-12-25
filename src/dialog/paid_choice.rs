//! May Fonsos use this key by themselves?: the dialog about one key with a
//! price per use. Its rules and words are core's
//! ([`alfonso_core::panes::settings::routing_page::paid_choice`]); what an
//! answer sends is [`crate::source::routing_page::paid`]'s.
//!
//! It opens by itself right after a key was saved, and from the places that
//! keep the question ([`open`]). Closing it answers nothing. After a yes it
//! turns to a last page that offers a spending limit, since money can be
//! spent from then on.

use std::time::Instant;

use alfonso_core::gate::DWELL;
use alfonso_core::panes::settings::routing_page::paid_choice::{Face, words};
use rune::{El, Key, KeyEvent, Mods, Tx, col, row, text};

use super::{Dialog, Foot, Frame, Ground, Head, SURFACE};
use crate::source::routing_page::paid;
use crate::state::{App, InWindow, Which, WindowId};
use crate::ui::action::{self, Size, Weight};
use crate::ui::scale::{BODY, S8, S12, S16, TEXT};

pub(crate) mod scenes;
const WIDTH: f32 = 480.;
pub(crate) const NO: &str = "paid-choice-no";
pub(crate) const YES: &str = "paid-choice-yes";
/// The line under the buttons: where to change the answer later, or what
/// became of the last one. It keeps its place, so nothing moves.
pub(crate) const LINE: &str = "paid-choice-line";
pub(crate) const DONE: &str = "paid-choice-done";
pub(crate) const LIMIT: &str = "paid-choice-limit";

pub struct Opened {
    plan: String,
    /// Whether no task could run by itself when it opened, which its words
    /// say. A reply that comes later doesn't change what is being read.
    jobs_refused: bool,
    /// The page the window showed then; showing another closes the dialog.
    view: String,
    /// When it opened, if it did so by itself. A press that was already on
    /// its way to something else then does nothing.
    by_itself: Option<Instant>,
    /// The yes given here was saved: only the last page is left.
    allowed: bool,
    /// The buttons it had are gone, and the keyboard with them.
    keyboard_due: bool,
}

impl Opened {
    pub(crate) fn plan(&self) -> &str {
        &self.plan
    }

    /// Whether it shows its last page.
    pub(crate) fn answered(&self) -> bool {
        self.allowed
    }
}

/// Opens the dialog about `plan` for a press on Decide… in the window `tx`
/// runs in. Opening it changes nothing.
pub(crate) fn open(s: &mut App, plan: &str, tx: &mut Tx) {
    if tx.key_repeat() {
        return;
    }
    open_on(s, tx.window_key(), plan, None);
    tx.instant();
}

/// The same right after the key was saved, without a press.
pub(crate) fn open_by_itself(s: &mut App, window: WindowId, plan: &str) {
    let now = crate::gate::now(s);
    open_on(s, window, plan, Some(now));
}

fn open_on(s: &mut App, which: impl Which, plan: &str, by_itself: Option<Instant>) {
    let window = s.windows.id_of(which);
    let opened = Opened {
        plan: plan.to_owned(),
        jobs_refused: paid::question(s).jobs_refused(),
        view: s.view_of(window).id.clone(),
        by_itself,
        allowed: false,
        keyboard_due: false,
    };
    paid::opened(s);
    s.open_dialog(window, Dialog::PaidChoice(Box::new(opened)));
}

fn opened_mut(s: &mut App, window: WindowId) -> Option<&mut Opened> {
    match s.windows.find_mut(window)?.dialog.as_mut()? {
        Dialog::PaidChoice(opened) => Some(opened),
        _ => None,
    }
}

fn opened(s: &App, window: WindowId) -> Option<&Opened> {
    match s.windows.find(window)?.dialog.as_ref()? {
        Dialog::PaidChoice(opened) => Some(opened),
        _ => None,
    }
}

/// The yes given in the dialog over `window` was saved.
pub(crate) fn said_yes(s: &mut App, window: WindowId) {
    if let Some(opened) = opened_mut(s, window) {
        opened.allowed = true;
        opened.keyboard_due = true;
    }
}

/// Closes the dialog once its window shows another page, and moves the
/// keyboard to the dialog when the button it was on is gone.
pub(crate) fn poll(s: &mut App, tx: &mut Tx) {
    for window in s.windows.ids() {
        if opened(s, window).is_some_and(|opened| opened.view != s.view_of(window).id) {
            s.close_dialog(window);
        }
    }
    let here = s.windows.id_of(tx.window_key());
    if opened(s, here).is_some_and(|opened| opened.keyboard_due)
        && let Some(opened) = opened_mut(s, here)
    {
        opened.keyboard_due = false;
        crate::ui::focus(tx, SURFACE);
    }
}

/// Keys while the dialog itself has the keyboard. Tab goes to the left
/// button, past the x in the corner. Return is Done on the last page and
/// answers nothing before that: it may have been meant for what was there a
/// moment ago.
pub(super) fn key(s: &mut App, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if ev.mods != Mods::default() || tx.focused() != Some(SURFACE) {
        return false;
    }
    let window = s.windows.id_of(tx.window_key());
    if ev.key == Key::Tab {
        let left = match opened(s, window) {
            Some(opened) if opened.answered() => DONE,
            _ => NO,
        };
        crate::ui::focus(tx, left);
        return true;
    }
    if ev.key != Key::Enter {
        return false;
    }
    if !tx.key_repeat() && opened(s, window).is_some_and(Opened::answered) {
        super::close(s, tx);
    }
    true
}

pub(super) fn draw(s: &InWindow, opened: &Opened) -> Frame {
    let (title, body) = if opened.allowed {
        let who = who(s, &opened.plan);
        (words::allowed_about(&who), last_page(s))
    } else {
        let who = who(s, &opened.plan);
        (words::TITLE.to_owned(), question(s, opened, &who))
    };
    Frame {
        width: WIDTH,
        label: title.clone(),
        ground: Ground::Flat(s.palette.sheet),
        // No answer is preselected: the keyboard starts on the dialog.
        focus_surface: true,
        scroll: true,
        head: Head::new(s, title),
        body: col()
            .w_full()
            .min_w(0.)
            .padding(S16)
            .gap(S12)
            .children(body),
        foot: Foot::new([]),
    }
}

/// What the dialog calls what charges: the account's name when the plan
/// itself is named by an account's id, and the company that charges otherwise.
fn who(s: &InWindow, plan: &str) -> String {
    s.data
        .routing_page
        .draft()
        .page()
        .and_then(|page| crate::source::routing_page::names(s, page).account_plan(plan))
        .unwrap_or_else(|| words::company(plan))
}

fn question(s: &InWindow, opened: &Opened, who: &str) -> Vec<El> {
    let p = &s.palette;
    let face = paid::question(s).face(&opened.plan);
    let (ready, saving, line, ink) = match face {
        Face::Asks { ready, note: None } => (ready, None, words::LATER.to_owned(), p.ink_3),
        Face::Asks {
            ready,
            note: Some(note),
        } => (ready, None, words::note(note), p.page_warning),
        Face::Saves { on, check: true } => {
            (false, Some(on), words::check_open().to_owned(), p.ink_2)
        }
        Face::Saves { on, check: false } => (false, Some(on), words::LATER.to_owned(), p.ink_3),
        Face::Checks => (false, None, words::CHECKING.to_owned(), p.ink_2),
    };
    // Where to change the answer is part of the text. Anything else is news,
    // which a screen reader says when it comes.
    let role = if line == words::LATER {
        "note"
    } else {
        "status"
    };
    let answer = |key: &'static str, on: bool| {
        let label = if saving == Some(on) {
            alfonso_core::panes::settings::routing_page::words::SAVING
        } else {
            words::button(on)
        };
        let plan = opened.plan.clone();
        half(s, key, label, ready, move |s: &mut App, tx: &mut Tx| {
            pressed(s, &plan, on, key, tx)
        })
    };
    vec![
        paragraph(&words::charges_about(who), p.ink),
        paragraph(words::stakes(opened.jobs_refused), p.ink_2),
        pair([answer(NO, false), answer(YES, true)]),
        text(line.clone())
            .font(TEXT)
            .color(ink)
            .key(LINE)
            .role(role)
            .label(line)
            .w_full()
            .min_w(0.)
            .wrap(),
    ]
}

fn last_page(s: &InWindow) -> Vec<El> {
    vec![
        paragraph(words::LIMIT, s.palette.ink_2),
        pair([
            half(s, DONE, words::DONE, true, super::close),
            half(s, LIMIT, words::SET_LIMIT, true, set_limit),
        ]),
    ]
}

fn paragraph(words: &str, ink: rune::Color) -> El {
    text(words.to_owned())
        .font(BODY)
        .color(ink)
        .w_full()
        .min_w(0.)
        .wrap()
}

/// Two buttons that look the same and are as wide as each other.
fn pair(buttons: [El; 2]) -> El {
    row().w_full().min_w(0.).gap(S8).children(buttons)
}

fn half(
    s: &App,
    key: &'static str,
    label: &str,
    enabled: bool,
    press: impl Fn(&mut App, &mut Tx) + 'static,
) -> El {
    let button = action::button(&s.palette, label, Weight::Plain, Size::Form, enabled)
        .key(key)
        .w(0.)
        .min_w(0.)
        .grow(1.)
        // The keyboard stays on a button whose answer is being saved, for
        // the person's next try.
        .focusable(true);
    if enabled {
        button.press_on_return().on_press(press)
    } else {
        button
    }
}

fn pressed(s: &mut App, plan: &str, on: bool, control: &'static str, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    let now = crate::gate::now(s);
    let too_soon = |at: Instant| now.saturating_duration_since(at) < DWELL;
    if opened(s, window).is_none_or(|opened| opened.by_itself.is_some_and(too_soon)) {
        return;
    }
    paid::press(s, plan, on, control, tx);
    tx.instant();
}

/// Set a spending limit…: closes the dialog and shows Budgets.
fn set_limit(s: &mut App, tx: &mut Tx) {
    if tx.key_repeat() {
        return;
    }
    s.close_dialog(tx.window_key());
    crate::panes::settings::open_budgets(s, tx);
}
