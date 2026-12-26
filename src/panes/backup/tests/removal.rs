//! A computer whose removal from the backup isn't finished, in a window with
//! no screen: its row and its button, the press sent once through the input
//! gate, and the lists read again after it.

use alfonso_core::panes::backup::removal::{FINISH, REMOVED, UNNAMED};
use alfonso_core::wire::backup::finish_removal_operation;

use super::*;
use crate::screen_tests::labelled;

const BUTTON: &str = "button:finish-removal";

/// A window over the recorded account whose removal waits for a person.
fn owed(engram: &Engram) -> Runtime<App> {
    engram.watch("overview-key-change-needs-person");
    engram.computers("computers-key-change-needs-person");
    let mut rt = live(engram);
    until(&mut rt, |rt| boxed(rt, BUTTON).is_some());
    rt
}

fn press(rt: &mut Runtime<App>) {
    let at = boxed(rt, BUTTON).expect("the button is drawn");
    click(rt, at);
    settle(rt, 3);
}

/// The page's scene `state` of an owed key change.
fn drawn(state: &'static str) -> Runtime<App> {
    let mut rt = window_of((1400., 900.));
    rt.update(move |s, _| scenes::removal(s, state));
    until(&mut rt, |rt| boxed(rt, "head").is_some());
    rt
}

#[test]
fn backup_removal_that_waits_for_a_person_has_a_button_and_one_that_does_not_has_none() {
    let head = "Backups go on \u{b7} last backup today at 08:00";
    let rt = drawn("rest");
    assert_shows(&rt, &[head, UNNAMED, REMOVED, FINISH]);
    assert!(labelled(&rt, &format!("{FINISH} {UNNAMED}")).is_some());
    // engram finishes this one itself, so nothing is asked of anybody.
    let rt = drawn("itself");
    assert_shows(&rt, &[head]);
    assert_eq!(boxed(&rt, BUTTON), None);
}

#[test]
fn backup_removal_goes_out_once_and_reads_the_overview_and_the_computers_again() {
    let engram = Engram::default();
    let mut rt = owed(&engram);
    let read = engram.sent(Op::BackupComputers).len();
    let done = json!({"result": {"revoked": true, "complete": true}});
    engram.answer(Ok(serde_json::to_vec(&done).unwrap()));
    engram.answer(Ok(scenes::v5_reply("overview")));
    engram.computers("computers-with-names");
    crate::gate::take_authorized();
    press(&mut rt);
    until(&mut rt, |rt| boxed(rt, BUTTON).is_none());
    settle(&mut rt, 5);
    assert_eq!(
        engram.sent(Op::BackupRevoke),
        [json!({"devicePseudonym": scenes::REMOVED_COMPUTER})]
    );
    assert_eq!(
        crate::gate::take_authorized(),
        [finish_removal_operation(scenes::REMOVED_COMPUTER)]
    );
    assert_eq!(engram.sent(Op::BackupOverview), [json!({})]);
    assert_eq!(engram.sent(Op::BackupComputers).len(), read + 1);
    assert!(!shows(&rt, REMOVED));
}

#[test]
fn backup_removal_a_refusal_stays_under_the_row_and_nothing_goes_again() {
    let engram = Engram::default();
    let mut rt = owed(&engram);
    engram.answer(Err(refused("rotation_unsettled")));
    engram.answer(Ok(scenes::v5_reply("overview-key-change-needs-person")));
    press(&mut rt);
    let words = "An earlier try may still go through, so nothing changed. Try again later.";
    until(&mut rt, |rt| shows(rt, words));
    settle(&mut rt, 5);
    assert_shows(&rt, &[REMOVED, FINISH, words]);
    assert_eq!(engram.sent(Op::BackupRevoke).len(), 1);
}
