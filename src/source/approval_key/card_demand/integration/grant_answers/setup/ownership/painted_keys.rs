//! The keyboard alone on the permission review's setup controls, each as
//! the footer painted it: Tab and Return start setup, number key 1 sends
//! the typed confirmation shown whole above it, and number key 1 on Check
//! again only reads where setup stands on the filing computer.

use super::*;
use crate::screen_tests::physical_return;
use crate::source::approval_key::card_demand::integration::grant_answers::keys as keyboard;

const ACTION: &str = "permission-setup-action";

#[test]
fn tab_and_return_start_setup_and_number_key_1_confirms_the_shown_challenge() {
    let runtime = daemon_runtime();
    let mut w = input::window();
    let (_, opener) = reset_store(&mut w, false);
    let mut daemon = Daemon::install(&mut w, &runtime);
    local_off(&mut w);
    w.until("Set up approvals painted", |s| {
        input::button_key(s, Some(RowAction::SetUp)).is_some()
    });
    let _ = crate::gate::take_authorized();
    settle_gate(&mut w);
    keyboard::tab_to(&mut w, ACTION);
    physical_return(&mut w.rt);
    w.until("the first local registration", |_| {
        daemon.calls().contains(&REGISTER.into())
    });
    assert_eq!(
        crate::gate::take_authorized().len(),
        1,
        "Set up passed once"
    );
    daemon.release();
    w.until(
        "Confirm painted under its whole challenge",
        input::confirm_painted,
    );
    daemon.record.lock().unwrap().fingerprint = Some(fingerprint(&opener));
    settle_gate(&mut w);
    keyboard::physical_number(&mut w, '1');
    w.until("the typed confirmation registers", |_| {
        daemon.calls().iter().filter(|op| *op == REGISTER).count() == 2
    });
    w.until("a fresh Allow in the same review", allow);
    assert_eq!(
        crate::gate::take_authorized().len(),
        1,
        "Confirm passed once"
    );
    idle(&mut w);
    assert_eq!(
        daemon.calls().iter().filter(|op| *op == REGISTER).count(),
        2,
        "nothing more was registered"
    );
}

#[test]
fn number_key_1_on_check_again_reads_once_and_writes_nothing() {
    let mut w = input::window();
    let there = paired(&w.approval);
    w.rt.update(|s, _| links(s, &there, None));
    w.until("ordinary paired status", |s| settled(s, A));
    there.replace_with_refusal(PAIRED, json!({}), REFUSAL);
    w.list(Some(A), &[ID]);
    w.open(ID);
    w.until("Check again painted", |s| {
        input::button_key(s, Some(RowAction::CheckAgain)).is_some()
    });
    let before = reads(&there);
    let _ = crate::gate::take_authorized();
    there.replace_reply_when(PAIRED, json!({}), &positive(&w.approval));
    settle_gate(&mut w);
    keyboard::physical_number(&mut w, '1');
    w.until("a fresh Allow after the keyboard's Check again", allow);
    idle(&mut w);
    assert_eq!(reads(&there), before + 1, "one status read");
    assert!(writes(&there).is_empty());
    assert!(
        crate::gate::take_authorized().is_empty(),
        "a read takes no authorization"
    );
}
