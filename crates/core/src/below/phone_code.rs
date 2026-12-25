//! Tests of `crate::wire::phone_code` replies in the words the Add a phone
//! dialog makes of them.

use serde_json::{Value, json};

use crate::panes::computers::add_phone::{
    self as rules, Again, Reason,
    attempt::{Attempt, Next, Stage},
};
use crate::wire::phone_code::{Notice, Purpose, Secret, Write, notice, reply};

const PHONE: &str = "4bb06f8e4e3a7715d201d573d0aa4237";
const NOW: i64 = 1_792_500_000_000;

fn recorded_set() -> Value {
    serde_json::from_str(fixture!("pairing-qr-watch-v3-pretag/events.json")).unwrap()
}

fn recorded_confirm_cases() -> Vec<Value> {
    let set: Value =
        serde_json::from_str(fixture!("pairing-qr-watch-v3-pretag/confirm.json")).unwrap();
    set["cases"].as_array().unwrap().clone()
}

#[test]
fn recorded_claims_mark_only_the_already_paired_one() {
    let mut paired = Vec::new();
    let set = recorded_set();
    for case in set["cases"].as_array().unwrap() {
        let event: Value = serde_json::from_str(case["event_json"].as_str().unwrap()).unwrap();
        if event["state"] != "claimed" {
            continue;
        }
        let notice = notice(case["event_json"].as_str().unwrap().as_bytes())
            .unwrap()
            .unwrap();
        let Notice::Claimed {
            name,
            already_paired,
            ..
        } = notice
        else {
            panic!("{} isn't a claim", case["id"]);
        };
        if already_paired {
            paired.push(case["id"].as_str().unwrap().to_owned());
            assert_eq!(name.as_deref(), Some("iPhone"));
            assert_eq!(
                rules::already_paired(name.as_deref()),
                "iPhone is already paired here. Pairing it again starts afresh."
            );
        }
    }
    assert_eq!(paired, ["claimed_already_paired"]);
}

/// Every reply Callosum recorded for `pairing_qr_confirm`, replayed through
/// the reader and into the attempt, reads in its page's words and buttons.
#[test]
fn every_recorded_confirm_reply_reaches_the_page_in_its_own_words() {
    let cases = recorded_confirm_cases();
    assert_eq!(cases.len(), 7, "a yes, wrong words and five reasons");

    for purpose in [Purpose::Add, Purpose::Check(PHONE.into())] {
        for case in &cases {
            let id = case["id"].as_str().unwrap();
            let bytes = case["reply_json"].as_str().unwrap().as_bytes();
            let write = Write::Confirm {
                window: 42,
                words: Secret::new("river apple cloud lamp"),
            };
            let answer = reply(&write, bytes).expect("a recorded confirm reply");

            let mut attempt = Attempt::default();
            let number = attempt.begin(purpose.clone());
            assert_eq!(
                attempt.opened(number, Some((42, NOW + 300_000))),
                Some(Next::Watch(42))
            );
            assert_eq!(
                attempt.heard(
                    number,
                    Notice::Claimed {
                        name: Some("iPhone".into()),
                        fingerprint: PHONE.into(),
                        already_paired: false,
                    },
                    NOW,
                ),
                None
            );
            attempt.sent();
            let next = attempt.answered(number, Ok(answer));

            match id {
                "granted" => {
                    assert_eq!(next, Some(Next::Look));
                    let Some(Stage::Added {
                        name,
                        unconfirmed: None,
                    }) = attempt.stage()
                    else {
                        panic!("{id}: expected Added, got {:?}", attempt.stage());
                    };
                    assert_eq!(
                        rules::added_title(&purpose, name.as_deref()),
                        if purpose == Purpose::Add {
                            "iPhone is added"
                        } else {
                            "iPhone is confirmed"
                        }
                    );
                }
                "wrong_words" => {
                    assert_eq!(next, None);
                    let Some(Stage::Over(over)) = attempt.stage() else {
                        panic!("wrong_words: expected Over, got {:?}", attempt.stage());
                    };
                    assert_eq!(*over, rules::Over::Mismatch);
                    assert_eq!(
                        over.title(&purpose),
                        if purpose == Purpose::Add {
                            "The phone wasn\u{2019}t added"
                        } else {
                            "The phone wasn\u{2019}t confirmed"
                        }
                    );
                    assert_eq!(
                        over.words(&purpose),
                        "These aren\u{2019}t the words the phone showed. If you didn\u{2019}t \
                         mistype them, another device may have used the code."
                    );
                }
                "device_not_available"
                | "device_changed"
                | "paired_otherwise"
                | "not_a_verified_phone"
                | "no_proof" => {
                    assert_eq!(next, None);
                    let Some(Stage::NotPaired { reason, name }) = attempt.stage() else {
                        panic!("{id}: expected NotPaired, got {:?}", attempt.stage());
                    };
                    let (expected_reason, expected_words, expected_button) = match id {
                        "device_not_available" => (
                            Reason::DeviceNotAvailable,
                            "iPhone isn\u{2019}t in your account any more.".to_owned(),
                            Again::NewCode,
                        ),
                        "device_changed" => (
                            Reason::DeviceChanged,
                            "Something changed while you were pairing. Show a new code.".to_owned(),
                            Again::NewCode,
                        ),
                        "paired_otherwise" => (
                            Reason::PairedOtherwise,
                            "iPhone is paired here in another way, for example as a computer. \
                             Unpair it first."
                                .to_owned(),
                            Again::OnlyClose,
                        ),
                        "not_a_verified_phone" | "no_proof" => (
                            if id == "not_a_verified_phone" {
                                Reason::NotAVerifiedPhone
                            } else {
                                Reason::NoProof
                            },
                            "This phone couldn\u{2019}t show that it\u{2019}s paired here. Pair it again."
                                .to_owned(),
                            Again::PairAgain,
                        ),
                        _ => unreachable!(),
                    };
                    assert_eq!(*reason, expected_reason, "{id}");
                    assert_eq!(name.as_deref(), Some("iPhone"), "{id}");
                    assert_eq!(reason.words(name.as_deref()), expected_words, "{id}");
                    assert_eq!(reason.again(), expected_button, "{id}");
                    assert!(!attempt.takes_words(), "{id}: no more words on this code");
                    assert_eq!(attempt.confirm("river apple cloud lamp"), None);
                    // The watch declining the window afterwards keeps this page.
                    assert_eq!(attempt.heard(number, Notice::Declined, NOW), None);
                    assert_eq!(attempt.unfollowed(number), None);
                    assert!(matches!(attempt.stage(), Some(Stage::NotPaired { .. })));
                    assert_eq!(attempt.leave(), None, "{id}: window is over already");
                    assert_eq!(attempt.stage(), None, "{id}: closing ended the session");
                }
                other => panic!("a recorded reply nobody listed: {other}"),
            }
        }
    }
}

/// `confirm.json` holds no reply with a `reason` Connected Devices of a later
/// version might add, so this one reply is written by hand.
#[test]
fn a_hand_written_unknown_reason_reads_like_other_pairing_failures() {
    let bytes = serde_json::to_vec(&json!({
        "result": "mismatch",
        "reason": "a_reason_from_later",
    }))
    .unwrap();
    let write = Write::Confirm {
        window: 42,
        words: Secret::new("river apple cloud lamp"),
    };
    let answer = reply(&write, &bytes).unwrap();

    let mut attempt = Attempt::default();
    let number = attempt.begin(Purpose::Add);
    assert_eq!(
        attempt.opened(number, Some((42, NOW + 300_000))),
        Some(Next::Watch(42))
    );
    assert_eq!(
        attempt.heard(
            number,
            Notice::Claimed {
                name: Some("iPhone".into()),
                fingerprint: PHONE.into(),
                already_paired: false,
            },
            NOW,
        ),
        None
    );
    attempt.sent();
    assert_eq!(attempt.answered(number, Ok(answer)), None);

    let Some(Stage::NotPaired { reason, name }) = attempt.stage() else {
        panic!("expected NotPaired, got {:?}", attempt.stage());
    };
    assert_eq!(*reason, Reason::Other);
    assert_eq!(
        reason.words(name.as_deref()),
        "The words were right, but the phone couldn\u{2019}t be paired. Show a new code."
    );
    assert_eq!(reason.again(), Again::NewCode);
    assert!(!attempt.takes_words());
}
