//! The line under Browser and Computer Use's Fonso browser setting that
//! says whether Google Chrome is ready on this computer, and the Check
//! again link under it. What the line says is core's
//! ([`alfonso_core::panes::settings::browser`]); the read itself is
//! [`crate::source::settings_browser`]'s.
//!
//! Each window keeps its own visit ([`Browser`]): it begins when the window
//! comes to the module's page, which reads once, and ends when the window
//! leaves, taking the answer with it. After that only Check again reads,
//! one read per press, and never while a read is out. Check again only
//! reads, so it needs no approval through the input gate.

use alfonso_core::panes::settings::Page;
use alfonso_core::panes::settings::browser::{self as rules, Answer, Mode, Tone};
use rune::{Cursor, El, Key, Mods, Tx, col, row};
use serde_json::Value;

use super::{fields, line, settings_pane, views, views_mut};
use crate::palette::Palette;
use crate::shown::Shown;
use crate::source::settings_browser::{self as reads, Call};
use crate::state::{App, WindowId};
use crate::ui::scale::{LABEL, S4, S8};
use crate::ui::{REGULAR, icon};

/// The size of the mark before the words, as Settings' other notes draw it.
const GLYPH: f32 = 14.;
/// The longest the words run, as the setting's description above them.
const WORDS_MAX: f32 = 440.;
/// The words' size, as the setting's description above them.
const WORDS_SIZE: f32 = 12.;

/// What one window keeps of the line.
#[derive(Default)]
pub(crate) struct Browser {
    /// The visit while the window shows the module's page.
    visit: Option<Visit>,
}

/// One visit: from the window coming to the page until it leaves.
struct Visit {
    id: u64,
    /// The read out, if any, by its request number.
    waiting: Option<u64>,
    /// The last read's answer. A failure replaces an earlier answer, so the
    /// line never shows an old answer as if it were current.
    answer: Option<Answer>,
}

/// The window leaves the page: an answer still out then finds no visit.
pub(super) fn leave(own: &mut Browser) {
    own.visit = None;
}

/// Whether window `window` shows Browser and Computer Use's page.
fn shown(s: &App, window: WindowId) -> bool {
    settings_pane(s, window).is_some()
        && matches!(&views(s, window).page, Page::Module(id) if id == rules::MODULE)
}

/// The line's part of each frame's poll: ends the visit of a window that
/// left the page, begins one for a window that came to it, and hands each
/// window the answer to the read it waits for. Nothing here reads on a
/// timer.
pub(crate) fn poll(s: &mut App) -> bool {
    let mut changed = false;
    for window in s.windows.ids() {
        let held = views(s, window).browser.visit.is_some();
        match (shown(s, window), held) {
            (false, true) => {
                leave(&mut views_mut(s, window).browser);
                changed = true;
            }
            (true, false) => {
                start(s, window);
                changed = true;
            }
            _ => {}
        }
    }
    for answer in Shown::quiet(&mut s.data.settings_browser).take() {
        changed |= land(s, answer);
    }
    changed
}

/// A visit begins with one read, when the window may send it. A window
/// that only looks keeps a visit with no answer, and so shows no line.
fn start(s: &mut App, window: WindowId) {
    let send = reads::can_send(s, window);
    let inbox = Shown::quiet(&mut s.data.settings_browser);
    let id = inbox.next();
    let request = send.then(|| inbox.next());
    views_mut(s, window).browser.visit = Some(Visit {
        id,
        waiting: request,
        answer: None,
    });
    if let Some(request) = request {
        reads::send(
            s,
            Call {
                window,
                visit: id,
                request,
            },
        );
    }
}

/// Hands window `answer.call.window` the answer to the read it waits for.
/// Any other answer is dropped.
fn land(s: &mut App, answer: reads::Answer) -> bool {
    let Call {
        window,
        visit,
        request,
    } = answer.call;
    if !s.windows.has(window) {
        return false;
    }
    let waits = views(s, window)
        .browser
        .visit
        .as_ref()
        .is_some_and(|held| held.id == visit && held.waiting == Some(request));
    if !waits {
        return false;
    }
    let found = match answer.reply {
        Ok(detection) => Answer::Found(detection.status),
        Err(_) => Answer::Failed,
    };
    if let Some(held) = views_mut(s, window).browser.visit.as_mut() {
        held.waiting = None;
        held.answer = Some(found);
    }
    true
}

/// Check again: one read, while none is out. The line keeps what it says
/// until the answer comes.
fn check_again(s: &mut App, tx: &mut Tx) {
    let Some(window) = s.windows.id(tx.window_key()) else {
        return;
    };
    if !shown(s, window) || !reads::can_send(s, window) {
        return;
    }
    let Some(id) = views(s, window)
        .browser
        .visit
        .as_ref()
        .filter(|visit| visit.waiting.is_none())
        .map(|visit| visit.id)
    else {
        return;
    };
    let request = Shown::quiet(&mut s.data.settings_browser).next();
    if let Some(visit) = views_mut(s, window).browser.visit.as_mut() {
        visit.waiting = Some(request);
    }
    reads::send(
        s,
        Call {
            window,
            visit: id,
            request,
        },
    );
}

/// The key of the line under the setting.
pub(super) fn line_key(pane: u64) -> String {
    format!("settings-browser-status-{pane}")
}

/// The key of Check again.
pub(super) fn check_key(pane: u64) -> String {
    format!("settings-browser-check-{pane}")
}

/// The line under the Fonso browser setting whose row shows `value`, as
/// window `window` holds the read: None while there is nothing to say.
/// The line stays in the row's text column; the picker's column beside
/// the setting is left as it is.
pub(super) fn status(s: &App, window: WindowId, pane: u64, value: Option<&Value>) -> Option<El> {
    let visit = views(s, window).browser.visit.as_ref()?;
    let said = rules::line(Mode::of(value), visit.answer)?;
    let p = &s.palette;
    let reading = visit.waiting.is_some();
    let mark = row()
        .pt(1.)
        .child(icon(glyph(said.tone), GLYPH, ink(said.tone, p)).a11y_hidden());
    let sentence = line(said.words, WORDS_SIZE, REGULAR, p.ink_2)
        .key(line_key(pane))
        .role("status")
        .label(said.words)
        .min_w(0.)
        .wrap();
    // Check again stands on its own line under the words, starting where
    // they start.
    let words = col()
        .min_w(0.)
        .shrink()
        .gap(S4)
        .child(sentence)
        // In a row of its own, so the link takes only its words' width.
        .children(
            said.check_again
                .then(|| row().min_w(0.).child(link(pane, reading, p))),
        );
    Some(
        row().w_full().min_w(0.).child(
            row()
                .min_w(0.)
                .max_w(WORDS_MAX + GLYPH + S8)
                .shrink()
                .gap(S8)
                .items_start()
                .child(mark)
                .child(words),
        ),
    )
}

fn glyph(tone: Tone) -> &'static rune::Icon {
    match tone {
        Tone::Success => &crate::icons::CIRCLE_CHECK,
        Tone::Warning | Tone::Danger => &crate::icons::CIRCLE_ALERT,
        Tone::Info => &crate::icons::INFO,
    }
}

fn ink(tone: Tone, p: &Palette) -> rune::Color {
    match tone {
        Tone::Success => p.ok,
        Tone::Warning => p.warn,
        Tone::Info => p.info,
        Tone::Danger => p.danger,
    }
}

/// Check again, in the style of Settings' other links. It is a control
/// the keyboard reaches with Tab and presses with Return or Space. While
/// a read is out it says Checking… and takes no press, so each press sends
/// one read. A window that only looks never sends one ([`check_again`]).
fn link(pane: u64, reading: bool, p: &Palette) -> El {
    let words = if reading {
        rules::CHECKING
    } else {
        rules::CHECK_AGAIN
    };
    let face = super::toolbar::styled(words, LABEL, if reading { p.ink_3 } else { p.link_ink })
        .role("button")
        .label(words);
    if reading {
        return face.key(check_key(pane)).disabled(true);
    }
    fields::activate_with(
        face.focusable(true)
            .focus_on_press()
            .cursor(Cursor::Pointer),
        check_key(pane),
        check_again,
        |s, event, tx| {
            let space = matches!(&event.key, Key::Text(text) if text == " ");
            if !space || event.mods != Mods::default() {
                return false;
            }
            if !tx.key_repeat() {
                check_again(s, tx);
            }
            true
        },
    )
}

/// Puts the scene's window on a visit holding `answer`, with a read out
/// when `reading`, as a scene draws it without asking the module.
pub(super) fn scene_visit(s: &mut App, answer: Option<Answer>, reading: bool) {
    s.windows.scene_mut().panes.settings.browser.visit = Some(Visit {
        id: 0,
        waiting: reading.then_some(0),
        answer,
    });
}
