//! Tests of `crate::wire::consent` that need a page: its words, rows or controls.

use crate::wire::consent::*;
use serde_json::Value;
use std::path::PathBuf;

fn folder() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(format!("../../fixtures/{SET}"))
}

fn bytes(name: &str) -> Vec<u8> {
    std::fs::read(folder().join(name)).unwrap_or_else(|error| panic!("{name}: {error}"))
}

fn json(name: &str) -> Value {
    serde_json::from_slice(&bytes(name)).unwrap_or_else(|error| panic!("{name}: {error}"))
}

/// The card as this computer's Desktop reads it.
fn served() -> Card {
    card(&json("desktop-get-reply.json")["result"]).unwrap()
}

/// No Allow is ever built for this card, by any of the ways an answer is
/// made, though Cingulate would take the recorded choice-only Allow: an
/// Allow stands for a recovery file, which only the phone makes.
#[test]
fn recovery_passkey_allow_is_never_built() {
    let card = served();
    let allow = json("answer-desktop-allow-request.json");
    assert_eq!(allow["params"]["choiceId"], "allow");
    assert_eq!(
        allow["params"].as_object().unwrap().len(),
        3,
        "the recorded Allow is choice-only"
    );
    for option in card.options.iter().filter(|o| o.effect != "decline") {
        let refused = crate::panes::ask_dialog::approval::ON_YOUR_PHONE;
        assert_eq!(
            AnswerRequest::new(&card, &option.id, Vec::new())
                .err()
                .as_deref(),
            Some(refused)
        );
        assert_eq!(
            AnswerRequest::picked(&card, &option.id, &Default::default())
                .err()
                .as_deref(),
            Some(refused)
        );
    }
    // Even a card that calls its Decline something else keeps it, and a
    // grant renamed to look like one is still refused.
    let mut renamed = card.clone();
    renamed.options[0].id = "decline".into();
    renamed.options[1].id = "no".into();
    assert!(AnswerRequest::new(&renamed, "no", Vec::new()).is_ok());
    assert!(AnswerRequest::new(&renamed, "decline", Vec::new()).is_err());
}

const SET: &str = "vault-recovery-passkey-served-v1.1";
