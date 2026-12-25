use serde_json::{Value, json};

use super::super::recorded::{self, first, held, listing, machine, neighbour, row};
use super::*;
use crate::wire::permissions::Scoped;

/// The card of the first row `held` lists.
fn card(held: &Permissions, removals: &Removals) -> Card {
    let grant = first(held);
    let machines = Machines::of(held.inventory.as_ref().unwrap());
    match shared_row(held, removals, &machines, &grant, true) {
        Some(SharedRow::Card(card)) => *card,
        other => panic!("no card: {other:?}"),
    }
}

/// The card of the first row of `reply`, with nothing held beside it.
fn card_of(reply: &Value) -> Card {
    card(&held(reply), &Removals::default())
}

/// A recorded row, read alone.
fn alone(row: Value) -> Value {
    listing(vec![row], "v")
}

/// The recorded removal everywhere, with each change made to a copy.
fn applied_removal(change: impl FnOnce(&mut Value)) -> Value {
    let mut row = row("removal-applied");
    change(&mut row);
    alone(row)
}

/// A completed removal everywhere of `row`, from every computer it lists.
fn completed(mut row: Value) -> Value {
    let computers: Vec<Value> = row["fleet"]["computers"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| {
            json!({"machine_id": c["machine_id"], "state": "applied", "revision": 1,
                   "result_at_ms": 1_059_998})
        })
        .collect();
    row["revoke"] = json!({
        "scope": "all_computers",
        "record": {"id": "0000000000000000000000000000000c", "digest": "ab"},
        "computers": computers,
        "complete": true,
    });
    alone(row)
}

/// The recorded row, its computer `last` set to `state`.
fn with_state(name: &str, last: &str, state: &str) -> Value {
    let mut row = row(name);
    for computer in row["fleet"]["computers"].as_array_mut().unwrap() {
        if computer["machine_id"] == machine(last) {
            computer["state"] = state.into();
        }
    }
    row
}

/// A computer by its id, sharing the recorded local computer's name.
fn namesake() -> Value {
    let mut row = neighbour();
    row["fleet"]["computers"] = json!([
        {"machine_id": "1111111111111111", "name": "My Computer", "name_source": "paired",
         "state": "applied"}
    ]);
    row
}

#[test]
fn a_revised_local_answer_replaces_the_first_even_at_the_same_time() {
    let mut list = Permissions::default();
    let removals = Removals::default();
    for (name, revision, word, reason) in [
        ("local-published", 1, "Applied", None),
        (
            "local-revision-replaced",
            2,
            "Refused",
            Some("This computer doesn’t allow this permission."),
        ),
    ] {
        list.begin_read();
        assert!(list.apply_read(crate::wire::permissions::inventory(&recorded::reply(name))));
        let grant = first(&list);
        let shared = grant.shared.as_ref().unwrap();
        assert_eq!(shared.computers.len(), 1);
        assert_eq!(shared.computers[0].revision, Some(revision));
        let shown = card(&list, &removals);
        let [line] = shown.computers.as_slice() else {
            panic!("expected one local computer")
        };
        assert_eq!(line.this_computer, Some("This computer"));
        assert_eq!(line.machine_id, machine("a"));
        assert_eq!(line.answered_at, Some(1_700_000_000_012));
        assert_eq!((line.word, line.reason), (word, reason));
    }
}

#[test]
fn the_folded_summary_reads_by_the_first_rule_that_holds() {
    let label_alone = |name: &str| format!("{name} \u{b7} 00000000");
    let cases: Vec<(&str, Value, String)> = vec![
        // An unresolved removal everywhere reads as pending, refused or not.
        (
            "one applied, one refused, not complete",
            applied_removal(|row| {
                row["revoke"].as_object_mut().unwrap().remove("complete");
                row["revoke"]["computers"][1]["state"] = "refused".into();
            }),
            "Revoke pending".into(),
        ),
        (
            "every answer applied, not complete",
            applied_removal(|row| {
                row["revoke"].as_object_mut().unwrap().remove("complete");
            }),
            "Revoke pending".into(),
        ),
        (
            "complete without a removal record",
            applied_removal(|row| {
                row["revoke"].as_object_mut().unwrap().remove("record");
            }),
            "Revoke pending".into(),
        ),
        (
            "in progress",
            recorded::reply("kept-removal-in-progress"),
            "Revoke pending".into(),
        ),
        (
            "awaiting its record",
            recorded::reply("kept-awaiting-removal-record"),
            "Revoke pending".into(),
        ),
        (
            "the legacy marker",
            {
                let mut marked = row("applied");
                marked["revoke_pending"] = json!({"requested_at_ms": 1_060_000});
                alone(marked)
            },
            "Revoke pending".into(),
        ),
        // A completed removal everywhere, by how many computers it was for.
        (
            "complete on both",
            recorded::reply("removal-applied"),
            "Removed on both computers".into(),
        ),
        (
            "complete on one",
            completed(row("queued")),
            "Removed on My Computer".into(),
        ),
        (
            "complete on three",
            completed(row("mixed-outcomes")),
            "Removed on all 3 computers".into(),
        ),
        (
            "complete on one whose name another computer has",
            listing(
                vec![
                    completed(row("queued"))["modules"][0]["grants"][0].clone(),
                    namesake(),
                ],
                "v",
            ),
            format!("Removed on {}", label_alone("My Computer")),
        ),
        // A local removal the kept row proves.
        (
            "kept local removal",
            recorded::reply("kept-local-removal"),
            "Removed on My Computer".into(),
        ),
        // Otherwise the grant's own answers.
        (
            "one computer",
            recorded::reply("pending"),
            label_alone("My Computer"),
        ),
        (
            "one computer whose name another computer has",
            listing(vec![row("pending"), namesake()], "v"),
            label_alone("My Computer"),
        ),
        (
            "one computer, not this one",
            recorded::reply("unknown"),
            label_alone("Juniper"),
        ),
        (
            "every computer applied",
            recorded::reply("approved-grant-card"),
            "2 computers".into(),
        ),
        (
            "one of two applied",
            recorded::reply("applied"),
            "1 of 2 computers confirmed".into(),
        ),
        (
            "none confirmed, results incomplete",
            recorded::reply("unconfirmed"),
            "0 of 2 computers confirmed".into(),
        ),
        (
            "removed by the grant's answers, with no removal asked for",
            recorded::reply("removed"),
            "0 of 2 computers confirmed".into(),
        ),
        (
            "superseded",
            recorded::reply("superseded"),
            "0 of 2 computers confirmed".into(),
        ),
        (
            "mixed answers",
            recorded::reply("mixed-outcomes"),
            "1 of 3 computers confirmed".into(),
        ),
        (
            "status unavailable",
            recorded::reply("status-unavailable"),
            "1 of 3 computers confirmed".into(),
        ),
    ];
    for (case, reply, summary) in cases {
        assert_eq!(card_of(&reply).summary, summary, "{case}");
    }
}

#[test]
fn a_kept_local_removal_then_a_removal_everywhere_reads_as_pending() {
    let held = held(&recorded::reply("kept-local-removal"));
    let mut removals = Removals::default();
    removals.read(held.inventory.as_ref().unwrap(), held.read_sequence());
    assert_eq!(card(&held, &removals).summary, "Removed on My Computer");
    let grant = first(&held);
    removals.press(
        &grant,
        RemovalScope::AllComputers,
        BTreeSet::from([machine("a"), machine("b")]),
    );
    removals.answer(&grant.identity().unwrap(), Scoped::Accepted(None), 1);
    let card = card(&held, &removals);
    assert_eq!(card.summary, "Revoke pending");
    assert_eq!(card.message, Some("Revoke pending"));
    assert_eq!(card.scopes, None);
}

#[test]
fn the_spoken_summary_says_whether_the_computers_are_shown() {
    let card = card_of(&recorded::reply("applied"));
    assert_eq!(card.spoken(false), "1 of 2 computers confirmed, collapsed");
    assert_eq!(card.spoken(true), "1 of 2 computers confirmed, expanded");
    assert_eq!(card.note, None);
    let unavailable = card_of(&recorded::reply("status-unavailable"));
    assert_eq!(
        unavailable.note,
        Some("Not all computers\u{2019} results could be checked.")
    );
    assert_eq!(STATUS_UNAVAILABLE, unavailable.note.unwrap());
}

/// Each line's word and answer time.
fn words(card: &Card) -> Vec<(&'static str, Option<i64>)> {
    card.computers
        .iter()
        .map(|line| (line.word, line.answered_at))
        .collect()
}

#[test]
fn each_computer_shows_its_removal_apart_from_any_answer_time() {
    let pending = "Revoke pending";
    let in_progress = card_of(&recorded::reply("kept-removal-in-progress"));
    assert_eq!(words(&in_progress), [(pending, None), (pending, None)]);
    assert_eq!(
        in_progress.notes,
        [
            "My Computer hasn\u{2019}t confirmed the removal. It may still have access.",
            "Juniper hasn\u{2019}t confirmed the removal. It may still have access.",
        ]
    );

    // Without its record no computer's removal is confirmed.
    let awaiting = card_of(&recorded::reply("kept-awaiting-removal-record"));
    assert_eq!(words(&awaiting), [(pending, None), (pending, None)]);

    let complete = card_of(&recorded::reply("removal-applied"));
    assert_eq!(
        words(&complete),
        [("Removed", Some(1_059_998)), ("Removed", Some(1_059_999))]
    );
    assert!(complete.notes.is_empty());

    let refused = card_of(&applied_removal(|row| {
        row["revoke"].as_object_mut().unwrap().remove("complete");
        row["revoke"]["computers"][1]["state"] = "refused".into();
    }));
    assert_eq!(
        words(&refused),
        [("Removed", Some(1_059_998)), ("Refused", Some(1_059_999))]
    );
    assert!(refused.notes.is_empty());

    // The kept row proves the local removal with no answer time, and
    // claims nothing for the other computer.
    let local = card_of(&recorded::reply("kept-local-removal"));
    assert_eq!(
        words(&local),
        [("Removed", None), ("Applied", Some(1_700_000_000_012))]
    );
    assert_eq!(local.notes, ["Access was removed on My Computer only."]);
}

#[test]
fn each_computer_line_names_it_and_its_answer_to_the_grant() {
    let card = card_of(&recorded::reply("mixed-outcomes"));
    let names: Vec<(&str, Option<&str>, Option<&str>)> = card
        .computers
        .iter()
        .map(|line| {
            (
                line.name.as_str(),
                line.this_computer,
                line.prefix.as_deref(),
            )
        })
        .collect();
    let (a, b, c) = (machine("a"), machine("b"), machine("c"));
    assert_eq!(
        names,
        [
            ("My Computer", Some("This computer"), Some(a.as_str())),
            ("Juniper", None, Some(b.as_str())),
            ("Unknown computer", None, Some(c.as_str())),
        ]
    );
    assert_eq!(
        words(&card),
        [
            ("Refused", Some(1_700_000_000_012)),
            ("Applied", Some(1_700_000_000_012)),
            ("No confirmation yet", None),
        ]
    );
    let reasons: Vec<Option<&str>> = card.computers.iter().map(|line| line.reason).collect();
    assert_eq!(
        reasons,
        [
            Some("This computer doesn\u{2019}t allow this permission."),
            None,
            None
        ]
    );

    // Only an explicit local answer stands while the others' can't be read.
    let unavailable = card_of(&recorded::reply("status-unavailable"));
    assert_eq!(
        words(&unavailable),
        [
            ("Applied", None),
            ("No confirmation yet", None),
            ("No confirmation yet", None),
        ]
    );
}

#[test]
fn a_local_removal_with_no_single_local_computer_stays_unresolved() {
    let mut kept = row("kept-local-removal");
    kept["fleet"]["computers"][0]["this_computer"] = false.into();
    let card = card_of(&alone(kept));
    assert_eq!(card.summary, "Revoke pending");
    assert!(card.computers.iter().all(|line| line.word != "Removed"));
    assert_eq!(
        card.scopes,
        Some(Scopes {
            this_computer: false,
            all_computers: true,
        })
    );
}

#[test]
fn sixty_four_computers_are_each_listed_with_number_sixty_four_reachable() {
    let computers: Vec<Value> = (1..=64)
        .map(|n| {
            json!({"machine_id": format!("c0ffee00c0ffee00c0ff{n:012x}"),
                   "name": format!("Computer {n}"), "name_source": "paired",
                   "state": "applied", "this_computer": n == 1})
        })
        .collect();
    let mut many = row("applied");
    many["fleet"]["computers"] = Value::Array(computers);
    let card = card_of(&alone(many));
    assert_eq!(card.summary, "64 computers");
    assert_eq!(card.computers.len(), 64);
    let last = &card.computers[63];
    assert_eq!(last.name, "Computer 64");
    assert_eq!(
        last.prefix.as_deref(),
        Some("c0ffee00c0ffee00c0ff00000000004")
    );
    let prefixes: BTreeSet<&str> = card
        .computers
        .iter()
        .filter_map(|line| line.prefix.as_deref())
        .collect();
    assert_eq!(prefixes.len(), 64);
}

/// What Revoke… offers for the first row of `reply`, and for an unrelated
/// shared row beside it.
fn offered(reply: &Value, removals: &Removals) -> (Option<Scopes>, Option<Scopes>) {
    let mut reply = reply.clone();
    reply["modules"][0]["grants"]
        .as_array_mut()
        .unwrap()
        .push(neighbour());
    let held = held(&reply);
    let grants = &held.inventory.as_ref().unwrap().grants;
    (
        scopes(&held, removals, &grants[0], true),
        scopes(&held, removals, grants.last().unwrap(), true),
    )
}

#[test]
fn permissions_require_both_declarations_for_removal_everywhere() {
    let missing = Value::Null;
    for (catalog, flag, all) in [
        (true, json!(true), true),
        (false, json!(true), false),
        (true, json!(false), false),
        (true, json!("true"), false),
        (true, json!(1), false),
        (true, missing, false),
    ] {
        let mut grant = row("applied");
        if flag.is_null() {
            grant["fleet"].as_object_mut().unwrap().remove("revoke_all");
        } else {
            grant["fleet"]["revoke_all"] = flag;
        }
        let held = held(&alone(grant));
        assert_eq!(
            scopes(&held, &Removals::default(), &first(&held), catalog),
            Some(Scopes {
                this_computer: true,
                all_computers: all
            }),
        );
    }
    let mut pending = row("applied");
    pending["revoke_pending"] = json!({"requested_at_ms": 1_100_000});
    let held = held(&alone(pending));
    assert_eq!(
        scopes(&held, &Removals::default(), &first(&held), true),
        None
    );
}

#[test]
fn revoke_offers_every_computer_and_this_one_only_where_it_can_be_chosen() {
    let both = Some(Scopes {
        this_computer: true,
        all_computers: true,
    });
    let everywhere = Some(Scopes {
        this_computer: false,
        all_computers: true,
    });
    let cases: Vec<(&str, Value, Option<Scopes>)> = vec![
        (
            "applied: this one pending",
            recorded::reply("applied"),
            both,
        ),
        (
            "mixed: this one refused",
            recorded::reply("mixed-outcomes"),
            everywhere,
        ),
        (
            "queued: no other computer",
            recorded::reply("queued"),
            everywhere,
        ),
        (
            "unknown: none is this one",
            recorded::reply("unknown"),
            everywhere,
        ),
        (
            "removed here already",
            recorded::reply("kept-local-removal"),
            everywhere,
        ),
        (
            "status unavailable",
            recorded::reply("status-unavailable"),
            both,
        ),
        (
            "this one in a state the app doesn't know",
            alone(with_state("applied", "a", "frobbed")),
            everywhere,
        ),
        (
            "every computer removed or superseded",
            alone({
                let mut row = with_state("applied", "a", "removed");
                row["fleet"]["computers"][1]["state"] = "superseded".into();
                row
            }),
            None,
        ),
        (
            "a removal everywhere completed, the grant still applied",
            completed(with_state("applied", "a", "applied")),
            None,
        ),
        (
            "a removal everywhere in progress",
            recorded::reply("kept-removal-in-progress"),
            None,
        ),
        (
            "awaiting the removal's record",
            recorded::reply("kept-awaiting-removal-record"),
            None,
        ),
        (
            "the legacy marker",
            alone({
                let mut marked = row("applied");
                marked["revoke_pending"] = json!({"requested_at_ms": 1_060_000});
                marked
            }),
            None,
        ),
        (
            "a shared denial",
            alone({
                let mut denial = row("applied");
                denial["effect"] = "deny".into();
                denial
            }),
            None,
        ),
        (
            "neither subject nor scope",
            alone({
                let mut blank = row("applied");
                blank["subject_label"] = "".into();
                blank["scope_label"] = " ".into();
                blank
            }),
            None,
        ),
    ];
    for (case, reply, expected) in cases {
        let (row, unrelated) = offered(&reply, &Removals::default());
        assert_eq!(row, expected, "{case}");
        assert_eq!(unrelated, both, "{case}: the unrelated grant");
    }
}

#[test]
fn nothing_is_offered_on_a_list_whose_latest_read_failed() {
    let mut held = held(&recorded::reply("applied"));
    let grant = first(&held);
    assert!(scopes(&held, &Removals::default(), &grant, true).is_some());
    held.begin_read();
    held.apply_read(Err("the read failed".into()));
    assert_eq!(scopes(&held, &Removals::default(), &grant, true), None);
    // A row no longer listed as it was drawn offers nothing either.
    let mut changed = grant.clone();
    changed.subject = "Something else".into();
    let fresh = recorded::held(&recorded::reply("applied"));
    assert_eq!(scopes(&fresh, &Removals::default(), &changed, true), None);
}

#[test]
fn a_flagged_or_incomplete_shared_row_shows_that_it_couldnt_be_read() {
    let mut contradictory = row("kept-local-removal");
    contradictory["revoke_pending"] = json!({"requested_at_ms": 1_060_000});
    let held = held(&alone(contradictory));
    let machines = Machines::of(held.inventory.as_ref().unwrap());
    assert_eq!(
        shared_row(&held, &Removals::default(), &machines, &first(&held), true),
        Some(SharedRow::Flagged)
    );
    assert_eq!(
        INCOMPLETE,
        "This permission couldn\u{2019}t be read completely."
    );

    let mut blank = row("applied");
    blank["subject_label"] = "".into();
    blank["scope_label"] = "".into();
    let card = card_of(&alone(blank));
    assert!(card.incomplete);
    assert_eq!(card.scopes, None);
}

#[test]
fn reads_out_of_order_never_undo_a_completed_removal() {
    let in_progress = recorded::whole(&recorded::reply("kept-removal-in-progress"));
    let complete = recorded::whole(&recorded::reply("removal-applied"));
    for order in [[&in_progress, &complete], [&complete, &in_progress]] {
        let mut removals = Removals::default();
        for (at, inventory) in order.into_iter().enumerate() {
            removals.read(inventory, at as u64 + 1);
        }
        let mut held = Permissions::default();
        held.begin_read();
        held.apply_read(Ok((
            crate::wire::permissions::InventoryRead::Full(order[1].clone()),
            Vec::new(),
        )));
        let card = card(&held, &removals);
        assert_eq!(card.summary, "Removed on both computers");
        assert_eq!(card.scopes, None);
    }
}
