//! Keeping a saved key on this computer alone, in the window: the mark in a
//! kept key's quiet line, the open row's button only while keys and
//! secrets sync, the question a synced key's button opens, and the
//! vault's refusal under the row.

use super::{mount_scene, wait, words};
use crate::screen_tests::{click, labelled};

const SIZE: (f32, f32) = (1280., 800.);
const KEEP: &str = "Keep only on this computer";

#[test]
fn a_kept_key_says_so_in_its_quiet_line() {
    let mut rt = mount_scene("this-computer-only-list", SIZE);
    wait(&mut rt, "the mark shows", |rt| {
        words(rt, "This computer only")
    });
}

/// The button shows while the vault's settings say keys and secrets sync,
/// and never while they say not or haven't answered.
#[test]
fn the_button_shows_only_while_keys_and_secrets_sync() {
    let mut rt = mount_scene("this-computer-only-keep", SIZE);
    wait(&mut rt, "the button shows with sync on", |rt| {
        words(rt, KEEP)
    });
    for off in [Some(false), None] {
        rt.update(move |s, _| crate::panes::sign_ins::sync_setting::picture(s, off));
        wait(&mut rt, "the button goes", |rt| !words(rt, KEEP));
    }
    rt.update(|s, _| crate::panes::sign_ins::sync_setting::picture(s, Some(true)));
    wait(&mut rt, "the button comes back", |rt| words(rt, KEEP));
}

/// Known writers are not a list of the computers that will lose a copy.
#[test]
fn a_synced_keys_button_opens_the_question() {
    let mut rt = mount_scene("this-computer-only-keep", SIZE);
    wait(&mut rt, "the button shows", |rt| {
        labelled(rt, KEEP).is_some()
    });
    let button = labelled(&rt, KEEP).unwrap();
    click(&mut rt, button);
    wait(&mut rt, "the question opens", |rt| {
        words(
            rt,
            "Keep \u{201c}sync-listing\u{201d} only on this computer?",
        )
    });
    assert!(words(
        &rt,
        "Your other computers delete their copies the next time they sync."
    ));
    assert!(!words(&rt, "Its copies on Laptop and Travel are deleted."));
    assert!(words(&rt, "It stays on this computer."));
    assert!(labelled(&rt, "Keep only here").is_some());
}

/// The vault's recorded refusal of a key whose copies changed meanwhile,
/// replayed through the vault state, leaves its sentence under the row.
#[test]
fn a_refusal_shows_its_sentence_under_the_row() {
    let mut rt = mount_scene("this-computer-only-refused", SIZE);
    wait(&mut rt, "the refusal shows", |rt| {
        words(
            rt,
            "Its copies changed since this list was read. Read again, then try again.",
        )
    });
}

mod presses;
