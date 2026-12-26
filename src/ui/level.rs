//! The slider from 0 to 1, with its four stops named under it, that
//! Details and Settings both show for what a Fonso does when a question
//! goes unanswered. The number itself is
//! [`alfonso_core::panes::autonomy_level::Level`]: exact, typed or read,
//! never the slider's lower-precision position. The knob moves freely and lands
//! on one of the [`STOPS`] when it is let go or held near one. This module only
//! draws and reports what the person did; the editor around it owns the number,
//! the box it is typed in, and what a change means.

use alfonso_core::panes::autonomy_level::{Level, STOPS};
use rune::{El, TextStyle, Tx, col, el, row, text};

use super::SEMIBOLD;
use super::scale::TEXT;
use crate::state::App;

/// The words under each of the [`STOPS`], in the same order. Each names
/// its stop's exact number.
pub(crate) const STOP_WORDS: [&str; STOPS.len()] = [
    "Always wait \u{b7} 0",
    "Checkpoint \u{b7} 0.4",
    "Hands off \u{b7} 0.9",
    "1",
];

/// What the person did on the slider.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Edit {
    /// A pointer holds the knob here. Nothing is settled until it is
    /// released.
    Preview(Level),
    /// The pointer was released here. Only a release that follows
    /// a preview moved anything: a click on the knob that never moved it
    /// leaves the exact number alone.
    Release(Level),
    /// The drag ended without settling: Escape, or the pointer was lost.
    Cancel,
    /// An arrow key or a screen reader's increment or decrement, one step up
    /// or down from the exact number. A page key goes `far`: to the next stop.
    Step { up: bool, far: bool },
    /// Home or End: exactly 0 or exactly 1.
    Limit(Level),
    /// A screen reader set the slider to a value.
    Set(Level),
}

/// Words for the slider's spoken value while it rests at its lower end only
/// because no number is chosen, so a screen reader never says 0 there.
pub(crate) const INHERIT: &str = "Inherit from Settings";

/// The slider's knob is this wide on each side of its centre, so at a stop
/// its centre stands this far in from the slider's end. Each stop's tick
/// is set in by as much, under the knob's centre at that stop.
const KNOB_RADIUS: f32 = 9.;
/// The room under the slider for the stops' ticks and their words.
const STOPS_HEIGHT: f32 = 25.;
/// How far a stop's tick reaches down from the slider.
const TICK: f32 = 5.;
/// How far below the slider a stop's words start, clear of its tick.
const WORDS_TOP: f32 = 8.;
/// The room for a stop's words.
const WORDS_WIDTH: f32 = 120.;
/// How far past its tick the words of a stop that ends them there reach.
const WORDS_PAST: f32 = 4.;
/// The room for the last stop's words, the single figure 1.
const LAST_WIDTH: f32 = 21.;
/// The words of the stop the slider rests on exactly.
const PICKED: TextStyle = TextStyle {
    weight: SEMIBOLD,
    ..TEXT
};

/// The slider, its stops' ticks and their words under it, for the owner to
/// place. `key` names it, and every part of it. `at` is the exact number
/// the slider shows, or `None` when none is chosen: then the knob stands at
/// `rests`, the number that holds instead, or at its lower end, and is spoken
/// as `unset_words`. `enabled` false draws it and takes no input.
#[allow(clippy::too_many_arguments)]
pub(crate) fn control(
    s: &App,
    key: &str,
    label: &str,
    at: Option<Level>,
    rests: Option<Level>,
    unset_words: &str,
    enabled: bool,
    tab: i32,
    on: impl Fn(&mut App, Edit, &mut Tx) + Clone + 'static,
) -> El {
    let p = &s.palette;
    // Only drawing uses the lower-precision position.
    let stands = at.or(rests);
    let position = stands.map_or(0., |level| level.get() as f32);
    let spoken = at.map_or_else(|| unset_words.to_owned(), |level| level.to_string());
    let mut slider = rune_kit::Slider::new(slider_key(key), position)
        .range(0.0..=1.0)
        .label(label)
        .hide_label()
        .fill()
        .value_text(spoken)
        .disabled(!enabled);
    if enabled {
        let (moved, cancelled) = (on.clone(), on.clone());
        slider = slider
            .on_change_tx(move |s: &mut App, value, done, tx| {
                if let Some(level) = Level::at_pointer(value) {
                    let edit = if done {
                        Edit::Release(level)
                    } else {
                        Edit::Preview(level)
                    };
                    moved(s, edit, tx);
                }
            })
            .on_cancel_tx(move |s: &mut App, tx| cancelled(s, Edit::Cancel, tx));
    }
    let mut slider = slider.build(&s.kit).tab_index(tab);
    if enabled {
        // A key's step goes from the exact number; the slider's own position
        // never says where it goes.
        let (step, limit, set) = (on.clone(), on.clone(), on);
        slider = slider
            .on_step(move |s: &mut App, delta, tx| {
                if delta != 0 {
                    let (up, far) = (delta > 0, delta.abs() > 1);
                    step(s, Edit::Step { up, far }, tx);
                }
            })
            .on_step_limit(move |s: &mut App, to_max, tx| {
                let end = if to_max { Level::MAX } else { Level::MIN };
                limit(s, Edit::Limit(end), tx);
            })
            .on_set_value(move |s: &mut App, target, tx| {
                if let Some(level) = Level::hundredth(target) {
                    set(s, Edit::Set(level), tx);
                }
            });
    }
    let stops = STOPS
        .iter()
        .zip(STOP_WORDS)
        .enumerate()
        .map(|(index, (&stop, words))| {
            let picked = stands == Some(stop);
            // A number that isn't chosen here is named more quietly.
            let ink = if at == Some(stop) { p.ink } else { p.ink_2 };
            // The first stop's words start at the slider's start and the last
            // ones end at its end; between, the first of them centre under
            // their tick and the second end just past it.
            let (left, width) = match index {
                0 => (-KNOB_RADIUS, WORDS_WIDTH),
                1 => (-WORDS_WIDTH / 2., WORDS_WIDTH),
                2 => (WORDS_PAST - WORDS_WIDTH, WORDS_WIDTH),
                _ => (KNOB_RADIUS - LAST_WIDTH, LAST_WIDTH),
            };
            let place = row()
                .pin(Some(left), Some(WORDS_TOP), None, None)
                .w(width)
                .h(TEXT.line_height);
            let place = match index {
                0 => place,
                1 => place.justify_center(),
                _ => place.justify_end(),
            };
            let words = text(words)
                .key(stop_key(key, index))
                .font(if picked { PICKED } else { TEXT })
                .color(ink)
                .nowrap();
            let tick = el()
                .pin(Some(-0.5), Some(0.), None, None)
                .w(1.)
                .h(TICK)
                .fill(ink);
            row()
                .pin(Some(KNOB_RADIUS), Some(0.), Some(KNOB_RADIUS), Some(0.))
                .child(el().w_frac(stop.get() as f32))
                .child(el().w(0.).h_full().child(tick).child(place.child(words)))
        });
    col()
        .key(format!("{key}-stops"))
        .w_full()
        .min_w(0.)
        .child(slider)
        .child(row().w_full().h(STOPS_HEIGHT).children(stops))
}

/// The slider's key under `key`.
pub(crate) fn slider_key(key: &str) -> String {
    format!("{key}-slider")
}

/// The key of the words under the stop at `at` in [`STOPS`], under `key`.
pub(crate) fn stop_key(key: &str, at: usize) -> String {
    format!("{key}-stop-{at}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_stop_is_named_with_its_exact_number() {
        let named: Vec<(&str, String)> = STOP_WORDS
            .iter()
            .zip(STOPS)
            .map(|(words, level)| (*words, level.to_string()))
            .collect();
        assert_eq!(
            named,
            [
                ("Always wait · 0", "0".to_owned()),
                ("Checkpoint · 0.4", "0.4".to_owned()),
                ("Hands off · 0.9", "0.9".to_owned()),
                ("1", "1".to_owned()),
            ]
        );
    }
}
