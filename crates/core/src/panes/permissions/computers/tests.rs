use serde_json::{Value, json};

use super::super::recorded;
use super::*;
use crate::wire::permissions::Grant;

/// A computer entry as `fleet.computers` lists it.
fn entry(id: &str, name: Option<&str>, source: Option<&str>) -> Value {
    json!({"machine_id": id, "name": name, "name_source": source, "state": "applied"})
}

/// The recorded shared row, sent to `computers` instead of its own.
fn sent_to(id: &str, computers: Vec<Value>) -> Value {
    let mut row = recorded::row("applied");
    row["id"] = id.into();
    row["fleet"]["computers"] = Value::Array(computers);
    row
}

/// The inventory listing `rows`, and every computer in it.
fn machines_in(rows: Vec<Value>) -> (Vec<Grant>, Machines) {
    let inventory = recorded::whole(&recorded::listing(rows, "v"));
    let machines = Machines::of(&inventory);
    (inventory.grants, machines)
}

/// The computers of the first row.
fn computers(grants: &[Grant]) -> &[Computer] {
    &grants[0].shared.as_ref().unwrap().computers
}

#[test]
fn a_prefix_has_eight_characters_or_as_many_as_tell_the_computers_apart() {
    let ids = [
        "f358a05c11",
        "f358a05d99",
        "75bc40e322",
        "abc",
        "1234567890ab",
        "1234567890cd",
        "abcdefgh",
        "abcdefghij",
    ];
    let (_, machines) = machines_in(vec![sent_to(
        "row",
        ids.iter()
            .map(|id| entry(id, Some("Studio"), Some("paired")))
            .collect(),
    )]);
    let prefixes: Vec<String> = ids.iter().map(|id| machines.prefix(id)).collect();
    assert_eq!(
        prefixes,
        [
            "f358a05c",
            "f358a05d",
            "75bc40e3",
            "abc",
            "1234567890a",
            "1234567890c",
            "abcdefgh",
            "abcdefghi",
        ]
    );

    // The recorded computers differ only in their last character, so each
    // shows its whole id.
    let inventory = recorded::whole(&recorded::reply("applied"));
    let machines = Machines::of(&inventory);
    assert_eq!(
        machines.prefix(&recorded::machine("a")),
        recorded::machine("a")
    );
    // Alone in its list, a computer shows eight characters.
    let inventory = recorded::whole(&recorded::reply("pending"));
    assert_eq!(
        Machines::of(&inventory).prefix(&recorded::machine("a")),
        "00000000"
    );
}

#[test]
fn a_computer_is_named_alone_only_by_a_paired_name_no_other_computer_has() {
    let (grants, machines) = machines_in(vec![
        sent_to(
            "first",
            vec![
                entry("f358a05c11", Some("Studio"), Some("paired")),
                entry(
                    "75bc40e322",
                    Some("Unknown computer \u{2039}75bc40e322\u{203a}"),
                    Some("unknown"),
                ),
                entry("aaaaaaaa01", None, Some("paired")),
                entry("bbbbbbbb02", Some(""), Some("paired")),
                entry("cccccccc03", Some("Laptop"), None),
                entry("dddddddd04", Some("Laptop 2"), Some("remote")),
                entry("eeeeeeee05", Some("Twin"), Some("paired")),
                entry("ffffffff06", Some("Twin"), Some("paired")),
            ],
        ),
        // The same computer in another row, by the same name, is no clash.
        sent_to(
            "second",
            vec![entry("f358a05c11", Some("Studio"), Some("paired"))],
        ),
    ]);
    let each: Vec<(String, String, Option<String>)> = computers(&grants)
        .iter()
        .map(|c| (machines.label(c), machines.name(c), machines.plain_name(c)))
        .collect();
    let unnamed = |label: &str| (label.to_owned(), label.to_owned(), None);
    assert_eq!(
        each,
        [
            (
                "Studio \u{b7} f358a05c".to_owned(),
                "Studio".to_owned(),
                Some("Studio".to_owned())
            ),
            unnamed("Unknown computer \u{b7} 75bc40e3"),
            unnamed("Unknown computer \u{b7} aaaaaaaa"),
            unnamed("Unknown computer \u{b7} bbbbbbbb"),
            unnamed("Unknown computer \u{b7} cccccccc"),
            unnamed("Unknown computer \u{b7} dddddddd"),
            unnamed("Twin \u{b7} eeeeeeee"),
            unnamed("Twin \u{b7} ffffffff"),
        ]
    );
    assert_eq!(
        Machines::shown_name(&computers(&grants)[1]),
        UNKNOWN_COMPUTER
    );

    // A name given to another computer under any source clashes too.
    let (grants, machines) = machines_in(vec![sent_to(
        "row",
        vec![
            entry("f358a05c11", Some("Studio"), Some("paired")),
            entry("75bc40e322", Some("Studio"), Some("unknown")),
        ],
    )]);
    assert_eq!(
        machines.name(&computers(&grants)[0]),
        "Studio \u{b7} f358a05c"
    );
}

#[test]
fn a_name_already_carrying_its_prefix_shows_it_once() {
    let (grants, machines) = machines_in(vec![sent_to(
        "row",
        vec![
            entry("f358a05c11", Some("Studio f358a05c"), Some("paired")),
            entry("75bc40e322", Some("Portable"), Some("paired")),
        ],
    )]);
    let studio = &computers(&grants)[0];
    assert_eq!(machines.label(studio), "Studio f358a05c");
    assert_eq!(machines.row_prefix(studio), None);
    assert_eq!(
        machines.row_prefix(&computers(&grants)[1]).as_deref(),
        Some("75bc40e3")
    );
}

#[test]
fn sixty_four_computers_whose_ids_start_alike_are_each_told_apart() {
    let long = "A computer with a name far longer than any line it is shown on, ".repeat(4);
    let ids: Vec<String> = (1..=64)
        .map(|n| format!("c0ffee00c0ffee00c0ff{n:012x}"))
        .collect();
    let rows = ids
        .iter()
        .enumerate()
        .map(|(at, id)| match at + 1 {
            // Two computers share a name.
            62 | 63 => entry(id, Some("Twin"), Some("paired")),
            1 => entry(id, Some(&long), Some("paired")),
            n => entry(id, Some(&format!("Computer {n}")), Some("paired")),
        })
        .collect();
    let (grants, machines) = machines_in(vec![sent_to("row", rows)]);
    let listed = computers(&grants);
    assert_eq!(listed.len(), 64);
    let prefixes: BTreeSet<String> = ids.iter().map(|id| machines.prefix(id)).collect();
    assert_eq!(prefixes.len(), 64, "no two computers share a prefix");
    for (computer, id) in listed.iter().zip(&ids) {
        let prefix = machines.prefix(id);
        assert!(prefix.chars().count() >= 8 && id.starts_with(&prefix));
        let label = machines.label(computer);
        assert_eq!(label.matches(&prefix).count(), 1, "{label}");
        assert_eq!(machines.name(computer).matches(&prefix).count(), {
            usize::from(machines.plain_name(computer).is_none())
        });
    }
    assert_eq!(
        machines.label(&listed[63]),
        format!("Computer 64 \u{b7} {}", machines.prefix(&ids[63]))
    );
    assert_eq!(machines.name(&listed[63]), "Computer 64");
    assert_eq!(
        machines.name(&listed[61]),
        format!("Twin \u{b7} {}", machines.prefix(&ids[61]))
    );
    assert!(machines.label(&listed[0]).starts_with(&long));
}

#[test]
fn each_answer_to_the_grant_and_each_reason_reads_in_plain_words() {
    let words: Vec<&str> = [
        "applied",
        "refused",
        "waiting",
        "queued",
        "pending",
        "unconfirmed",
        "unverifiable",
        "superseded",
        "removed",
        "frobbed",
    ]
    .iter()
    .map(|state| {
        let row = recorded::listing(
            vec![sent_to(
                "row",
                vec![json!({"machine_id": "f358a05c11", "state": state})],
            )],
            "v",
        );
        grant_word(&computers(&recorded::whole(&row).grants)[0].state)
    })
    .collect();
    assert_eq!(
        words,
        [
            "Applied",
            "Refused",
            "Waiting",
            "Queued",
            "No confirmation yet",
            "No confirmation yet",
            "Can\u{2019}t verify",
            "Superseded",
            "Removed",
            "No confirmation yet",
        ]
    );

    let reasons: Vec<Option<&str>> = [
        Some("policy_denied"),
        Some("not_paired"),
        Some("key_unknown"),
        Some("guard_unavailable"),
        Some("signer_unknown"),
        Some("offline"),
        None,
    ]
    .into_iter()
    .map(reason_sentence)
    .collect();
    assert_eq!(
        reasons,
        [
            Some("This computer doesn\u{2019}t allow this permission."),
            Some("This computer isn\u{2019}t paired."),
            Some("This computer doesn\u{2019}t recognize the approval key."),
            Some("The required check isn\u{2019}t available on this computer."),
            Some("This computer doesn\u{2019}t recognize who signed the approval."),
            None,
            None,
        ]
    );
}

#[test]
fn each_answer_to_a_removal_reads_in_plain_words() {
    assert_eq!(
        [
            RemovalWord::Pending,
            RemovalWord::Refused,
            RemovalWord::Removed,
        ]
        .map(removal_word),
        ["Revoke pending", "Refused", "Removed"]
    );
}

#[test]
fn an_answer_time_is_the_computers_own_clock_time_and_only_after_1970() {
    assert_eq!(
        answered_line(Some(1_700_000_000_012), Zone::Utc).as_deref(),
        Some("Answered at 22:13")
    );
    assert_eq!(
        answered_line(Some(1_059_999), Zone::Utc).as_deref(),
        Some("Answered at 00:17")
    );
    for missing in [None, Some(0), Some(-5)] {
        assert_eq!(answered_line(missing, Zone::Utc), None);
    }
}
