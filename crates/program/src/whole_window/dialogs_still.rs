//! What the app reads for every window goes on behind a dialog, and none of it
//! may move the dialog. Every scene that shows one is looked at.

use alfonso_desktop::test_support::rested::dialogs;

/// Looks at every sixth scene from `part` on.
fn look_at(part: usize) {
    super::set_areas();
    dialogs::look_at(part);
}

#[test]
#[ignore = "draws 1,400 scenes, ten minutes on eight CPUs; run cargo test --locked -p alfonso-program -- --ignored dialogs_stay_still"]
fn dialogs_stay_still_while_the_feeds_behind_them_are_read_again_1() {
    look_at(0);
}

#[test]
#[ignore = "draws 1,400 scenes, ten minutes on eight CPUs; run cargo test --locked -p alfonso-program -- --ignored dialogs_stay_still"]
fn dialogs_stay_still_while_the_feeds_behind_them_are_read_again_2() {
    look_at(1);
}

#[test]
#[ignore = "draws 1,400 scenes, ten minutes on eight CPUs; run cargo test --locked -p alfonso-program -- --ignored dialogs_stay_still"]
fn dialogs_stay_still_while_the_feeds_behind_them_are_read_again_3() {
    look_at(2);
}

#[test]
#[ignore = "draws 1,400 scenes, ten minutes on eight CPUs; run cargo test --locked -p alfonso-program -- --ignored dialogs_stay_still"]
fn dialogs_stay_still_while_the_feeds_behind_them_are_read_again_4() {
    look_at(3);
}

#[test]
#[ignore = "draws 1,400 scenes, ten minutes on eight CPUs; run cargo test --locked -p alfonso-program -- --ignored dialogs_stay_still"]
fn dialogs_stay_still_while_the_feeds_behind_them_are_read_again_5() {
    look_at(4);
}

#[test]
#[ignore = "draws 1,400 scenes, ten minutes on eight CPUs; run cargo test --locked -p alfonso-program -- --ignored dialogs_stay_still"]
fn dialogs_stay_still_while_the_feeds_behind_them_are_read_again_6() {
    look_at(5);
}
