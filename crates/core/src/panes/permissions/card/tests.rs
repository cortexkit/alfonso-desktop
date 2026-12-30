use serde_json::{Value, json};

use super::super::recorded::{self, first, held, listing, machine, neighbour, row};
use super::*;
use crate::wire::permissions::Scoped;

/// The card of the first row `held` lists.
fn card(held: &Permissions, removals: &Removals) -> Card {
    let grant = first(held);
    let machines = Machines::of(held.inventory.as_ref().unwrap(), &Default::default());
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
        assert_eq!((line.word, line.reason.as_deref()), (word, reason));
    }
}

#[test]
fn the_folded_summary_reads_by_the_first_rule_that_holds() {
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
            "Removed on My Computer \u{b7} 00000000".into(),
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
            "My Computer".into(),
        ),
        (
            "one computer whose name another computer has",
            listing(vec![row("pending"), namesake()], "v"),
            "My Computer \u{b7} 00000000".into(),
        ),
        (
            "one computer, not this one",
            recorded::reply("unknown"),
            "Juniper".into(),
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
fn a_shared_card_without_an_answer_says_the_computer_could_not_be_checked() {
    let card = card_of(&recorded::reply("applied"));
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
    let names: Vec<(&str, Option<&str>)> = card
        .computers
        .iter()
        .map(|line| (line.name.as_str(), line.this_computer))
        .collect();
    let unknown = format!("Unknown computer \u{b7} {}", machine("c"));
    assert_eq!(
        names,
        [
            ("My Computer", Some("This computer")),
            ("Juniper", None),
            (unknown.as_str(), None),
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
    let reasons: Vec<Option<&str>> = card
        .computers
        .iter()
        .map(|line| line.reason.as_deref())
        .collect();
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
fn recorded_fleet_grants_read_as_computer_lines() {
    let vectors: Value = serde_json::from_str(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../fixtures/fleet-record-status-v1.3-pretag/cases.json"
    )))
    .unwrap();
    let mut snapshots = 0;
    for case in vectors["cases"].as_array().unwrap() {
        for reply in case
            .get("reply")
            .into_iter()
            .chain(case.pointer("/watch/notice"))
        {
            let record = &reply["records"][0];
            if record["kind"] != "fleet-grant/v1" {
                continue;
            }
            let targets = record["targets"].as_array().unwrap();
            let mut projected = targets.clone();
            for target in &mut projected {
                let local = target["machine_id"] == machine("a");
                target["this_computer"] = local.into();
                target["name"] = if local { "My Computer" } else { "MacBook" }.into();
                target["name_source"] = "paired".into();
            }
            let mut row = row("mixed-outcomes");
            row["fleet"]["computers"] = projected.into();
            let shown = card_of(&alone(row));
            for (target, line) in targets.iter().zip(&shown.computers) {
                let word = match target["state"].as_str().unwrap() {
                    "pending" | "unconfirmed" => "No confirmation yet",
                    "queued" => "Queued",
                    "waiting" => "Waiting",
                    "unverifiable" => "Can’t verify",
                    "applied" => "Applied",
                    "refused" => "Refused",
                    "superseded" => "Superseded",
                    "removed" => "Removed",
                    other => panic!("unhandled recorded state {other}"),
                };
                assert_eq!(line.word, word, "{}", case["name"]);
                if target["reason"] == "signer_unknown" {
                    let reason = if line.this_computer.is_some() {
                        "This computer doesn’t recognize who signed the approval."
                    } else {
                        "MacBook doesn’t recognize who signed the approval."
                    };
                    assert_eq!(line.reason.as_deref(), Some(reason), "{}", case["name"]);
                }
            }
            snapshots += 1;
        }
    }
    assert!(snapshots >= 20);
}

#[test]
fn waiting_signer_names_the_computer_and_tracks_watch_changes() {
    use crate::wire::setting_status::{RecordKey, RecordSet, TargetState};

    let vectors: Value = serde_json::from_str(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../fixtures/fleet-record-status-v1.3-pretag/cases.json"
    )))
    .unwrap();
    let cases = vectors["cases"].as_array().unwrap();
    for (name, expected) in [
        ("remote_signer_unknown", "Waiting"),
        ("remote_signer_now_known", "No confirmation yet"),
        ("remote_signer_unknown_again", "Waiting"),
        ("remote_result_wins_over_signers", "Applied"),
    ] {
        let case = cases.iter().find(|case| case["name"] == name).unwrap();
        let record = &case["request"]["params"]["records"][0];
        let key = RecordKey::new(
            record["id"].as_str().unwrap(),
            record["digest"].as_str().unwrap(),
        )
        .unwrap();
        let keys = RecordSet::new(vec![key.clone()]).unwrap();
        for reply in [&case["reply"], &case["watch"]["notice"]] {
            let snapshot = keys.decode(&serde_json::to_vec(reply).unwrap()).unwrap();
            let answer = snapshot.record(&key).unwrap();
            let target = &answer.targets[&machine("b")];
            if expected == "Waiting" {
                assert_eq!(target.state, TargetState::Waiting);
                assert_eq!(target.reason.as_deref(), Some("signer_unknown"));
            }
            let mut row = row("mixed-outcomes");
            let mut computers = reply["records"][0]["targets"].as_array().unwrap().clone();
            computers[0]["name"] = "My Computer".into();
            computers[0]["name_source"] = "paired".into();
            computers[0]["this_computer"] = true.into();
            computers[1]["name"] = "MacBook".into();
            computers[1]["name_source"] = "paired".into();
            row["fleet"]["computers"] = computers.into();
            let shown = card_of(&alone(row));
            let remote = &shown.computers[1];
            assert_eq!(remote.word, expected, "{name}");
            assert_eq!(
                remote.reason.as_deref(),
                (expected == "Waiting")
                    .then_some("MacBook doesn’t recognize who signed the approval."),
                "{name}"
            );
            assert_ne!(shown.confirmed, Some((2, 2)));
        }
    }

    let mut row = row("mixed-outcomes");
    for computer in row["fleet"]["computers"].as_array_mut().unwrap() {
        computer["state"] = "waiting".into();
        computer["reason"] = "signer_unknown".into();
    }
    let shown = card_of(&alone(row));
    assert_eq!(
        shown.computers[0].reason.as_deref(),
        Some("This computer doesn’t recognize who signed the approval.")
    );
    assert_eq!(
        shown.computers[1].reason.as_deref(),
        Some("Juniper doesn’t recognize who signed the approval.")
    );
    assert_eq!(
        shown.computers[2].reason.as_deref(),
        Some("That computer doesn’t recognize who signed the approval.")
    );
    assert_eq!(shown.confirmed, Some((0, 3)));
}

#[test]
fn a_reason_on_another_computers_row_names_that_computer() {
    for (reason, named, unnamed) in [
        (
            "policy_denied",
            "Juniper doesn’t allow this permission.",
            "That computer doesn’t allow this permission.",
        ),
        (
            "not_paired",
            "Juniper isn’t paired with this computer.",
            "That computer isn’t paired with this computer.",
        ),
        (
            "key_unknown",
            "Juniper’s answers can’t be checked here yet.",
            "That computer’s answers can’t be checked here yet.",
        ),
        (
            "guard_unavailable",
            "Juniper can’t run the required check.",
            "That computer can’t run the required check.",
        ),
    ] {
        let mut row = row("mixed-outcomes");
        for computer in row["fleet"]["computers"].as_array_mut().unwrap() {
            computer["reason"] = reason.into();
        }
        let shown = card_of(&alone(row));
        let under = |at: usize| shown.computers[at].reason.as_deref();
        assert!(
            under(0).is_some_and(|words| words.contains("his computer")),
            "{reason}"
        );
        assert_eq!((under(1), under(2)), (Some(named), Some(unnamed)));
    }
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
    let names: BTreeSet<&str> = card
        .computers
        .iter()
        .map(|line| line.name.as_str())
        .collect();
    assert_eq!(names.len(), 64);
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
    let machines = Machines::of(held.inventory.as_ref().unwrap(), &Default::default());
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
