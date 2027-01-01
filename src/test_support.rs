//! What the tests of the window do with it, for this library's own tests and,
//! with the feature `test-support`, for those of the crates above it: windows
//! of the sample fleet with no screen, and a person's hands and eyes in them.
//! No program that is shipped has it (`script/source-checks` looks).

use std::sync::Arc;

use alfonso_core::gate::Gate;
use alfonso_core::wire::conn::PairedLink;
use rune::{Env, Key, KeyEvent, Mods, Runtime, Tx};

use crate::placement::WindowFile;
use crate::source::Live;
use crate::state::{self, App, Options, Which};

pub use alfonso_core::views::SIGN_INS_PLACE as SIGN_INS;

pub use crate::source::connection::{connection_changed, testing::LinkControl};
pub use crate::source::reach::fake::Recorder;

pub use crate::scene_table::picture_scenes;

/// The setup behind Set up…, under a refusal that says this computer can't ask
/// "Verify it's you": a person's way through it, and the service's word that
/// the computer can ask now.
pub use crate::dialog::setup::operator_prompt_scenes::{
    service_ready as verify_set_up, visit_sheet as visit_setup_sheet,
};

pub mod at_rest;
pub mod buttons;
pub mod names;
pub(crate) mod new_ids;
pub mod opener;
pub mod pointer;
#[cfg(feature = "test-support")]
pub mod recovery;
pub mod rested;
pub mod spacing;
#[cfg(feature = "test-support")]
pub mod startup;
pub mod still;
pub mod touches;
pub mod tree;
pub mod waiting;

/// A test's own window: it takes a key without a physical code for the
/// person's, as Rune plays them here. A window that isn't made here refuses
/// a write by such a key. This library's own tests take them everywhere, by
/// the constant in `source/screen_reader.rs`.
#[cfg_attr(test, allow(unused_mut))]
fn own(mut rt: Runtime<App>) -> Runtime<App> {
    #[cfg(all(feature = "test-support", not(test)))]
    {
        rt.state.screen_reader.codeless_test_window = true;
    }
    rt
}

/// A window on the design sample, as wide as a chat pane alone needs.
pub(crate) fn window() -> Runtime<App> {
    window_of((838., 900.))
}

/// A window on the design sample, `size` points wide and high.
pub fn window_of(size: (f32, f32)) -> Runtime<App> {
    window_at_scale(size, 1.)
}

/// The window as the program's own start makes it, but with no screen: nothing
/// of a test's own is set on it.
#[cfg(feature = "test-support")]
pub fn window_as_started(size: (f32, f32)) -> Runtime<App> {
    let _ = state::OPTIONS.set(Options {
        sample: true,
        ..Options::default()
    });
    let mut rt = crate::app().headless_runtime(size, Env::new(false, 1.));
    rt.frame(0.);
    rt
}

/// A window like [`window_of`] whose state `before` changes ahead of its
/// first frame, as the app's own start does before Rune draws anything.
pub fn window_starting(size: (f32, f32), before: impl FnOnce(&mut App)) -> Runtime<App> {
    let _ = state::OPTIONS.set(Options {
        sample: true,
        ..Options::default()
    });
    let mut rt = own(crate::app().headless_runtime(size, Env::new(false, 1.)));
    rt.set_wheel_glide(false);
    rt.update(|s, _| before(s));
    rt.frame(0.);
    rt
}

pub(crate) fn window_at_scale(size: (f32, f32), scale: f32) -> Runtime<App> {
    // Every test here asks for the sample, and the first to run sets it for
    // them all.
    let _ = state::OPTIONS.set(Options {
        sample: true,
        ..Options::default()
    });
    let mut rt = own(crate::app().headless_runtime(size, Env::new(false, scale)));
    rt.set_wheel_glide(false);
    rt.frame(0.);
    rt
}

/// Where the element with `key` is drawn: x, y, width and height.
pub fn rect_of(rt: &Runtime<App>, key: &str) -> Option<[f32; 4]> {
    rt.elements()
        .into_iter()
        .find(|element| element.key.as_deref() == Some(key) && !element.exiting)
        .map(|element| element.rect)
}

/// How far down the window the words `words` are drawn, if they are.
pub fn top_of(rt: &Runtime<App>, words: &str) -> Option<f32> {
    rt.elements()
        .into_iter()
        .find(|element| element.text.as_deref() == Some(words) && !element.exiting)
        .map(|element| element.rect[1].round())
}

/// Where the control a screen reader calls `label` is drawn.
pub fn labelled(rt: &Runtime<App>, label: &str) -> Option<[f32; 4]> {
    rt.elements()
        .into_iter()
        .find(|element| {
            element.label.as_deref() == Some(label) && element.focusable && !element.exiting
        })
        .map(|element| element.rect)
}

/// Whether `element` is the control that shows `words`. In a list its spoken
/// name goes on with the thing it acts on: "Remove work laptop", "Try again:
/// work laptop".
pub(crate) fn offers(element: &rune::ElementInfo, words: &str) -> bool {
    let label = element.label.as_deref().unwrap_or_default();
    let after = label.strip_prefix(words.trim_end_matches('…'));
    !element.exiting && (label == words || after.is_some_and(|after| after.starts_with([' ', ':'])))
}

/// A click in the middle of `rect`, and the frame after it.
pub fn click(rt: &mut Runtime<App>, rect: [f32; 4]) {
    let (x, y) = (rect[0] + rect[2] / 2., rect[1] + rect[3] / 2.);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    // A finger stays down for some frames, and what they draw anew must not take
    // the button away under it.
    rt.frame(1. / 60.);
    rt.frame(1. / 60.);
    rt.pointer_up(x, y);
    rt.frame(0.);
}

/// Draws `frames` frames a sixtieth of a second apart, so whatever is
/// moving comes to rest.
pub fn settle(rt: &mut Runtime<App>, frames: usize) {
    for _ in 0..frames {
        rt.frame(1. / 60.);
    }
}

/// The element that holds the keyboard, by its key.
pub fn keyboard_at(rt: &Runtime<App>) -> Option<String> {
    rt.elements()
        .into_iter()
        .find(|element| element.focused && !element.exiting)
        .and_then(|element| element.key)
}

/// The platform's shortcut key with `letter`.
pub(crate) fn shortcut(letter: char) -> KeyEvent {
    KeyEvent {
        key: Key::Command(letter),
        mods: Mods {
            cmd: true,
            ..Mods::default()
        },
    }
}

/// The design sample started as the real start starts it, with a second
/// window opened from the first by ⌘N / Ctrl+N. Returns the second
/// window's key.
pub fn two_windows() -> (Runtime<App>, String) {
    let _ = state::OPTIONS.set(Options {
        sample: true,
        ..Options::default()
    });
    crate::windows::let_tests_open_windows();
    let file = WindowFile::chosen(None, Vec::new());
    let app = crate::placement::start(crate::app(), file, &[], false);
    let mut rt = own(app.headless_runtime((1440., 900.), Env::new(false, 1.)));
    rt.set_wheel_glide(false);
    rt.frame(0.);
    rt.key(shortcut('n'));
    settle(&mut rt, 2);
    let keys = rt.shared_window_keys();
    assert_eq!(keys.len(), 1, "\u{2318}N opened one window: {keys:?}");
    let b = keys[0].to_owned();
    (rt, b)
}

/// Runs `act` as a handler of the shared window `key`.
pub fn in_window(rt: &mut Runtime<App>, key: &str, act: impl FnOnce(&mut App, &mut Tx)) {
    rt.with_window(key, |window| window.update(act))
        .unwrap_or_else(|| panic!("no window {key:?} is open"));
}

/// The person used this window last, of all that are open.
pub fn window_used(s: &mut App, which: impl Which) {
    let number = s.windows.number(which);
    s.window_place.focused(number);
}

/// The input gate of a window, for a test to set as it needs it.
pub fn gate_of(s: &mut App, which: impl Which) -> &mut Gate {
    &mut s.windows.get_mut(which).gate
}

/// The window has been in front and at rest for as long as its gate waits, so
/// the next press goes through.
pub fn settle_gate(s: &mut App, which: impl Which) {
    let now = crate::gate::now(s);
    *gate_of(s, which) = Gate::settled(now);
}

/// Lets `seconds` go by on the clock of the gates, which stands still in a test.
pub fn gate_later(s: &mut App, seconds: f64) {
    s.gate_clock += seconds;
}

/// Puts the app on `live`, a connection that a test answers for.
pub fn connect(s: &mut App, live: Live) {
    *s.live = Some(live);
}

/// Pairs computers with this one: in `paired` each by its fingerprint and the id
/// of the daemon on it, in `links` its link, or none for one that hasn't
/// answered yet.
pub fn pair(
    s: &mut App,
    paired: &[(&str, &str)],
    links: impl IntoIterator<Item = (String, Option<Arc<dyn PairedLink>>)>,
) {
    s.data.links.stand_in(paired, links);
}
