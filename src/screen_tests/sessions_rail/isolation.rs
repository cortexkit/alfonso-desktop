//! The page under a quick session, which waits as the person left it: no key
//! and no command acts on it, nothing is read for its panes, and Back shows
//! it with its chat at the same row, its folds, its draft and its focus.
//!
//! `keys` presses the window's keys over a real session's chat, `commands`
//! opens the command list there, `reads` counts what a covered page asks its
//! computers for, and `retention` follows a chat the person had scrolled back
//! in, through the cuts and releases that would drop its old messages.

use std::sync::Arc;

use rune::{Key, KeyEvent, Mods, Runtime, Tx};

use super::chat::{Runner, box_words, listed, queue_chat, shown, type_words, until_drawn};
use super::{click_row, focused};
use crate::screen_tests::paired_reads::live_sample_fleet;
use crate::screen_tests::{settle, window_of};
use crate::source::quick_sessions::area::Area;
use crate::source::quick_sessions::recorders::{Archive, Recorder};
use crate::source::quick_sessions::tests::{A, Rig};
use crate::state::{App, FIRST};

mod commands;
mod keys;
mod reads;
mod retention;

/// The modifier of the window's shortcuts: Command on a Mac, else Control.
const PRIMARY: Mods = Mods {
    cmd: true,
    alt: false,
    ctrl: !cfg!(target_os = "macos"),
    logo: cfg!(target_os = "macos"),
    shift: false,
};

/// A key with `mods`, and the frames after it.
fn press(rt: &mut Runtime<App>, key: Key, mods: Mods) {
    rt.key(KeyEvent { key, mods });
    settle(rt, 3);
}

/// Letter `letter` as a keyboard sends it, with Shift for a capital.
fn letter(rt: &mut Runtime<App>, letter: &str) {
    let mods = Mods {
        shift: letter.chars().any(char::is_uppercase),
        ..Mods::default()
    };
    press(rt, Key::Text(letter.into()), mods);
}

fn blur(rt: &mut Runtime<App>) {
    rt.update(|_, tx| tx.blur());
    settle(rt, 2);
}

/// [`listed`], with the design sample's Fonsos at home on this computer. The
/// stand-in daemon has answered by then that it has none, which emptied the
/// rail.
pub(super) fn listed_with_fonsos() -> (Rig, Arc<Recorder>) {
    listed_beside_fonsos(Runner::ModelRunner)
}

/// [`listed_with_fonsos`], the session listed being `runner`'s recorded one.
pub(super) fn listed_beside_fonsos(runner: Runner) -> (Rig, Arc<Recorder>) {
    let (mut rig, a) = listed(runner);
    let sample = window_of((400., 400.)).state.model.agents.clone();
    rig.rt.update(move |s, _| {
        s.model.agents = sample;
        live_sample_fleet(s);
        s.live.as_ref().unwrap().queue_for_test(|_| {});
    });
    rig.settle();
    let fonsos = rig.rt.state.model.agents.len();
    assert!(fonsos > 1, "{fonsos} Fonsos after the model was made again");
    (rig, a)
}

/// Presses the row of the session [`listed`] lists, and waits for its chat.
fn open_session(rig: &mut Rig, a: &Recorder) {
    queue_chat(a, Runner::ModelRunner, Archive::ChatV1);
    click_row(&mut rig.rt, A, "qs_a");
    assert!(shown(rig).is_some(), "the session's chat shows");
    assert!(rig.rt.state.covered(FIRST));
    until_drawn(rig, Runner::ModelRunner.reply());
}

/// Stands an area over the page the window of `tx` shows, by the way every
/// press that opens a session takes, for a test with no session to open.
fn cover(s: &mut App, tx: &mut Tx) {
    let opened = s.cover_page(tx, |s, window| {
        let page = s.view_of(window).id.clone();
        s.windows.get_mut(window).quick_sessions.area = Some(Area::over(&page));
        true
    });
    assert!(opened && s.covered(tx.window_key()));
}

/// Back in the window of `tx`, to the page [`cover`] covered.
fn uncover(s: &mut App, tx: &mut Tx) {
    crate::rail::quick_area::back(s, tx);
    assert!(!s.covered(tx.window_key()));
}
