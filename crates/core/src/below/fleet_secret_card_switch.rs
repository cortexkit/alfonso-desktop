//! Tests of `crate::fleet_secret_card` that need a page: its words, rows or controls.

use crate::fleet_secret_card::*;
use crate::wire::consent;
use crate::wire::consent::AnswerRequest;
use crate::wire::consent::Card;
use crate::wire::vault_approval::Duration;
use serde_json::Value;
use std::collections::BTreeMap;

/* ------------------------------------------------- every other card */

/// Every pending card recorded under `fixtures/`, but for fleet cards.
fn other_recorded_cards() -> Vec<Value> {
    fn cards_in(value: &Value, found: &mut Vec<Value>) {
        match value {
            Value::Object(fields) => {
                let card = value["elicitationId"].is_string()
                    && value["options"].is_array()
                    && value["kind"].is_string()
                    && value["state"] == "pending";
                if card && value.pointer("/secretUse/computer").is_none() {
                    found.push(value.clone());
                }
                fields.values().for_each(|field| cards_in(field, found));
            }
            Value::Array(items) => items.iter().for_each(|item| cards_in(item, found)),
            _ => {}
        }
    }
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../../fixtures");
    let mut folders = vec![std::path::PathBuf::from(root)];
    let mut found = Vec::new();
    while let Some(folder) = folders.pop() {
        let mut entries: Vec<_> = std::fs::read_dir(&folder)
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .collect();
        entries.sort();
        for path in entries {
            if path.is_dir() {
                folders.push(path);
            } else if path.extension().is_some_and(|kind| kind == "json")
                && let Ok(text) = std::fs::read_to_string(&path)
                && text.contains("\"elicitationId\"")
                && let Ok(value) = serde_json::from_str(&text)
            {
                cards_in(&value, &mut found);
            }
        }
    }
    found
}

/// Everything an answer to `card` could send now: each of its options as an
/// ordinary answer and as a vault answer, by what goes out or why nothing
/// does, and the route the dialog would take for it.
fn answers(card: &Card) -> Vec<String> {
    use crate::panes::ask_dialog::approval;
    use crate::wire::vault_answer::VaultAnswer;
    use crate::wire::vault_approval::Authority;
    use crate::wire::vault_cards::VaultCard;
    let requests: Vec<String> = match &card.vault {
        Some(Ok(VaultCard::SecretUse { items })) => {
            items.iter().map(|item| item.request_id.clone()).collect()
        }
        _ => Vec::new(),
    };
    let ask = crate::live::tests_approval(card);
    let mut answers: Vec<String> = ask
        .options
        .iter()
        .map(|option| format!("{:?} by {:?}", option.id, approval::route(&ask, option)))
        .collect();
    for option in &card.options {
        answers.push(match AnswerRequest::new(card, &option.id, Vec::new()) {
            Ok(request) => String::from_utf8(request.body().to_vec()).unwrap(),
            Err(why) => why,
        });
        for authority in [
            Authority::Unknown,
            Authority::Confirm("00000000000000000000000000000011".into()),
        ] {
            let answer = VaultAnswer::new(
                card,
                &option.id,
                &requests,
                Some(Duration::Once),
                card.created_at,
                &authority,
            );
            answers.push(match answer {
                Ok(answer) => format!(
                    "{} {} then {}",
                    answer.vault_request().op.name(),
                    answer.vault_request().params,
                    String::from_utf8(answer.answer_body().to_vec()).unwrap()
                ),
                Err(why) => why,
            });
        }
    }
    answers
}

/// Every other pending card ever recorded here, of every kind, reads the
/// same and is answered by the same route with the same bytes whether or
/// not the app answers fleet cards, and none of those answers declares the
/// fleet cards' feature or a permission card's new ones. The cards that offer
/// a choice of records are the ones that do, and they are recorded here, too.
#[test]
fn every_other_recorded_card_is_answered_the_same_either_way() {
    let mut kinds: BTreeMap<String, usize> = BTreeMap::new();
    let mut sent = 0;
    let mut offering = 0;
    for record in other_recorded_cards() {
        let bytes = serde_json::to_vec(&record).unwrap();
        let read = |on: bool| {
            let _set = switched_for_tests(on);
            let card = consent::card_from_bytes(&bytes).ok()?;
            // A statement filed for the fleet marks a card even without
            // the computer that names it.
            card.fleet.is_none().then(|| {
                let answers = answers(&card);
                (card, answers)
            })
        };
        // A card that offers a choice of records is a fleet card as well, and
        // answered as one ([`crate::fleet_secret_card`]).
        if consent::card_from_bytes(&bytes).is_ok_and(|card| card.offers_records()) {
            assert!(record.pointer("/grant/alternatives").is_some());
            offering += 1;
            continue;
        }
        let (off, on) = (read(false), read(true));
        assert_eq!(off, on, "{record}");
        let Some((card, answers)) = on else { continue };
        *kinds.entry(card.kind).or_default() += 1;
        for answer in answers {
            sent += usize::from(answer.contains("clientFeatures"));
            for feature in [
                "secret-use-envelope",
                "grant-card-alternatives",
                "grant-card-batch",
            ] {
                assert!(!answer.contains(feature), "{answer}");
            }
        }
    }
    // These sets also contain cards of kinds this app no longer asks for, so
    // the check above covers only the kinds still on its answer list.
    for kind in [
        "config_plan",
        "consent",
        "flow_decision",
        "flow_install",
        "grant",
        "package",
        "sandbox_escape",
        "secret_use",
        "tool_permission",
        "vault_access",
    ] {
        assert!(kinds.contains_key(kind), "no {kind} card read: {kinds:?}");
    }
    assert!(sent > 100, "only {sent} answers built");
    assert!(offering > 1, "no card that offers a choice was recorded");
}
