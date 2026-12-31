//! A fleet filing's list read again: which pages prove the filing still
//! waits, which prove it gone, and which prove nothing.

use serde_json::{Value, json};
use subc_client_rs::CallError;

use super::readback::{Fold, MOST_MS, MOST_PAGES, Readback, Step, Target};
use super::samples::{self, record, recording};
use super::switched_for_tests;
use crate::wire::consent::Features;

const AT: i64 = 1_000;

/// The served v4 card on this computer's list, as Approvals filed it.
fn filed() -> Value {
    record("local-desktop-v4-get.json")
}

/// The card's id and filing, as an answer was made from them.
fn target(record: &Value) -> Target {
    let card = samples::card(record);
    Target::new(&card.id, card.fleet.as_deref().unwrap())
}

/// What a list declares while the app answers no fleet card, written out.
const HIDING: [&str; 21] = [
    "option-group",
    "secret-use-approval",
    "sandbox-escape-approval",
    "vault-access-approval",
    "sandbox-escape-always",
    "transient-preview",
    "transient-preview-once",
    "option-presence",
    "vault-recovery-passkey",
    "grant-card",
    "grant-card-groups",
    "grant-card-secrets",
    "grant-card-batch",
    "flow-install-grants",
    "flow-install-entry-statements",
    "flow-install-fleet-statements",
    "served-time",
    "secret-rule-port",
    "folder-choice",
    "grant-card-batch-64",
    "option-grant",
];

/// What a list declares while the app answers fleet cards, written out.
const DECLARING: [&str; 27] = [
    "option-group",
    "secret-use-approval",
    "sandbox-escape-approval",
    "vault-access-approval",
    "sandbox-escape-always",
    "transient-preview",
    "transient-preview-once",
    "option-presence",
    "vault-recovery-passkey",
    "grant-card",
    "grant-card-groups",
    "grant-card-secrets",
    "grant-card-batch",
    "flow-install-grants",
    "flow-install-entry-statements",
    "flow-install-fleet-statements",
    "served-time",
    "secret-rule-port",
    "secret-use-envelope",
    "grant-card-alternatives",
    "secret-hour",
    "grant-hour",
    "secret-sign-in",
    "secret-program-input",
    "folder-choice",
    "grant-card-batch-64",
    "option-grant",
];

fn page(records: &[&Value], next: Option<&str>) -> Result<Vec<u8>, CallError> {
    let mut body = json!({"result": {"records": records, "revision": "pending-v1:1"}});
    if let Some(next) = next {
        body["result"]["continuation"] = json!(next);
    }
    Ok(serde_json::to_vec(&body).unwrap())
}

/// What a read of `pages`, each answering the page asked before it, comes
/// to, with the parameters of every page it asked for.
fn read(mut fold: Fold, pages: &[Result<Vec<u8>, CallError>]) -> (Readback, Vec<Value>) {
    let mut asked = vec![fold.first()];
    for reply in pages {
        match fold.page(reply, AT + 1) {
            Step::Page(params) => asked.push(params),
            Step::Done(readback) => return (readback, asked),
        }
    }
    panic!("the read asked for a page no test answered: {asked:?}");
}

/// Every page declares what the app's lists declare now: the features of the
/// ordinary cards, and the envelope's after them only while the app answers
/// fleet cards.
#[test]
fn the_read_asks_for_each_page_with_the_lists_own_features_and_its_continuation() {
    let card = filed();
    let mut other = record("local-desktop-local-v2-get.json");
    other["elicitationId"] = json!("el_2");
    for (on, features) in [(false, json!(HIDING)), (true, json!(DECLARING))] {
        let _set = switched_for_tests(on);
        let (readback, asked) = read(
            Fold::new(
                target(&card),
                AT,
                Features {
                    option_grants: true,
                    ..Features::default()
                },
            ),
            &[
                page(&[&other], Some("second")),
                page(&[], Some("third")),
                page(&[&card], None),
            ],
        );
        assert_eq!(readback, Readback::Pending, "on {on}");
        assert_eq!(
            asked,
            [
                json!({"clientFeatures": features}),
                json!({"clientFeatures": features, "continuation": "second"}),
                json!({"clientFeatures": features, "continuation": "third"}),
            ],
            "on {on}"
        );
    }
}

#[test]
fn a_local_read_back_keeps_settings_cards_in_the_list() {
    let card = filed();
    let (_, requests) = read(
        Fold::new(
            target(&card),
            AT,
            Features {
                settings: true,
                ..Features::default()
            },
        ),
        &[page(&[], Some("second")), page(&[&card], None)],
    );
    assert_eq!(requests.len(), 2);
    for params in requests {
        let features = params["clientFeatures"].as_array().unwrap();
        assert!(features.contains(&json!("config-plan")));
        assert!(features.contains(&json!("config-plan-files")));
    }
}

/// The same empty list, before and after the app declares the envelope: as
/// the older reader was served it, it proves nothing; the app's own read,
/// declaring the envelope, proves the filing gone from it. Whatever else
/// the app does, a read that left the envelope out proves nothing.
#[test]
fn only_a_list_that_declares_the_envelope_proves_a_filing_gone() {
    let card = filed();
    // The older reader's empty list, recorded without the envelope feature.
    let older = recording(samples::V19, "older-reader-list.json");
    let older = || Ok(serde_json::to_vec(&older["reply"]).unwrap());
    let own = || Fold::new(target(&card), AT, Features::default());
    {
        let _off = switched_for_tests(false);
        for pages in [vec![older()], vec![page(&[], Some("two")), page(&[], None)]] {
            assert_eq!(
                read(own(), &pages).0,
                Readback::Unknown,
                "a list that hides fleet cards proves nothing by leaving one out"
            );
        }
    }
    let _on = switched_for_tests(true);
    assert_eq!(read(own(), &[older()]).0, Readback::Absent);
    assert_eq!(
        read(own(), &[page(&[], Some("two")), page(&[], None)]).0,
        Readback::Absent
    );
    assert_eq!(
        read(
            Fold::declaring_for_tests(target(&card), AT, &HIDING),
            &[older()]
        )
        .0,
        Readback::Unknown,
        "judged by what the read itself declared"
    );
}

#[test]
fn a_filing_listed_twice_anywhere_in_the_list_proves_nothing() {
    let card = filed();
    // The same id and round, another statement: a filing that isn't the
    // one answered.
    let flat = record("v4-flat-host-get.json");
    assert_eq!(flat["elicitationId"], card["elicitationId"]);
    let declared = || Fold::declaring_for_tests(target(&card), AT, &DECLARING);
    for pages in [
        vec![page(&[&card], Some("two")), page(&[&flat], None)],
        vec![page(&[&card], Some("two")), page(&[&card], None)],
        vec![page(&[&card, &card], None)],
        vec![page(&[&flat], Some("two")), page(&[&card], None)],
    ] {
        assert_eq!(read(declared(), &pages).0, Readback::Unknown);
    }
    // Once is the filing waiting; the other filing alone is no proof of
    // either.
    assert_eq!(
        read(declared(), &[page(&[&card], None)]).0,
        Readback::Pending
    );
    assert_eq!(
        read(declared(), &[page(&[&flat], None)]).0,
        Readback::Unknown
    );
}

#[test]
fn a_filing_changed_in_place_or_no_longer_pending_is_not_the_one_answered() {
    let card = filed();
    let declared = || Fold::declaring_for_tests(target(&card), AT, &DECLARING);
    let mut controls = Vec::new();
    for change in [
        json!({"round": 0}),
        json!({"round": 1}),
        json!({"noAnswer": "Ask again later."}),
        json!({"expiresAtMs": card["expiresAtMs"].as_i64().unwrap() + 1}),
        json!({"state": "answered"}),
    ] {
        let mut listed = card.clone();
        for (name, value) in change.as_object().unwrap() {
            listed[name] = value.clone();
        }
        controls.push(listed);
    }
    let mut items = card.clone();
    items["secretUse"]["items"][0]["statement_b64url"] = json!("not the statement");
    controls.push(items);
    for listed in &controls {
        assert_eq!(
            read(declared(), &[page(&[listed], None)]).0,
            Readback::Unknown,
            "{listed}"
        );
    }
    // Countdowns aren't the filing: a later reading of the same one counts.
    let mut later = card.clone();
    later["expiresInMs"] = json!(1);
    assert_eq!(
        read(declared(), &[page(&[&later], None)]).0,
        Readback::Pending
    );
}

#[test]
fn a_marked_card_that_cant_be_read_is_found_by_its_raw_items() {
    let mut card = filed();
    card["secretUse"]["items"][0]["statement_b64url"] = json!("e30");
    let mut other = card.clone();
    other["secretUse"]["items"][0]["statement_b64url"] = json!("e31");
    assert!(samples::card(&card).fleet.is_some());
    let declared = || Fold::declaring_for_tests(target(&card), AT, &DECLARING);
    assert_eq!(
        read(declared(), &[page(&[&card], None)]).0,
        Readback::Pending
    );
    assert_eq!(
        read(declared(), &[page(&[&other], None)]).0,
        Readback::Unknown
    );
}

#[test]
fn a_page_that_cant_be_read_whole_proves_nothing() {
    let card = filed();
    let declared = || Fold::declaring_for_tests(target(&card), AT, &DECLARING);
    let bodies = [
        r#"{"result":{"records":[]},"ok":true}"#.to_owned(),
        r#"{"result":{"records":[],"records":[]}}"#.to_owned(),
        r#"{"result":{"records":[{}]}}"#.to_owned(),
        r#"{"result":{"records":[{"elicitationId":7}]}}"#.to_owned(),
        r#"{"result":{"records":["el_1"]}}"#.to_owned(),
        r#"{"result":{"records":[],"unchanged":true}}"#.to_owned(),
        r#"{"result":{"records":[],"revision":3}}"#.to_owned(),
        r#"{"result":{"records":[],"elicitation":{}}}"#.to_owned(),
        r#"{"result":{}}"#.to_owned(),
        r#"{"records":[{"elicitationId":"x","state":"pending","state":"answered"}]}"#.to_owned(),
        "[]".to_owned(),
        "{".to_owned(),
    ];
    for body in &bodies {
        assert_eq!(
            read(declared(), &[Ok(body.clone().into_bytes())]).0,
            Readback::Unknown,
            "{body}"
        );
    }
    // A bare page reads as one inside `result` does.
    assert_eq!(
        read(declared(), &[Ok(br#"{"records":[]}"#.to_vec())]).0,
        Readback::Absent
    );
    for error in [
        CallError::OutcomeUnknown("lost".into()),
        CallError::NotSent("down".into()),
    ] {
        assert_eq!(read(declared(), &[Err(error)]).0, Readback::Unknown);
    }
}

#[test]
fn a_repeated_continuation_or_too_many_pages_ends_the_read_unknown() {
    let card = filed();
    let declared = || Fold::declaring_for_tests(target(&card), AT, &DECLARING);
    let (readback, asked) = read(
        declared(),
        &[
            page(&[], Some("a")),
            page(&[], Some("b")),
            page(&[], Some("a")),
        ],
    );
    assert_eq!(readback, Readback::Unknown);
    assert_eq!(asked.len(), 3, "no page is asked for again");

    let mut fold = declared();
    let mut asked = 1;
    let readback = loop {
        let next = format!("page {asked}");
        match fold.page(&page(&[], Some(&next)), AT) {
            Step::Page(_) => asked += 1,
            Step::Done(readback) => break readback,
        }
    };
    assert_eq!((readback, asked), (Readback::Unknown, MOST_PAGES));
}

#[test]
fn a_read_that_runs_past_its_time_proves_nothing() {
    let card = filed();
    let declared = || Fold::declaring_for_tests(target(&card), AT, &DECLARING);
    let mut fold = declared();
    assert_eq!(
        fold.page(&page(&[&card], None), AT + MOST_MS - 1),
        Step::Done(Readback::Pending)
    );
    let mut fold = declared();
    assert_eq!(
        fold.page(&page(&[&card], None), AT + MOST_MS),
        Step::Done(Readback::Unknown)
    );
    let mut fold = declared();
    assert!(matches!(
        fold.page(&page(&[], Some("b")), AT),
        Step::Page(_)
    ));
    assert_eq!(
        fold.page(&page(&[], None), AT + MOST_MS),
        Step::Done(Readback::Unknown)
    );
    // A clock that went back is no time inside the read.
    let mut fold = declared();
    assert_eq!(
        fold.page(&page(&[], None), AT - 1),
        Step::Done(Readback::Unknown)
    );
}
