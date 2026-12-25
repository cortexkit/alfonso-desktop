//! Tests of `crate::fleet_secret_card` that need a page: its words, rows or controls.

use crate::fleet_secret_card::samples::card;
use crate::fleet_secret_card::samples::record;
use crate::panes::ask_dialog::approval::grants::VaultAnswers;
use crate::panes::ask_dialog::approval::grants::VaultSelection;
use crate::wire::consent::Card;
use crate::wire::vault_approval::Authority;
use serde_json::Value;
use serde_json::json;

/// The served v4 card with one operator member changed.
fn operator(change: impl FnOnce(&mut Value)) -> Card {
    let mut record = record("v4-get.json");
    change(&mut record);
    card(&record)
}

/// The two actions read, are spoken and are named to the gate by their
/// option's id and effect: swapped or identical served labels never make
/// a grant read as Decline, nor both actions one gate choice.
#[test]
fn the_action_words_come_from_the_option_never_its_label() {
    use crate::panes::ask_dialog::approval;
    for options in [
        json!([{"id": "allow", "label": "Decline", "effect": "grant"}, {"id": "decline", "label": "Allow", "effect": "decline"}]),
        json!([{"id": "allow", "label": "Allow", "effect": "grant"}, {"id": "decline", "label": "Allow", "effect": "decline"}]),
        json!([{"id": "allow", "label": "Decline", "effect": "grant"}, {"id": "decline", "label": "Decline", "effect": "decline"}]),
    ] {
        let card = operator(|r| r["options"] = options.clone());
        let ask = crate::live::tests_approval(&card);
        let words: Vec<(&str, bool)> = ask
            .options
            .iter()
            .map(|option| (option.label.as_str(), option.grant))
            .collect();
        assert_eq!(words, [("Allow", true), ("Decline", false)], "{options}");
        let gate: Vec<_> = ask
            .options
            .iter()
            .map(|option| approval::operation(&card.id, &option.label))
            .collect();
        assert_ne!(gate[0], gate[1], "{options}");
    }
}

/// A vault grant kept for a legacy card, its commit unconfirmed or its
/// choice unanswered, never goes out for a fleet card listed under the
/// same id and round, and a fresh one never starts; the legacy card itself
/// still continues it.
#[tokio::test]
async fn kept_legacy_grants_never_go_out_for_a_fleet_card() {
    use crate::wire::vault_answer::Step;
    use subc_client_rs::CallError;
    let legacy_record: Value =
        serde_json::from_slice(fixture_bytes!("desktop-dev-cards-v1/secret-use-list.json"))
            .unwrap();
    let mut legacy_record = legacy_record["reply"]["result"]["records"][0].clone();
    let fleet = card(&record("local-desktop-v4-get.json"));
    legacy_record["elicitationId"] = json!(fleet.id);
    let legacy = card(&legacy_record);
    assert_eq!(
        (legacy.id.as_str(), legacy.round),
        (fleet.id.as_str(), fleet.round)
    );
    let crate::wire::vault_cards::VaultCard::SecretUse { items } =
        legacy.vault.clone().unwrap().unwrap()
    else {
        panic!("the legacy card reads")
    };
    let included: Vec<String> = items.iter().map(|item| item.request_id.clone()).collect();
    let selection = || VaultSelection {
        choice: "allow".into(),
        included: included.clone(),
        duration: items[0].decoded.durations.first().copied(),
    };
    let granted = serde_json::to_vec(&json!({"results": included
        .iter()
        .map(|id| json!({"request_id": id, "outcome": "granted"}))
        .collect::<Vec<_>>()}))
    .unwrap();
    for (vault_reaches, kept_step) in [(false, Step::Vault), (true, Step::Answer)] {
        let mut held = VaultAnswers::default();
        let confirm = Authority::Confirm("00000000000000000000000000000011".into());
        let mut answer = held
            .begin(&legacy, selection(), legacy.created_at, &confirm)
            .expect("the legacy card starts a grant");
        // The vault's reply is lost, or the vault grants and the choice's
        // reply is lost.
        let granted = granted.clone();
        let outcome = answer
            .send_wire(move |op, _| {
                std::future::ready(if vault_reaches && op != crate::wire::Op::ConsentAnswer {
                    Ok(granted.clone())
                } else {
                    Err(CallError::OutcomeUnknown("lost reply".into()))
                })
            })
            .await;
        let stopped = outcome.clone().unwrap_err();
        held.finish(answer, &outcome, legacy.created_at);
        assert_eq!(held.step(&legacy.id, legacy.round), Some(kept_step));
        // The fleet card under the same id and round: nothing goes out,
        // whatever this computer's authority.
        for authority in [&Authority::Unknown, &confirm] {
            assert!(
                held.begin(&fleet, selection(), fleet.created_at, authority)
                    .is_err(),
                "{stopped:?}"
            );
        }
        assert!(
            !held.sending(&fleet.id, fleet.round),
            "{stopped:?}: nothing on its way"
        );
        assert_eq!(held.stopped(&legacy.id, legacy.round), Some(&stopped));
        // The legacy filing still continues the grant it kept.
        let resumed = held
            .begin(&legacy, selection(), legacy.created_at, &confirm)
            .expect("the legacy card continues");
        assert_eq!(resumed.step(), kept_step);
    }
}
