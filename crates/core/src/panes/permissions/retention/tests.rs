use serde_json::{Value, json};

use super::super::card::{Scopes, scopes};
use super::super::recorded::{self, listing, machine, row};
use super::*;

/// A recording's inventory.
fn inventory(name: &str) -> Inventory {
    recorded::whole(&recorded::reply(name))
}

/// The recorded shared row, as the recording named reads it.
fn grant(name: &str) -> Grant {
    inventory(name).grants[0].clone()
}

/// The recorded row's identity, the same in every recording.
fn identity() -> Identity {
    grant("applied").identity().unwrap()
}

/// The two recorded computers.
fn both() -> BTreeSet<String> {
    BTreeSet::from([machine("a"), machine("b")])
}

/// What Revoke… offers for the first row of `reply`, given `removals`.
fn offered(reply: &Value, removals: &Removals) -> Option<Scopes> {
    let held = recorded::held(reply);
    scopes(&held, removals, &recorded::first(&held), true)
}

/// The identities the notices name.
fn noticed(removals: &Removals, inventory: &Inventory) -> Vec<Identity> {
    removals
        .notices(inventory)
        .into_iter()
        .map(|(identity, _)| identity.clone())
        .collect()
}

/// A list whose only module couldn't be read.
fn unreachable() -> Inventory {
    recorded::whole(&json!({
        "modules": [{"module": "plexus", "status": "unreachable"}],
        "version": "v",
    }))
}

#[test]
fn each_reply_reads_as_its_own_sentence_and_never_a_code() {
    let sentences: Vec<&str> = [
        Message::Accepted,
        Message::Unconfirmed,
        Message::Refused(ScopedRefusal::RowChanged),
        Message::Refused(ScopedRefusal::ScopeUnsupported),
        Message::Refused(ScopedRefusal::PermissionsUnavailable),
        Message::Refused(ScopedRefusal::GrantIdRequired),
        Message::Refused(ScopedRefusal::NotAProvider),
        Message::Refused(ScopedRefusal::CheckNotCompleted),
        Message::Refused(ScopedRefusal::Other),
    ]
    .into_iter()
    .map(Message::words)
    .collect();
    assert_eq!(
        sentences,
        [
            "Revoke pending",
            "Removal hasn\u{2019}t been confirmed. This permission may still be in effect.",
            "This permission changed. Review it again.",
            "This service can\u{2019}t remove the permission for the selected computers.",
            "Permissions aren\u{2019}t available right now.",
            "This permission needs a new review.",
            "That module no longer holds permissions.",
            crate::wire::permissions::CHECK_NOT_COMPLETED,
            "The service refused to remove this permission.",
        ]
    );
    assert_eq!(SENDING, "Revoking\u{2026}");
}

#[test]
fn a_lost_local_answer_cannot_outlive_a_confirmed_removal_everywhere() {
    let id = identity();
    for late in [true, false] {
        let mut removals = Removals::default();
        removals.press(
            &grant("applied"),
            RemovalScope::ThisComputer,
            BTreeSet::from([machine("a")]),
        );
        if late {
            removals.read(&inventory("removal-applied"), 1);
        }
        removals.answer(&id, Scoped::Unknown, 1);
        removals.read(&inventory("removal-applied"), 2);
        assert_eq!(removals.completed(&id), Some(&both()));
        assert!(
            !removals.unresolved(&id),
            "all computers confirmed, but a lost local receipt still says pending"
        );
        assert_eq!(removals.message(&id), None);
        let empty = inventory("removal-retention-expired");
        removals.read(&empty, 3);
        assert!(noticed(&removals, &empty).is_empty());
        assert_eq!(offered(&recorded::reply("applied"), &removals), None);
    }
}

#[test]
fn a_late_receipt_after_a_completed_row_disappears_cannot_recreate_its_removal() {
    let id = identity();
    let empty = inventory("removal-retention-expired");
    for outcome in [Scoped::Accepted(None), Scoped::Unknown] {
        let mut removals = Removals::default();
        removals.press(&grant("applied"), RemovalScope::AllComputers, both());
        removals.read(&inventory("removal-applied"), 1);
        assert_eq!(removals.completed(&id), Some(&both()));
        removals.read(&empty, 2);
        assert!(noticed(&removals, &empty).is_empty());
        removals.answer(&id, outcome, 2);
        removals.read(&empty, 3);
        assert!(
            !removals.unresolved(&id),
            "the receipt resurrected a completed operation"
        );
        assert!(noticed(&removals, &empty).is_empty());
        assert_eq!(offered(&recorded::reply("applied"), &removals), None);
    }
}

#[test]
fn a_revocation_completed_before_a_gap_does_not_show_applied_again_on_return() {
    let mut removals = Removals::default();
    removals.read(&inventory("removal-applied"), 1);
    removals.read(&inventory("removal-retention-expired"), 2);
    removals.read(&inventory("applied"), 3);
    let held = recorded::held(&recorded::reply("applied"));
    let names = super::super::computers::Machines::of(
        held.inventory.as_ref().unwrap(),
        &Default::default(),
    );
    let Some(super::super::card::SharedRow::Card(card)) =
        super::super::card::shared_row(&held, &removals, &names, &recorded::first(&held), true)
    else {
        panic!("the recorded row")
    };
    assert_eq!(card.summary, "Removed on both computers");
    assert_eq!(card.scopes, None);
    assert_eq!(card.computers.len(), 2);
    for computer in &card.computers {
        assert_eq!(
            computer.word, "Removed",
            "the expanded row disagrees with the summary"
        );
        assert_eq!(
            computer.answered_at, None,
            "the grant's time is not a removal time"
        );
    }
}

#[test]
fn a_removal_everywhere_binds_its_record_once_and_completes_on_its_set() {
    let identity = identity();
    let mut removals = Removals::default();
    removals.press(&grant("applied"), RemovalScope::AllComputers, both());
    assert_eq!(removals.message(&identity), Some("Revoking\u{2026}"));
    assert!(removals.blocks(&identity));

    removals.answer(&identity, Scoped::Accepted(None), 1);
    assert_eq!(removals.message(&identity), Some("Revoke pending"));
    assert!(removals.blocks(&identity) && removals.unresolved(&identity));

    // The list unchanged: the removal stays unresolved.
    removals.read(&inventory("applied"), 2);
    assert!(removals.blocks(&identity));
    removals.read(&inventory("kept-awaiting-removal-record"), 3);
    assert_eq!(
        removals.everywhere_of(&identity, None).unwrap().0.record(),
        None
    );
    removals.read(&inventory("kept-removal-in-progress"), 4);
    let record = removals
        .everywhere_of(&identity, None)
        .unwrap()
        .0
        .record()
        .cloned();
    assert!(record.is_some());
    assert!(removals.blocks(&identity));

    removals.read(&inventory("removal-applied"), 5);
    let (progress, frozen) = removals.everywhere_of(&identity, None).unwrap();
    assert!(progress.complete());
    assert_eq!(progress.record().cloned(), record, "bound once");
    assert_eq!(frozen, &both());
    assert_eq!(removals.completed(&identity), Some(&both()));
    assert!(!removals.blocks(&identity) && !removals.unresolved(&identity));
    assert_eq!(removals.message(&identity), None);
}

#[test]
fn a_local_removal_then_one_everywhere_and_the_identity_remembered_after() {
    let identity = identity();
    let mut removals = Removals::default();
    removals.press(
        &grant("applied"),
        RemovalScope::ThisComputer,
        BTreeSet::from([machine("a")]),
    );
    removals.answer(&identity, Scoped::Accepted(None), 1);
    assert!(removals.blocks(&identity), "until a read after the reply");
    removals.read(&inventory("kept-local-removal"), 2);
    assert_eq!(
        removals.local_of(&identity),
        Some((true, &BTreeSet::from([machine("a")])))
    );
    assert_eq!(removals.message(&identity), None);
    assert!(!removals.blocks(&identity) && !removals.unresolved(&identity));
    assert_eq!(
        offered(&recorded::reply("kept-local-removal"), &removals),
        Some(Scopes {
            this_computer: false,
            all_computers: true,
        })
    );

    removals.press(
        &grant("kept-local-removal"),
        RemovalScope::AllComputers,
        both(),
    );
    removals.answer(&identity, Scoped::Accepted(None), 2);
    removals.read(&inventory("removal-applied"), 3);
    assert_eq!(removals.completed(&identity), Some(&both()));

    // The row's retention ends: no notice, and the identity is remembered.
    removals.read(&inventory("removal-retention-expired"), 4);
    assert!(noticed(&removals, &inventory("removal-retention-expired")).is_empty());
    removals.read(&inventory("applied"), 5);
    assert_eq!(offered(&recorded::reply("applied"), &removals), None);
}

#[test]
fn a_completed_removal_is_never_offered_again_after_a_gap() {
    for gap in [inventory("removal-retention-expired"), unreachable()] {
        let mut removals = Removals::default();
        removals.read(&inventory("removal-applied"), 1);
        removals.read(&gap, 2);
        assert!(noticed(&removals, &gap).is_empty());
        removals.read(&inventory("applied"), 3);
        assert_eq!(offered(&recorded::reply("applied"), &removals), None);
        // A genuine replacement, under another approved grant, is its own.
        let mut replacement = row("applied");
        replacement["fleet"]["grant_id"] = "000000000000000000000000000000ff".into();
        assert!(offered(&listing(vec![replacement], "v"), &removals).is_some());
    }
}

#[test]
fn an_unresolved_removal_whose_row_leaves_keeps_its_notice() {
    let identity = identity();
    let empty = inventory("removal-retention-expired");
    for gap in [false, true] {
        let mut removals = Removals::default();
        removals.read(&inventory("kept-removal-in-progress"), 1);
        if gap {
            removals.read(&empty, 2);
            assert_eq!(noticed(&removals, &empty), std::slice::from_ref(&identity));
        }
        // The same grant without its removal: still nothing to review.
        removals.read(&inventory("applied"), 3);
        assert!(noticed(&removals, &inventory("applied")).is_empty());
        assert_eq!(offered(&recorded::reply("applied"), &removals), None);
        removals.read(&empty, 4);
        let notices = removals.notices(&empty);
        assert_eq!(notices.len(), 1);
        assert_eq!(notices[0].1.subject, "Hire helpers");
        // A replacement is independent, and doesn't clear the notice.
        let mut replacement = row("applied");
        replacement["fleet"]["record_digest"] = "ff".into();
        let replaced = listing(vec![replacement], "v");
        removals.read(&recorded::whole(&replaced), 5);
        assert_eq!(
            noticed(&removals, &recorded::whole(&replaced)),
            std::slice::from_ref(&identity)
        );
        assert!(offered(&replaced, &removals).is_some());
    }
}

/// The recorded row sent to three computers.
fn three() -> Value {
    let mut row = row("applied");
    row["fleet"]["computers"].as_array_mut().unwrap().push(
        json!({"machine_id": machine("c"), "name": "Cedar", "name_source": "paired",
                     "state": "applied"}),
    );
    row
}

/// [`three`] with a removal everywhere that `answered` confirmed.
fn three_removed(answered: &[&str]) -> Inventory {
    let mut row = three();
    row["revoke"] = json!({
        "scope": "all_computers",
        "record": {"id": "0000000000000000000000000000000c", "digest": "ab"},
        "computers": answered.iter().map(|last| json!({
            "machine_id": machine(last), "state": "applied", "revision": 1,
        })).collect::<Vec<_>>(),
        "complete": true,
    });
    recorded::whole(&listing(vec![row], "v"))
}

#[test]
fn a_read_during_the_send_binds_to_the_reviewed_computers() {
    let identity = three_removed(&[]).grants[0].identity().unwrap();
    let reviewed = BTreeSet::from([machine("a"), machine("b"), machine("c")]);
    let sent = recorded::whole(&listing(vec![three()], "v")).grants[0].clone();

    let mut removals = Removals::default();
    removals.press(&sent, RemovalScope::AllComputers, reviewed.clone());
    // Two of the three report complete: not the set reviewed.
    removals.read(&three_removed(&["a", "b"]), 1);
    assert_eq!(
        removals.everywhere_of(&identity, None).unwrap().1,
        &reviewed
    );
    assert!(removals.completed(&identity).is_none());
    removals.answer(&identity, Scoped::Accepted(None), 1);
    assert_eq!(removals.message(&identity), Some("Revoke pending"));
    removals.read(&three_removed(&["a", "b", "c"]), 2);
    assert_eq!(removals.completed(&identity), Some(&reviewed));

    // Complete before a late receipt: the receipt changes nothing.
    let mut removals = Removals::default();
    removals.press(&sent, RemovalScope::AllComputers, reviewed.clone());
    removals.read(&three_removed(&["a", "b", "c"]), 1);
    removals.answer(&identity, Scoped::Accepted(None), 1);
    assert_eq!(removals.completed(&identity), Some(&reviewed));
    assert!(!removals.unresolved(&identity));
    assert_eq!(removals.message(&identity), None);
}

#[test]
fn a_local_removal_never_binds_a_guessed_computer() {
    let empty = inventory("removal-retention-expired");
    // No computer is marked as this one: nothing proves the removal.
    let mut kept = row("kept-local-removal");
    kept["fleet"]["computers"][0]["this_computer"] = false.into();
    let kept = recorded::whole(&listing(vec![kept], "v"));
    let identity = kept.grants[0].identity().unwrap();
    let mut removals = Removals::default();
    removals.read(&kept, 1);
    assert!(removals.unresolved(&identity));
    removals.read(&empty, 2);
    assert_eq!(noticed(&removals, &empty), std::slice::from_ref(&identity));

    // A removal sent for one computer isn't proven by a kept row marking
    // another.
    let mut other = row("kept-local-removal");
    other["fleet"]["computers"][0]["this_computer"] = false.into();
    other["fleet"]["computers"][1]["this_computer"] = true.into();
    let other = recorded::whole(&listing(vec![other], "v"));
    let mut removals = Removals::default();
    removals.press(
        &grant("applied"),
        RemovalScope::ThisComputer,
        BTreeSet::from([machine("a")]),
    );
    removals.answer(&identity, Scoped::Accepted(None), 1);
    removals.read(&other, 2);
    assert_eq!(
        removals.local_of(&identity),
        Some((false, &BTreeSet::from([machine("a")])))
    );
    assert!(removals.unresolved(&identity));
}

#[test]
fn the_legacy_marker_holds_until_the_same_grant_lists_without_it() {
    let identity = identity();
    let mut marked = row("applied");
    marked["revoke_pending"] = json!({"requested_at_ms": 1_060_000});
    let marked = recorded::whole(&listing(vec![marked], "v"));
    let empty = inventory("removal-retention-expired");

    let mut removals = Removals::default();
    removals.read(&marked, 1);
    assert!(removals.blocks(&identity) && removals.unresolved(&identity));
    removals.read(&empty, 2);
    assert_eq!(noticed(&removals, &empty), std::slice::from_ref(&identity));
    removals.read(&inventory("applied"), 3);
    assert!(!removals.blocks(&identity));
    assert!(noticed(&removals, &empty).is_empty());

    // A scoped removal adopts it.
    let mut removals = Removals::default();
    removals.read(&marked, 1);
    removals.read(&inventory("kept-removal-in-progress"), 2);
    removals.read(&inventory("applied"), 3);
    assert!(removals.blocks(&identity), "the removal everywhere holds");
    removals.read(&inventory("removal-applied"), 4);
    assert!(!removals.blocks(&identity) && removals.completed(&identity).is_some());
}

#[test]
fn a_refusal_keeps_nothing_but_its_sentence() {
    let identity = identity();
    for refusal in [
        ScopedRefusal::ScopeUnsupported,
        ScopedRefusal::PermissionsUnavailable,
        ScopedRefusal::GrantIdRequired,
        ScopedRefusal::NotAProvider,
        ScopedRefusal::CheckNotCompleted,
        ScopedRefusal::Other,
    ] {
        let mut removals = Removals::default();
        removals.press(&grant("applied"), RemovalScope::AllComputers, both());
        removals.answer(&identity, Scoped::Refused(refusal), 1);
        assert_eq!(
            removals.message(&identity),
            Some(Message::Refused(refusal).words())
        );
        assert!(!removals.blocks(&identity) && !removals.unresolved(&identity));
        assert!(offered(&recorded::reply("applied"), &removals).is_some());
        // The sentence stays beside Revoke… until a new review opens.
        removals.read(&inventory("applied"), 2);
        assert!(removals.message(&identity).is_some());
        removals.reviewing(&identity);
        assert_eq!(removals.message(&identity), None);
        let empty = inventory("removal-retention-expired");
        removals.read(&empty, 3);
        assert!(removals.notices(&empty).is_empty());
    }
}

#[test]
fn a_changed_row_waits_for_a_whole_read_of_its_module_begun_after() {
    let identity = identity();
    let mut removals = Removals::default();
    removals.press(&grant("applied"), RemovalScope::AllComputers, both());
    removals.answer(&identity, Scoped::Refused(ScopedRefusal::RowChanged), 1);
    assert_eq!(
        removals.message(&identity),
        Some("This permission changed. Review it again.")
    );
    assert!(removals.blocks(&identity) && !removals.unresolved(&identity));
    removals.read(&inventory("applied"), 1);
    assert!(removals.blocks(&identity), "a read begun before");
    assert!(removals.message(&identity).is_some());
    removals.read(&unreachable(), 2);
    assert!(removals.blocks(&identity), "its module wasn't read");
    removals.read(&inventory("applied"), 3);
    assert!(!removals.blocks(&identity));
    // The row left the list while its module couldn't be read, which ended
    // its sentence.
    assert_eq!(removals.message(&identity), None);
}

#[test]
fn a_lost_reply_blocks_until_a_read_after_it_and_keeps_its_sentence() {
    let identity = identity();
    for (scope, frozen, scopes) in [
        (RemovalScope::AllComputers, both(), true),
        (
            RemovalScope::ThisComputer,
            BTreeSet::from([machine("a")]),
            true,
        ),
    ] {
        let mut removals = Removals::default();
        removals.press(&grant("applied"), scope, frozen);
        removals.answer(&identity, Scoped::Unknown, 1);
        assert_eq!(removals.message(&identity), Some(NOT_CONFIRMED));
        assert!(removals.blocks(&identity) && removals.unresolved(&identity));
        removals.read(&inventory("applied"), 1);
        assert!(removals.blocks(&identity), "a read begun before the loss");
        removals.read(&inventory("applied"), 2);
        assert!(!removals.blocks(&identity) && !removals.unresolved(&identity));
        assert_eq!(removals.message(&identity), Some(NOT_CONFIRMED));
        assert_eq!(
            offered(&recorded::reply("applied"), &removals),
            Some(Scopes {
                this_computer: scopes,
                all_computers: true,
            }),
            "the scopes offered before return"
        );
        removals.reviewing(&identity);
        assert_eq!(removals.message(&identity), None);
    }

    // A read after the loss that shows the removal takes the reviewed set.
    let mut removals = Removals::default();
    removals.press(&grant("applied"), RemovalScope::AllComputers, both());
    removals.answer(&identity, Scoped::Unknown, 1);
    removals.read(&inventory("kept-removal-in-progress"), 2);
    assert_eq!(removals.message(&identity), None);
    assert_eq!(removals.everywhere_of(&identity, None).unwrap().1, &both());
    assert!(removals.blocks(&identity));

    // A row gone before any read settles it leaves a notice.
    let empty = inventory("removal-retention-expired");
    let mut removals = Removals::default();
    removals.press(&grant("applied"), RemovalScope::AllComputers, both());
    removals.answer(&identity, Scoped::Unknown, 1);
    removals.read(&empty, 2);
    assert_eq!(noticed(&removals, &empty), std::slice::from_ref(&identity));
    removals.read(&empty, 3);
    assert_eq!(noticed(&removals, &empty), [identity]);
}

/// The card of the first row of `reply`, given `removals`.
fn card_with(reply: &Value, removals: &Removals) -> super::super::card::Card {
    let held = recorded::held(reply);
    let names = super::super::computers::Machines::of(
        held.inventory.as_ref().unwrap(),
        &Default::default(),
    );
    match super::super::card::shared_row(&held, removals, &names, &recorded::first(&held), true) {
        Some(super::super::card::SharedRow::Card(card)) => *card,
        other => panic!("no card: {other:?}"),
    }
}

#[test]
fn a_completed_removal_covers_only_its_own_record_and_computers() {
    let id = identity();
    let empty = inventory("removal-retention-expired");

    // A computer the grant reaches after the removal was never confirmed.
    let mut removals = Removals::default();
    removals.read(&inventory("removal-applied"), 1);
    removals.read(&empty, 2);
    let mut grown = row("applied");
    grown["fleet"]["computers"].as_array_mut().unwrap().push(
        json!({"machine_id": machine("c"), "name": "Cedar", "name_source": "paired",
                     "state": "applied"}),
    );
    let card = card_with(&listing(vec![grown], "v"), &removals);
    let words: Vec<(&str, Option<i64>)> = card
        .computers
        .iter()
        .map(|line| (line.word, line.answered_at))
        .collect();
    assert_eq!(
        words,
        [("Removed", None), ("Removed", None), ("Applied", None)]
    );
    assert_eq!(card.scopes, None);

    // A late local receipt for a computer outside the confirmed set stays
    // pending, and its notice outlives the row.
    let mut removals = Removals::default();
    removals.press(
        &grant("applied"),
        RemovalScope::ThisComputer,
        BTreeSet::from([machine("c")]),
    );
    removals.read(&inventory("removal-applied"), 1);
    removals.answer(&id, Scoped::Accepted(None), 1);
    assert!(removals.unresolved(&id));
    removals.read(&empty, 2);
    assert_eq!(noticed(&removals, &empty), std::slice::from_ref(&id));

    // A removal under another record is a removal of its own.
    let mut removals = Removals::default();
    removals.read(&inventory("removal-applied"), 1);
    let mut other = row("kept-removal-in-progress");
    other["revoke"]["record"]["id"] = "000000000000000000000000000000dd".into();
    let reply = listing(vec![other], "v");
    removals.read(&recorded::whole(&reply), 2);
    assert!(removals.unresolved(&id));
    let card = card_with(&reply, &removals);
    assert_eq!(card.summary, "Revoke pending");
    assert!(
        card.computers
            .iter()
            .all(|line| line.word == "Revoke pending")
    );
}
