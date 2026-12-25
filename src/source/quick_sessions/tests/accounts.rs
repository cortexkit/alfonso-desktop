//! Account changes the links have not followed yet: a pairing dropped and
//! back within one batch of account events, a connection-only break, and a
//! change that leaves a computer alone.

use alfonso_fed::{PairedComputer as Pairing, RuntimeState};

use super::*;
use crate::source::desktop_account::Driver as Account;

fn pairing(fingerprint: &str, machine: &str) -> Pairing {
    Pairing {
        fingerprint: fingerprint.to_owned(),
        box_id: Some(machine.to_owned()),
    }
}

/// A and B paired and read in window 1, with an account the test drives.
fn a_and_b() -> (Rig, Arc<Recorder>, Arc<Recorder>) {
    let mut rig = Rig::new();
    rig.rt.update(|s, _| {
        s.panes.computers.account = Account::for_test(RuntimeState::NotJoined { reason: None });
    });
    rig.show_sessions(1, true);
    let a = rig.pair("fa", A);
    let b = rig.pair("fb", B);
    a.script.set_rows(vec![row(A, "Studio", "a1")]);
    b.script.set_rows(vec![row(B, "Desk", "b1")]);
    rig.until("both computers' rows", |rig| {
        rig.rows(1, A) == ["a1"] && rig.rows(1, B) == ["b1"]
    });
    rig.settle();
    (rig, a, b)
}

fn queue(rig: &mut Rig, inventories: Vec<Vec<Pairing>>) {
    rig.rt.update(move |s, _| {
        for computers in inventories {
            s.panes
                .computers
                .account
                .queue_inventory_for_test(computers);
        }
    });
}

#[test]
fn a_pairing_dropped_and_back_in_one_batch_leaves_scope_and_its_old_link_with_it() {
    let (mut rig, a, b) = a_and_b();
    let (a_sequence, b_sequence) = (rig.sequence(A), rig.sequence(B).unwrap());
    let a_sent = a.script.sent();
    rig.rt.update(|s, _| {
        s.windows.first_mut().quick_sessions.selection = Some(row_key(B, "b1"));
    });
    // A notice on B's old watch waits in the change queue meanwhile.
    b.notice(&json!({"version": 1, "deleted": ["b1"]}));
    queue(
        &mut rig,
        vec![
            vec![pairing("fa", A)],
            vec![pairing("fa", A), pairing("fb", B)],
        ],
    );
    rig.until("B read again", |_| b.script.lists() == 2);
    rig.settle();
    assert_eq!(
        rig.record(B),
        [Standing::Bound, Standing::Exit, Standing::Bound]
    );
    assert!(rig.sequence(B).unwrap() > b_sequence);
    assert_eq!(b.script.watches(), 2);
    assert_eq!(b.open_watches(), 1);
    // The old watch's notice never retired B's row on the new link.
    assert_eq!(rig.rows(1, B), ["b1"]);
    // Leaving scope took the selection, and coming back did not restore it.
    assert_eq!(rig.rt.state.windows.first().quick_sessions.selection, None);
    assert_eq!(rig.record(A), [Standing::Bound]);
    assert_eq!(rig.sequence(A), a_sequence);
    assert_eq!(a.script.sent(), a_sent);
}

#[test]
fn a_connection_break_is_not_a_change_of_scope_and_an_unrelated_change_leaves_a_alone() {
    let (mut rig, a, b) = a_and_b();
    let a_sequence = rig.sequence(A);
    rig.rt.update(|s, _| {
        s.windows.first_mut().quick_sessions.selection = Some(row_key(B, "b1"));
    });
    rig.link("fb", None);
    rig.until("B out of date", |rig| {
        rig.status(1, B) == Some(ScopeStatus::Stale)
    });
    rig.link("fb", Some(&b));
    rig.until("B read again", |_| b.script.lists() == 2);
    assert!(!rig.record(B).contains(&Standing::Exit));
    assert_eq!(
        rig.rt.state.windows.first().quick_sessions.selection,
        Some(row_key(B, "b1"))
    );
    let a_sent = a.script.sent();
    queue(
        &mut rig,
        vec![vec![pairing("fa", A), pairing("fb", B), pairing("fc", C)]],
    );
    rig.settle();
    assert_eq!(rig.record(A), [Standing::Bound]);
    assert_eq!(rig.sequence(A), a_sequence);
    assert_eq!(a.script.sent(), a_sent);
    assert!(!rig.record(B).contains(&Standing::Exit));
}
