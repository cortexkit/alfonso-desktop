//! The microphone button beside a message box's Send, and the strip that
//! stands in the box's field while its voice message records, turns into
//! text, or couldn't.

use alfonso_core::voice::{self, Control, Phase};
use rune::{Color, Cursor, El, TextStyle, el, row, text};

use super::Spot;
use crate::state::{App, InWindow};
use crate::ui::scale::{S2, S10};
use crate::ui::{MEDIUM, REGULAR, icon};

fn words(value: impl Into<String>, size: f32, weight: f32, color: Color) -> El {
    text(value.into())
        .font(TextStyle::new(size, weight).lh(size * crate::panes::LINE_HEIGHT))
        .color(color)
}

/// The microphone, `size` points square, where the box offers voice input
/// and holds no recording.
pub(crate) fn microphone(s: &InWindow, spot: &Spot, size: f32) -> Option<El> {
    if s.voice.held(&spot.at).is_some() || !super::offered(s, spot) {
        return None;
    }
    let p = &s.palette;
    let pressed = spot.clone();
    let control = row()
        .key(spot.microphone_key())
        .role("button")
        .label(voice::MICROPHONE)
        .help(voice::microphone_tip(s.voice.system().is_mac()))
        .focusable(true)
        .cursor(Cursor::Pointer)
        .size(size, size)
        .center()
        .radius(8.)
        .hover(p.sheet_3)
        .child(icon(crate::icons::module_icon(Some("mic")), 16., p.ink_3));
    // Space presses it, as every button, and so does Return.
    Some(crate::ui::pressable(control, move |s: &mut App, tx| {
        super::press(s, &pressed, tx);
    }))
}

/// The strip in place of the box's field while the box holds a recording.
pub(crate) fn strip(s: &InWindow, spot: &Spot) -> Option<El> {
    // Keep room for the clock and a few recent levels. Let the buttons
    // wrap as a group first, then individually in the narrowest columns.
    const STATUS_MIN: f32 = 84.;
    const BAR_WIDTH: f32 = 3.;
    let held = s.voice.held(&spot.at)?;
    let p = &s.palette;
    let session = &held.session;
    let mut strip = row()
        .key(spot.strip_key())
        .w_full()
        .min_w(0.)
        .min_h(28.)
        .gap(S10)
        .flex_wrap()
        .justify_end()
        .center_y();
    let status = |line: El| line.role("status").min_w(STATUS_MIN).grow(1.);
    match &session.phase {
        Phase::Recording => {
            // Only the waveform gives up width. Keep its newest levels at
            // the right edge in view even before the first sound arrives.
            let bars = row()
                .grow(1.)
                .min_w(0.)
                .max_w((BAR_WIDTH + S2) * voice::BARS as f32 - S2)
                .clip_rounded(0.)
                .justify_end()
                .gap(S2)
                .h(24.)
                .center_y()
                .children(padded(&session.levels).map(|level| {
                    el().w(BAR_WIDTH)
                        .h(voice::bar_height(level))
                        .radius(1.5)
                        .fill(p.ink_3)
                }));
            strip = strip
                .child(
                    status(row())
                        .label(voice::recording_spoken(session.heard))
                        .gap(S10)
                        .center_y()
                        .child(el().size(8., 8.).radius(4.).fill(p.danger))
                        .child(words(voice::clock(session.heard), 13., REGULAR, p.ink).nowrap())
                        .child(bars),
                )
                .child(words(voice::ESC_CANCELS, 13., REGULAR, p.ink_3).nowrap());
        }
        Phase::Stopped => {
            strip = strip
                .child(status(words(voice::STOPPED, 13., REGULAR, p.ink).wrap()))
                .child(words(voice::ESC_CANCELS, 13., REGULAR, p.ink_3).nowrap());
        }
        Phase::Checking | Phase::Transcribing => {
            let label = if session.phase == Phase::Checking {
                "Checking speech recognition…"
            } else {
                voice::TRANSCRIBING
            };
            strip = strip
                .child(icon(&crate::icons::LOADER_CIRCLE, 14., p.ink_3))
                .child(status(words(label, 13., REGULAR, p.ink_3).wrap()));
        }
        Phase::Ended(end) => {
            let ink = if end.is_failure() { p.danger } else { p.ink };
            let mac = s.voice.system().is_mac();
            strip = strip.child(status(words(end.words(mac), 13., REGULAR, ink).wrap()));
        }
    }
    let controls = voice::controls(&session.phase, s.voice.system());
    strip = strip.child(
        row()
            .shrink()
            .justify_end()
            .flex_wrap()
            .gap(S10)
            .children(controls.into_iter().map(|control| button(s, spot, control))),
    );
    let at = spot.at.clone();
    Some(strip.on_key_preview(move |s: &mut App, ev, tx| super::strip_key(s, &at, ev, tx)))
}

/// The latest levels, right-aligned in [`voice::BARS`] bars, silence before
/// the first.
fn padded(levels: &[f32]) -> impl Iterator<Item = f32> + '_ {
    std::iter::repeat_n(0., voice::BARS.saturating_sub(levels.len())).chain(levels.iter().copied())
}

fn button(s: &InWindow, spot: &Spot, control: Control) -> El {
    let p = &s.palette;
    let at = spot.at.clone();
    let button = row()
        .key(spot.control(control))
        .role("button")
        .label(control.label())
        .focusable(true)
        .cursor(Cursor::Pointer)
        .min_h(26.)
        .shrink()
        .px(S10)
        .center_y()
        .radius(7.)
        .fill(p.sheet)
        .border(1., p.control_rule)
        .border_layout()
        .hover(p.sheet_3)
        .child(words(control.label(), 12., MEDIUM, p.ink).shrink().wrap());
    crate::ui::pressable(button, move |s: &mut App, tx| {
        super::control(s, &at, control, tx)
    })
}
