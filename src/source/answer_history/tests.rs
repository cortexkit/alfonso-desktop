use alfonso_core::wire::{Link, consent, permissions};
use serde_json::json;

use super::*;

const SHED: &str = "shed";

fn card(id: &str) -> consent::Card {
    let card = json!({"elicitationId": id, "kind": "consent", "state": "pending",
        "title": "Open a page", "prompt": "Open it?", "createdAtMs": 1,
        "options": [{"id": "allow", "label": "Allow", "effect": "grant"}]});
    consent::card(&card).unwrap()
}

fn list(data: &mut Data, computer: Option<&str>, ids: &[&str]) {
    let cards = ids.iter().map(|id| card(id)).collect();
    Shown::apply(&mut data.approvals, |held| match computer {
        None => held.apply(consent::Update::All(cards)),
        Some(computer) => held.apply_there(computer, consent::Update::All(cards)),
    });
}

#[test]
fn a_request_that_left_its_list_has_that_computer_read_again() {
    let mut data = Data::new(Link::Connecting);
    list(&mut data, None, &["here-1", "here-2"]);
    list(&mut data, Some(SHED), &["shed-1"]);
    let mut reads = Reads::default();
    assert!(reads.answered(&data).is_empty(), "the lists as they are");
    assert!(reads.answered(&data).is_empty());

    list(&mut data, None, &["here-1", "here-2", "here-3"]);
    assert!(
        reads.answered(&data).is_empty(),
        "a new request is no answer"
    );
    list(&mut data, Some(SHED), &[]);
    assert_eq!(reads.answered(&data), [Some(SHED.to_owned())]);
    list(&mut data, None, &["here-1", "here-3"]);
    assert_eq!(reads.answered(&data), [None]);
    assert!(reads.answered(&data).is_empty(), "once");
}

#[test]
fn a_change_of_the_permissions_here_has_this_computer_read_again() {
    let mut data = Data::new(Link::Connecting);
    let mut reads = Reads::default();
    reads.answered(&data);
    let served: serde_json::Value = serde_json::from_str(include_str!(
        "../../../fixtures/permissions-v1/list-all-unreachable.json"
    ))
    .unwrap();
    data.apply_permission_inventory(permissions::inventory(&served["reply"]));
    assert_eq!(reads.answered(&data), [None]);
}
