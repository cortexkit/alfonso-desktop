//! What a status read of the paired computer says of this desktop's
//! readiness for a served fleet card: which read may answer for the card,
//! and what each answer means, the registration judged first. Connected
//! Devices' recorded registered status (`desktop-approver-v2.3`,
//! `revouch.status_before`) is the shape; each case puts this test's own
//! pairing, device and approval key in it, so every value below is
//! synthetic.

use super::*;
use crate::approval_registration::KeyFailure;
use crate::fleet_secret_card::paired::ready::{Demand, Read, State, Status, state};
use crate::wire::paired_approval::registration::decode_status_observation;

/// A change a case makes to a served value.
type Edit<'a> = &'a dyn Fn(&mut Value);

/// The recorded registered status, counting for fleet records since 100.
fn recorded() -> Value {
    parse(fixture!("callosum-desktop-approver-v2.3/cases.json"))["revouch"]["status_before"].clone()
}

/// The card's filing time, as served.
fn filed(case: &Case) -> i64 {
    case.card.created_at
}

/// The recorded status, naming `case`'s pairing, device and approval key,
/// counting since the card was filed, then `edit`ed.
fn status_reply(case: &Case, edit: impl FnOnce(&mut Value)) -> Vec<u8> {
    let mut status = recorded();
    let facts = &case.registration;
    status["computer"] = json!(facts.pairing.computer);
    status["device_fingerprint"] = json!(facts.pairing.device_fingerprint);
    status["pairing_id"] = json!(facts.pairing.pairing_id);
    status["fingerprint"] = json!(facts.approval_key_fingerprint);
    status["fleet_since_ms"] = json!(filed(case));
    edit(&mut status);
    serde_json::to_vec(&status).unwrap()
}

/// What read `number` over the card's link answered with `bytes`.
fn answered(case: &Case, number: u64, bytes: &[u8]) -> Status {
    Status::answered(
        Read::sent(number, &case.live),
        decode_status_observation(bytes).ok(),
    )
}

/// The card shown after read 5 was sent.
fn shown(case: &Case) -> Demand {
    Demand::new(case.served.clone(), 5)
}

/// What `case`'s own key in the store and current pairing make of
/// `status`.
fn judged(case: &Case, status: &Status) -> State {
    let pairing = case.rules.pairing_identity(F);
    let key = Slot::Found(case.key.clone());
    state(
        &shown(case),
        Some(status),
        pairing.as_ref(),
        Some(&key),
        filed(case),
    )
}

fn name(state: &State) -> &'static str {
    match state {
        State::Unread => "unread",
        State::SetUp => "set up",
        State::Lost => "lost",
        State::Early => "early",
        State::Ready(_) => "ready",
        State::Unknown => "unknown",
    }
}

#[test]
fn only_a_read_sent_after_the_card_was_shown_over_its_link_answers_for_it() {
    let case = Case::of(&parse(GET)["reply"]["result"]);
    let eligible = status_reply(&case, |_| {});
    // Sent before the card was shown, or as the last read before it: its
    // answer, however late it arrives, says nothing about the card.
    for number in [1, 5] {
        assert_eq!(
            name(&judged(&case, &answered(&case, number, &eligible))),
            "unread",
            "read {number}"
        );
    }
    // Sent after, over another link allocation under the same number.
    let other = route();
    let over_another = Status::answered(
        Read::sent(6, &other),
        decode_status_observation(&eligible).ok(),
    );
    assert!(!Read::sent(6, &other).over(&case.served));
    assert_eq!(name(&judged(&case, &over_another)), "unread");
    // Sent after, over the link that served the card.
    assert!(shown(&case).answered_by(&Read::sent(6, &case.live)));
    let State::Ready(ready) = judged(&case, &answered(&case, 6, &eligible)) else {
        panic!("a read sent after the card was shown answers for it");
    };
    assert!(ready.serves(&case.served));
    // With no read at all, nothing is known.
    let pairing = case.rules.pairing_identity(F);
    let key = Slot::Found(case.key.clone());
    assert_eq!(
        name(&state(
            &shown(&case),
            None,
            pairing.as_ref(),
            Some(&key),
            filed(&case)
        )),
        "unread"
    );
}

#[test]
fn true_with_a_safe_time_counts_false_with_null_is_lost_and_every_other_pair_proves_nothing() {
    let case = Case::of(&parse(GET)["reply"]["result"]);
    let since = json!(filed(&case));
    let cases: [(&str, Option<Value>, Option<Value>); 11] = [
        ("ready", Some(json!(true)), Some(since.clone())),
        ("lost", Some(json!(false)), Some(Value::Null)),
        ("unknown", Some(json!(true)), Some(Value::Null)),
        ("unknown", Some(json!(false)), Some(since.clone())),
        ("unknown", Some(json!(true)), None),
        ("unknown", None, Some(since.clone())),
        ("unknown", None, None),
        ("unknown", Some(json!(false)), None),
        ("unknown", Some(json!(true)), Some(json!(since.to_string()))),
        ("unknown", Some(json!(true)), Some(json!(-1))),
        ("unknown", Some(json!("true")), Some(since.clone())),
    ];
    for (expected, records, start) in cases {
        let bytes = status_reply(&case, |status| {
            let fields = status.as_object_mut().unwrap();
            fields.remove("fleet_records");
            fields.remove("fleet_since_ms");
            if let Some(records) = &records {
                fields.insert("fleet_records".into(), records.clone());
            }
            if let Some(start) = &start {
                fields.insert("fleet_since_ms".into(), start.clone());
            }
        });
        assert_eq!(
            name(&judged(&case, &answered(&case, 6, &bytes))),
            expected,
            "fleet_records {records:?}, fleet_since_ms {start:?}"
        );
    }
    // A time past the largest a JSON number carries exactly.
    let unsafe_time = status_reply(&case, |status| {
        status["fleet_since_ms"] = json!(9_007_199_254_740_992_u64)
    });
    assert_eq!(
        name(&judged(&case, &answered(&case, 6, &unsafe_time))),
        "unknown"
    );
}

#[test]
fn the_registration_is_judged_before_whether_it_counts() {
    let case = Case::of(&parse(GET)["reply"]["result"]);
    let lost = |edit: &dyn Fn(&mut Value)| {
        status_reply(&case, |status| {
            status["fleet_records"] = json!(false);
            status["fleet_since_ms"] = Value::Null;
            edit(status);
        })
    };
    assert_eq!(
        name(&judged(&case, &answered(&case, 6, &lost(&|_| {})))),
        "lost"
    );
    // Another pairing, another answering device, another key there, or
    // another computer: whatever it says of fleet records names nothing
    // this desktop can act on.
    let elsewhere: [(&str, Edit<'_>); 4] = [
        ("pairing", &|status| {
            status["pairing_id"] = json!("another-pairing")
        }),
        ("device", &|status| {
            status["device_fingerprint"] = json!("0123456789abcdef0123456789abcdef")
        }),
        ("key", &|status| {
            status["fingerprint"] = json!("cd".repeat(32))
        }),
        ("computer", &|status| {
            status["computer"] = json!("ef".repeat(32))
        }),
    ];
    for (what, edit) in elsewhere {
        for counting in [false, true] {
            let bytes = if counting {
                status_reply(&case, edit)
            } else {
                lost(edit)
            };
            assert_eq!(
                name(&judged(&case, &answered(&case, 6, &bytes))),
                "unknown",
                "another {what}, counting {counting}"
            );
        }
    }
    // This desktop's own key isn't there to match, or can't be read: the
    // key store's missing key and its access are each their own case.
    let pairing = case.rules.pairing_identity(F);
    let registered = answered(&case, 6, &status_reply(&case, |_| {}));
    let slots: [(
        &str,
        Option<Slot<crate::approval_registration::ApprovalKey>>,
    ); 5] = [
        ("not looked at", None),
        ("missing", Some(Slot::Missing)),
        ("half made", Some(Slot::HalfMade(None))),
        (
            "locked",
            Some(Slot::Blocked(KeyFailure::LockedOrUnavailable)),
        ),
        ("another", Some(Slot::Found(key_material(7).1))),
    ];
    for (what, slot) in slots {
        assert_eq!(
            name(&state(
                &shown(&case),
                Some(&registered),
                pairing.as_ref(),
                slot.as_ref(),
                filed(&case),
            )),
            "unknown",
            "{what} key"
        );
    }
    // No pairing known with that computer.
    let key = Slot::Found(case.key.clone());
    assert_eq!(
        name(&state(
            &shown(&case),
            Some(&registered),
            None,
            Some(&key),
            filed(&case)
        )),
        "unknown"
    );
    // A read that failed, was refused or whose reply can't be read.
    let failed = Status::answered(Read::sent(6, &case.live), None);
    assert_eq!(name(&judged(&case, &failed)), "unknown");
}

#[test]
fn no_key_for_this_pairing_offers_set_up_and_no_key_for_another_does_not() {
    let case = Case::of(&parse(GET)["reply"]["result"]);
    let none = |edit: &dyn Fn(&mut Value)| {
        status_reply(&case, |status| {
            let fields = status.as_object_mut().unwrap();
            for gone in ["fingerprint", "fleet_records", "fleet_since_ms"] {
                fields.remove(gone);
            }
            status["state"] = json!("none");
            edit(status);
        })
    };
    assert_eq!(
        name(&judged(&case, &answered(&case, 6, &none(&|_| {})))),
        "set up"
    );
    // Whatever key this desktop has or lacks.
    let pairing = case.rules.pairing_identity(F);
    let none_here = answered(&case, 6, &none(&|_| {}));
    assert_eq!(
        name(&state(
            &shown(&case),
            Some(&none_here),
            pairing.as_ref(),
            Some(&Slot::Missing),
            filed(&case),
        )),
        "set up"
    );
    let others: [(&str, Edit<'_>); 3] = [
        ("pairing", &|status| {
            status["pairing_id"] = json!("another-pairing")
        }),
        ("device", &|status| {
            status["device_fingerprint"] = json!("0123456789abcdef0123456789abcdef")
        }),
        ("computer", &|status| {
            status["computer"] = json!("ef".repeat(32))
        }),
    ];
    for (what, edit) in others {
        assert_eq!(
            name(&judged(&case, &answered(&case, 6, &none(edit)))),
            "unknown",
            "another {what}"
        );
    }
    // Sent before the card was shown.
    assert_eq!(
        name(&judged(&case, &answered(&case, 5, &none(&|_| {})))),
        "unread"
    );
}

#[test]
fn a_card_filed_before_the_key_counted_is_early_and_the_same_millisecond_counts() {
    let case = Case::of(&parse(GET)["reply"]["result"]);
    let at = filed(&case);
    for (since, expected) in [
        (at + 1, "early"),
        (at + 60_000, "early"),
        (at, "ready"),
        (at - 1, "ready"),
        (0, "ready"),
    ] {
        let bytes = status_reply(&case, |status| status["fleet_since_ms"] = json!(since));
        assert_eq!(
            name(&judged(&case, &answered(&case, 6, &bytes))),
            expected,
            "since {since}, filed {at}"
        );
    }
}

/// The review takes a readiness the status read gave as it takes any:
/// Allow is offered from a card filed no earlier than the key counted, and
/// what it binds is exactly that readiness.
#[test]
fn a_review_takes_the_readiness_a_status_read_gave() {
    let _scope = allow_for_tests();
    let case = Case::of(&parse(GET)["reply"]["result"]);
    let State::Ready(ready) = judged(&case, &answered(&case, 6, &status_reply(&case, |_| {})))
    else {
        panic!("a matching registration counting since the filing is ready");
    };
    assert!(*ready == case.ready, "the same readiness as the stand-in's");
    let facts = Facts {
        readiness: Some(&*ready),
        ..case.facts()
    };
    assert!(review(&case.card, &facts, NOW).is_ok());
    let facts = Facts {
        readiness: None,
        ..case.facts()
    };
    assert_eq!(
        review(&case.card, &facts, NOW).err(),
        Some(Refusal::Readiness)
    );
}

/// Only a card whose Allow waits on nothing but readiness is asked about
/// or shown waiting: the switch on, a readable card the vault filed for
/// a named Fonso (the Alfonso agent the secret is for), offering one usable
/// Allow and one usable Decline, served
/// over the current link by the computer it names, within its own times.
#[test]
fn readiness_waits_only_on_a_card_every_other_check_passes() {
    let record = parse(GET)["reply"]["result"].clone();
    let refused = |edit: &dyn Fn(&mut Value), on: bool| {
        let _scope = switched_for_tests(on);
        let mut record = record.clone();
        edit(&mut record);
        let case = Case::of(&record);
        awaiting(&case.card, &case.facts(), NOW).err()
    };
    assert_eq!(refused(&|_| {}, true), None);
    assert_eq!(refused(&|_| {}, false), Some(Refusal::Off));
    let decline = json!({"effect": "decline", "id": "decline", "label": "Decline"});
    let cases: [(&str, Edit<'_>, Refusal); 6] = [
        (
            "filed by another",
            &|record| record["requesterLabel"] = json!("reserved:aft"),
            Refusal::Filer,
        ),
        (
            "a second decline",
            &|record| {
                record["options"]
                    .as_array_mut()
                    .unwrap()
                    .push(decline.clone())
            },
            Refusal::Options,
        ),
        (
            "no filing time",
            &|record| {
                record.as_object_mut().unwrap().remove("createdAtMs");
            },
            Refusal::Deadline,
        ),
        (
            "a negative filing time",
            &|record| record["createdAtMs"] = json!(-1),
            Refusal::Deadline,
        ),
        (
            "a filing time past the safe range",
            &|record| record["createdAtMs"] = json!(9_007_199_254_740_992_u64),
            Refusal::Deadline,
        ),
        (
            "filed after now",
            &|record| record["createdAtMs"] = json!(NOW + 1),
            Refusal::Deadline,
        ),
    ];
    for (what, edit, expected) in cases {
        assert_eq!(refused(edit, true), Some(expected), "{what}");
    }
    // A card naming no Fonso, no Alfonso agent the secret is for, is the
    // vault's own request: never asked about.
    let _scope = allow_for_tests();
    let null_agent = parse(fixture!(
        "secret-use-fleet-statements-v1.9/null-agent-v4-get.json"
    ))["reply"]["result"]
        .clone();
    let case = Case::of(&null_agent);
    assert_eq!(
        awaiting(&case.card, &case.facts(), NOW).err(),
        Some(Refusal::NoFonso)
    );
}
