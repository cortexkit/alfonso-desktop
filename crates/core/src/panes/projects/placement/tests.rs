use serde_json::{Value, json};

use super::*;
use crate::wire::projects::Write;
use crate::wire::projects::computers;

const A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const B: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
const C: &str = "cccccccccccccccccccccccccccccccc";
const D: &str = "dddddddddddddddddddddddddddddddd";

fn read(file: &str) -> Locations {
    let [row]: [Value; 1] = serde_json::from_str(file).unwrap();
    computers::locations(&serde_json::to_vec(&row["reply"]).unwrap()).unwrap()
}

fn paired<'a>(entries: &[(&'a str, Option<&'a str>)]) -> Vec<PairedComputer<'a>> {
    entries
        .iter()
        .map(|&(fingerprint, box_id)| PairedComputer {
            fingerprint,
            box_id,
        })
        .collect()
}

fn machines<'a>(computers: &Computers<'a>) -> Vec<(&'a str, &'a str)> {
    computers
        .candidates()
        .iter()
        .map(|candidate| (candidate.machine, candidate.fingerprint))
        .collect()
}

#[test]
fn only_a_unique_valid_box_id_other_than_this_computer_makes_a_candidate() {
    let inventory = paired(&[
        ("fp-b", Some(B)),
        // Two pairings, one of them offline, name the same box: neither is
        // that computer.
        ("fp-d-online", Some(D)),
        ("fp-d-offline", Some(D)),
        ("fp-unknown", None),
        ("fp-self", Some(A)),
        ("fp-loud", Some("BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB")),
        ("fp-short", Some("cccc")),
        // A blank link reaches no computer, whatever box it names.
        ("", Some("eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee")),
        ("  ", Some("ffffffffffffffffffffffffffffffff")),
        // A paired computer with no projects needs no directory row.
        ("fp-c", Some(C)),
    ]);
    let computers = Computers::new(Some(A), inventory.clone());
    assert_eq!(computers.this_computer(), Some(A));
    assert_eq!(machines(&computers), [(B, "fp-b"), (C, "fp-c")]);
    assert_eq!(computers.candidate(D), None);
    assert_eq!(computers.candidate(A), None);
    // Without this computer's id, no paired computer can be told from it.
    for unknown in [None, Some("Studio Mac")] {
        assert!(
            Computers::new(unknown, inventory.clone())
                .candidates()
                .is_empty()
        );
    }
}

#[test]
fn a_fresh_empty_directory_names_a_paired_computer_and_an_older_reply_names_none() {
    let inventory = paired(&[("fp-b", Some(B))]);
    let current = read(fixture!("project-computers-v1/old-member-v1.1.json"));
    assert!(current.projects.is_empty() && current.workspaces.is_empty());
    let computers = Computers::new(current.this_computer.as_deref(), inventory.clone());
    assert_eq!(machines(&computers), [(B, "fp-b")]);
    for older in [
        fixture!("project-computers-v1/old-member.json"),
        fixture!("project-computers-v1/fleet.json"),
        fixture!("project-computers-v1/sharing-disabled.json"),
    ] {
        let older = read(older);
        let computers = Computers::new(older.this_computer.as_deref(), inventory.clone());
        assert!(computers.candidates().is_empty());
        let labels = Labels::new(
            &computers,
            Some("Studio"),
            |_| Some("Workshop"),
            Some(&older),
        );
        assert_eq!(labels.peer(B), None);
        assert_eq!(labels.here(), "Studio · This computer");
    }
}

fn labels(
    this_computer: &str,
    here: Option<&str>,
    peers: &[(&str, &str, Option<&str>)],
    directory: Option<&Locations>,
) -> Labels {
    let inventory: Vec<_> = peers
        .iter()
        .map(|&(fingerprint, machine, _)| PairedComputer {
            fingerprint,
            box_id: Some(machine),
        })
        .collect();
    let computers = Computers::new(Some(this_computer), inventory);
    let name = |fingerprint: &str| {
        peers
            .iter()
            .find(|peer| peer.0 == fingerprint)
            .and_then(|peer| peer.2)
    };
    Labels::new(&computers, here, name, directory)
}

#[test]
fn this_computer_is_named_from_its_inventory_and_never_takes_an_id() {
    assert_eq!(
        this_computer_label(Some("Studio")),
        "Studio · This computer"
    );
    assert_eq!(
        this_computer_label(Some("  Studio ")),
        "Studio · This computer"
    );
    for unnamed in [None, Some(""), Some("   ")] {
        assert_eq!(this_computer_label(unnamed), "This computer");
    }
    // A peer with this computer's name, in any case and spacing, takes the
    // suffix; this computer keeps its plain label.
    let namesake = labels(A, Some("Studio"), &[("fp-b", B, Some(" studio "))], None);
    assert_eq!(namesake.here(), "Studio · This computer");
    assert_eq!(namesake.peer(B), Some("studio · bbbbbbbb"));
    assert_eq!(namesake.machine(A), Some("Studio · This computer"));
    assert_eq!(namesake.machine(B), Some("studio · bbbbbbbb"));
    assert_eq!(namesake.machine("fp-b"), None);
    let unnamed_here = labels(A, None, &[("fp-b", B, Some("Workshop"))], None);
    assert_eq!(unnamed_here.here(), "This computer");
    assert_eq!(unnamed_here.peer(B), Some("Workshop"));
}

#[test]
fn peers_with_one_name_take_the_shortest_start_of_their_ids_that_differs() {
    let first = "0123456789abcdef0123456789abcdef";
    let second = "01234567ffffffffffffffffffffffff";
    let third = "fedcba9876543210fedcba9876543210";
    let named = labels(
        A,
        Some("Studio"),
        &[
            ("fp-1", first, Some("Workshop")),
            ("fp-2", second, Some("WORKSHOP")),
            ("fp-3", third, Some("Garage")),
        ],
        None,
    );
    assert_eq!(named.peer(first), Some("Workshop · 012345678"));
    assert_eq!(named.peer(second), Some("WORKSHOP · 01234567f"));
    assert_eq!(named.peer(third), Some("Garage"));
    // This computer's id counts among the ids a suffix must differ from.
    let near_here = "aaaaaaaaa0000000000000000000000a";
    let unnamed = labels(A, None, &[("fp", near_here, None)], None);
    assert_eq!(
        unnamed.peer(near_here),
        Some("Another computer · aaaaaaaaa0")
    );
}

fn directory(projects: Value, workspaces: Value) -> Locations {
    let body = json!({"result": {
        "generation": 1,
        "thisComputer": A,
        "projects": projects,
        "workspaces": workspaces,
    }});
    computers::locations(&serde_json::to_vec(&body).unwrap()).unwrap()
}

#[test]
fn a_peer_without_an_inventory_name_takes_one_only_where_the_directory_agrees() {
    let agreeing = directory(
        json!([{"projectId": "pj-x", "computers": [
            {"machine": C, "name": "Lab", "rootKeys": [], "unkeyed": true}
        ]}]),
        json!([{"workspaceId": "wk-x", "computers": [{"machine": C, "name": " Lab "}]}]),
    );
    let conflicting = directory(
        json!([{"projectId": "pj-x", "computers": [
            {"machine": C, "name": "Lab", "rootKeys": [], "unkeyed": true}
        ]}]),
        json!([{"workspaceId": "wk-x", "computers": [{"machine": C, "name": "Garage"}]}]),
    );
    let peers = [("fp-b", B, Some("Workshop")), ("fp-c", C, None)];
    let with = |directory: &Locations| labels(A, Some("Studio"), &peers, Some(directory));
    assert_eq!(with(&agreeing).peer(C), Some("Lab"));
    assert_eq!(
        with(&conflicting).peer(C),
        Some("Another computer · cccccccc")
    );
    // The inventory's name wins over the directory's.
    let renamed = labels(
        A,
        Some("Studio"),
        &[("fp-c", C, Some("Workshop"))],
        Some(&agreeing),
    );
    assert_eq!(renamed.peer(C), Some("Workshop"));
    // B isn't in the directory at all and keeps its inventory name.
    assert_eq!(with(&agreeing).peer(B), Some("Workshop"));
    assert_eq!(
        labels(A, None, &[("fp-b", B, None)], Some(&agreeing)).peer(B),
        Some("Another computer · bbbbbbbb")
    );
    // A fallback name collides like any other.
    let clash = labels(
        A,
        Some("Studio"),
        &[("fp-b", B, Some("LAB")), ("fp-c", C, None)],
        Some(&agreeing),
    );
    assert_eq!(clash.peer(B), Some("LAB · bbbbbbbb"));
    assert_eq!(clash.peer(C), Some("Lab · cccccccc"));
}

#[test]
fn the_same_facts_give_the_same_labels_in_any_inventory_order() {
    let fleet = read(fixture!("project-computers-v1/fleet-v1.1.json"));
    let forward = labels(
        A,
        Some("Studio Mac"),
        &[("fp-b", B, None), ("fp-c", C, Some("Studio Mac"))],
        Some(&fleet),
    );
    let backward = labels(
        A,
        Some("Studio Mac"),
        &[("fp-c", C, Some("Studio Mac")), ("fp-b", B, None)],
        Some(&fleet),
    );
    assert_eq!(forward, backward);
    // The recorded directory gives B no name.
    assert_eq!(forward.peer(B), Some("Another computer · bbbbbbbb"));
    assert_eq!(forward.peer(C), Some("Studio Mac · cccccccc"));
    assert_eq!(forward.here(), "Studio Mac · This computer");
}

fn place(row: &Value) -> Place {
    serde_json::from_value(row.clone()).unwrap()
}

#[test]
fn a_head_row_is_labelled_only_by_its_place_box_against_this_computer_and_the_candidates() {
    let [row]: [Value; 1] =
        serde_json::from_str(fixture!("agent-sessions-v1/where-many-hub-mixed.json")).unwrap();
    let [here, away]: [Value; 2] = row["reply"]["result"]["agents"]
        .as_array()
        .unwrap()
        .clone()
        .try_into()
        .unwrap();
    let this = here["holder_box"].as_str().unwrap();
    let holder = away["holder_box"].as_str().unwrap();
    let shown = labels(
        this,
        Some("Studio"),
        &[("paired-a", holder, Some("Workshop"))],
        None,
    );
    assert_eq!(
        shown.head(Some(&place(&here))),
        Some("Studio · This computer")
    );
    assert_eq!(shown.head(Some(&place(&away))), Some("Workshop"));
    assert_eq!(shown.head(None), None);

    // A box id no pairing names, or two pairings name, gives no label.
    let unknown = labels_for(this, &[("paired-a", B)]);
    assert_eq!(unknown.head(Some(&place(&away))), None);
    let shared = labels_for(this, &[("paired-a", holder), ("paired-b", holder)]);
    assert_eq!(shared.head(Some(&place(&away))), None);
    assert_eq!(shared.head(Some(&place(&here))), Some("This computer"));

    // A claim that contradicts itself, or names no box, gives none either.
    for (status, holder_box) in [
        ("held_elsewhere", Value::from(this)),
        ("held_here", Value::from(holder)),
        ("held_elsewhere", Value::Null),
        ("unclaimed", Value::from(holder)),
        ("archived", Value::from(this)),
        ("held_elsewhere", Value::from(holder.to_uppercase())),
    ] {
        let mut row = away.clone();
        row["status"] = status.into();
        row["holder_box"] = holder_box.clone();
        assert_eq!(
            shown.head(Some(&place(&row))),
            None,
            "{status} {holder_box}"
        );
    }
}

fn labels_for(this_computer: &str, peers: &[(&str, &str)]) -> Labels {
    let peers: Vec<_> = peers
        .iter()
        .map(|&(fingerprint, machine)| (fingerprint, machine, Some("Workshop")))
        .collect();
    labels(this_computer, None, &peers, None)
}

mod count;
mod ids;
