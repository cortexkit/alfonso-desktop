//! Every order in which Connected Devices' answers can come, and what the
//! dialog makes of it.

use super::*;
use crate::wire::computers::{Proof, inventory};

const PHONE: &str = "4bb06f8e4e3a7715d201d573d0aa4237";
const NOW: i64 = 1_792_500_000_000;
const UNTIL: i64 = NOW + 300_000;

fn claimed(name: Option<&str>) -> Notice {
    Notice::Claimed {
        name: name.map(str::to_owned),
        fingerprint: PHONE.into(),
        already_paired: false,
    }
}

fn proof(state: &str, reason: Option<&str>) -> Proof {
    Proof {
        state: state.into(),
        reason: reason.map(str::to_owned),
    }
}

/// A device list with the phone in it, its proof as given, or without it.
fn list(phone: Option<Option<&str>>) -> Inventory {
    let devices: Vec<_> = phone
        .map(|state| {
            let mut row = serde_json::json!({
                "fingerprint": PHONE, "device_class": "phone", "tunnel": "dialing",
            });
            if let Some(state) = state {
                row["proof"] = serde_json::json!({"state": state, "reason": "unlocked"});
            }
            row
        })
        .into_iter()
        .collect();
    let bytes = serde_json::to_vec(&serde_json::json!({ "devices": devices })).unwrap();
    inventory(&bytes).unwrap().0
}

fn check() -> Purpose {
    Purpose::Check(PHONE.into())
}

/// An attempt whose code is on screen.
fn open(purpose: Purpose) -> (Attempt, u64) {
    let mut attempt = Attempt::default();
    let number = attempt.begin(purpose);
    assert_eq!(attempt.stage(), Some(&Stage::Making));
    let next = attempt.opened(number, Some((42, UNTIL)));
    assert_eq!(next, Some(Next::Watch(42)));
    (attempt, number)
}

/// An attempt that asks for the words.
fn scanned(purpose: Purpose) -> (Attempt, u64) {
    let (mut attempt, number) = open(purpose);
    assert_eq!(attempt.heard(number, claimed(Some("Pixel")), NOW), None);
    (attempt, number)
}

/// An attempt whose words are on their way.
fn sent(purpose: Purpose) -> (Attempt, u64) {
    let (mut attempt, number) = scanned(purpose);
    assert!(attempt.confirm("river apple cloud lamp").is_some());
    attempt.sent();
    (attempt, number)
}

fn over(attempt: &Attempt) -> Option<Over> {
    match attempt.stage() {
        Some(Stage::Over(over)) => Some(*over),
        _ => None,
    }
}

fn added(attempt: &Attempt) -> Option<Option<Unconfirmed>> {
    match attempt.stage() {
        Some(Stage::Added { unconfirmed, .. }) => Some(*unconfirmed),
        _ => None,
    }
}

#[test]
fn a_phone_goes_from_the_code_to_the_words_to_added() {
    let (mut attempt, number) = open(Purpose::Add);
    assert_eq!(attempt.heard(number, Notice::Open, NOW), None);
    assert!(!attempt.takes_words());
    attempt.heard(number, Notice::Stranger, NOW);
    let code = |stranger| Stage::Code {
        until_ms: UNTIL,
        stranger,
    };
    assert_eq!(attempt.stage(), Some(&code(true)));
    attempt.heard(number, claimed(Some("Pixel")), NOW + 5_000);
    let words = |note| Stage::Words {
        name: Some("Pixel".into()),
        until_ms: NOW + 125_000,
        note,
        already_paired: false,
    };
    assert_eq!(attempt.stage(), Some(&words(None)));
    // The same phone said again moves nothing, its two minutes neither.
    attempt.heard(number, claimed(Some("Pixel")), NOW + 60_000);
    attempt.heard(number, Notice::Open, NOW + 60_000);
    attempt.heard(number, Notice::Stranger, NOW + 60_000);
    assert_eq!(attempt.stage(), Some(&words(None)));

    let write = attempt.confirm("river apple cloud lamp").unwrap();
    assert_eq!(write.params()["window_id"], 42);
    attempt.sent();
    assert!(attempt.confirm("river apple cloud lamp").is_none(), "once");
    // The person said no to the system, and tries again.
    let said = "You declined. Nothing was added.".to_string();
    assert_eq!(
        attempt.answered(number, Err(Refusal::Said(said.clone()))),
        None
    );
    assert_eq!(attempt.stage(), Some(&words(Some(said))));
    assert!(attempt.confirm("river apple cloud lamp").is_some());
    attempt.sent();
    let answer = Reply::Granted { proof: None };
    assert_eq!(attempt.answered(number, Ok(answer)), Some(Next::Look));
    assert_eq!(added(&attempt), Some(None));
    // The watch's own word of it comes after, and changes nothing.
    assert_eq!(attempt.heard(number, Notice::Granted, NOW), None);
    assert_eq!(attempt.unfollowed(number), None);
    attempt.looked(number, Some(&list(Some(None))));
    assert_eq!(added(&attempt), Some(None));
    assert_eq!(attempt.leave(), None, "nothing is left to end");
}

#[test]
fn the_last_state_ends_each_page_its_own_way() {
    for (scan, notice, expected) in [
        (false, Notice::Expired, Over::CodeRanOut),
        (false, Notice::Declined, Over::Declined),
        (true, Notice::Expired, Over::WordsLate),
        (true, Notice::Declined, Over::Declined),
    ] {
        let (mut attempt, number) = if scan {
            scanned(Purpose::Add)
        } else {
            open(Purpose::Add)
        };
        assert_eq!(attempt.heard(number, notice, NOW), None);
        assert_eq!(over(&attempt), Some(expected));
        assert_eq!(attempt.unfollowed(number), None, "its end is known");
        assert_eq!(attempt.leave(), None);
    }
    // Two states can come as one: a phone added without a word before it.
    let (mut attempt, number) = open(Purpose::Add);
    let next = attempt.heard(number, Notice::Granted, NOW);
    assert_eq!((next, added(&attempt)), (Some(Next::Look), Some(None)));
}

/// While the words' answer is on its way, the watch's end waits for it: the
/// answer alone tells wrong words from a phone that gave up.
#[test]
fn the_answer_to_the_words_comes_before_the_watchs_end() {
    let cases = [
        (
            Notice::Declined,
            Ok(Reply::Mismatch {
                proof: None,
                reason: None,
            }),
            Some(Over::Mismatch),
        ),
        (Notice::Declined, Err(Refusal::Ended), Some(Over::Declined)),
        (Notice::Expired, Err(Refusal::Ended), Some(Over::WordsLate)),
        (
            Notice::Expired,
            Err(Refusal::Unanswered),
            Some(Over::WordsLate),
        ),
        (Notice::Granted, Ok(Reply::Granted { proof: None }), None),
        (Notice::Granted, Err(Refusal::Unanswered), None),
    ];
    for (notice, answer, expected) in cases {
        // In this order, and in the other where the answer isn't the end.
        for answer_first in [false, true] {
            let (mut attempt, number) = sent(Purpose::Add);
            if answer_first {
                attempt.answered(number, answer.clone());
                attempt.heard(number, notice.clone(), NOW);
            } else {
                assert_eq!(attempt.heard(number, notice.clone(), NOW), None);
                assert!(matches!(attempt.stage(), Some(Stage::Checking { .. })));
                attempt.answered(number, answer.clone());
            }
            assert_eq!(over(&attempt), expected, "{notice:?} {answer:?}");
            assert_eq!(added(&attempt).is_some(), expected.is_none());
        }
    }
}

#[test]
fn words_whose_answer_was_lost_are_not_blamed_on_the_phone() {
    let (mut attempt, number) = sent(Purpose::Add);
    assert_eq!(attempt.answered(number, Err(Refusal::Unanswered)), None);
    assert!(matches!(attempt.stage(), Some(Stage::Checking { .. })));
    assert_eq!(
        attempt.heard(number, Notice::Declined, NOW),
        Some(Next::Look)
    );
    attempt.looked(number, Some(&list(None)));
    assert_eq!(over(&attempt), Some(Over::Gone));
}

#[test]
fn a_watch_that_breaks_off_leaves_the_device_list_to_say() {
    for (held, expected) in [
        (Some(list(Some(None))), None),
        (Some(list(None)), Some(Over::Gone)),
        (None, Some(Over::Unknown)),
    ] {
        let (mut attempt, number) = scanned(Purpose::Add);
        assert_eq!(attempt.unfollowed(number), Some(Next::Look));
        assert!(!attempt.takes_words(), "it is being found out");
        assert_eq!(attempt.unfollowed(number), None, "one read");
        attempt.looked(number, held.as_ref());
        assert_eq!(over(&attempt), expected);
        assert_eq!(added(&attempt).is_some(), expected.is_none());
        // What nobody saw end may still wait for a phone.
        let left = expected.map(|_| Next::Cancel(42));
        assert_eq!(attempt.leave(), left);
    }
    // Before a scan no phone is known, whatever stands in the list.
    let (mut attempt, number) = open(Purpose::Add);
    assert_eq!(attempt.unfollowed(number), Some(Next::Look));
    attempt.looked(number, Some(&list(Some(None))));
    assert_eq!(over(&attempt), Some(Over::Gone));
    // With the words on their way, their answer is waited for.
    let (mut attempt, number) = sent(Purpose::Add);
    assert_eq!(attempt.unfollowed(number), None);
    let next = attempt.answered(number, Err(Refusal::Declined));
    assert_eq!(next, Some(Next::Look), "nobody would see it end now");
}

#[test]
fn each_refusal_of_the_words_keeps_them_and_says_why() {
    let safety =
        "This computer\u{2019}s safety level allows this change only from the Alfonso app.";
    for (refusal, note) in [
        (Refusal::Said("Nobody answered.".into()), "Nobody answered."),
        (
            Refusal::Declined,
            "This computer\u{2019}s check was declined. Nothing was added yet.",
        ),
        (
            Refusal::Wait(Some(28_100)),
            "Wait 29 seconds before you verify it\u{2019}s you again.",
        ),
        (
            Refusal::Wait(None),
            "Wait a moment before you verify it\u{2019}s you again.",
        ),
        (Refusal::AppOnly, safety),
        (
            Refusal::Busy,
            "Another check for this phone is already open on this computer. Answer that one first.",
        ),
        (
            Refusal::Refused,
            "This computer couldn\u{2019}t check it just now. Nothing was added yet. Try again.",
        ),
    ] {
        let (mut attempt, number) = sent(Purpose::Add);
        assert_eq!(attempt.answered(number, Err(refusal)), None);
        let Some(Stage::Words {
            until_ms,
            note: Some(said),
            ..
        }) = attempt.stage()
        else {
            panic!("the words stay for {note}");
        };
        assert_eq!((said.as_str(), *until_ms), (note, NOW + WORDS_MS));
        assert!(attempt.takes_words());
    }
    // A window that is over takes nothing more: the watch says how it ended.
    for refusal in [Refusal::Ended, Refusal::Unanswered] {
        let (mut attempt, number) = sent(Purpose::Add);
        assert_eq!(attempt.answered(number, Err(refusal)), None);
        assert!(matches!(attempt.stage(), Some(Stage::Checking { .. })));
        assert!(!attempt.takes_words());
    }
}

#[test]
fn a_code_that_couldnt_be_made_says_so() {
    let mut attempt = Attempt::default();
    let number = attempt.begin(Purpose::Add);
    assert_eq!(attempt.opened(number, None), None);
    assert_eq!(over(&attempt), Some(Over::NoCode));
    assert_eq!(attempt.leave(), None);
    let (mut attempt, number) = open(Purpose::Add);
    attempt.no_code(number);
    assert_eq!(over(&attempt), Some(Over::NoCode));
    assert_eq!(attempt.leave(), Some(Next::Cancel(42)));
}

#[test]
fn leaving_ends_a_window_that_still_waits_once() {
    let (mut attempt, _) = open(Purpose::Add);
    assert_eq!(attempt.leave(), Some(Next::Cancel(42)));
    assert_eq!(attempt.leave(), None);
    let (mut attempt, _) = scanned(Purpose::Add);
    assert_eq!(attempt.leave(), Some(Next::Cancel(42)));
    // While the system asks the person: ending the window takes its
    // question away, and the words' late answer changes nothing.
    let (mut attempt, number) = sent(Purpose::Add);
    assert_eq!(attempt.leave(), Some(Next::Cancel(42)));
    let late = attempt.answered(number, Ok(Reply::Granted { proof: None }));
    assert_eq!((late, attempt.stage()), (None, None));
    assert_eq!(attempt.heard(number, Notice::Granted, NOW), None);
    assert_eq!(attempt.unfollowed(number), None);
    attempt.looked(number, Some(&list(Some(None))));
    assert_eq!(attempt.stage(), None);
}

#[test]
fn a_window_that_opens_after_its_dialog_closed_is_ended() {
    let mut attempt = Attempt::default();
    let left = attempt.begin(Purpose::Add);
    assert_eq!(attempt.leave(), None, "its window isn't known yet");
    assert_eq!(
        attempt.opened(left, Some((41, UNTIL))),
        Some(Next::Cancel(41))
    );
    // The next attempt keeps its own.
    let number = attempt.begin(Purpose::Add);
    assert_eq!(
        attempt.opened(left, Some((40, UNTIL))),
        Some(Next::Cancel(40))
    );
    assert_eq!(attempt.stage(), Some(&Stage::Making));
    assert_eq!(
        attempt.opened(number, Some((42, UNTIL))),
        Some(Next::Watch(42))
    );
    assert_eq!(attempt.heard(left, Notice::Expired, NOW), None);
    assert!(matches!(attempt.stage(), Some(Stage::Code { .. })));
}

#[test]
fn a_new_phone_whose_proof_isnt_accepted_says_why() {
    let (mut attempt, number) = sent(Purpose::Add);
    let answer = Reply::Granted {
        proof: Some(proof("refused", Some("not_hardware"))),
    };
    attempt.answered(number, Ok(answer));
    assert_eq!(added(&attempt), Some(Some(Unconfirmed::NotHardware)));
    // Added while the answer was lost: the phone's row says it.
    let (mut attempt, number) = sent(Purpose::Add);
    attempt.answered(number, Err(Refusal::Unanswered));
    attempt.heard(number, Notice::Granted, NOW);
    assert_eq!(added(&attempt), Some(None));
    attempt.looked(number, Some(&list(Some(Some("refused")))));
    assert_eq!(added(&attempt), Some(Some(Unconfirmed::Unlocked)));
    // Wrong words stay wrong words, whatever the phone's proof says.
    let (mut attempt, number) = sent(Purpose::Add);
    let answer = Reply::Mismatch {
        proof: Some(proof("refused", Some("unlocked"))),
        reason: None,
    };
    attempt.answered(number, Ok(answer));
    assert_eq!(over(&attempt), Some(Over::Mismatch));
}

#[test]
fn a_phone_that_proves_itself_again_is_taken_or_told_why() {
    let answered = |answer| {
        let (mut attempt, number) = sent(check());
        attempt.answered(number, Ok(answer));
        attempt
    };
    let accepted = || Some(proof("accepted", None));
    let taken = answered(Reply::Granted { proof: accepted() });
    assert_eq!(added(&taken), Some(None));
    let still = answered(Reply::Mismatch {
        proof: Some(proof("refused", Some("unlocked"))),
        reason: None,
    });
    assert_eq!(added(&still), Some(Some(Unconfirmed::Unlocked)));
    for proof in [None, accepted()] {
        let wrong = answered(Reply::Mismatch {
            proof,
            reason: None,
        });
        assert_eq!(over(&wrong), Some(Over::Mismatch));
    }
    // It was in the list before, so standing there says nothing of today.
    for (state, expected) in [
        (Some("accepted"), None),
        (Some("refused"), Some(Over::Gone)),
        (None, Some(Over::Gone)),
    ] {
        let (mut attempt, number) = scanned(check());
        assert_eq!(attempt.unfollowed(number), Some(Next::Look));
        attempt.looked(number, Some(&list(Some(state))));
        assert_eq!(over(&attempt), expected, "{state:?}");
    }
    // An iPhone's row says no more than that there is a proof.
    let mut iphone = list(Some(None));
    iphone.devices[0].pairing_release_build = Some(true);
    let (mut attempt, number) = scanned(check());
    attempt.unfollowed(number);
    attempt.looked(number, Some(&iphone));
    assert_eq!(added(&attempt), Some(None));
}

/// Every state and reason the producer lists has a sentence of its own.
#[test]
fn every_recorded_proof_has_its_words() {
    let set: serde_json::Value =
        serde_json::from_str(fixture!("android-proof-v1.1/own-proof-read.json")).unwrap();
    let mut said = std::collections::BTreeMap::new();
    for case in set["cases"].as_array().unwrap() {
        let id = case["id"].as_str().unwrap();
        let held: Proof = serde_json::from_value(case["reply"].clone()).unwrap();
        let why = Unconfirmed::of(&held);
        let fine = matches!(held.state.as_str(), "accepted" | "none");
        assert_eq!(why.is_none(), fine, "{id}");
        assert_ne!(why, Some(Unconfirmed::Other), "{id}");
        if let Some(reason) = held.reason {
            said.insert(reason, why.unwrap().words());
        }
    }
    let words: std::collections::BTreeSet<_> = said.values().collect();
    assert_eq!((said.len(), words.len()), (6, 6));
}

#[test]
fn an_already_paired_claim_says_so_until_another_device_claims() {
    let (mut attempt, number) = open(Purpose::Add);
    let claim = |fingerprint: &str, name: &str, already_paired: bool| Notice::Claimed {
        name: Some(name.to_owned()),
        fingerprint: fingerprint.to_owned(),
        already_paired,
    };
    assert_eq!(
        attempt.heard(number, claim(PHONE, "iPhone", true), NOW),
        None
    );
    let words = |until_ms, already_paired| Stage::Words {
        name: Some("iPhone".into()),
        until_ms,
        note: None,
        already_paired,
    };
    assert_eq!(
        attempt.stage(),
        Some(&words(NOW + WORDS_MS, true)),
        "an already paired phone is named in Words"
    );
    assert!(attempt.takes_words());

    // The same phone said again moves neither the page nor its time.
    assert_eq!(
        attempt.heard(number, claim(PHONE, "iPhone", true), NOW + 60_000),
        None
    );
    assert_eq!(attempt.stage(), Some(&words(NOW + WORDS_MS, true)));

    // A refusal to check keeps the sentence for the next try.
    attempt.sent();
    assert_eq!(attempt.answered(number, Err(Refusal::Declined)), None);
    assert!(matches!(
        attempt.stage(),
        Some(Stage::Words {
            already_paired: true,
            note: Some(_),
            ..
        })
    ));

    // Another device taking the window replaces the phone and its sentence.
    assert_eq!(
        attempt.heard(
            number,
            claim("b7e21c04b7e21c04b7e21c04b7e21c04", "Pixel", false),
            NOW + 70_000
        ),
        None
    );
    assert_eq!(
        attempt.stage(),
        Some(&Stage::Words {
            name: Some("Pixel".into()),
            until_ms: NOW + 70_000 + WORDS_MS,
            note: None,
            already_paired: false,
        })
    );
}

#[test]
fn a_mismatch_with_a_reason_ends_the_code_and_keeps_its_words_out_of_blame() {
    for (purpose, reason, with_proof) in [
        (Purpose::Add, "device_not_available", false),
        (Purpose::Add, "device_changed", false),
        (Purpose::Add, "paired_otherwise", false),
        (check(), "not_a_verified_phone", false),
        (check(), "no_proof", false),
        (check(), "from_later", false),
        // A reason decides even when a refused proof comes beside it.
        (check(), "device_changed", true),
    ] {
        let (mut attempt, number) = sent(purpose);
        let answer = Reply::Mismatch {
            proof: with_proof.then(|| proof("refused", Some("unlocked"))),
            reason: Some(reason.to_owned()),
        };
        assert_eq!(attempt.answered(number, Ok(answer)), None);
        assert_eq!(
            attempt.stage(),
            Some(&Stage::NotPaired {
                reason: Reason::read(reason),
                name: Some("Pixel".into()),
            }),
            "{reason}"
        );
        assert!(
            !attempt.takes_words(),
            "{reason}: no more words on this code"
        );
        assert_eq!(attempt.confirm("river apple cloud lamp"), None);

        // Callosum declines the window and ends the watch; neither the watch's
        // end nor a device list read replaces the reason's page.
        assert_eq!(attempt.heard(number, Notice::Declined, NOW), None);
        assert_eq!(attempt.heard(number, Notice::Expired, NOW), None);
        assert_eq!(attempt.unfollowed(number), None);
        assert!(matches!(attempt.stage(), Some(Stage::NotPaired { .. })));
        assert_eq!(attempt.leave(), None, "{reason}: window is over already");
    }
}
