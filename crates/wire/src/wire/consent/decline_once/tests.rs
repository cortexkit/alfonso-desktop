use super::*;
use crate::gate::{DWELL, Gate, Press, Refusal};
use std::time::Instant;

fn served(kind: &str) -> Value {
    json!({
        "elicitationId": "request", "kind": kind, "state": "pending", "round": 2,
        "createdAtMs": 5, "expiresAtMs": 50, "onExpiry": "deny", "default": "decline",
        "options": [
            {"id": "allow", "effect": "grant", "label": "Yes"},
            {"id": "decline", "effect": "decline", "label": "Not now"}
        ]
    })
}

#[test]
fn gate_decline_classifies_every_known_approval_kind_and_effect() {
    const ALWAYS_ASK: &[&str] = &["flow_install", "flow_decision", "package"];
    let classes: BTreeSet<_> = ELIGIBLE.iter().chain(ALWAYS_ASK).copied().collect();
    assert_eq!(classes, super::super::CARD_KINDS.into_iter().collect());
    assert_eq!(ELIGIBLE.len() + ALWAYS_ASK.len(), classes.len());
    assert_eq!(OPTION_EFFECTS, ["grant", "decline", "choose"]);
    for kind in classes {
        let mut record = served(kind);
        if kind == "config_plan" {
            record["declineDoes"] = "leaves_the_file".into();
        }
        assert_eq!(
            Offer::read(&record).is_some(),
            ELIGIBLE.contains(&kind),
            "{kind}"
        );
    }
    assert!(Offer::read(&served("vault_recovery_transfer")).is_none());
}

#[test]
fn gate_decline_requires_one_plain_served_default_with_a_deny_deadline() {
    let record = served("consent");
    let good = super::super::card(&record).unwrap();
    assert!(good.decline_once("decline", "here".into(), 1).is_some());
    assert!(good.decline_once("allow", "here".into(), 1).is_none());
    for (field, value) in [
        ("onExpiry", json!(null)),
        ("onExpiry", json!("proceed")),
        ("expiresAtMs", json!(null)),
        ("expiresAtMs", json!("50")),
        ("expiresAtMs", json!(5)),
        ("default", json!("allow")),
        ("default", json!(null)),
        ("cardPicks", json!({})),
        ("signIn", json!({})),
        ("declineDoes", json!("unknown")),
        ("kind", json!("new_kind")),
    ] {
        let mut bad = record.clone();
        bad[field] = value;
        assert!(Offer::read(&bad).is_none(), "{field}: {}", bad[field]);
    }
    for edit in [
        |r: &mut Value| r["options"][1]["scope"] = json!("all"),
        |r: &mut Value| r["options"][1]["grant"] = json!({}),
        |r: &mut Value| r["options"][1]["effect"] = json!("choose"),
        |r: &mut Value| r["options"][0]["effect"] = json!("future"),
        |r: &mut Value| r["options"][0]["id"] = json!("decline"),
        |r: &mut Value| r["options"][0]["effect"] = json!("decline"),
    ] {
        let mut bad = record.clone();
        edit(&mut bad);
        assert!(Offer::read(&bad).is_none(), "{}", bad["options"]);
    }
    for (effect, eligible) in [
        ("leaves_the_file", true),
        ("restores_the_file", false),
        ("unknown", false),
    ] {
        let mut settings = served("config_plan");
        settings["declineDoes"] = effect.into();
        assert_eq!(Offer::read(&settings).is_some(), eligible, "{effect}");
    }
}

#[test]
fn gate_decline_typed_press_alone_omits_verification() {
    let card = super::super::card(&served("consent")).unwrap();
    let no = card.decline_once("decline", "here".into(), 6).unwrap();
    assert!(no.names(&card, "decline", 49));
    assert!(!no.names(&card, "decline", 50));
    assert!(!no.names(&card, "allow", 49));
    assert_ne!(no, card.decline_once("decline", "here".into(), 7).unwrap());
    let start = Instant::now();
    let mut gate = Gate::default();
    gate.set_active(1, true, start);
    assert_eq!(
        gate.press_decline_once(&no, Press::Assistive, start),
        Err(Refusal::TooSoon)
    );
    let now = start + DWELL;
    assert_eq!(
        gate.press(no.operation(), Press::Assistive, now),
        Err(Refusal::Unconfirmed)
    );
    assert_eq!(
        gate.press_decline_once(&no, Press::Refused, now),
        Err(Refusal::NotAPress)
    );
    assert_eq!(gate.press_decline_once(&no, Press::Assistive, now), Ok(()));
    assert!(gate.take_unconfirmed().is_empty());
    assert_eq!(
        gate.consume(no.operation(), now),
        Err(Refusal::NotAuthorized)
    );
    for (kind, choice) in [
        ("ask.answer", "Allow once"),
        ("ask.answer", "Don’t ask again"),
        ("config.revert", "Undo"),
        ("ask.answer", "Unknown decline"),
    ] {
        let op = Operation {
            kind,
            target: "request".into(),
            choice: choice.into(),
        };
        assert_eq!(
            gate.press(&op, Press::Assistive, now),
            Err(Refusal::Unconfirmed),
            "{choice}"
        );
        assert_eq!(gate.take_unconfirmed(), std::slice::from_ref(&op));
        for press in [Press::of_key(false), Press::of_pointer(false, 1)] {
            assert_eq!(gate.press(&op, press, now), Ok(()), "{choice}");
        }
    }
    gate.look_only();
    assert_eq!(
        gate.press_decline_once(&no, Press::Assistive, now),
        Err(Refusal::NotAPress)
    );
}

#[test]
fn gate_decline_uses_the_settings_effect_and_refuses_unknown_vault_or_sign_in_choices() {
    let suite: Value =
        serde_json::from_str(fixture!("config-plan-local-v1.1/dedup-key.json")).unwrap();
    let mut settings = suite["operator_reads"][0]["reply"]["result"]["records"][0].clone();
    let programs: Value =
        serde_json::from_str(fixture!("secret-program-input-v1/routes.json")).unwrap();
    let program = &programs["local-desktop"]["get"]["reply"]["result"];
    let sign_ins: Value = serde_json::from_str(fixture!("consent-sign-in-v2/filed.json")).unwrap();
    let sign_in = &sign_ins["apps"]["local_desktop"]["get"]["reply"]["result"];

    let start = Instant::now();
    let mut gate = Gate::default();
    gate.set_active(1, true, start);
    let now = start + DWELL;
    let mut check = |record: &Value, choice: &str, verifies| {
        let card = super::super::card(record).unwrap();
        let result = if let Some(decline) = card.decline_once(choice, "here".into(), 1) {
            gate.press_decline_once(&decline, Press::Assistive, now)
        } else {
            gate.press(
                &Operation {
                    kind: "ask.answer",
                    target: card.id.clone(),
                    choice: choice.into(),
                },
                Press::Assistive,
                now,
            )
        };
        assert_eq!(
            result,
            if verifies {
                Err(Refusal::Unconfirmed)
            } else {
                Ok(())
            },
            "{choice}: {}",
            card.kind
        );
    };
    check(program, "decline", false);
    check(program, "allow", true);
    check(sign_in, "not_now", true);
    check(sign_in, "dont_ask", true);
    settings["declineDoes"] = "restores_the_file".into();
    check(&settings, "decline", true);
    settings["declineDoes"] = "leaves_the_file".into();
    check(&settings, "decline", false);
}
