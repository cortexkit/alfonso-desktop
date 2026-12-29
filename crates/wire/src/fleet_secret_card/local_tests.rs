//! This computer's own route for a fleet card's Allow: what it trusts, the
//! review a press acts on, the one envelope a press issues, and the
//! app-wide hold on each filing's Allow. The served recordings are read
//! unchanged; every control is made from them in [`super::samples`].

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde_json::{Value, json};
use sha2::{Digest as _, Sha256};

use super::local::{Attempts, Facts, MOST_SAFE, Review, Serving, review};
use super::samples::{card, changed, record, record_of};
use super::{Refusal, allow_for_tests, switched_for_tests};
use crate::wire::consent::{self, Card};
use crate::wire::vault_approval::Duration::{self, Hour, Once, Session};
use crate::wire::vault_cards::home::{self, Home};

/// M: the machine id the served local recordings name, which this
/// computer's own description would report.
const M: &str = "22222222222222222222222222222222";
const F: &str = "11111111111111111111111111111111";
/// This computer's inventory fingerprint: also 32 hex, and never M.
const DEVICE: &str = "33333333333333333333333333333333";
/// The approval key's fingerprint: 64 hex, and never M.
const APPROVAL_KEY: &str = "4444444444444444444444444444444444444444444444444444444444444444";

const SERVING: Serving = Serving {
    epoch: 7,
    list: 3,
    home: 1,
};

const LOCAL: [&str; 4] = [
    "local-desktop-v4-get.json",
    "local-desktop-v4-list.json",
    "local-desktop-local-v2-get.json",
    "local-desktop-local-v2-list.json",
];

/// The vault's `secret.home` answer as an explicit fleet home whose
/// desktop approval confirms for `fingerprint`.
fn fleet_home(fingerprint: &str) -> Home {
    home_of(&format!(
        r#""mode":"fleet","home":true,"home_member_id":null,"desktop_approval":{{"mode":"confirm","device_fingerprint":"{fingerprint}"}}"#
    ))
    .unwrap()
}

/// `secret.home`'s answer with `members`, as the vault wraps it.
fn home_of(members: &str) -> Option<Home> {
    home::decode(format!(r#"{{"result":{{{members}}}}}"#).as_bytes())
}

fn facts<'a>(machine: &'a str, home: &'a Home, duration: Duration) -> Facts<'a> {
    Facts {
        machine: Some(machine),
        collides: false,
        home: Some(home),
        duration: Some(duration),
        serving: SERVING,
    }
}

/// A minute after the card was filed.
fn soon(card: &Card) -> i64 {
    card.created_at + 60_000
}

fn reviewed(card: &Card, facts: &Facts<'_>) -> Result<Review, Refusal> {
    review(card, facts, soon(card))
}

fn decoded(encoded: &str) -> Value {
    serde_json::from_slice(&URL_SAFE_NO_PAD.decode(encoded).unwrap()).unwrap()
}

fn sha256_hex(encoded: &str) -> String {
    Sha256::digest(URL_SAFE_NO_PAD.decode(encoded).unwrap())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

#[test]
fn the_issuing_member_and_the_machine_are_independent() {
    let _on = allow_for_tests();
    let member = DEVICE;
    assert_ne!(M, member);
    let home = fleet_home(member);
    for name in LOCAL {
        let mut row = record(name);
        let mut statement = super::samples::statement(&row);
        assert_eq!(row["secretUse"]["computer"]["machine_id"], M);
        statement["member_id"] = json!(format!("fed-computer:{member}"));
        row["secretUse"]["computer"]["member_id"] = statement["member_id"].clone();
        row["secretUse"]["computer"]["short_id"] = json!(&member[..8]);
        // Change just the member, never rewrite the served machine to match it.
        row["secretUse"]["items"][0]["statement_b64url"] =
            json!(super::samples::encode(&statement));
        let card = card(&row);
        let review = reviewed(&card, &facts(M, &home, Once))
            .unwrap_or_else(|why| panic!("distinct machine and member: {name} refused: {why:?}"));
        assert_eq!(review.machine(), M);
        assert_eq!(
            decoded(review.issue(soon(&card)).unwrap().envelope_b64url())["device_fingerprint"],
            member
        );
        assert!(reviewed(&card, &facts(member, &home, Once)).is_err());
        assert!(reviewed(&card, &facts(M, &fleet_home(M), Once)).is_err());
    }
}

/// The served local v4 and local-v2 recordings, from the list and from
/// `consent.get`, each allow for M with every duration their statement
/// offers. One press issues one envelope from its own clock: the
/// statement's request id and hash, the duration, F as the approving
/// device and the grant's end worked out from the issue time, carried by
/// `secret.approve` with the card's id (never its dedup key) as
/// `card_ref`.
#[test]
fn the_served_local_cards_allow_for_m_and_issue_one_envelope_per_press() {
    let _on = allow_for_tests();
    let home = fleet_home(F);
    for name in LOCAL {
        let record = record(name);
        let card = card(&record);
        assert_eq!(card.id, "el_1", "{name}");
        let offered: &[Duration] = if name.contains("local-v2") {
            &[Once]
        } else {
            &[Once, Session]
        };
        for &duration in offered {
            let at = soon(&card);
            let drawn = review(&card, &facts(M, &home, duration), at).unwrap();
            assert_eq!((drawn.machine(), drawn.duration()), (M, duration));
            assert_eq!(drawn.card(), "el_1");
            let handoff = drawn.clone().issue(at).unwrap();
            assert_eq!(handoff.review(), &drawn);
            assert_eq!(handoff.issued_at_ms(), at);
            let span = if duration == Once {
                600_000
            } else {
                86_400_000
            };
            assert_eq!(handoff.grant_expires_at_ms(), at + span);
            let item = &record["secretUse"]["items"][0];
            let statement = item["statement_b64url"].as_str().unwrap();
            assert_eq!(
                decoded(handoff.envelope_b64url()),
                json!({
                    "decision": "allow",
                    "device_fingerprint": F,
                    "duration": duration.as_str(),
                    "grant_expires_at_ms": at + span,
                    "issued_at_ms": at,
                    "items": [{
                        "request_id": item["request_id"],
                        "statement_sha256": sha256_hex(statement),
                    }],
                    "v": "ck-secret-use-envelope/v1",
                }),
                "{name} {duration:?}"
            );
            let request = handoff.request();
            assert_eq!(request.op, crate::wire::Op::VaultSecretApprove);
            assert_eq!(
                request.params,
                json!({"envelope_b64url": handoff.envelope_b64url(), "card_ref": "el_1"})
            );
            assert_ne!(request.params["card_ref"], record["dedupKey"]);
        }
        if offered == [Once] {
            assert_eq!(
                reviewed(&card, &facts(M, &home, Session)).err(),
                Some(Refusal::Duration),
                "{name}: a local program is allowed once only"
            );
        }
    }
}

/// The switch off, nothing is reviewed at all; a card naming no Fonso is
/// never allowed, on this computer's list as anywhere.
#[test]
fn no_review_with_the_switch_off_or_without_a_named_fonso() {
    let home = fleet_home(F);
    for name in LOCAL {
        let _off = switched_for_tests(false);
        let card = card(&record(name));
        assert_eq!(
            reviewed(&card, &facts(M, &home, Once)).err(),
            Some(Refusal::Off)
        );
    }
    let _on = allow_for_tests();
    for name in [
        "null-agent-v4-get.json",
        "null-agent-local-v2-sudo-get.json",
        "null-agent-local-v2-ssh-get.json",
    ] {
        let record = record(name);
        let machine = record["secretUse"]["computer"]["machine_id"]
            .as_str()
            .unwrap();
        let home = fleet_home(F);
        let card = card(&record);
        assert_eq!(
            reviewed(&card, &facts(machine, &home, Once)).err(),
            Some(Refusal::NoFonso),
            "{name}"
        );
    }
}

/// The SSH form, from the set where the vault files it for Cedar, allows
/// once for the computer it names; its served null-agent twin doesn't.
#[test]
fn the_named_ssh_request_allows_once_for_the_computer_it_names() {
    let _on = allow_for_tests();
    let record = record_of(super::samples::V19, "local-v2-ssh-get.json");
    let machine = record["secretUse"]["computer"]["machine_id"]
        .as_str()
        .unwrap()
        .to_owned();
    let home = fleet_home(F);
    let card = card(&record);
    let review = reviewed(&card, &facts(&machine, &home, Once)).unwrap();
    assert_eq!(review.machine(), machine);
    assert!(review.issue(soon(&card)).is_ok());
    assert_eq!(
        reviewed(&card, &facts(&machine, &home, Session)).err(),
        Some(Refusal::Duration)
    );
}

/// Only the vault's raw principal on this computer's own list files a card
/// its Allow may follow: never a name shown, and never a missing, empty or
/// unreadable label.
#[test]
fn only_the_vaults_raw_label_lets_allow_through() {
    let _on = allow_for_tests();
    let home = fleet_home(F);
    let shell = record("local-desktop-v4-get.json");
    let filed = |label: Option<Value>, name: &str| {
        let mut record = shell.clone();
        match label {
            Some(label) => record["requesterLabel"] = label,
            None => {
                record.as_object_mut().unwrap().remove("requesterLabel");
            }
        }
        record["requesterName"] = json!(name);
        reviewed(&card(&record), &facts(M, &home, Once)).err()
    };
    assert_eq!(
        filed(Some(json!("reserved:claustrum")), "Someone else"),
        None
    );
    for (label, name) in [
        (Some(json!("reserved:aft")), "Credential Vault"),
        (None, "Credential Vault"),
        (Some(json!("")), "Credential Vault"),
        (Some(json!(7)), "Credential Vault"),
        (Some(json!(null)), "Credential Vault"),
        (Some(json!("reserved:claustrum ")), "Credential Vault"),
    ] {
        assert_eq!(
            filed(label.clone(), name),
            Some(Refusal::Filer),
            "{label:?}"
        );
    }
}

/// Only the vault's explicit fleet home on this computer, confirming
/// approvals for the issuing member, gives this computer's Allow its authority. Every
/// other answer, or none, leaves Allow out.
#[test]
fn only_a_fleet_home_confirming_for_the_member_authorizes() {
    let _on = allow_for_tests();
    let card = card(&record("local-desktop-v4-get.json"));
    let confirm = |fingerprint: &str| {
        format!(r#""desktop_approval":{{"mode":"confirm","device_fingerprint":"{fingerprint}"}}"#)
    };
    let refused = [
        // The mode missing (an older home) or not fleet.
        format!(r#""home":true,"home_member_id":null,{}"#, confirm(F)),
        format!(
            r#""mode":"forwarded","home":true,"home_member_id":null,{}"#,
            confirm(F)
        ),
        // Not the home, or naming a member.
        format!(
            r#""mode":"fleet","home":false,"home_member_id":null,{}"#,
            confirm(F)
        ),
        format!(
            r#""mode":"fleet","home":true,"home_member_id":"fed-computer:{M}",{}"#,
            confirm(F)
        ),
        format!(r#""mode":"fleet","home_member_id":null,{}"#, confirm(F)),
        // Approving here off, in a mode vaults no longer have, unreadable or
        // unsaid.
        r#""mode":"fleet","home":true,"home_member_id":null,"desktop_approval":{"mode":"off","device_fingerprint":null}"#.into(),
        r#""mode":"fleet","home":true,"home_member_id":null,"desktop_approval":{"mode":"development","device_fingerprint":"00000000000000000000000000000000"}"#.into(),
        r#""mode":"fleet","home":true,"home_member_id":null,"desktop_approval":{"mode":"confirm"}"#.into(),
        r#""mode":"fleet","home":true,"home_member_id":null"#.into(),
        // Confirming, but for another device than M.
        format!(
            r#""mode":"fleet","home":true,"home_member_id":null,{}"#,
            confirm(DEVICE)
        ),
    ];
    let confirming = fleet_home(F);
    for members in &refused {
        let home = home_of(members);
        let facts = Facts {
            home: home.as_ref(),
            ..facts(M, &confirming, Once)
        };
        assert_eq!(
            reviewed(&card, &facts).err(),
            Some(Refusal::Home),
            "{members}"
        );
    }
    // No answer at all, or a refused one.
    let none = Facts {
        home: None,
        ..facts(M, &confirming, Once)
    };
    assert_eq!(reviewed(&card, &none).err(), Some(Refusal::Home));
    assert!(reviewed(&card, &facts(M, &confirming, Once)).is_ok());
}

/// M is this computer's own description, never anything else of the same
/// shape: an inventory fingerprint or the approval key's fingerprint in
/// its place leaves Allow out, the actual M lets it through, and so does a
/// card naming another computer when M is that computer. M is canonical,
/// known on a current connection and named by no paired computer.
#[test]
fn m_must_be_this_computers_and_the_one_the_card_names() {
    let _on = allow_for_tests();
    let card = card(&record("local-desktop-v4-get.json"));
    for (machine, why) in [
        (DEVICE, "the inventory fingerprint"),
        (APPROVAL_KEY, "the approval key's fingerprint"),
        ("2222222222222222222222222222222A", "not lower case"),
        ("222222222222222222222222222222", "too short"),
    ] {
        let home = fleet_home(F);
        assert_eq!(
            reviewed(&card, &facts(machine, &home, Once)).err(),
            Some(Refusal::Machine),
            "{why}"
        );
    }
    let home = fleet_home(F);
    let missing = Facts {
        machine: None,
        ..facts(M, &home, Once)
    };
    let ambiguous = Facts {
        collides: true,
        ..facts(M, &home, Once)
    };
    let unconnected = Facts {
        serving: Serving {
            epoch: 0,
            ..SERVING
        },
        ..facts(M, &home, Once)
    };
    for facts in [missing, ambiguous, unconnected] {
        assert_eq!(reviewed(&card, &facts).err(), Some(Refusal::Machine));
    }
    assert!(reviewed(&card, &facts(M, &home, Once)).is_ok());
    // A card filed by another computer's vault names that computer: never
    // this one's, whatever its own home says.
    let other = "55555555555555555555555555555555";
    let mut elsewhere = changed(&record("local-desktop-v4-get.json"), |s| {
        s["member_id"] = json!(format!("fed-computer:{other}"));
    });
    let other_machine = "66666666666666666666666666666666";
    elsewhere["secretUse"]["computer"]["machine_id"] = json!(other_machine);
    let elsewhere = card_of(elsewhere);
    assert_eq!(
        reviewed(&elsewhere, &facts(M, &home, Once)).err(),
        Some(Refusal::Machine)
    );
    let there = fleet_home(other);
    assert!(reviewed(&elsewhere, &facts(other_machine, &there, Once)).is_ok());
}

fn card_of(record: Value) -> Card {
    card(&record)
}

/// Only a duration the statement offers, among once and session, can be
/// allowed; none picked allows nothing.
#[test]
fn only_an_offered_duration_is_allowed() {
    let _on = allow_for_tests();
    let home = fleet_home(F);
    let shell = record("local-desktop-v4-get.json");
    for (offered, allowed, refused) in [
        (json!(["once"]), vec![Once], vec![Session, Hour]),
        (json!(["session"]), vec![Session], vec![Once, Hour]),
        (json!(["once", "session"]), vec![Once, Session], vec![Hour]),
    ] {
        let card = card_of(changed(&shell, |s| s["durations"] = offered.clone()));
        for duration in allowed {
            assert!(reviewed(&card, &facts(M, &home, duration)).is_ok());
        }
        for duration in refused {
            assert_eq!(
                reviewed(&card, &facts(M, &home, duration)).err(),
                Some(Refusal::Duration),
                "{offered} {duration:?}"
            );
        }
    }
    let card = card(&shell);
    let none = Facts {
        duration: None,
        ..facts(M, &home, Once)
    };
    assert_eq!(reviewed(&card, &none).err(), Some(Refusal::Duration));
}

/// The grant's end, worked out the same way on either route: ten minutes
/// or an hour or a day after the issue time, with checked arithmetic. An end exactly
/// at the largest safe time is given, one a millisecond past it is not,
/// and neither is an end from an issue time outside the safe range or a
/// duration a fleet card never grants; none is ever clamped.
#[test]
fn the_grant_end_is_checked_never_clamped_for_either_route() {
    use super::grant_expires_at_ms as end;
    for (duration, span) in [(Once, 600_000), (Hour, 3_600_000), (Session, 86_400_000)] {
        assert_eq!(end(1_000, duration), Some(1_000 + span));
        assert_eq!(end(MOST_SAFE - span, duration), Some(MOST_SAFE));
        assert_eq!(end(MOST_SAFE - span + 1, duration), None, "{duration:?}");
        for issued in [-1, MOST_SAFE + 1, i64::MAX, i64::MIN] {
            assert_eq!(end(issued, duration), None, "{issued}");
        }
    }
    for duration in [Duration::Permanent, Duration::Version] {
        assert_eq!(end(1_000, duration), None, "{duration:?}");
    }
}

#[test]
fn the_recorded_local_hours_commit_from_the_press_and_answer_with_the_choice() {
    use super::local::replies::{Chosen, Committed, chosen};
    use super::samples::{HOUR, recording};

    let _on = allow_for_tests();
    let home = fleet_home(F);
    for file in ["main-agent-card.json", "worker-card.json"] {
        let recording = recording(HOUR, file);
        let exchange = &recording["local-desktop"];
        let card = card(&exchange["get"]["reply"]["result"]);
        let drawn = reviewed(&card, &facts(M, &home, Hour)).unwrap();
        let at = soon(&card);
        let handoff = drawn.clone().issue(at).unwrap();
        let envelope = decoded(handoff.envelope_b64url());
        assert_eq!(envelope["duration"], "hour");
        assert_eq!(envelope["device_fingerprint"], F);
        assert_eq!(envelope["issued_at_ms"], at);
        assert_eq!(envelope["grant_expires_at_ms"], at + 3_600_000);

        // A kept commit must be rebuilt from the filing, not trusted as a
        // new source of the grant's end time.
        let kept = handoff.entry();
        assert!(super::local::Handoff::continued(&card, &kept).is_some());
        for span in [3_599_999, 3_600_001] {
            let mut changed = handoff.entry();
            let mut request: Value = serde_json::from_str(&changed.request).unwrap();
            let mut envelope = envelope.clone();
            envelope["grant_expires_at_ms"] = json!(at + span);
            request["params"]["envelope_b64url"] =
                json!(URL_SAFE_NO_PAD.encode(serde_json::to_vec(&envelope).unwrap()));
            changed.request = serde_json::to_string(&request).unwrap();
            assert!(
                super::local::Handoff::continued(&card, &changed).is_none(),
                "{file} {span}"
            );
        }

        let mut held = Attempts::default();
        held.hand_on(1, handoff, at).unwrap();
        let key = drawn.key();
        assert!(held.choose(&key, &drawn, at).is_none());
        assert!(held.committed(&key, &Committed::Granted));
        let choice = held.choose(&key, &drawn, at).unwrap();
        let answer = &exchange["answer"];
        let expected = crate::wire::request(crate::wire::Op::ConsentAnswer, &answer["params"]).2;
        assert_eq!(choice.body(), expected, "{file}");

        let refused = &exchange["app_without_the_feature"];
        let mut without = answer["params"].clone();
        assert_eq!(
            without["clientFeatures"]
                .as_array_mut()
                .unwrap()
                .pop()
                .unwrap(),
            "secret-hour"
        );
        assert_eq!(without, refused["params"]);
        assert_eq!(
            refused["reply"]["error"]["code"],
            "elicitation_invalid_choice"
        );
        let returned = |reply: &Value| chosen(&Ok(serde_json::to_vec(reply).unwrap()));
        assert!(matches!(returned(&refused["reply"]), Chosen::Refused(_)));
        assert_eq!(returned(&answer["reply"]), Chosen::Taken);
        assert_eq!(
            exchange["requester_get"]["reply"]["result"]["state"],
            "answered"
        );
    }
}

/// The filing time and the deadline as Approvals served them: a review
/// needs both as safe nonnegative integers, the clock at or after the
/// filing and strictly before the deadline.
#[test]
fn the_filing_time_and_deadline_bound_the_review() {
    let _on = allow_for_tests();
    let home = fleet_home(F);
    let shell = record("local-desktop-v4-get.json");
    let card = card(&shell);
    let (created, expires) = (card.created_at, card.expires_at.unwrap());
    let at = |now: i64| review(&card, &facts(M, &home, Once), now).err();
    assert_eq!(at(created), None, "the filing's own millisecond");
    assert_eq!(at(expires - 1), None);
    for now in [created - 1, expires, expires + 1, -1] {
        assert_eq!(at(now), Some(Refusal::Deadline), "{now}");
    }
    for filed in [
        None,
        Some(json!(null)),
        Some(json!(-1)),
        Some(json!(9_007_199_254_740_992_u64)),
        Some(json!("1700000000000")),
        Some(json!(1_700_000_000_000.5)),
    ] {
        let mut record = shell.clone();
        match &filed {
            Some(value) => record["createdAtMs"] = value.clone(),
            None => {
                record.as_object_mut().unwrap().remove("createdAtMs");
            }
        }
        // A card that can't be read at all is no more allowed.
        if let Ok(card) = consent::card(&record) {
            assert_eq!(
                review(&card, &facts(M, &home, Once), created + 60_000).err(),
                Some(Refusal::Deadline),
                "{filed:?}"
            );
        }
    }
}

/// A press issues its envelope only inside the filing's window, on a safe
/// clock, and only for a grant that ends no later than the largest safe
/// time: a grant ending exactly there is issued, one a millisecond later
/// is not, for each duration.
#[test]
fn an_envelope_is_issued_only_inside_the_window_and_the_safe_range() {
    let _on = allow_for_tests();
    let home = fleet_home(F);
    let card = card(&record("local-desktop-v4-get.json"));
    let (created, expires) = (card.created_at, card.expires_at.unwrap());
    let review = reviewed(&card, &facts(M, &home, Once)).unwrap();
    assert!(review.clone().issue(created).is_ok());
    for now in [created - 1, expires, -1, i64::MAX] {
        assert_eq!(
            review.clone().issue(now).err(),
            Some(Refusal::Deadline),
            "{now}"
        );
    }
    // A card whose deadline is the largest safe time.
    let late = card_of(changed(&record("local-desktop-v4-get.json"), |s| {
        s["request_expires_at_ms"] = json!(MOST_SAFE);
    }));
    assert_eq!(late.expires_at, Some(MOST_SAFE));
    for (duration, span) in [(Once, 600_000), (Session, 86_400_000)] {
        let review = reviewed(&late, &facts(M, &home, duration)).unwrap();
        let fits = review.clone().issue(MOST_SAFE - span).unwrap();
        assert_eq!(fits.grant_expires_at_ms(), MOST_SAFE);
        assert_eq!(
            review.issue(MOST_SAFE - span + 1).err(),
            Some(Refusal::Deadline),
            "{duration:?}"
        );
    }
}

/// Two reviews are the same only when everything a press acts on is: the
/// filing, the duration and where the facts were observed. A changed
/// statement under the same id and round, or the same facts observed
/// again under a newer list, is another review.
#[test]
fn a_review_differs_when_anything_it_acts_on_does() {
    let _on = allow_for_tests();
    let home = fleet_home(F);
    let shell = record("local-desktop-v4-get.json");
    let card = card(&shell);
    let drawn = reviewed(&card, &facts(M, &home, Once)).unwrap();
    assert_eq!(reviewed(&card, &facts(M, &home, Once)).unwrap(), drawn);
    assert_ne!(reviewed(&card, &facts(M, &home, Session)).unwrap(), drawn);
    for serving in [
        Serving {
            epoch: 8,
            ..SERVING
        },
        Serving { list: 4, ..SERVING },
        Serving { home: 2, ..SERVING },
    ] {
        let again = Facts {
            serving,
            ..facts(M, &home, Once)
        };
        assert_ne!(reviewed(&card, &again).unwrap(), drawn, "{serving:?}");
    }
    let restated = card_of(changed(&shell, |s| s["durations"] = json!(["once"])));
    assert_eq!((restated.id.as_str(), restated.round), ("el_1", card.round));
    assert_ne!(reviewed(&restated, &facts(M, &home, Once)).unwrap(), drawn);
    // The deadline moved, the statement's and the card's together.
    let sooner = card_of(changed(&shell, |s| {
        s["request_expires_at_ms"] = json!(1_700_000_500_000_i64);
    }));
    assert_eq!(sooner.expires_at, Some(1_700_000_500_000));
    assert_ne!(reviewed(&sooner, &facts(M, &home, Once)).unwrap(), drawn);
}

#[test]
fn spelling_out_round_zero_neither_reopens_a_request_nor_matches_its_reply() {
    use super::local::{AttemptKey, replies::Committed};

    let _on = allow_for_tests();
    let home = fleet_home(F);
    let shell = record("local-desktop-v4-get.json");
    let mut zero = shell.clone();
    zero["round"] = json!(0);
    let at = soon(&card(&shell));
    for (original, changed) in [(&shell, &zero), (&zero, &shell)] {
        let current = card(original);
        let replacement = card(changed);
        let first = reviewed(&current, &facts(M, &home, Once)).unwrap();
        let second = reviewed(&replacement, &facts(M, &home, Once)).unwrap();
        let (key, other) = (first.key(), second.key());
        assert_ne!(key, other);
        let mut held = Attempts::default();
        held.hand_on("A", first.issue(at).unwrap(), at).unwrap();
        assert!(!held.shows_allow(&other));
        assert!(
            held.hand_on("B", second.clone().issue(at).unwrap(), at)
                .is_err()
        );
        assert!(!held.committed(&other, &Committed::Granted));
        assert_eq!(held.owner(&key), Some(&"A"));
        assert!(held.committed(&key, &Committed::Uncertain));
        assert!(held.hand_on("B", second.issue(at).unwrap(), at).is_err());
        let unknown = AttemptKey::decline(&replacement, None).unwrap();
        assert!(!held.decline(&unknown));

        let mut declined = Attempts::<&str>::default();
        assert!(declined.decline(&unknown));
        assert!(!declined.free(&key, at));
        assert!(!declined.declines(&key));
        declined.undecline(&unknown);
        assert!(declined.free(&key, at));
    }
}

/// A new card or a positive round has its own attempt. A held filing takes no second
/// Allow until what came of the first frees it, and the one it holds is
/// kept, as issued, with the press that issued it; a wait the vault asked
/// for bars a new one strictly before its end.
#[test]
fn each_filings_allow_is_held_once_for_the_whole_app() {
    let _on = allow_for_tests();
    let home = fleet_home(F);
    let shell = record("local-desktop-v4-get.json");
    let drawn = |record: &Value| reviewed(&card(record), &facts(M, &home, Once)).unwrap();
    let first = drawn(&shell);
    let at = soon(&card(&shell));
    let mut later = shell.clone();
    later["round"] = json!(3);
    let mut renamed = shell.clone();
    renamed["elicitationId"] = json!("el_9");
    let others = [drawn(&later), drawn(&renamed)];
    for other in &others {
        assert_ne!(other.key(), first.key());
    }
    let key = first.key();
    let mut held = Attempts::<&str>::default();
    assert!(held.free(&key, at));
    assert!(
        held.hand_on("window A", first.clone().issue(at).unwrap(), at)
            .is_ok()
    );
    assert!(!held.free(&key, at));
    let again = first.clone().issue(at + 1).unwrap();
    let refused = held.hand_on("window B", again, at + 1).unwrap_err();
    assert_eq!(refused.issued_at_ms(), at + 1, "given back, held nowhere");
    let kept: Vec<_> = held.handed_on().collect();
    assert_eq!(kept.len(), 1);
    assert_eq!(kept[0].0, Some(&"window A"));
    assert_eq!(kept[0].1.issued_at_ms(), at, "the first, as issued");
    for other in others {
        let handoff = other.issue(at).unwrap();
        assert!(held.hand_on("window B", handoff, at).is_ok(), "its own");
    }
    assert_eq!(held.handed_on().count(), 3);
    held.release(&key);
    assert!(held.free(&key, at));
    assert!(
        held.hand_on("window B", first.clone().issue(at).unwrap(), at)
            .is_ok()
    );
    let turned_down = super::local::replies::Committed::Cancelled {
        refusal: crate::wire::vault_cards::ConfirmationRefusal::Declined {
            reason: "backoff",
            retry_after_ms: Some(2_500),
        },
        retry_at_ms: Some(at + 2_500),
    };
    assert!(held.committed(&key, &turned_down));
    assert!(!held.free(&key, at + 2_499));
    let early = first.clone().issue(at + 2_499).unwrap();
    assert!(held.hand_on("window A", early, at + 2_499).is_err());
    assert!(held.free(&key, at + 2_500));
    let fresh = first.issue(at + 2_500).unwrap();
    assert!(held.hand_on("window A", fresh, at + 2_500).is_ok());
}

/// On this computer's own list, the short durations of a permission card that
/// offers a choice of records go to the vault as a worker's request does: one
/// unsigned envelope over the vault's own statement. The choice Approvals then
/// gets is the recorded one, and the press named the choice, the Fonso, the
/// secret and the statement. A longer duration is never answered this way.
#[test]
fn a_card_that_offers_records_takes_its_short_durations_to_the_vault_here() {
    use crate::fleet_secret_card::Action;
    use crate::grant_review::choices_tests::{recorded, suite};
    use crate::wire::consent::AnswerRequest;
    const MEMBER: &str = "10000000000000000000000000000000";
    let _on = allow_for_tests();
    let home = fleet_home(MEMBER);
    let record = recorded();
    let card = card(&record);
    let statement = record["grant"]["local_statement_b64url"].as_str().unwrap();
    let suite = suite();
    for (duration, choice) in [(Once, "once"), (Session, "session")] {
        let drawn = reviewed(&card, &facts(M, &home, duration)).unwrap();
        let named = drawn.choice_named();
        for part in [
            format!("{}:{choice}", choice.len()),
            "7:agent-A".into(),
            "12:github-token".into(),
            format!("64:{}", sha256_hex(statement)),
        ] {
            assert!(named.contains(&part), "{named}");
        }
        let at = soon(&card);
        let handoff = drawn.clone().issue(at).unwrap();
        let envelope = decoded(handoff.envelope_b64url());
        assert_eq!(envelope["device_fingerprint"], MEMBER);
        assert_eq!(envelope["duration"], choice);
        assert_eq!(
            envelope["items"],
            json!([{
                "request_id": decoded(statement)["request_id"],
                "statement_sha256": sha256_hex(statement),
            }])
        );
        let request = handoff.request();
        assert_eq!(request.op, crate::wire::Op::VaultSecretApprove);
        assert_eq!(
            request.params,
            json!({"envelope_b64url": handoff.envelope_b64url(), "card_ref": "el_1"})
        );
        let answer = AnswerRequest::fleet_choice(
            drawn.card(),
            0,
            (drawn.filing(), duration),
            Action::Allow,
            false,
        );
        let mut answers = suite["answers"].as_array().unwrap().iter();
        let recorded = answers
            .find(|one| one["route"] == "local-desktop" && one["choice"] == choice)
            .unwrap();
        let sent: Value = serde_json::from_slice(answer.body()).unwrap();
        assert_eq!(sent["params"], recorded["answer"]["params"], "{choice}");
    }
    for duration in [Hour, Duration::Permanent] {
        assert_eq!(
            reviewed(&card, &facts(M, &home, duration)).err(),
            Some(Refusal::Duration)
        );
    }
    // Another computer's statement is never allowed here.
    assert_eq!(
        reviewed(&card, &facts(M, &fleet_home(F), Once)).err(),
        Some(Refusal::Home)
    );
}

#[test]
fn the_local_short_choices_on_a_card_with_a_new_hour_match_the_recording() {
    use crate::fleet_secret_card::{Action, decline};
    let suite: Value = serde_json::from_str(fixture!("grant-hour-v1/key-card.json")).unwrap();
    let others: Value =
        serde_json::from_str(fixture!("grant-hour-v1/key-card-other-choices.json")).unwrap();
    let record = &suite["local-desktop"]["get"]["reply"]["result"];
    let card = card(record);
    let home = fleet_home(F);
    let sent = |request: &consent::AnswerRequest| {
        let body: Value = serde_json::from_slice(request.body()).unwrap();
        body["params"].clone()
    };
    let expected = &others["local-desktop"];
    for (duration, choice) in [(Once, "once"), (Session, "session")] {
        let drawn = reviewed(&card, &facts(M, &home, duration)).unwrap();
        let answer = consent::AnswerRequest::fleet_choice(
            drawn.card(),
            0,
            (drawn.filing(), duration),
            Action::Allow,
            false,
        );
        assert_eq!(sent(&answer), expected[choice]["answer"]["params"]);
    }
    assert_eq!(
        reviewed(&card, &facts(M, &home, Hour)).err(),
        Some(Refusal::Duration)
    );
    let no = decline::review(&card, decline::Feed::Local { epoch: 3 }, 1)
        .unwrap()
        .hand_off();
    assert_eq!(sent(no.request()), expected["decline"]["answer"]["params"]);
}
