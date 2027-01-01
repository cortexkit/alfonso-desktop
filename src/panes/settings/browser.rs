//! The line under Browser and Computer Use's Fonso browser setting that
//! says whether Google Chrome is ready on this computer, and the Check
//! again link under it. What the line says is core's
//! ([`alfonso_core::panes::settings::browser`]); the read itself is
//! [`crate::source::settings_browser`]'s.
//!
//! Each window keeps its last check for when it returns to the page. Only
//! the first visit without a result checks automatically; a request still
//! out when the window leaves can't update a later visit. Check again only
//! reads, so it needs no approval through the input gate.

use alfonso_core::panes::settings::Page;
use alfonso_core::panes::settings::browser::{self as rules, Answer, Mode, Tone};
use chrono::Datelike;
use rune::{Cursor, El, Key, Mods, Tx, WakeKey, col, row};
use serde_json::Value;

use super::{fields, line, settings_pane, views, views_mut};
use crate::palette::Palette;
use crate::shown::Shown;
use crate::source::settings_browser::{self as reads, Call};
use crate::state::{App, WindowId};
use crate::ui::action::{Waiting, dim_waiting};
use crate::ui::scale::{LABEL, S4, S8};
use crate::ui::{REGULAR, icon};

/// The size of the mark before the words, as Settings' other notes draw it.
const GLYPH: f32 = 14.;
/// The words' size, as the setting's description above them.
const WORDS_SIZE: f32 = 12.;
const CHECK_WAKE: WakeKey = WakeKey::new(0x4252_4f57_5345_5243);
pub(super) const CHECK_FAILED: &str = "Couldn’t check just now. Try again in a moment.";

/// What one window keeps of the line.
#[derive(Default)]
pub(crate) struct Browser {
    /// The visit while the window shows the module's page.
    visit: Option<Visit>,
    checked: Option<Checked>,
    failed: bool,
}

/// One visit: from the window coming to the page until it leaves.
struct Visit {
    id: u64,
    /// The read out, if any, by its request number.
    waiting: Option<u64>,
    feedback: Waiting,
}

#[derive(Clone, Copy)]
struct Checked {
    answer: Answer,
    at: i64,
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
/// window the answer to the read it waits for. A timed wake only changes
/// the button's feedback; it never starts a read.
pub(crate) fn poll(s: &mut App, tx: &mut Tx) -> bool {
    let mut changed = false;
    let down = s.data.module_names.runs(rules::MODULE) == Some(false);
    for window in s.windows.ids() {
        if down {
            let own = &views(s, window).browser;
            if own.visit.is_some() || own.checked.is_some() || own.failed {
                views_mut(s, window).browser = Browser::default();
                changed = true;
            }
            continue;
        }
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
    let now = crate::gate::now(s);
    let window = s.windows.id_of(tx.window_key());
    let mut feedback = Waiting::Ready;
    if let Some(visit) = &views(s, window).browser.visit {
        feedback = visit.feedback.advance(now);
        if feedback != visit.feedback {
            views_mut(s, window)
                .browser
                .visit
                .as_mut()
                .unwrap()
                .feedback = feedback;
            changed = true;
        }
    }
    feedback.wake(now, CHECK_WAKE, tx);
    changed
}

/// A visit only reads on entry if the window has never seen an outcome.
fn start(s: &mut App, window: WindowId) {
    let own = &views(s, window).browser;
    let send = own.checked.is_none() && !own.failed && reads::can_send(s, window);
    let inbox = Shown::quiet(&mut s.data.settings_browser);
    let id = inbox.next();
    let request = send.then(|| inbox.next());
    views_mut(s, window).browser.visit = Some(Visit {
        id,
        waiting: request,
        feedback: Waiting::Ready,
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
    let checked = answer.reply.ok().map(|detection| Checked {
        answer: Answer::Found(detection.status),
        at: s.app_clock_ms(),
    });
    let now = crate::gate::now(s);
    let own = &mut views_mut(s, window).browser;
    let failed = checked.is_none();
    let unchanged = match checked {
        Some(checked) => !own.failed && own.checked.is_some_and(|was| was.answer == checked.answer),
        None => own.failed,
    };
    own.failed = failed;
    if let Some(checked) = checked {
        own.checked = Some(checked);
    }
    if let Some(held) = &mut own.visit {
        held.waiting = None;
        let still_checks = failed
            || checked.is_some_and(|checked| {
                rules::line(Some(Mode::Automatic), Some(checked.answer))
                    .is_some_and(|line| line.check_again)
            });
        held.feedback = held.feedback.answered(now, unchanged, still_checks);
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
        .filter(|visit| visit.waiting.is_none() && !visit.feedback.busy())
        .map(|visit| visit.id)
    else {
        return;
    };
    let request = Shown::quiet(&mut s.data.settings_browser).next();
    let now = crate::gate::now(s);
    let feedback = Waiting::start(now);
    if let Some(visit) = views_mut(s, window).browser.visit.as_mut() {
        visit.waiting = Some(request);
        visit.feedback = feedback;
    }
    feedback.wake(now, CHECK_WAKE, tx);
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

pub(super) fn checked_key(pane: u64) -> String {
    format!("settings-browser-checked-{pane}")
}

/// The line under the Fonso browser setting whose row shows `value`, as
/// window `window` holds the read: None while there is nothing to say.
/// The line stands under the setting and its picker, and runs as wide as
/// the row.
pub(super) fn status(s: &App, window: WindowId, pane: u64, value: Option<&Value>) -> Option<El> {
    let own = &views(s, window).browser;
    let picked = rules::line(Mode::of(value), own.checked.map(|checked| checked.answer));
    let said =
        picked.or_else(|| rules::line(Mode::of(value), own.failed.then_some(Answer::Failed)))?;
    let p = &s.palette;
    let feedback = own
        .visit
        .as_ref()
        .map_or(Waiting::Ready, |visit| visit.feedback);
    let mark = row()
        .pt(1.)
        .child(icon(glyph(said.tone), GLYPH, ink(said.tone, p)).a11y_hidden());
    let sentence = line(said.words, WORDS_SIZE, REGULAR, p.ink_2)
        .key(line_key(pane))
        .role("status")
        .label(said.words)
        .min_w(0.)
        .wrap();
    let stamp = picked
        .and(own.checked)
        .and_then(|checked| checked_at(s, checked.at));
    let sentence = row()
        .min_w(0.)
        .flex_wrap()
        .gap(S4)
        .child(sentence)
        .children(
            stamp.map(|stamp| line(stamp, WORDS_SIZE, REGULAR, p.ink_3).key(checked_key(pane))),
        );
    // Check again stands on its own line under the words, starting where
    // they start.
    let words = col()
        .min_w(0.)
        .shrink()
        .gap(S4)
        .child(sentence)
        // In a row of its own, so the link takes only its words' width.
        .children(
            (said.check_again || own.failed)
                .then(|| row().min_w(0.).child(link(pane, feedback, p))),
        )
        .children((own.failed && picked.is_some()).then(|| {
            line(CHECK_FAILED, WORDS_SIZE, REGULAR, p.danger)
                .role("status")
                .label(CHECK_FAILED)
                .min_w(0.)
                .wrap()
        }));
    Some(
        row().w_full().min_w(0.).child(
            row()
                .min_w(0.)
                .shrink()
                .gap(S8)
                .items_start()
                .child(mark)
                .child(words),
        ),
    )
}

fn checked_at(s: &App, ms: i64) -> Option<String> {
    let zone = s.zone();
    let at = zone.at(ms)?;
    let today = zone.at(s.fleet_model().now)?;
    Some(if at.date_naive() == today.date_naive() {
        format!("· Checked at {}", at.format("%H:%M"))
    } else if at.year() == today.year() {
        format!("· Checked {}", at.format("%-d %B at %H:%M"))
    } else {
        format!("· Checked {}", at.format("%-d %B %Y at %H:%M"))
    })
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
/// it waits, the link keeps its width and keyboard focus without taking a press.
fn link(pane: u64, feedback: Waiting, p: &Palette) -> El {
    let words = feedback.words(rules::CHECK_AGAIN, rules::CHECKING);
    let width = rune::text::measure(rules::CHECK_AGAIN, &[], LABEL, None).0;
    let face = super::toolbar::styled(words, LABEL, p.link_ink)
        .w(width)
        .role("button")
        .label(words)
        .focusable(true)
        .focus_on_press();
    if feedback.busy() {
        return dim_waiting(face.key(check_key(pane)));
    }
    fields::activate_with(
        face.cursor(Cursor::Pointer),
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
    let now = crate::gate::now(s);
    let at = s.fleet_model().now;
    let own = &mut s.windows.scene_mut().panes.settings.browser;
    own.checked = answer
        .filter(|answer| *answer != Answer::Failed)
        .map(|answer| Checked { answer, at });
    own.failed = answer == Some(Answer::Failed);
    own.visit = Some(Visit {
        id: 0,
        waiting: reading.then_some(0),
        feedback: if reading {
            Waiting::Named { keep_until: now }
        } else {
            Waiting::Ready
        },
    });
}
