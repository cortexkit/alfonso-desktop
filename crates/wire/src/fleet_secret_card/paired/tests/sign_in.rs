//! A yes to a saved login that also covers signing in, on a paired computer's
//! list, against the answers Approvals recorded
//! (`fixtures/secret-sign-in-v1`).

use super::*;
use crate::fleet_secret_card::decline::{self, Feed};
use crate::saved_login_sign_in::tests::{FILED, HOME, assert_recorded, permission, served, worker};

/// What the recording signs as the paired devices with.
const DEVICE_KEY: u8 = 7;

/// "Once" on the Fonso's card and Allow on the worker's sign the recorded
/// envelope over the unchanged statement, and the recorded receipt settles
/// the answer once it names this device.
#[test]
fn both_cards_give_the_recorded_answers_and_take_their_receipts() {
    let _fleet = allow_for_tests();
    for route in ["paired-desktop", "paired-phone"] {
        for (suite, choice) in [(permission(), "once"), (worker(), "allow")] {
            let answers = &suite[route]["answers"];
            let case = Case::on(&served(&suite, route), HOME, DEVICE_KEY, FILED);
            let facts = Facts {
                duration: Duration::Once,
                ..case.facts()
            };
            let drawn = review(&case.card, &facts, FILED).unwrap();
            let (mut gate, now) = window_gate();
            let issued = drawn
                .clone()
                .activate(Some(&drawn), true, FILED, |op| {
                    gate.press(op, Press::Direct, now).is_ok()
                })
                .unwrap();
            let signature = sign(&case.signer, issued.bytes_to_sign());
            let signed = issued.verify(Some(&drawn), &signature, FILED).unwrap();
            let (op, mut params, sent) = signed.handoff(Some(&drawn), &case.live, FILED).unwrap();
            assert_eq!(op, Op::ConsentAnswer);
            // A signature has two valid forms. The recorder keeps whichever it
            // made, and this app always sends the lower one.
            let recorded = &answers[choice]["answer"]["params"]["signature_b64url"];
            let bytes = BASE64.decode(recorded.as_str().unwrap()).unwrap();
            let made = Signature::from_der(&bytes).unwrap();
            let lower = made.normalize_s().unwrap_or(made).to_der();
            assert_eq!(params["signature_b64url"], BASE64.encode(lower.as_bytes()));
            let ours = std::mem::replace(&mut params["signature_b64url"], recorded.clone());
            assert_recorded(&answers[choice]["answer"], &params);

            let device = case.rules.pairing_identity(HOME).unwrap();
            let mut reply = answers[choice]["answer"]["reply"].clone();
            reply["result"]["elicitation"]["answeredDevice"] = json!(device.device_fingerprint());
            // The worker's receipt repeats the signature it got.
            if let Some(repeated) =
                reply["result"]["elicitation"].pointer_mut("/secretUseAnswer/signature_b64url")
            {
                *repeated = ours;
            }
            assert_eq!(
                sent.returned(&Ok(serde_json::to_vec(&reply).unwrap())),
                Allowed::Taken,
                "{choice} on {route}"
            );

            let feed = Feed::Paired {
                computer: HOME.into(),
                binding: Some(LINK),
                pairing: None,
            };
            let handoff = decline::review(&case.card, feed, 1).unwrap().hand_off();
            let body: Value = serde_json::from_slice(handoff.request().body()).unwrap();
            assert_recorded(&answers["decline"]["answer"], &body["params"]);
        }
    }
}

/// What the vault reads after each answer is what was answered.
#[test]
fn the_vault_reads_the_choice_that_was_sent() {
    for (suite, choices) in [
        (
            permission(),
            &["once", "until-you-revoke-it", "decline"][..],
        ),
        (worker(), &["allow", "decline"]),
    ] {
        for route in crate::saved_login_sign_in::tests::ROUTES {
            for &choice in choices {
                let answer = &suite[route]["answers"][choice];
                let read = &answer["requester_get"]["reply"]["result"];
                assert_eq!(
                    read["answered_choice_id"], answer["answer"]["params"]["choiceId"],
                    "{choice} on {route}"
                );
            }
        }
    }
}
