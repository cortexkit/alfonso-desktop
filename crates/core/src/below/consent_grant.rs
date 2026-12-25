//! Tests of `crate::wire::consent` that need a page: its words, rows or controls.

use crate::panes::ask_dialog::approval;
use crate::wire::card_picks::Selections;
use crate::wire::consent::FEATURES;
use crate::wire::consent::list_features;
use crate::wire::consent::*;
use serde_json::Value;
use serde_json::json;
use std::collections::BTreeMap;
use std::sync::Arc;

fn served() -> Value {
    serde_json::from_str(fixture!("grant-card-v2.3/cases.json")).unwrap()
}

fn bytes(value: &Value) -> Vec<u8> {
    serde_json::to_vec(value).unwrap()
}

fn checked_get(reply: &Value) -> Card {
    card_from_bytes(&bytes(reply)).unwrap()
}

fn unreviewable(card: &Card, id: &str, round: u64) {
    assert_eq!(
        (&*card.id, card.round, &*card.state),
        (id, round, "pending")
    );
    assert_eq!(card.kind, "grant");
    assert!(
        card.grant_review().is_none(),
        "malformed card kept a review"
    );
    assert!(!card.can_grant());
    assert!(card.options.is_empty());
    assert!(card.expires_at.is_none());
    assert!(card.requester.is_empty());
    assert!(card.vault.is_none() && card.sandbox_escape.is_none());
}

fn ordinary_pending(id: &str, round: u64) -> Card {
    checked_get(&json!({
        "elicitationId": id, "round": round, "kind": "consent", "state": "pending",
        "options": [{"id": "approve", "label": "Approve", "effect": "grant"}]
    }))
}

fn one_repository() -> Value {
    served()["cases"][2]["get"]["reply"]["result"].take()
}

#[test]
fn a_bot_permission_cannot_use_an_ordinary_choice_instead_of_its_own_review() {
    let suite: Value = serde_json::from_str(fixture!("grant-card-v2.1/cases.json")).unwrap();
    let cases = suite["cases"].as_array().unwrap();
    assert_eq!(cases.len(), 3);
    for row in cases {
        let reply = &row["get"]["reply"];
        let record = &reply["result"];
        assert!(
            record["options"]
                .as_array()
                .unwrap()
                .iter()
                .any(|option| { option["effect"] == "grant" && option["id"] == "approve" })
        );
        let offered = checked_get(reply);
        unreviewable(&offered, record["elicitationId"].as_str().unwrap(), 0);
        assert!(!offered.can_grant(), "{} needs its own review", row["case"]);
        assert!(AnswerRequest::new(&offered, "approve", vec![]).is_err());
        assert!(AnswerRequest::new(&offered, "decline", vec![]).is_err());
        assert!(AnswerRequest::picked(&offered, "approve", &Selections::default()).is_err());
        let ask = crate::live::tests_approval(&offered);
        assert!(ask.options.is_empty());
    }
    // Each list asks for these cards, since their own review answers them,
    // and an ordinary answer never declares them.
    for feature in [
        "grant-card",
        "grant-card-groups",
        "grant-card-secrets",
        "grant-card-batch",
        "grant-card-alternatives",
    ] {
        assert!(list_features().contains(&feature));
        assert!(!FEATURES.contains(&feature));
    }
}

#[test]
fn a_grant_cannot_inherit_an_ordinary_answer_for_the_same_round_and_choice() {
    let record = one_repository();
    let checked = checked_get(&record);
    assert!(checked.grant_review().is_some());
    let ordinary = ordinary_pending(&checked.id, checked.round);
    let picks = Selections::default();
    let mut kept = AnswerRequests::default();
    let answer = approval::request(&ordinary, "approve", &kept).unwrap();
    kept.keep(&ordinary, answer.clone()).unwrap();
    kept.retain_pending(&BTreeMap::from([(ordinary.id.clone(), ordinary.clone())]));
    for retry in [
        approval::request(&ordinary, "approve", &kept).unwrap(),
        approval::picked_request(&ordinary, "approve", &picks, &kept).unwrap(),
    ] {
        assert!(Arc::ptr_eq(&answer, &retry));
    }

    let mut kind_only = ordinary.clone();
    kind_only.kind = "grant".to_owned();
    let mut marked = ordinary.clone();
    let mut malformed = record;
    malformed["kind"] = json!("consent");
    malformed["grant"] = Value::Null;
    marked.grant = checked_get(&malformed).grant;
    assert!(marked.grant.is_some() && marked.grant_review().is_none());
    // Keep an otherwise usable ordinary choice in each case so lookup cannot
    // accidentally pass the test by rejecting a missing option.
    let mut checked = checked;
    checked.options.clone_from(&ordinary.options);
    for grant in [kind_only, marked, checked] {
        assert!(grant.is_grant());
        assert!(!grant.can_grant());
        assert!(
            kept.get(&grant, "approve").is_none(),
            "a grant inherited the ordinary retry despite its marker"
        );
        assert!(kept.keep(&grant, answer.clone()).is_err());
        assert!(approval::request(&grant, "approve", &kept).is_err());
        assert!(approval::picked_request(&grant, "approve", &picks, &kept).is_err());
        assert!(AnswerRequest::new(&grant, "approve", Vec::new()).is_err());
        assert!(AnswerRequest::picked(&grant, "approve", &picks).is_err());
        assert!(Arc::ptr_eq(
            &answer,
            &kept.get(&ordinary, "approve").unwrap()
        ));

        kept.retain_pending(&BTreeMap::from([(grant.id.clone(), grant)]));
        assert!(kept.get(&ordinary, "approve").is_none());
        kept.keep(&ordinary, answer.clone()).unwrap();
    }
}

#[test]
fn a_grant_marker_discards_the_vault_command_and_presence_routing_fields() {
    let access: Value = serde_json::from_str(fixture!(
        "vault-access-cards-served-v1/grant-with-computer-get-reply.json"
    ))
    .unwrap();
    let commands: Value = serde_json::from_str(fixture!("sandbox-escape-v1/cases.json")).unwrap();
    let command = &commands["desktop-get"]["reply"]["result"];
    let presence = json!({
        "elicitationId": "paired", "kind": "consent", "state": "pending",
        "requirePresence": true,
        "options": [{"id": "approve", "label": "Approve", "effect": "grant"}]
    });
    let original = checked_get(&access);
    assert!(crate::vault_access_view::access(original.vault.as_ref()).is_some());
    assert!(AnswerRequest::new(&original, "decline", Vec::new()).is_ok());
    let original = checked_get(command);
    let kept = AnswerRequests::default();
    let now = original.expires_at.unwrap() - 1;
    assert!(
        AnswerRequest::command(
            &original,
            sandbox_escape::Choice::Decline,
            false,
            true,
            now,
            &kept
        )
        .is_ok()
    );
    let original = checked_get(&presence);
    assert!(original.runs_check(&original.options[0]));
    assert!(approval::withholds_allow(
        &original,
        true,
        &approval::HeldBack::default()
    ));
    assert!(approval::request(&original, "approve", &kept).is_ok());

    for raw in [&access["result"], command, &presence] {
        let mut conflict = raw.clone();
        conflict["grant"] = Value::Null;
        let grant = checked_get(&conflict);
        unreviewable(&grant, raw["elicitationId"].as_str().unwrap(), 0);
        assert!(grant.require_presence.is_none());
        assert!(crate::live::tests_approval(&grant).vault.is_none());
        assert!(approval::request(&grant, "decline", &kept).is_err());
    }

    // A card retaining the marker must still refuse even if command fields
    // are present in memory and would otherwise admit a decline.
    let mut command = checked_get(command);
    let request = AnswerRequest::command(
        &command,
        sandbox_escape::Choice::Decline,
        false,
        true,
        now,
        &kept,
    )
    .unwrap();
    command.grant = checked_get(&one_repository()).grant;
    assert!(command.is_grant());
    assert!(!request.matches_command(&command));
    assert!(
        AnswerRequest::command(
            &command,
            sandbox_escape::Choice::Decline,
            false,
            true,
            now,
            &kept
        )
        .is_err()
    );
}

#[test]
fn late_ordinary_results_do_not_touch_a_grant_or_its_origin() {
    let grant = checked_get(&one_repository());
    let id = grant.id.as_str();
    let ordinary = ordinary_pending(id, grant.round);
    let mut held = approval::HeldBack::default();
    let mut kept = AnswerRequests::default();
    let mut approvals = Approvals::default();
    assert!(approvals.apply_there("old", Update::All(vec![ordinary.clone()])));
    let request = approval::request(&ordinary, "approve", &kept).unwrap();
    kept.keep(&ordinary, request).unwrap();
    held.hold(ordinary.clone());
    assert!(held.holds(&ordinary));

    // The local watch can replace a paired item even if its id and round
    // haven't changed. Neither link's old answer can alter the replacement.
    assert!(approvals.apply(Update::Changed(Box::new(grant.clone()))));
    let observation = approvals.observed[id];
    approval::settle(&mut approvals, &mut kept, id, ordinary.round);
    for link in [Some("old"), None] {
        assert!(!approvals.refresh(link, Box::new(ordinary.clone())));
        let mut closed = ordinary.clone();
        closed.state = "answered".into();
        assert!(!approvals.refresh(link, Box::new(closed)));
    }
    assert_eq!(approvals.cards.get(id), Some(&grant));
    assert_eq!(approvals.observed.get(id), Some(&observation));
    assert_eq!(approvals.computer_of(id), None);

    held.hold(grant.clone());
    assert!(!held.holds(&grant));
    assert!(held.holds(&ordinary));
    assert!(held.retain_pending(&approvals.cards));
    assert!(held.is_empty());
    let mut grant_with_check = grant;
    grant_with_check.require_presence = Some(true);
    assert!(!approval::withholds_allow(&grant_with_check, true, &held));
}

#[test]
fn grant_summary_keeps_only_the_checked_title_and_service_even_without_its_card() {
    use crate::panes::approvals_panel::{self, Approval};
    use crate::panes::ask_dialog::approval::sheet;

    let mut raw = one_repository();
    raw["urgency"] = json!("high");
    raw["prompt"] = json!("UNTRUSTED prompt");
    raw["requesterName"] = json!("UNTRUSTED service");
    raw["facts"] = json!([{"label": "UNTRUSTED fact", "value": "UNTRUSTED value"}]);
    raw["subject"] = json!({"agentId": "UNTRUSTED agent", "label": "UNTRUSTED subject"});
    raw["target"] = json!({"label": "UNTRUSTED target"});
    for option in raw["options"].as_array_mut().unwrap() {
        option["label"] = json!("UNTRUSTED option and default label");
    }
    let mut invalid = raw.clone();
    invalid["default"] = json!("approve");
    let expected_title = raw["grant"]["card"]["title"].as_str().unwrap();
    assert_eq!(raw["requesterLabel"], "reserved:claustrum");
    for (record, title, service) in [
        (&raw, expected_title, Some("Credential Vault")),
        (&invalid, "This permission can’t be verified", None),
    ] {
        let (cards, _, skipped) = page(&bytes(&json!({"records": [record]}))).unwrap();
        assert!(skipped.is_empty());
        assert_eq!(cards.len(), 1);
        let card = &cards[0];
        assert_eq!(card.grant_review().is_some(), service.is_some());
        let ask = crate::live::tests_approval(card);
        assert_eq!(ask.will.as_deref(), service);
        let info = ask.approval.as_deref().expect("approval list metadata");
        assert_eq!(info.high_priority, service.is_some());
        assert_eq!(info.round, card.round);
        assert!(info.target.is_none());
        assert!(ask.agent.is_empty());
        assert!(ask.facts.is_empty() && ask.default.is_none() && ask.options.is_empty());

        let mut approvals = Approvals::default();
        assert!(approvals.apply_there("paired", Update::All(cards)));
        let model = crate::model::Model::sample(0);
        let row = approvals_panel::row(
            &model,
            &approvals,
            Approval::Card(&ask),
            crate::clock::Zone::Utc,
            Some("Unverified computer name"),
            &|_| 1,
            &|_| false,
        );
        assert_eq!(row.question, title);
        assert_eq!(row.kind, title);
        assert_eq!(row.who, service.unwrap_or(approval::NO_ASKER));

        // Even if something puts ordinary fields back on the card, they are
        // not a second source of summary text or controls.
        let mut conflicting = approvals.cards[&ask.id].clone();
        conflicting.title = "UNTRUSTED title".into();
        conflicting.prompt = "UNTRUSTED prompt".into();
        conflicting.requester = "UNTRUSTED service".into();
        conflicting.agent = Some("UNTRUSTED agent".into());
        conflicting.target = Some("UNTRUSTED target".into());
        conflicting.options = ordinary_pending(&ask.id, conflicting.round).options;
        conflicting.default = Some("approve".into());
        conflicting.facts = vec![("UNTRUSTED fact".into(), "UNTRUSTED value".into())];
        assert_eq!(crate::live::tests_approval(&conflicting), ask);
        let headline = approval::headline(&conflicting, |_| panic!("measured an unchecked prompt"));
        assert_eq!(headline.headline, title);
        assert!(headline.body.is_none());
        let heading = approval::heading(&conflicting, Some("UNTRUSTED vault title".into()));
        assert_eq!(heading.question, title);
        assert!(heading.context.is_none());
        assert_eq!(
            approval::who_asks(
                Some(&conflicting),
                Some("UNTRUSTED agent"),
                Some("UNTRUSTED computer")
            ),
            service.map(str::to_owned),
        );
        assert!(approvals.apply_there("paired", Update::Removed(ask.id.clone())));

        let retained = sheet::show(
            approvals.cards.get(&ask.id),
            &ask,
            None,
            sheet::State {
                now: 0,
                clock: Default::default(),
                folds: &sheet::Folds::default(),
                vault: &approval::grants::VaultChoices::of(&ask),
                vault_stop: None,
                hide_decline: false,
                armed: None,
                sending: None,
                can_act: true,
                danger_open: true,
                secret_field: true,
                notice: None,
                computer: None,
                connect_here: true,
                settings_here: false,
                picks: None,
                flow_keys: None,
                headline_lines: &|_| 1,
            },
        );
        assert_eq!(retained.question.prompt, title);
        assert!(retained.question.body.is_none() && retained.question.target.is_none());
        assert!(retained.foot.ordinary.is_empty() && retained.foot.danger.is_none());
        assert!(retained.foot.no_answer.is_none() && retained.foot.field.is_none());
    }
}
