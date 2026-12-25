//! When the list says "No sessions yet": only once every computer it lists
//! was read in full and has no session. A pairing that never named a
//! computer, or one removed after its computer was read, leaves nothing to
//! wait for. A computer out of reach, or one named before whose pairing
//! no longer proves it while still claiming it, may have sessions the app
//! can't see, so the list never says it has none.

use alfonso_core::panes::quick_sessions::ScopeStatus;

use super::*;
use crate::rail::sessions::EMPTY;
use crate::source::quick_sessions::Standing;
use crate::source::quick_sessions::tests::{C, HERE, key};

/// An account's whole paired inventory: each pairing's fingerprint and the
/// box id its record names.
type Inventory = &'static [(&'static str, Option<&'static str>)];

/// Window 1 showing the Sessions list of this computer, read over its own
/// connection, and of paired A; neither has a session.
fn this_computer_and_a() -> (Rig, Arc<Recorder>) {
    let mut rig = Rig::with_service_sized((1280., 800.));
    offer(&mut rig);
    press_switch(&mut rig, SESSIONS);
    let a = rig.pair("fa", A);
    (rig, a)
}

/// Waits until both this computer and A were read in full.
fn both_read(rig: &mut Rig) {
    rig.until("this computer and A read", |rig| {
        rig.status(1, HERE) == Some(ScopeStatus::Complete)
            && rig.status(1, A) == Some(ScopeStatus::Complete)
    });
}

/// The computers window 1 lists.
fn listed(rig: &Rig) -> Vec<String> {
    rig.rail(1)
        .map(|rail| {
            rail.owners
                .keys()
                .map(|owner| owner.as_str().to_owned())
                .collect()
        })
        .unwrap_or_default()
}

#[test]
fn a_pairing_that_never_named_a_computer_leaves_the_list_empty() {
    for (case, machine) in [
        ("no box id", None),
        ("a box id that names no computer", Some("zz")),
    ] {
        let (mut rig, _) = this_computer_and_a();
        // B's pairing has a link, which holds a session, but its record
        // never named a computer.
        let b = Recorder::new();
        b.script.set_rows(vec![row(B, "Workshop", "b1")]);
        rig.inventory(&[("fa", Some(A)), ("fb", machine)]);
        rig.link("fb", Some(&b));
        both_read(&mut rig);
        rig.until(case, |rig| notice(&rig.rt).as_deref() == Some(EMPTY));
        rig.settle();
        assert_eq!(notice(&rig.rt).as_deref(), Some(EMPTY), "{case}");
        assert_eq!(listed(&rig), [HERE, A], "{case}");
        assert!(rig.record(B).is_empty(), "{case}: never listed");
        assert_eq!(b.script.sent(), Vec::<String>::new(), "{case}");
    }
}

#[test]
fn a_pairing_removed_after_its_computer_was_read_leaves_the_list_empty() {
    let (mut rig, _) = this_computer_and_a();
    let b = rig.pair("fb", B);
    b.script.set_rows(vec![session(
        &rig,
        (B, "Workshop"),
        "b1",
        Some("On B"),
        "/w/b",
        1,
    )]);
    both_read(&mut rig);
    rig.until("B's row", |rig| drawn(rig) == [key_of(B, "b1")]);
    assert_eq!(rig.status(1, B), Some(ScopeStatus::Complete));
    assert_eq!(notice(&rig.rt), None);
    rig.inventory(&[("fa", Some(A))]);
    rig.until("B gone", |rig| {
        rig.record(B).last() == Some(&Standing::Exit)
    });
    rig.until("empty", |rig| notice(&rig.rt).as_deref() == Some(EMPTY));
    rig.settle();
    assert_eq!(notice(&rig.rt).as_deref(), Some(EMPTY));
    assert!(drawn(&rig).is_empty());
    assert_eq!(listed(&rig), [HERE, A]);
    // Leaving the list deletes nothing: the engine still has B's row.
    assert!(rig.host().engine().row(&row_key_of(B, "b1")).is_some());
}

#[test]
fn a_computer_out_of_reach_is_never_taken_for_one_with_no_sessions() {
    // Out of reach from the start: B is listed but never read.
    let (mut rig, _) = this_computer_and_a();
    rig.inventory(&[("fa", Some(A)), ("fb", Some(B))]);
    rig.link("fb", None);
    both_read(&mut rig);
    rig.until("B listed", |rig| listed(rig).contains(&B.to_owned()));
    rig.settle();
    assert_eq!(rig.record(B).last(), Some(&Standing::Unavailable));
    assert_ne!(notice(&rig.rt).as_deref(), Some(EMPTY), "never read");
    assert!(element(&rig.rt, LIST).is_some());

    // Read in full with no session, then out of reach: its last read is out
    // of date.
    let (mut rig, _) = this_computer_and_a();
    rig.pair("fb", B);
    rig.until("all empty", |rig| {
        rig.status(1, B) == Some(ScopeStatus::Complete) && notice(&rig.rt).as_deref() == Some(EMPTY)
    });
    rig.link("fb", None);
    rig.until("B out of date", |rig| {
        rig.status(1, B) == Some(ScopeStatus::Stale)
    });
    rig.settle();
    assert_ne!(notice(&rig.rt).as_deref(), Some(EMPTY), "out of date");
}

#[test]
fn a_computer_that_lost_its_proof_while_still_claimed_is_never_taken_for_one_with_no_sessions() {
    let cases: [(&str, Inventory); 6] = [
        ("its box id gone", &[("fa", Some(A)), ("fb", None)]),
        ("its box id no id", &[("fa", Some(A)), ("fb", Some("zz"))]),
        (
            "a second pairing names it",
            &[("fa", Some(A)), ("fb", Some(B)), ("fc", Some(B))],
        ),
        (
            "its pairing names another computer too",
            &[("fa", Some(A)), ("fb", Some(B)), ("fb", Some(C))],
        ),
        (
            "a pairing with no fingerprint names it",
            &[("fa", Some(A)), ("", Some(B))],
        ),
        (
            "its pairing names this computer",
            &[("fa", Some(A)), ("fb", Some(HERE))],
        ),
    ];
    for (case, inventory) in cases {
        let (mut rig, _) = this_computer_and_a();
        let b = rig.pair("fb", B);
        rig.until("all read, none with a session", |rig| {
            rig.status(1, B) == Some(ScopeStatus::Complete)
                && notice(&rig.rt).as_deref() == Some(EMPTY)
        });
        let sent = b.script.sent();
        rig.inventory(inventory);
        rig.until(case, |rig| {
            rig.record(B).last() == Some(&Standing::Unavailable)
        });
        rig.settle();
        assert!(!rig.record(B).contains(&Standing::Exit), "{case}");
        assert!(
            rig.rail(1).unwrap().owners.contains_key(&key(B)),
            "{case}: still listed"
        );
        assert_ne!(notice(&rig.rt).as_deref(), Some(EMPTY), "{case}");
        assert!(element(&rig.rt, LIST).is_some(), "{case}");
        assert_eq!(b.script.sent(), sent, "{case}: B is not read again");
    }
}
