//! Tests of `crate::wire::consent` that need a page: its words, rows or controls.

use crate::panes::ask_dialog::approval::needs_proof_there;
use crate::wire::consent::classified_answer;
use crate::wire::consent::*;
use serde_json::Value;

/// A paired computer refuses an Allow from this app on a card that needs
/// the person's check, as it refuses a phone without the check's mark.
#[test]
fn a_refused_check_on_a_paired_computer_needs_proof_there() {
    let cases: Value =
        serde_json::from_slice(fixture_bytes!("consent-card-picks-v1.1/cases.json")).unwrap();
    let refused =
        serde_json::to_vec(&cases["answer_refusals"]["missing-phone-mark"]["reply"]["body"])
            .unwrap();
    let delivery = classified_answer(&refused);
    assert!(needs_proof_there(&delivery), "{delivery:?}");
    assert!(needs_proof_there(&AnswerDelivery::CommandNotHere));
    let declined = serde_json::to_vec(&cases["decline"]["reply"]["body"]).unwrap();
    assert!(!needs_proof_there(&classified_answer(&declined)));
    assert!(!needs_proof_there(&AnswerDelivery::NotTaken(
        "This approval has expired.".into()
    )));
}
