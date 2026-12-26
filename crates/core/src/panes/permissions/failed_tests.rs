//! A shared permission whose removal on every computer the service ended
//! as failed: the card names the one computer the removal is confirmed on
//! by the route that read the list, shows every computer's own answer to
//! the grant, offers nothing, and keeps the failure apart from a success
//! across reads, a send's reply, and a record read before or after it.

use serde_json::{Value, json};

use super::recorded::{listing, machine, neighbour};
use super::*;
use crate::wire::permissions::{self, ListSource, Scoped};

/// The eight kept-removal recordings each route was recorded with.
const SCENARIOS: [&str; 8] = [
    "failed",
    "failed-not-found",
    "failed-mixed",
    "pending",
    "malformed-confirmation",
    "complete",
    "error-then-record",
    "record-then-error",
];

/// The three routes the recordings were read by.
const ROUTES: [&str; 3] = ["local-desktop", "paired-desktop", "paired-phone"];

/// The name the paired routes' tests give the computer whose list they read.
const CEDAR: &str = "Cedar";

/// The computers of the recordings: Cedar, which served the list and
/// marks itself as this computer, and Juniper.
fn cedar() -> String {
    machine("a")
}

fn juniper() -> String {
    machine("b")
}

/// A recording of a kept removal, as `kept-{scenario}-{route}` names it.
fn recording(scenario: &str, route: &str) -> Value {
    permissions::recorded::recording(&format!("kept-{scenario}-{route}"))
}

/// Whose list a recording's route read, named from that route alone: the
/// local Desktop's direct read is this computer's, and a paired route's is
/// the computer the test names for it.
fn source_of(recording: &Value) -> ListSource {
    let route = &recording["route"];
    match (route["harness"].as_str(), route["principal"].as_str()) {
        (Some("local-desktop"), Some("direct")) => ListSource::ThisComputer,
        (Some(harness), Some("reserved:callosum")) if harness.starts_with("fed-") => {
            ListSource::Paired(CEDAR.into())
        }
        other => panic!("a route the recordings don't have: {other:?}"),
    }
}

/// The summary the failure reads as over `source`'s list.
fn removed_on(source: &ListSource) -> &'static str {
    match source {
        ListSource::ThisComputer => "Removed on this computer.",
        ListSource::Paired(_) => "Removed on Cedar.",
    }
}

/// The list and the record of removals after one read of `reply` from
/// `source`, as the app takes a whole list in.
fn read(reply: &Value, source: ListSource) -> (Permissions, Removals) {
    let mut held = Permissions::default();
    held.source = source;
    let mut removals = Removals::default();
    land(&mut held, &mut removals, reply);
    (held, removals)
}

/// One more whole read of `reply`, begun now.
fn land(held: &mut Permissions, removals: &mut Removals, reply: &Value) {
    held.begin_read();
    held.apply_read(permissions::inventory(reply));
    removals.read(held.inventory.as_ref().unwrap(), held.read_sequence());
}

/// The first row `held` lists.
fn grant(held: &Permissions) -> Grant {
    held.inventory.as_ref().unwrap().grants[0].clone()
}

/// The card of the first row `held` lists.
fn card(held: &Permissions, removals: &Removals) -> Card {
    let machines = Machines::of(held.inventory.as_ref().unwrap(), &Default::default());
    match shared_row(held, removals, &machines, &grant(held), true) {
        Some(SharedRow::Card(card)) => *card,
        other => panic!("no card: {other:?}"),
    }
}

/// Each computer's line as `(machine, word, time)`.
fn lines(card: &Card) -> Vec<(String, &'static str, Option<i64>)> {
    card.computers
        .iter()
        .map(|line| (line.machine_id.clone(), line.word, line.answered_at))
        .collect()
}

/// Every sentence and word a card shows.
fn words(card: &Card) -> Vec<String> {
    let mut words = vec![card.summary.clone()];
    words.extend(card.note.map(str::to_owned));
    words.extend(card.message.map(str::to_owned));
    words.extend(card.notes.iter().cloned());
    for line in &card.computers {
        words.push(line.word.into());
        words.extend(line.reason.map(str::to_owned));
    }
    words
}

/// What a failure shows, whatever else differs: its summary, the sentence
/// about what is left, nothing offered, nothing pending and its computers
/// unfolded from the start.
fn assert_failed(card: &Card, source: &ListSource, what: &str) {
    assert_eq!(card.summary, removed_on(source), "{what}");
    assert_eq!(card.message, Some(FAILED_ELSEWHERE), "{what}");
    assert_eq!(card.scopes, None, "{what}: no Revoke\u{2026}");
    assert!(card.notes.is_empty(), "{what}: {:?}", card.notes);
    assert!(card.starts_unfolded, "{what}");
    assert!(card.historical, "{what}");
    for word in words(card) {
        for pending in [REVOKE_PENDING, SENDING, NOT_CONFIRMED, "Removed on both"] {
            assert!(!word.contains(pending), "{what}: {word:?}");
        }
    }
}

#[test]
fn each_route_shows_each_kept_removal_as_its_own_outcome() {
    for route in ROUTES {
        for scenario in SCENARIOS {
            let what = format!("{scenario} over {route}");
            let recorded = recording(scenario, route);
            let source = source_of(&recorded);
            let (held, removals) = read(&recorded["reply"], source.clone());
            let shown = card(&held, &removals);
            let identity = grant(&held).identity().unwrap();
            let inventory = held.inventory.as_ref().unwrap();
            match scenario {
                "failed" | "failed-not-found" | "malformed-confirmation" => {
                    assert_failed(&shown, &source, &what);
                    assert_eq!(
                        lines(&shown),
                        [
                            (cedar(), "Removed", None),
                            (juniper(), "Applied", Some(1_700_000_000_012)),
                        ],
                        "{what}"
                    );
                }
                "failed-mixed" => {
                    assert_failed(&shown, &source, &what);
                    assert_eq!(
                        lines(&shown),
                        [
                            (cedar(), "Removed", None),
                            (juniper(), "Expired", Some(1_059_997)),
                            (machine("c"), "Superseded", Some(1_059_998)),
                            (machine("d"), "Applied", Some(1_059_999)),
                            (machine("e"), NO_CONFIRMATION, None),
                        ],
                        "{what}"
                    );
                }
                "pending" => {
                    assert_eq!(shown.summary, REVOKE_PENDING, "{what}");
                    assert_eq!(shown.message, None, "{what}");
                    assert!(!shown.starts_unfolded, "{what}");
                    assert!(
                        shown.computers.iter().all(|c| c.word == REVOKE_PENDING),
                        "{what}"
                    );
                    assert!(removals.unresolved(&identity), "{what}");
                    assert!(!removals.failed(&identity), "{what}");
                }
                _ => {
                    assert_eq!(shown.summary, "Removed on both computers", "{what}");
                    assert_eq!(shown.message, None, "{what}");
                    assert!(!shown.starts_unfolded, "{what}");
                    assert_eq!(
                        lines(&shown),
                        [
                            (cedar(), "Removed", Some(1_059_998)),
                            (juniper(), "Removed", Some(1_059_999)),
                        ],
                        "{what}"
                    );
                    assert!(removals.completed(&identity).is_some(), "{what}");
                    assert!(!removals.failed(&identity), "{what}");
                }
            }
            if scenario.starts_with("failed") || scenario == "malformed-confirmation" {
                // The failure ends the removal without completing it.
                assert!(removals.failed(&identity), "{what}");
                assert!(!removals.unresolved(&identity), "{what}");
                assert!(removals.completed(&identity).is_none(), "{what}");
                assert!(removals.blocks(&identity), "{what}");
                assert!(removals.notices(inventory).is_empty(), "{what}");
                assert!(starts_unfolded(&removals, &grant(&held)), "{what}");
                // The row alone says as much, with nothing held beside it.
                assert_failed(&card(&held, &Removals::default()), &source, &what);
            } else {
                assert!(!starts_unfolded(&removals, &grant(&held)), "{what}");
            }
        }
    }
}

#[test]
fn the_summary_names_the_route_never_the_computer_marked_as_this_one() {
    let base = recording("failed", "local-desktop")["reply"].clone();
    let reply = |change: &dyn Fn(&mut Value)| {
        let mut reply = base.clone();
        change(&mut reply["modules"][0]["grants"][0]);
        reply
    };
    let unmarked = reply(&|row| {
        for list in ["fleet", "revoke"] {
            for computer in row[list]["computers"].as_array_mut().unwrap() {
                computer.as_object_mut().unwrap().remove("this_computer");
            }
        }
    });
    let elsewhere = reply(&|row| {
        let computers = row["fleet"]["computers"].as_array_mut().unwrap();
        computers[0]
            .as_object_mut()
            .unwrap()
            .remove("this_computer");
        computers[1]["this_computer"] = true.into();
    });
    let renamed = reply(&|row| {
        for computer in row["fleet"]["computers"].as_array_mut().unwrap() {
            let name = computer["name"].as_str().unwrap().to_owned();
            computer["name"] = format!("Oak {name}").into();
        }
    });
    for source in [ListSource::ThisComputer, ListSource::Paired(CEDAR.into())] {
        // No computer is marked as the one whose service answered: the
        // summary still names it, and no line claims a removal.
        let (held, removals) = read(&unmarked, source.clone());
        let shown = card(&held, &removals);
        assert_failed(&shown, &source, "unmarked");
        assert_eq!(
            lines(&shown),
            [
                (cedar(), NO_CONFIRMATION, None),
                (juniper(), "Applied", Some(1_700_000_000_012)),
            ]
        );
        assert!(shown.computers.iter().all(|c| c.this_computer.is_none()));
        // The marker on another computer marks only that line.
        let (held, removals) = read(&elsewhere, source.clone());
        let shown = card(&held, &removals);
        assert_failed(&shown, &source, "marked elsewhere");
        assert_eq!(
            lines(&shown),
            [
                (cedar(), NO_CONFIRMATION, None),
                (juniper(), "Removed", None)
            ]
        );
        // The computers' names never name the source.
        let (held, removals) = read(&renamed, source.clone());
        assert_failed(&card(&held, &removals), &source, "renamed");
    }
}

#[test]
fn a_failure_offers_no_review_on_either_scope() {
    let recorded = recording("failed", "local-desktop");
    let (held, removals) = read(&recorded["reply"], ListSource::ThisComputer);
    let row = grant(&held);
    assert_eq!(scopes(&held, &removals, &row, true), None);
    assert_eq!(scopes(&held, &Removals::default(), &row, true), None);
    for scope in [RemovalScope::AllComputers, RemovalScope::ThisComputer] {
        assert!(
            review_of(
                &held,
                &removals,
                &Model::sample(0),
                &Default::default(),
                &row,
                scope,
                true
            )
            .is_none(),
            "{scope:?}"
        );
    }
}

#[test]
fn a_record_wins_over_a_failure_in_either_order() {
    let failed = recording("failed", "local-desktop")["reply"].clone();
    let complete = recording("complete", "local-desktop")["reply"].clone();
    let completed = |held: &Permissions, removals: &Removals, what: &str| {
        let shown = card(held, removals);
        assert_eq!(shown.summary, "Removed on both computers", "{what}");
        assert!(!shown.starts_unfolded, "{what}");
        let identity = grant(held).identity().unwrap();
        assert!(removals.completed(&identity).is_some(), "{what}");
        assert!(!removals.failed(&identity), "{what}");
    };
    // The failure first, then the record that completes the removal.
    let (mut held, mut removals) = read(&failed, ListSource::ThisComputer);
    land(&mut held, &mut removals, &complete);
    completed(&held, &removals, "failure then record");
    // The completed record first: a failure read after it changes nothing.
    let (mut held, mut removals) = read(&complete, ListSource::ThisComputer);
    land(&mut held, &mut removals, &failed);
    completed(&held, &removals, "record then failure");

    // A record not yet complete wins too, and the removal stays pending
    // on what the record's answers say.
    let mut recorded = recording("complete", "local-desktop")["reply"].clone();
    let revoke = &mut recorded["modules"][0]["grants"][0]["revoke"];
    revoke.as_object_mut().unwrap().remove("complete");
    revoke["computers"][1]["state"] = "pending".into();
    revoke["computers"][1]["revision"] = Value::Null;
    revoke["computers"][1]["result_at_ms"] = Value::Null;
    for (first, then) in [(&recorded, &failed), (&failed, &recorded)] {
        let (mut held, mut removals) = read(first, ListSource::ThisComputer);
        land(&mut held, &mut removals, then);
        let identity = grant(&held).identity().unwrap();
        assert!(!removals.failed(&identity));
        assert!(removals.unresolved(&identity));
        let shown = card(&held, &removals);
        assert_eq!(shown.summary, REVOKE_PENDING);
        assert_ne!(shown.message, Some(FAILED_ELSEWHERE));
        assert_eq!(
            lines(&shown),
            [
                (cedar(), "Removed", Some(1_059_998)),
                (juniper(), REVOKE_PENDING, None),
            ]
        );
    }
}

/// The press of the review's red button for the first row on every
/// computer, as a send records it.
fn press(held: &Permissions, removals: &mut Removals) -> Identity {
    let row = grant(held);
    let frozen = [cedar(), juniper()].into_iter().collect();
    removals.press(&row, RemovalScope::AllComputers, frozen);
    row.identity().unwrap()
}

#[test]
fn a_send_answered_on_either_side_of_the_failure_joins_it() {
    let applied = recording("failed", "local-desktop")["reply"].clone();
    let mut before = applied.clone();
    before["modules"][0]["grants"][0]
        .as_object_mut()
        .unwrap()
        .remove("revoke");
    for outcome in [Scoped::Accepted(None), Scoped::Unknown] {
        // A read leaves before the press and lands with the failure before
        // the send's reply.
        let (mut held, mut removals) = read(&before, ListSource::ThisComputer);
        held.begin_read();
        let identity = press(&held, &mut removals);
        held.apply_read(permissions::inventory(&applied));
        removals.read(held.inventory.as_ref().unwrap(), held.read_sequence());
        assert_failed(
            &card(&held, &removals),
            &ListSource::ThisComputer,
            "in flight",
        );
        removals.answer(&identity, outcome.clone(), held.read_sequence());
        let shown = card(&held, &removals);
        assert_failed(&shown, &ListSource::ThisComputer, "reply after the read");
        assert_eq!(removals.message(&identity), None, "{outcome:?}");
        assert!(!removals.unresolved(&identity), "{outcome:?}");
        // The row then leaves the list: nothing follows it as unresolved.
        land(&mut held, &mut removals, &listing(Vec::new(), "gone"));
        assert!(
            removals
                .notices(held.inventory.as_ref().unwrap())
                .is_empty()
        );

        // The reply first, then the read that shows the failure.
        let (mut held, mut removals) = read(&before, ListSource::ThisComputer);
        let identity = press(&held, &mut removals);
        removals.answer(&identity, outcome.clone(), held.read_sequence());
        assert!(removals.unresolved(&identity), "{outcome:?}");
        land(&mut held, &mut removals, &applied);
        let shown = card(&held, &removals);
        assert_failed(&shown, &ListSource::ThisComputer, "reply before the read");
        assert_eq!(removals.message(&identity), None, "{outcome:?}");
        assert!(!removals.unresolved(&identity), "{outcome:?}");
        land(&mut held, &mut removals, &listing(Vec::new(), "gone"));
        assert!(
            removals
                .notices(held.inventory.as_ref().unwrap())
                .is_empty(),
            "{outcome:?}"
        );
    }
}

#[test]
fn a_stale_or_failed_refresh_leaves_the_failure_standing() {
    let failed = recording("failed", "local-desktop")["reply"].clone();
    let pending = recording("pending", "local-desktop")["reply"].clone();
    let (mut held, mut removals) = read(&failed, ListSource::ThisComputer);
    let identity = grant(&held).identity().unwrap();
    // A read that fails keeps the list as last read, offering nothing.
    held.begin_read();
    assert!(held.apply_read(Err("the service didn\u{2019}t answer".into())));
    assert_failed(
        &card(&held, &removals),
        &ListSource::ThisComputer,
        "failed read",
    );
    // A reply that nothing changed since the version held.
    let since = held.begin_read();
    let version = failed["version"].as_str().unwrap();
    assert_eq!(since.as_deref(), Some(version));
    held.apply_read(permissions::inventory(&json!({
        "unchanged": true,
        "version": version,
    })));
    assert!(held.failed.is_none());
    assert_failed(
        &card(&held, &removals),
        &ListSource::ThisComputer,
        "unchanged",
    );
    // A stale read showing the removal still pending, without a record,
    // can't undo the failure.
    land(&mut held, &mut removals, &pending);
    assert!(removals.failed(&identity));
    assert!(!removals.unresolved(&identity));
    assert_failed(&card(&held, &removals), &ListSource::ThisComputer, "stale");
    assert!(
        removals
            .notices(held.inventory.as_ref().unwrap())
            .is_empty()
    );
}

#[test]
fn the_failure_stays_with_its_identity_alone() {
    let failed = recording("failed", "local-desktop")["reply"].clone();
    let (mut held, mut removals) = read(&failed, ListSource::ThisComputer);
    let identity = grant(&held).identity().unwrap();
    // The row leaves the list as a removal's row does: no notice.
    land(&mut held, &mut removals, &listing(Vec::new(), "gone"));
    assert!(
        removals
            .notices(held.inventory.as_ref().unwrap())
            .is_empty()
    );
    // The same row back without its removal is never offered again.
    let mut back = failed["modules"][0]["grants"][0].clone();
    back.as_object_mut().unwrap().remove("revoke");
    land(
        &mut held,
        &mut removals,
        &listing(vec![back.clone()], "back"),
    );
    assert_eq!(scopes(&held, &removals, &grant(&held), true), None);
    assert!(removals.blocks(&identity));
    // A replacement under another approved grant inherits nothing.
    let mut replacement = back;
    replacement["fleet"]["grant_id"] = "000000000000000000000000000000ee".into();
    land(&mut held, &mut removals, &listing(vec![replacement], "new"));
    let row = grant(&held);
    let replaced = row.identity().unwrap();
    assert_eq!(
        (replaced.module.as_str(), replaced.id.as_str()),
        (identity.module.as_str(), identity.id.as_str())
    );
    assert!(!removals.failed(&replaced) && !removals.blocks(&replaced));
    assert!(scopes(&held, &removals, &row, true).is_some());
    let shown = card(&held, &removals);
    assert_eq!(shown.summary, "1 of 2 computers confirmed");
    assert_eq!(shown.message, None);
    assert!(!shown.starts_unfolded);
}

#[test]
fn the_other_rows_keep_their_own_controls_beside_a_failure() {
    let failed = recording("failed", "local-desktop")["reply"].clone();
    let ordinary = json!({
        "id": "notes", "module": "plexus",
        "holder": {"kind": "agent", "agent_id": "agent-alf"},
        "subject_label": "Notes", "scope_label": "read your notes",
        "granted_at_ms": 1_000_000,
    });
    let rows = vec![
        failed["modules"][0]["grants"][0].clone(),
        neighbour(),
        ordinary,
    ];
    let (held, removals) = read(&listing(rows, "mixed"), ListSource::ThisComputer);
    let names = crate::wire::health::ModuleNames::default();
    let shown = Shown {
        alfonso: None,
        names: &names,
        computers: None,
        called: &Default::default(),
        connections: Connections::default(),
        computer: None,
        zone: crate::clock::Zone::Utc,
    };
    let View::List(list) = view_of(
        &held,
        &removals,
        &Model::sample(0),
        shown,
        Workers::default(),
        None,
        0,
    ) else {
        panic!("the inventory is held")
    };
    let rows: Vec<&Row> = list.given.iter().flat_map(|group| &group.rows).collect();
    assert_eq!(rows.len(), 3);
    let (row, failure) = shared_card(&rows, "provider-row");
    assert_failed(failure, &ListSource::ThisComputer, "beside others");
    assert!(row.revoke.is_none() && row.status.is_none());
    let (_, neighbour) = shared_card(&rows, "neighbour-row");
    assert!(
        neighbour.scopes.is_some(),
        "the neighbour keeps Revoke\u{2026}"
    );
    assert!(!neighbour.starts_unfolded);
    let ordinary = rows
        .iter()
        .find(|row| row.shared.is_none())
        .expect("the ordinary row");
    assert_eq!(ordinary.status, None);
    let control = ordinary.revoke.as_ref().expect("its Revoke");
    assert_eq!(control.label, "Revoke");
    assert!(revocable(&held, &control.grant));
}

/// The row among `rows` whose shared card is for the provider row `id`,
/// with that card.
fn shared_card<'a>(rows: &[&'a Row], id: &str) -> (&'a Row, &'a Card) {
    rows.iter()
        .copied()
        .find_map(|row| match &row.shared {
            Some(SharedRow::Card(card)) if card.identity.id == id => Some((row, &**card)),
            _ => None,
        })
        .unwrap_or_else(|| panic!("no card for {id}"))
}
