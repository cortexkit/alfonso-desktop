//! How long this desktop's shared keys live, with this computer's own
//! registration counted beside the paired computers'. Each step is the
//! rules' answer to one input: slot observations and replies are
//! constructed or recorded, and no key store, connection or real key is used.

use super::local::{
    P256_SHA, absent, answer, here, local_key, local_read, local_register, local_rules, ours,
    recorded_reply, registered, registered_status, removed, set_up, status,
    turn_off as turn_off_here,
};
use super::*;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;

/// Every computer paired now, as the caller names them.
const PAIRED: [&str; 2] = [A, B];

/// No computer paired, as when no account is signed in.
const NOTHING_PAIRED: [&str; 0] = [];

/// Something that happens to the rules between two steps of a test.
type Change = fn(&mut Rules, Instant);

fn b_absent(device: u8) -> StatusReply {
    let mut pairing = facts(B, "").pairing;
    pairing.device_fingerprint = hex::encode(&fingerprint(&[device; 32])[..16]);
    StatusReply::None(pairing)
}

fn b_idle() -> Rules {
    let mut rules = super::rules(found());
    rules.observe_links([(A, 1), (B, 1)]);
    ready(&mut rules, A, Instant::now());
    rules.observe_status(B, &b_absent(6));
    rules.observe_fresh_status(B, 1, &observed(Ok(b_absent(6))));
    absent_here(&mut rules);
    turn_off_a(&mut rules);
    rules
}

/// A report of absence from an earlier connection or device cannot release
/// the shared keys. No write to B needs to be in progress for this to matter.
#[test]
fn cleanup_needs_a_current_absence_even_if_the_other_computer_was_idle() {
    let mut rules = b_idle();
    let cleanup = rules.queue_cleanup(PAIRED).unwrap();
    rules.observe_links([(A, 1), (B, 2)]);
    assert!(
        rules.begin_cleanup(&cleanup, PAIRED).is_none(),
        "B has not answered on its new connection"
    );
    assert!(rules.queue_cleanup(PAIRED).is_none());
    let check = read(rules.read_status(B));
    rules.status_finished(&check, observed(Ok(b_absent(6))));
    assert!(rules.queue_cleanup(PAIRED).is_some());
}

#[test]
fn cleanup_waits_for_a_fresh_absence_after_the_device_key_changes() {
    let mut rules = b_idle();
    let cleanup = rules.queue_cleanup(PAIRED).unwrap();
    rules.pair(Pairing {
        device_key: [7; 32],
        ..pairing(B)
    });
    assert!(
        rules.begin_cleanup(&cleanup, PAIRED).is_none(),
        "B has not answered for the new device key"
    );
    assert!(rules.queue_cleanup(PAIRED).is_none());
    let check = read(rules.read_status(B));
    rules.status_finished(&check, observed(Ok(b_absent(7))));
    assert!(rules.queue_cleanup(PAIRED).is_some());
}

#[test]
fn a_failed_background_check_makes_an_earlier_absence_unconfirmed_for_cleanup() {
    let mut rules = b_idle();
    let cleanup = rules.queue_cleanup(PAIRED).unwrap();
    rules.observe_fresh_status(B, 1, &Err(Failure::Unreachable));
    assert!(
        rules.begin_cleanup(&cleanup, PAIRED).is_none(),
        "B's last background check failed"
    );
    assert!(rules.queue_cleanup(PAIRED).is_none());
    let check = read(rules.read_status(B));
    rules.status_finished(&check, observed(Ok(b_absent(6))));
    assert!(rules.queue_cleanup(PAIRED).is_some());
}

#[test]
fn a_background_status_read_protects_the_local_key_until_it_answers() {
    let mut rules = local_rules(Slot::HalfMade(None));
    answer(&mut rules, &absent());
    let ticket = local_key(
        set_up(&mut rules, Instant::now()),
        KeyAction::RepairHalfMade(None),
    );
    let check = local_read(rules.read_local_status());
    assert!(
        !rules.begin_local_key(&ticket, NOTHING_PAIRED),
        "the latest local check has not answered yet"
    );
    rules.local_status_finished(&check, status(&absent()));
    assert!(rules.prepare_local_setup().is_some());
}

/// The saved reply a look at the store applies again is not a fresh
/// answer, and B's background read still out leaves what B holds
/// unanswered; only B's next answer over its link, for this device, frees
/// the keys.
#[test]
fn a_saved_reply_or_a_read_still_out_keeps_the_keys_until_b_answers() {
    let mut rules = b_idle();
    rules.observe_links([(A, 1), (B, 2)]);
    rules.observe_keys(found());
    rules.observe_status(B, &b_absent(6));
    assert!(rules.queue_cleanup(PAIRED).is_none());
    rules.observe_fresh_status(B, 1, &observed(Ok(b_absent(6))));
    assert!(
        rules.queue_cleanup(PAIRED).is_none(),
        "an answer over the replaced link"
    );
    rules.observe_status_read(B, 2);
    rules.observe_fresh_status(B, 2, &observed(Ok(b_absent(7))));
    assert!(
        rules.queue_cleanup(PAIRED).is_none(),
        "an absence for another device"
    );
    rules.observe_status_read(B, 2);
    assert!(rules.queue_cleanup(PAIRED).is_none(), "a read out");
    rules.observe_fresh_status(B, 2, &observed(Ok(b_absent(6))));
    let cleanup = rules
        .queue_cleanup(PAIRED)
        .expect("a fresh matching absence");

    // A background read sent after the deletion was planned keeps the keys
    // when the deletion begins.
    rules.observe_status_read(B, 2);
    assert!(rules.begin_cleanup(&cleanup, PAIRED).is_none());
    nothing_deleted(&rules, &found(), "a read out as it began");
}

/// A set up through the vault over link 1; B said afresh over its link 1,
/// and this computer's own Connected Devices over its connection, that they
/// hold no registration of this desktop's key.
fn only_a() -> Rules {
    let mut rules = super::rules(found());
    rules.observe_links([(A, 1), (B, 1)]);
    ready(&mut rules, A, Instant::now());
    none_there(&mut rules, B);
    absent_here(&mut rules);
    rules
}

/// Turn off A, settled as removed there.
fn turn_off_a(rules: &mut Rules) {
    let ticket = turn_off(rules, A, Instant::now());
    assert!(rules.remove_finished(&ticket, Ok(RemoveReply::Removed)));
}

fn missing() -> Keys {
    Keys {
        approval: Slot::Missing,
        deposit: Slot::Missing,
    }
}

fn half_made(kind: KeyKind) -> Keys {
    match kind {
        KeyKind::Approval => Keys {
            approval: Slot::HalfMade(None),
            ..found()
        },
        KeyKind::Deposit => Keys {
            deposit: Slot::HalfMade(None),
            ..found()
        },
    }
}

fn registered_on(computer: &str) -> StatusReply {
    StatusReply::Registered(facts(computer, APPROVAL_SHA))
}

/// Nothing deleted or about to be: no deletion is planned or under way and
/// the slots are as `keys` says.
fn nothing_deleted(rules: &Rules, keys: &Keys, case: &str) {
    assert!(
        rules.deletion.is_none(),
        "{case}: a deletion is still planned"
    );
    assert_eq!(&rules.keys, keys, "{case}");
}

/// Set-up on `computer`, pressed and authorized, refused for the half-made
/// key with nothing started.
fn repair_refused(rules: &mut Rules, computer: &str, now: Instant, case: &str) {
    assert_eq!(rules.step(computer), Step::Nothing, "{case}");
    let prepared = rules.prepare_setup(computer).expect(case);
    let mut gate = Gate::settled(now);
    gate.authorize(prepared.operation(), Press::Direct, now)
        .unwrap();
    assert_eq!(
        rules.start_setup(prepared, &mut gate, now).err(),
        Some(SetupError::Key(KeyFailure::Backend)),
        "{case}"
    );
    assert!(rules.records[computer].pending.is_none(), "{case}");
    assert_eq!(rules.setup_failure(computer), Some(KeyFailure::Backend));
}

#[test]
fn the_last_turn_off_deletes_the_keys_once_nothing_uses_them() {
    let now = Instant::now();
    let mut rules = only_a();
    let drawn_here = rules.prepare_local_setup().expect("Set up offered here");
    turn_off_a(&mut rules);
    let drawn_on_a = rules.prepare_setup(A).expect("Set up offered on A");
    let cleanup = rules.queue_cleanup(PAIRED).expect("nothing uses the keys");
    assert!(
        rules.queue_cleanup(PAIRED).is_none(),
        "one deletion at a time"
    );
    assert_eq!(
        rules.begin_cleanup(&cleanup, PAIRED),
        Some(found()),
        "it deletes exactly the keys it was planned for"
    );
    assert!(
        rules.begin_cleanup(&cleanup, PAIRED).is_none(),
        "it begins once"
    );

    // While the store work is out, no row starts a set-up.
    assert!(rules.prepare_setup(A).is_none());
    assert!(rules.prepare_setup(B).is_none());
    assert!(rules.prepare_local_setup().is_none());
    assert!(rules.queue_cleanup(PAIRED).is_none());

    // Another deletion's report, from other rules, ends nothing here.
    let mut other = only_a();
    turn_off_a(&mut other);
    let foreign = other.queue_cleanup(PAIRED).unwrap();
    rules.cleanup_finished(&foreign, missing());
    assert!(rules.deleting());
    assert_eq!(rules.keys, found());

    // The look after it says both keys are gone. Set-up starts from that
    // look: presses drawn on the deleted keys start nothing, and a fresh
    // press makes a new key.
    rules.cleanup_finished(&cleanup, missing());
    assert!(!rules.deleting());
    assert!(rules.deletion.is_none());
    assert_eq!(rules.keys, missing());
    let mut gate = Gate::settled(now);
    gate.authorize(drawn_here.operation(), Press::Direct, now)
        .unwrap();
    assert_eq!(
        rules.start_local(drawn_here, &mut gate, now).err(),
        Some(SetupError::Stale)
    );
    let mut gate = Gate::settled(now);
    gate.authorize(drawn_on_a.operation(), Press::Direct, now)
        .unwrap();
    assert!(rules.start_setup(drawn_on_a, &mut gate, now).is_err());
    assert!(rules.records[A].pending.is_none());
    assert_eq!(rules.local_state(), Some(LocalState::Off));
    assert_eq!(
        rules.prepare_local_setup().unwrap().operation().choice,
        "new key"
    );
    key(
        start(&mut rules, A, now),
        KeyKind::Approval,
        KeyAction::MakeIfAbsent,
    );
}

#[test]
fn a_registration_here_a_request_or_an_unverified_status_keeps_the_keys() {
    let now = Instant::now();
    let changes: &[(&str, Change)] = &[
        ("registered here", |rules, _| {
            answer(rules, &registered_status(APPROVAL_SHA))
        }),
        ("another key registered here", |rules, _| {
            answer(rules, &registered_status(P256_SHA))
        }),
        ("set-up's key work out here", |rules, now| {
            rules.observe_keys(Keys {
                approval: Slot::Missing,
                ..found()
            });
            local_key(set_up(rules, now), KeyAction::MakeIfAbsent);
        }),
        ("a registration out here", |rules, now| {
            local_register(set_up(rules, now));
        }),
        ("a typed confirmation waiting here", |rules, now| {
            let (ticket, _) = local_register(set_up(rules, now));
            let typed = registered(&recorded_reply("typed_challenge"));
            assert!(rules.local_register_finished(&ticket, typed, now).is_none());
            assert_eq!(rules.local_state(), Some(LocalState::Confirming));
        }),
        ("a removal out here", |rules, now| {
            answer(rules, &registered_status(APPROVAL_SHA));
            turn_off_here(rules, now);
        }),
        ("a lost removal here, its read failed", |rules, now| {
            answer(rules, &registered_status(APPROVAL_SHA));
            let ticket = turn_off_here(rules, now);
            let read = local_read(rules.local_remove_finished(&ticket, Err(Failure::Malformed)));
            rules.local_status_finished(&read, Err(Failure::Unreachable));
            assert_eq!(rules.local_state(), Some(LocalState::Unconfirmed));
        }),
        ("a read out here", |rules, _| {
            local_read(rules.read_local_status());
        }),
        ("the read here failed", |rules, _| {
            let read = local_read(rules.read_local_status());
            rules.local_status_finished(&read, Err(Failure::Unreachable));
        }),
        ("a new connection here, not read yet", |rules, _| {
            rules.observe_local_target(Some(here(2)))
        }),
        ("no connection here", |rules, _| {
            rules.observe_local_target(None)
        }),
        ("B re-paired, not read yet", |rules, _| {
            rules.pair(Pairing {
                pairing_id: "replacement".into(),
                ..pairing(B)
            })
        }),
        ("B's read failed", |rules, _| {
            let check = read(rules.read_status(B));
            rules.status_finished(&check, Err(Failure::Unreachable));
        }),
        ("B's read out", |rules, _| {
            read(rules.read_status(B));
        }),
        ("B's set-up out", |rules, now| {
            confirm(start(rules, B, now));
        }),
        ("a typed confirmation waiting on B", |rules, now| {
            let (ticket, _) = confirm(start(rules, B, now));
            let typed = Err(Failure::Refused(confirmation_needed()));
            assert!(rules.confirm_finished(&ticket, typed, now).is_none());
            assert!(rules.confirmation_summary(B).is_some());
        }),
        ("B registered", |rules, _| {
            rules.observe_status(B, &registered_on(B))
        }),
    ];
    // Each happens while the last Turn off is out, which then settles.
    for (case, change) in changes {
        let mut rules = only_a();
        let removal = turn_off(&mut rules, A, now);
        change(&mut rules, now);
        assert!(
            rules.remove_finished(&removal, Ok(RemoveReply::Removed)),
            "{case}"
        );
        let keys = rules.keys.clone();
        assert!(rules.queue_cleanup(PAIRED).is_none(), "{case}");
        nothing_deleted(&rules, &keys, case);
    }

    // A computer paired with no record yet counts too.
    let mut rules = only_a();
    turn_off_a(&mut rules);
    assert!(rules.queue_cleanup([A, B, "third"]).is_none());
    // With every one of them known to hold none, the deletion is planned.
    assert!(rules.queue_cleanup(PAIRED).is_some());

    // Slots that can't be read, or that hold nothing, give nothing to delete.
    for keys in [
        Keys {
            approval: Slot::Blocked(KeyFailure::LockedOrUnavailable),
            ..found()
        },
        Keys {
            deposit: Slot::Blocked(KeyFailure::Backend),
            ..found()
        },
        missing(),
    ] {
        let mut rules = only_a();
        turn_off_a(&mut rules);
        rules.observe_keys(keys.clone());
        assert!(rules.queue_cleanup(PAIRED).is_none(), "{keys:?}");
        nothing_deleted(&rules, &keys, "unreadable or empty");
    }
}

#[test]
fn a_planned_deletion_deletes_nothing_once_something_uses_the_keys() {
    let now = Instant::now();
    let changes: &[(&str, Change)] = &[
        ("Set up here", |rules, now| {
            local_register(set_up(rules, now));
        }),
        ("Set up on A again", |rules, now| {
            confirm(start(rules, A, now));
        }),
        ("Set up on B", |rules, now| {
            confirm(start(rules, B, now));
        }),
        ("registered here, read", |rules, _| {
            answer(rules, &registered_status(APPROVAL_SHA))
        }),
        ("the read here failed", |rules, _| {
            let read = local_read(rules.read_local_status());
            rules.local_status_finished(&read, Err(Failure::Unreachable));
        }),
        ("a new connection here", |rules, _| {
            rules.observe_local_target(Some(here(2)))
        }),
        ("B registered, read", |rules, _| {
            rules.observe_status(B, &registered_on(B))
        }),
        ("B re-paired", |rules, _| {
            rules.pair(Pairing {
                pairing_id: "replacement".into(),
                ..pairing(B)
            })
        }),
        ("B's static key changed", |rules, _| {
            rules.pair(Pairing {
                remote_static_key: "changed-static-key".into(),
                ..pairing(B)
            })
        }),
        ("a computer paired since", |rules, _| {
            rules.pair(pairing("third"))
        }),
        ("the approval key replaced", |rules, _| {
            rules.observe_keys(Keys {
                approval: Slot::Found(alternate_approval()),
                ..found()
            })
        }),
        ("the slots unreadable", |rules, _| {
            rules.observe_keys(Keys {
                approval: Slot::Blocked(KeyFailure::LockedOrUnavailable),
                ..found()
            })
        }),
    ];
    for (case, change) in changes {
        let mut rules = only_a();
        turn_off_a(&mut rules);
        let cleanup = rules.queue_cleanup(PAIRED).expect(case);
        change(&mut rules, now);
        let keys = rules.keys.clone();
        assert!(rules.begin_cleanup(&cleanup, PAIRED).is_none(), "{case}");
        assert!(!rules.deleting(), "{case}");
        nothing_deleted(&rules, &keys, case);
        assert!(rules.begin_cleanup(&cleanup, PAIRED).is_none(), "{case}");
    }

    // A computer paired since the deletion was planned, named as it begins.
    let mut rules = only_a();
    turn_off_a(&mut rules);
    let cleanup = rules.queue_cleanup(PAIRED).unwrap();
    assert!(rules.begin_cleanup(&cleanup, [A, B, "third"]).is_none());
    nothing_deleted(&rules, &found(), "paired since");

    // Set up here while the deletion waits: the registration names the key
    // the slot still holds, and it keeps the keys from then on.
    let mut rules = only_a();
    turn_off_a(&mut rules);
    let cleanup = rules.queue_cleanup(PAIRED).unwrap();
    let (ticket, params) = local_register(set_up(&mut rules, now));
    assert_eq!(
        params["public_key_b64url"],
        URL_SAFE_NO_PAD.encode(approval().public())
    );
    assert!(rules.begin_cleanup(&cleanup, PAIRED).is_none());
    let read = local_read(rules.local_register_finished(
        &ticket,
        registered(&recorded_reply("register")),
        now,
    ));
    rules.local_status_finished(&read, status(&registered_status(APPROVAL_SHA)));
    assert_eq!(rules.local_state(), Some(LocalState::On));
    nothing_deleted(&rules, &found(), "set up here");
    assert!(rules.queue_cleanup(PAIRED).is_none());
}

#[test]
fn set_up_on_one_row_never_repairs_a_half_made_key_another_relies_on() {
    let now = Instant::now();

    // Set-up on A, with this computer and B as the others.
    let others: &[(&str, Change)] = &[
        ("nothing read over a new connection here", |rules, _| {
            rules.observe_local_target(Some(here(2)))
        }),
        ("no connection here", |rules, _| {
            rules.observe_local_target(None)
        }),
        ("the read here failed", |rules, _| {
            let read = local_read(rules.read_local_status());
            rules.local_status_finished(&read, Err(Failure::Unreachable));
        }),
        ("a read out here", |rules, _| {
            local_read(rules.read_local_status());
        }),
        ("registered here", |rules, _| {
            answer(rules, &registered_status(APPROVAL_SHA))
        }),
        ("B registered", |rules, _| {
            rules.observe_status(B, &registered_on(B))
        }),
        ("B not read", |rules, _| {
            rules.pair(Pairing {
                pairing_id: "replacement".into(),
                ..pairing(B)
            })
        }),
        ("B's read out", |rules, _| {
            read(rules.check_again(B));
        }),
        ("B's background read out", |rules, _| {
            rules.observe_status_read(B, 1)
        }),
        ("B's background read failed", |rules, _| {
            rules.observe_fresh_status(B, 1, &Err(Failure::Unreachable))
        }),
        ("B's link replaced", |rules, _| {
            rules.observe_links([(B, 2)]);
        }),
        ("B's device key changed", |rules, _| {
            rules.pair(Pairing {
                device_key: [7; 32],
                ..pairing(B)
            })
        }),
    ];
    for kind in [KeyKind::Approval, KeyKind::Deposit] {
        let alone = || {
            let mut rules = super::rules(half_made(kind));
            none_there(&mut rules, B);
            absent_here(&mut rules);
            rules
        };
        let mut rules = alone();
        assert_eq!(rules.step(A), Step::MakeKey);
        key(
            start(&mut rules, A, now),
            kind,
            KeyAction::RepairHalfMade(None),
        );
        for (case, change) in others {
            let mut rules = alone();
            change(&mut rules, now);
            repair_refused(&mut rules, A, now, case);
        }
    }
    // A registration out here relies on the approval key it names, which a
    // deposit repair on A would not touch, but it is still out: refused.
    let mut rules = super::rules(half_made(KeyKind::Deposit));
    none_there(&mut rules, B);
    absent_here(&mut rules);
    local_register(set_up(&mut rules, now));
    repair_refused(&mut rules, A, now, "a registration out here");

    // Set-up here, with A and B as the others.
    let alone = || {
        let mut rules = super::rules(half_made(KeyKind::Approval));
        none_there(&mut rules, A);
        none_there(&mut rules, B);
        absent_here(&mut rules);
        rules
    };
    let mut rules = alone();
    assert_eq!(rules.local_state(), Some(LocalState::Off));
    local_key(set_up(&mut rules, now), KeyAction::RepairHalfMade(None));
    let others: &[(&str, Change)] = &[
        ("A registered", |rules, _| {
            rules.observe_status(A, &registered_on(A))
        }),
        ("A not read", |rules, _| {
            rules.pair(Pairing {
                pairing_id: "replacement".into(),
                ..pairing(A)
            })
        }),
        ("A's read out", |rules, _| {
            read(rules.check_again(A));
        }),
        ("A's repair out", |rules, now| {
            key(
                start(rules, A, now),
                KeyKind::Approval,
                KeyAction::RepairHalfMade(None),
            );
        }),
    ];
    for (case, change) in others {
        let mut rules = alone();
        change(&mut rules, now);
        assert_eq!(
            rules.local_state(),
            Some(LocalState::KeyUnavailable),
            "{case}"
        );
        assert!(rules.prepare_local_setup().is_none(), "{case}");
    }
}

#[test]
fn a_planned_repair_deletes_nothing_once_the_key_is_relied_on_or_whole() {
    let now = Instant::now();

    // A's repair, planned while nothing else relied on the half-made key.
    let planned = || {
        let mut rules = super::rules(half_made(KeyKind::Approval));
        none_there(&mut rules, B);
        absent_here(&mut rules);
        let ticket = key(
            start(&mut rules, A, now),
            KeyKind::Approval,
            KeyAction::RepairHalfMade(None),
        );
        (rules, ticket)
    };
    let (mut rules, ticket) = planned();
    assert!(rules.begin_key(&ticket, PAIRED));
    let (_, plan) = confirm(rules.key_finished(&ticket, Ok(MadeKey::Approval(approval()))));
    assert_confirm_params(&plan, A, &approval());

    let changes: &[(&str, Change)] = &[
        ("registered here, read", |rules, _| {
            answer(rules, &registered_status(APPROVAL_SHA))
        }),
        ("the read here failed", |rules, _| {
            let read = local_read(rules.read_local_status());
            rules.local_status_finished(&read, Err(Failure::Unreachable));
        }),
        ("a new connection here", |rules, _| {
            rules.observe_local_target(Some(here(2)))
        }),
        ("B registered, read", |rules, _| {
            rules.observe_status(B, &registered_on(B))
        }),
        ("B re-paired", |rules, _| {
            rules.pair(Pairing {
                pairing_id: "replacement".into(),
                ..pairing(B)
            })
        }),
        ("the key made whole", |rules, _| rules.observe_keys(found())),
        ("the slot unreadable", |rules, _| {
            rules.observe_keys(Keys {
                approval: Slot::Blocked(KeyFailure::LockedOrUnavailable),
                ..found()
            })
        }),
        ("a read out here", |rules, _| {
            local_read(rules.read_local_status());
        }),
        ("B's background read out", |rules, _| {
            rules.observe_status_read(B, 1)
        }),
        ("B's background read failed", |rules, _| {
            rules.observe_fresh_status(B, 1, &Err(Failure::Unreachable))
        }),
        ("B's link replaced", |rules, _| {
            rules.observe_links([(B, 2)]);
        }),
        ("B's device key changed", |rules, _| {
            rules.pair(Pairing {
                device_key: [7; 32],
                ..pairing(B)
            })
        }),
    ];
    for (case, change) in changes {
        let (mut rules, ticket) = planned();
        change(&mut rules, now);
        assert!(!rules.begin_key(&ticket, PAIRED), "{case}");
        assert!(rules.records[A].pending.is_none(), "{case}");
        assert!(rules.busy(A).is_none(), "{case}");
        assert!(
            rules
                .key_finished(&ticket, Ok(MadeKey::Approval(approval())))
                .is_none(),
            "{case}: settled, with nothing made or sent"
        );
        assert!(!rules.begin_key(&ticket, PAIRED), "{case}");
    }

    // A computer paired now with no record here, named as the repair begins.
    let (mut rules, ticket) = planned();
    assert!(!rules.begin_key(&ticket, [A, B, "third"]));
    assert!(rules.records[A].pending.is_none());
    assert_eq!(rules.setup_failure(A), Some(KeyFailure::Backend));

    // After B's background read failed, A's set-up repairs nothing until B
    // says afresh that it holds none; then a repair goes ahead.
    let mut rules = super::rules(half_made(KeyKind::Approval));
    none_there(&mut rules, B);
    absent_here(&mut rules);
    rules.observe_fresh_status(B, 1, &Err(Failure::Unreachable));
    repair_refused(&mut rules, A, now, "B's read failed");
    none_there(&mut rules, B);
    let ticket = key(
        start(&mut rules, A, now),
        KeyKind::Approval,
        KeyAction::RepairHalfMade(None),
    );
    assert!(rules.begin_key(&ticket, PAIRED));

    // Making a key deletes nothing, so it goes ahead whatever is read meanwhile.
    let mut rules = super::rules(Keys {
        approval: Slot::Missing,
        ..found()
    });
    let ticket = key(
        start(&mut rules, A, now),
        KeyKind::Approval,
        KeyAction::MakeIfAbsent,
    );
    rules.observe_status(B, &registered_on(B));
    assert!(rules.begin_key(&ticket, PAIRED));

    // The repair here, planned on a fresh absence with nothing paired.
    let here_key = Keys {
        approval: Slot::Found(ours()),
        deposit: Slot::Missing,
    };
    let planned = || {
        let mut rules = local_rules(Slot::HalfMade(None));
        answer(&mut rules, &absent());
        let ticket = local_key(set_up(&mut rules, now), KeyAction::RepairHalfMade(None));
        (rules, ticket)
    };
    let (mut rules, ticket) = planned();
    answer(&mut rules, &absent());
    assert!(
        rules.begin_local_key(&ticket, NOTHING_PAIRED),
        "the same absence read again"
    );
    rules.observe_keys(here_key.clone());
    local_register(rules.local_key_finished(&ticket, Ok(MadeKey::Approval(ours()))));

    let changes: &[(&str, Change)] = &[
        ("a computer paired since", |rules, _| rules.pair(pairing(A))),
        ("registered here, read", |rules, _| {
            answer(rules, &registered_status(P256_SHA))
        }),
        ("the read here failed", |rules, _| {
            let read = local_read(rules.read_local_status());
            rules.local_status_finished(&read, Err(Failure::Unreachable));
        }),
        ("the key made whole", |rules, _| {
            rules.observe_keys(Keys {
                approval: Slot::Found(ours()),
                deposit: Slot::Missing,
            })
        }),
        ("the key gone", |rules, _| {
            rules.observe_keys(Keys {
                approval: Slot::Missing,
                deposit: Slot::Missing,
            })
        }),
        ("a new connection here", |rules, _| {
            rules.observe_local_target(Some(here(2)))
        }),
    ];
    for (case, change) in changes {
        let (mut rules, ticket) = planned();
        change(&mut rules, now);
        assert!(!rules.begin_local_key(&ticket, NOTHING_PAIRED), "{case}");
        assert_ne!(rules.local_state(), Some(LocalState::SettingUp), "{case}");
        rules.observe_keys(here_key.clone());
        assert!(
            rules
                .local_key_finished(&ticket, Ok(MadeKey::Approval(ours())))
                .is_none(),
            "{case}: settled, with nothing made or sent"
        );
    }

    // The repair here beside B, which said afresh that it holds none.
    let beside_b = || {
        let mut rules = local_rules(Slot::HalfMade(None));
        rules.pair(pairing(B));
        none_there(&mut rules, B);
        answer(&mut rules, &absent());
        let ticket = local_key(set_up(&mut rules, now), KeyAction::RepairHalfMade(None));
        (rules, ticket)
    };
    let (mut rules, ticket) = beside_b();
    assert!(rules.begin_local_key(&ticket, [B]));
    let changes: &[(&str, Change)] = &[
        ("B's background read out", |rules, _| {
            rules.observe_status_read(B, 1)
        }),
        ("B's background read failed", |rules, _| {
            rules.observe_fresh_status(B, 1, &Err(Failure::Unreachable))
        }),
        ("B's link replaced", |rules, _| {
            rules.observe_links([(B, 2)]);
        }),
    ];
    for (case, change) in changes {
        let (mut rules, ticket) = beside_b();
        change(&mut rules, now);
        assert!(!rules.begin_local_key(&ticket, [B]), "{case}");
    }
    let (mut rules, ticket) = beside_b();
    assert!(
        !rules.begin_local_key(&ticket, [B, "third"]),
        "a computer paired now with no record here"
    );
    assert_ne!(rules.local_state(), Some(LocalState::SettingUp));
}

#[test]
fn a_deletion_or_repair_never_runs_beside_other_key_work() {
    let now = Instant::now();

    // Key work out for A: no deletion is planned.
    let mut rules = only_a();
    turn_off_a(&mut rules);
    rules.observe_keys(Keys {
        approval: Slot::Missing,
        ..found()
    });
    let ticket = key(
        start(&mut rules, A, now),
        KeyKind::Approval,
        KeyAction::MakeIfAbsent,
    );
    assert!(rules.queue_cleanup(PAIRED).is_none());
    assert!(rules.begin_key(&ticket, PAIRED));

    // A repair out for A: no other row repairs, and nothing is deleted.
    let mut rules = super::rules(half_made(KeyKind::Approval));
    none_there(&mut rules, B);
    absent_here(&mut rules);
    key(
        start(&mut rules, A, now),
        KeyKind::Approval,
        KeyAction::RepairHalfMade(None),
    );
    assert_eq!(rules.local_state(), Some(LocalState::KeyUnavailable));
    assert!(rules.prepare_local_setup().is_none());
    repair_refused(&mut rules, B, now, "A's repair out");
    assert!(rules.queue_cleanup(PAIRED).is_none());

    // A repair out here: no paired row repairs.
    let mut rules = super::rules(half_made(KeyKind::Approval));
    none_there(&mut rules, A);
    none_there(&mut rules, B);
    absent_here(&mut rules);
    let here_repair = local_key(set_up(&mut rules, now), KeyAction::RepairHalfMade(None));
    repair_refused(&mut rules, A, now, "a repair out here");
    assert!(rules.queue_cleanup(PAIRED).is_none());
    assert!(rules.begin_local_key(&here_repair, PAIRED));

    // While the keys are being deleted, no repair or key work starts.
    let mut rules = super::rules(half_made(KeyKind::Deposit));
    none_there(&mut rules, A);
    none_there(&mut rules, B);
    absent_here(&mut rules);
    let cleanup = rules.queue_cleanup(PAIRED).unwrap();
    assert_eq!(
        rules.begin_cleanup(&cleanup, PAIRED),
        Some(half_made(KeyKind::Deposit))
    );
    assert!(rules.prepare_setup(A).is_none());
    assert_eq!(rules.step(A), Step::Nothing);
    assert!(rules.prepare_local_setup().is_none());
}

#[test]
fn set_ups_here_and_on_a_paired_computer_share_one_key_and_turn_off_alone() {
    let now = Instant::now();
    let mut rules = super::rules(Keys {
        approval: Slot::Missing,
        ..found()
    });
    none_there(&mut rules, B);
    absent_here(&mut rules);

    // Both set-ups make the missing key at once; making deletes nothing,
    // so both go ahead, and both bind the one key the store made.
    let here_key = local_key(set_up(&mut rules, now), KeyAction::MakeIfAbsent);
    let on_a = key(
        start(&mut rules, A, now),
        KeyKind::Approval,
        KeyAction::MakeIfAbsent,
    );
    assert!(rules.begin_local_key(&here_key, PAIRED));
    assert!(rules.begin_key(&on_a, PAIRED));
    let (on_a, plan) = confirm(rules.key_finished(&on_a, Ok(MadeKey::Approval(approval()))));
    assert_confirm_params(&plan, A, &approval());
    let (here_register, params) =
        local_register(rules.local_key_finished(&here_key, Ok(MadeKey::Approval(approval()))));
    assert_eq!(
        params["public_key_b64url"],
        URL_SAFE_NO_PAD.encode(approval().public())
    );

    // Both registered.
    let (vault_ticket, _) = finish_confirm(&mut rules, &on_a, now);
    let check = read(rules.vault_finished(&vault_ticket, Ok(PhoneKeysReply::Stored)));
    rules.status_finished(&check, observed(Ok(registered_on(A))));
    let read_here = local_read(rules.local_register_finished(
        &here_register,
        registered(&recorded_reply("register")),
        now,
    ));
    rules.local_status_finished(&read_here, status(&registered_status(APPROVAL_SHA)));
    assert_eq!(rules.local_state(), Some(LocalState::On));
    assert!(rules.presence_binding(A).is_some());

    // The last paired Turn off keeps the keys this computer still uses.
    turn_off_a(&mut rules);
    assert!(rules.queue_cleanup(PAIRED).is_none());
    nothing_deleted(&rules, &found(), "registered here");

    // Turn off here removes only this computer's registration: one removal,
    // one read, and the keys stay with nothing planned to delete them.
    let removal = turn_off_here(&mut rules, now);
    let read_here =
        local_read(rules.local_remove_finished(&removal, removed(&recorded_reply("remove"))));
    rules.local_status_finished(&read_here, status(&absent()));
    assert_eq!(rules.local_state(), Some(LocalState::Off));
    nothing_deleted(&rules, &found(), "turned off here");
    assert_eq!(
        rules.connected_devices(A),
        Some(ConnectedDevices::NotRegistered)
    );
}

#[test]
fn this_computer_alone_sets_up_and_turns_off_with_no_account_or_pairing() {
    let now = Instant::now();
    // No account signed in, so nothing is paired: rules with no records.
    let mut rules = local_rules(Slot::Missing);
    answer(&mut rules, &absent());
    let made = local_key(set_up(&mut rules, now), KeyAction::MakeIfAbsent);
    assert!(rules.begin_local_key(&made, NOTHING_PAIRED));
    let here_key = Keys {
        approval: Slot::Found(ours()),
        deposit: Slot::Missing,
    };
    rules.observe_keys(here_key.clone());
    let (ticket, _) =
        local_register(rules.local_key_finished(&made, Ok(MadeKey::Approval(ours()))));
    let read = local_read(rules.local_register_finished(
        &ticket,
        registered(&recorded_reply("register")),
        now,
    ));
    rules.local_status_finished(&read, status(&registered_status(P256_SHA)));
    assert_eq!(rules.local_state(), Some(LocalState::On));

    let removal = turn_off_here(&mut rules, now);
    let read =
        local_read(rules.local_remove_finished(&removal, removed(&recorded_reply("remove"))));
    rules.local_status_finished(&read, status(&absent()));
    assert_eq!(rules.local_state(), Some(LocalState::Off));
    nothing_deleted(&rules, &here_key, "turned off with nothing paired");

    // With nothing paired, a half-made key here is this computer's alone to
    // repair.
    let mut rules = local_rules(Slot::HalfMade(None));
    answer(&mut rules, &absent());
    let repair = local_key(set_up(&mut rules, now), KeyAction::RepairHalfMade(None));
    assert!(rules.begin_local_key(&repair, NOTHING_PAIRED));
}

#[test]
fn a_changed_pairing_device_or_connection_keeps_the_keys_until_a_fresh_read() {
    let now = Instant::now();
    type Recheck = fn(&mut Rules);
    let changes: &[(&str, Change, Recheck)] = &[
        (
            "B re-paired",
            |rules, _| {
                rules.pair(Pairing {
                    pairing_id: "replacement".into(),
                    ..pairing(B)
                })
            },
            |rules| none_there(rules, B),
        ),
        (
            "B's static key changed",
            |rules, _| {
                rules.pair(Pairing {
                    remote_static_key: "changed-static-key".into(),
                    ..pairing(B)
                })
            },
            |rules| none_there(rules, B),
        ),
        (
            "B's link replaced, same computer",
            |rules, _| {
                rules.observe_links([(A, 1), (B, 2)]);
            },
            |rules| none_there(rules, B),
        ),
        (
            "B's device key changed",
            |rules, _| {
                rules.pair(Pairing {
                    device_key: [7; 32],
                    ..pairing(B)
                })
            },
            |rules| none_there(rules, B),
        ),
        (
            "B's absence then read for the old device key",
            |rules, _| {
                let old_device = none_for(rules, B);
                rules.pair(Pairing {
                    device_key: [7; 32],
                    ..pairing(B)
                });
                rules.observe_status(B, &old_device);
                rules.observe_fresh_status(B, 1, &observed(Ok(old_device)));
            },
            |rules| none_there(rules, B),
        ),
        (
            "B's cached absence applied again after its link changed",
            |rules, _| {
                let cached = none_for(rules, B);
                rules.observe_links([(A, 1), (B, 2)]);
                // A look at the store applies the saved reply again.
                rules.observe_keys(found());
                rules.observe_status(B, &cached);
            },
            |rules| none_there(rules, B),
        ),
        (
            "B's background read failed",
            |rules, _| rules.observe_fresh_status(B, 1, &Err(Failure::Unreachable)),
            |rules| none_there(rules, B),
        ),
        (
            "B's background read out",
            |rules, _| rules.observe_status_read(B, 1),
            |rules| none_there(rules, B),
        ),
        (
            "a new connection here",
            |rules, _| rules.observe_local_target(Some(here(2))),
            |rules| answer(rules, &absent()),
        ),
        (
            "the connection here dropped and came back",
            |rules, _| {
                rules.observe_local_target(None);
                rules.observe_local_target(Some(here(2)));
            },
            |rules| answer(rules, &absent()),
        ),
        (
            "a failed read here, then a successful one",
            |rules, _| {
                let read = local_read(rules.read_local_status());
                rules.local_status_finished(&read, Err(Failure::Unreachable));
            },
            |rules| answer(rules, &absent()),
        ),
        (
            "a failed read of B, then a successful one",
            |rules, _| {
                let check = read(rules.read_status(B));
                rules.status_finished(&check, Err(Failure::Unreachable));
            },
            |rules| {
                let check = read(rules.read_status(B));
                let none = none_for(rules, B);
                rules.status_finished(&check, observed(Ok(none)));
            },
        ),
    ];
    for (case, change, recheck) in changes {
        let mut rules = only_a();
        turn_off_a(&mut rules);
        change(&mut rules, now);
        assert!(rules.queue_cleanup(PAIRED).is_none(), "{case}");
        nothing_deleted(&rules, &found(), case);
        recheck(&mut rules);
        assert!(
            rules.queue_cleanup(PAIRED).is_some(),
            "{case}: a fresh read says nothing uses the keys"
        );
    }

    // B's Turn off answers after B's device key or its link (same computer,
    // new binding) changed: the removal may have applied, but its answer
    // settles nothing, and the keys stay until a read over the link now
    // says B holds none.
    for case in ["device key changed", "same-id link replaced"] {
        let mut rules = super::rules(found());
        rules.observe_links([(A, 1), (B, 1)]);
        ready(&mut rules, A, now);
        ready(&mut rules, B, now);
        absent_here(&mut rules);
        turn_off_a(&mut rules);
        let removal = turn_off(&mut rules, B, now);
        if case == "device key changed" {
            rules.pair(Pairing {
                device_key: [7; 32],
                ..pairing(B)
            });
        } else {
            rules.observe_links([(A, 1), (B, 2)]);
        }
        assert!(
            !rules.remove_finished(&removal, Ok(RemoveReply::Removed)),
            "{case}: a late answer settles nothing"
        );
        assert!(rules.queue_cleanup(PAIRED).is_none(), "{case}");
        let check = read(rules.read_status(B));
        rules.status_finished(&check, observed(Ok(none_for(&rules, B))));
        assert!(rules.queue_cleanup(PAIRED).is_some(), "{case}");
    }

    // An older reply arriving after the connection here changed proves no
    // absence over the new one.
    let mut rules = only_a();
    turn_off_a(&mut rules);
    let early = local_read(rules.read_local_status());
    rules.observe_local_target(Some(here(2)));
    rules.local_status_finished(&early, status(&absent()));
    assert!(rules.queue_cleanup(PAIRED).is_none());
    answer(&mut rules, &absent());
    assert!(rules.queue_cleanup(PAIRED).is_some());

    // Nor does B's older reply, over a link since replaced.
    let mut rules = only_a();
    turn_off_a(&mut rules);
    rules.pair(Pairing {
        pairing_id: "replacement".into(),
        ..pairing(B)
    });
    let early = read(rules.read_status(B));
    rules.observe_links([(A, 1), (B, 2)]);
    rules.status_finished(&early, observed(Ok(none_for(&rules, B))));
    assert!(rules.queue_cleanup(PAIRED).is_none());
    let check = read(rules.read_status(B));
    rules.status_finished(&check, observed(Ok(none_for(&rules, B))));
    assert!(rules.queue_cleanup(PAIRED).is_some());
}
