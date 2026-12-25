//! The vault's recordings of fleet-mode cards
//! (`fixtures/secret-fleet-readers-v1`) on this app's approval sheet. Each
//! recorded statement is put, byte for byte, on a card shell this app
//! reads today (`desktop-dev-cards-v1`): the shells are served forms, the
//! recordings hold only what the vault filed, and the statements are what
//! the sheet reads.
//!
//! A secret-use card's statements are the agent's fleet statements
//! (`ck-secret-use-statement/v4`). On a shell that names the vault's
//! computer, as Approvals serves a fleet card, this app reads them; on one
//! that doesn't, they can't be read. Either way such a card offers only
//! Decline here, since neither route has a checked Allow yet. A flow's
//! statements are the ones this app has read since before fleet mode, so a
//! flow card names its saved key and its connection apart.

use super::*;
use crate::wire::consent::{self, AnswerRequest};
use crate::wire::vault_answer::VaultAnswer;
use crate::wire::vault_approval::Authority;
use serde_json::{Value, json};

const ANSWERS: &str = fixture!("secret-fleet-readers-v1/card-answers.json");
const FLOWS: &str = fixture!("secret-fleet-readers-v1/flow-requests.json");

fn json_of(text: &str) -> Value {
    serde_json::from_str(text).unwrap()
}

fn statement_json(encoded: &str) -> Value {
    use base64::Engine as _;
    let bytes = base64::engine::general_purpose::URL_SAFE_NO_PAD
        .decode(encoded)
        .unwrap();
    serde_json::from_slice(&bytes).unwrap()
}

/// A served card of `kind` from this app's own samples, its vault
/// statements replaced by `encoded`, its deadline the earliest of theirs.
fn carrying(shell: &[u8], encoded: &[&str], edit: impl FnOnce(&mut Value)) -> Card {
    let list: Value = serde_json::from_slice(shell).unwrap();
    let mut record = list["reply"]["result"]["records"][0].clone();
    let items: Vec<Value> = encoded
        .iter()
        .map(
            |one| json!({"request_id": statement_json(one)["request_id"], "statement_b64url": one}),
        )
        .collect();
    let expires = encoded
        .iter()
        .map(|one| {
            statement_json(one)["request_expires_at_ms"]
                .as_i64()
                .unwrap()
        })
        .min()
        .unwrap();
    record["expiresAtMs"] = expires.into();
    record["createdAtMs"] = (expires - 600_000).into();
    if record["kind"] == "flow_install" {
        record["flowInstall"]["secrets"] = items.into();
        record["flowInstall"]["flow_identity"] = statement_json(encoded[0])["flow"].clone();
    } else {
        record["secretUse"]["items"] = items.into();
    }
    edit(&mut record);
    consent::card_from_bytes(&serde_json::to_vec(&record).unwrap()).unwrap()
}

fn sheet<'a>(card: &'a Card, ask: &'a Ask, choices: &'a grants::VaultChoices) -> Sheet<'a> {
    sheet_with(card, ask, choices, None, None)
}

/// The sheet with key uses `keys` checked, for a card listed by `computer`
/// and opened for that same list.
fn sheet_with<'a>(
    card: &'a Card,
    ask: &'a Ask,
    choices: &'a grants::VaultChoices,
    keys: Option<&'a CheckedFlowKeys>,
    computer: Option<&'a str>,
) -> Sheet<'a> {
    sheet_opened(card, ask, choices, keys, computer, true)
}

/// [`sheet_with`], where `connect_here` says whether the window's opening
/// may connect what the card needs on this computer.
fn sheet_opened<'a>(
    card: &'a Card,
    ask: &'a Ask,
    choices: &'a grants::VaultChoices,
    keys: Option<&'a CheckedFlowKeys>,
    computer: Option<&'a str>,
    connect_here: bool,
) -> Sheet<'a> {
    show(
        Some(card),
        ask,
        None,
        State {
            now: card.created_at,
            clock: Default::default(),
            folds: &Folds::default(),
            vault: choices,
            vault_stop: None,
            hide_decline: false,
            armed: None,
            sending: None,
            can_act: true,
            danger_open: false,
            secret_field: true,
            notice: None,
            computer,
            connect_here,
            settings_here: false,
            picks: None,
            flow_keys: keys,
            headline_lines: &|_| 1,
        },
    )
}

/// The labels of the answers the sheet offers.
fn answers(sheet: &Sheet<'_>) -> Vec<String> {
    let mut labels: Vec<String> = sheet
        .foot
        .ordinary
        .iter()
        .map(|choice| choice.label.to_string())
        .collect();
    if let Some(danger) = &sheet.foot.danger {
        labels.extend(danger.choices.iter().map(|choice| choice.label.to_string()));
    }
    labels
}

/// The statement each recorded card asked about: a worker's card carries it
/// as its one item, a head's grant card as its local statement.
fn card_statement(case: &Value) -> &str {
    let card = &case["card"];
    card["secret_use"]["items"][0]["statement_b64url"]
        .as_str()
        .or_else(|| card["grant"]["local_statement_b64url"].as_str())
        .unwrap()
}

/// Holds back every allow in `card-answers.json`. On the shell as
/// Approvals serves a fleet card (the vault's computer named, the subject's
/// agent the statement's, the card's deadline the statement's), each
/// recorded statement reads, and its sheet still offers Decline alone,
/// with no duration to pick: this app builds no allow for a fleet card on
/// any ordinary path, and neither route has a checked one yet. On the shell
/// without the computer, the same statement can't be read and offers
/// Decline alone too. A decline carries no envelope and no signature, as
/// the recorded decline doesn't, and no duration or grant is ever a choice.
#[test]
fn recorded_fleet_card_statements_offer_only_decline_and_decline_signs_nothing() {
    let shell = fixture_bytes!("desktop-dev-cards-v1/secret-use-list.json");
    // The shell as recorded reads, and offers Allow: what changes below is
    // only the statement and, for the served form, the card around it.
    let list: Value = serde_json::from_slice(shell).unwrap();
    let control = consent::card(&list["reply"]["result"]["records"][0]).unwrap();
    assert!(matches!(control.vault, Some(Ok(_))));
    // The recordings name the same vault member. Its computer has a
    // separate machine ID, which cannot stand in for the member.
    let vault = json!({
        "clash": false,
        "machine_id": "ffffffffffffffffffffffffffffff01",
        "member_id": "fed-computer:0000000000000000000000000000000a",
        "name": "Study computer",
        "name_source": "paired",
        "short_id": "0000000000000000",
    });

    let cases = json_of(ANSWERS);
    let cases = cases.as_array().unwrap();
    assert_eq!(cases.len(), 6);
    for case in cases {
        let name = case["case"].as_str().unwrap();
        let answer = &case["answer"];
        // What the phone's recorded answer carried.
        let signed = answer.get("secret_use_envelope_b64url").is_some();
        assert_eq!(
            signed,
            answer.get("secret_use_signature_b64url").is_some(),
            "{name}: an envelope comes with its signature"
        );
        match answer["answered_choice_id"].as_str().unwrap() {
            "decline" => {
                assert!(!signed, "{name}");
                assert!(answer.get("grant_container_b64url").is_none(), "{name}");
            }
            choice if choice.starts_with("grant:") => {
                assert!(!signed && answer.get("grant_container_b64url").is_some());
            }
            _ => assert!(signed, "{name}"),
        }

        let encoded = card_statement(case);
        let statement = statement_json(encoded);
        assert_eq!(statement["v"], "ck-secret-use-statement/v4", "{name}");
        assert_eq!(statement["member_id"], vault["member_id"], "{name}");
        let agent = if name == "record-choice" {
            "record-agent"
        } else {
            "review-agent"
        };
        assert_eq!(statement["agent_id"], agent, "{name}");
        let id = answer["elicitation_id"].as_str().unwrap();
        let served = carrying(shell, &[encoded], |record| {
            record["elicitationId"] = id.into();
            record["secretUse"]["computer"] = vault.clone();
            record["subject"]["agentId"] = agent.into();
            record["subject"]["headAgentId"] = agent.into();
        });
        assert_eq!(
            served.expires_at,
            statement["request_expires_at_ms"].as_i64(),
            "{name}"
        );
        assert!(
            matches!(
                &served.vault,
                Some(Ok(VaultCard::FleetSecretUse(fleet))) if fleet.item.statement_b64url == encoded
            ),
            "{name}: read as a fleet card: {:?}",
            served.vault
        );
        // Without the computer, the old reading: nothing readable.
        let unserved = carrying(shell, &[encoded], |record| {
            record["elicitationId"] = id.into();
        });
        assert!(
            matches!(unserved.vault, Some(Err(_))),
            "{name}: read as unreadable"
        );
        for (card, readable) in [(&served, true), (&unserved, false)] {
            let ask = crate::live::tests_approval(card);
            let choices = grants::VaultChoices::at(&ask, card.created_at);
            for on in [false, true] {
                let _set = crate::fleet_secret_card::switched_for_tests(on);
                let shown = sheet(card, &ask, &choices);
                assert_eq!(
                    shown
                        .sections
                        .iter()
                        .all(|section| matches!(section, Section::Unreadable(_))),
                    !readable,
                    "{name}: the request, or only the notice in place of it"
                );
                assert!(
                    shown.foot.durations.is_empty(),
                    "{name}: no duration to pick"
                );
                assert_eq!(answers(&shown), ["Decline"], "{name}");
            }

            for choice in [
                "allow",
                "once",
                "session",
                "grant:d0b4e56f96d60d01ee5aa170311ec32d",
            ] {
                assert!(
                    AnswerRequest::new(card, choice, Vec::new()).is_err(),
                    "{name}: {choice} is never sent as a choice"
                );
            }
            assert!(
                VaultAnswer::new(
                    card,
                    "allow",
                    &[],
                    None,
                    card.created_at,
                    &Authority::Confirm("00000000000000000000000000000011".into())
                )
                .is_err(),
                "{name}"
            );
            let ordinary = AnswerRequest::new(card, "decline", Vec::new()).unwrap();
            let fleet = crate::fleet_secret_card::decline::review(
                card,
                crate::fleet_secret_card::decline::Feed::Local { epoch: 1 },
                0,
            )
            .unwrap_or_else(|| panic!("{name}: no Decline"))
            .hand_off();
            for body in [ordinary.body(), fleet.request().body()] {
                let sent: Value = serde_json::from_slice(body).unwrap();
                assert_eq!(
                    sent,
                    json!({"method": "consent.answer", "params": {
                        "choiceId": "decline",
                        "clientFeatures": ["secret-use-approval", "secret-use-envelope"],
                        "elicitationId": id,
                    }}),
                    "{name}: the decline names the card, the choice and both fleet features, and nothing signed"
                );
            }
        }
    }
}

/// The statements one recorded flow request filed, by case and mode.
fn filed(case: &str, mode: &str) -> Vec<String> {
    let flows = json_of(FLOWS);
    let found = flows
        .as_array()
        .unwrap()
        .iter()
        .find(|one| one["case"] == case && one["mode"] == mode)
        .unwrap_or_else(|| panic!("{case} {mode}"));
    found["calls"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|call| call["reply"]["statement_b64url"].as_str())
        .map(str::to_owned)
        .collect()
}

/// A flow card carrying an ordinary secret and a connection keeps both online
/// destinations in served order. The connection still has its existing action.
#[test]
fn a_recorded_flow_card_names_its_saved_key_and_its_connection_apart() {
    let shell = fixture_bytes!("desktop-dev-cards-v1/flow-install-list.json");
    let saved = filed("member-present", "forwarded");
    assert_eq!(saved.len(), 1);
    for mode in ["fleet", "forwarded"] {
        let connection = filed("connection-item", mode);
        assert_eq!(connection.len(), 1);
        let card = carrying(shell, &[&saved[0], &connection[0]], |_| {});
        let Some(Ok(_)) = &card.vault else {
            panic!("{mode}: {:?}", card.vault);
        };
        let ask = crate::live::tests_approval(&card);
        let choices = grants::VaultChoices::at(&ask, card.created_at);
        let shown = sheet(&card, &ask, &choices);
        let saved_id = statement_json(&saved[0])["request_id"].clone();
        let connection_id = statement_json(&connection[0])["request_id"].clone();
        let review = card.flow_key_review().unwrap();
        assert!(!review.is_signed());
        assert_eq!(review.uses.len(), 2);
        let [ordinary, connection] = review.uses.as_slice() else {
            unreachable!()
        };
        assert_eq!(json!(ordinary.request_id), saved_id);
        assert_eq!(json!(connection.request_id), connection_id);
        let mut connect = Vec::new();
        let mut requests = Vec::new();
        for section in &shown.sections {
            match section {
                Section::Connect(needs) => connect.extend(needs.iter().cloned()),
                Section::Request { item, .. } => requests.push(*item),
                _ => {}
            }
        }
        assert!(ordinary.item().is_none());
        let [plain] = requests.as_slice() else {
            panic!("{mode}: expected exactly one ordinary request on the sheet");
        };
        assert_eq!(json!(plain.request_id), saved_id, "{mode}");
        assert_eq!(
            plain.secret,
            Some(("release-key".into(), "API key".into())),
            "{mode}"
        );
        assert_eq!(
            plain.use_lines,
            [
                "Used on api.example.test, under /v1",
                "Key goes in the X-Api-Key header"
            ],
            "{mode}"
        );
        assert_eq!(
            connect,
            [crate::connect::Need {
                provider: "anthropic".into(),
                connect_ref: "new-key".into(),
                resource: None,
            }],
            "{mode}"
        );
        let connection = connection.item().unwrap();
        assert_eq!(
            connection.secret,
            Some(("anthropic".into(), "Connection".into()))
        );
        assert!(connection.rows.is_empty());
        assert!(
            connection.use_lines
                == [
                    "Used on api.anthropic.com, under /v1",
                    "Only GET requests",
                    "Key goes in the x-api-key header"
                ],
            "{mode}"
        );
        assert!(answers(&shown).contains(&"Install".to_string()), "{mode}");
    }

    // A flow asking only for a connection, as the fleet vault files it for
    // a declared request, or as the second half of a mixed install.
    for (case, provider) in [
        ("declared-connection-only", "anthropic"),
        ("mixed-flow-and-connection-batch", "anthropic"),
    ] {
        let only = filed(case, "fleet");
        assert_eq!(only.len(), 1, "{case}");
        let card = carrying(shell, &[&only[0]], |_| {});
        let ask = crate::live::tests_approval(&card);
        let choices = grants::VaultChoices::at(&ask, card.created_at);
        let shown = sheet(&card, &ask, &choices);
        let [one] = card.flow_key_review().unwrap().uses.as_slice() else {
            panic!("one use in {case}")
        };
        assert_eq!(
            json!(one.request_id),
            statement_json(&only[0])["request_id"]
        );
        assert_eq!(
            one.item().unwrap().use_lines,
            [
                "Used on api.anthropic.com, under /v1",
                "Only GET requests",
                "Key goes in the x-api-key header"
            ]
        );
        assert!(
            !shown
                .sections
                .iter()
                .any(|section| matches!(section, Section::Request { .. })),
            "{case}: a connection-only card must not show an ordinary request"
        );
        assert!(
            shown.sections.iter().any(|section| matches!(
                section,
                Section::Connect(needs) if needs.len() == 1 && needs[0].provider == provider
            )),
            "{case}"
        );
    }
}

/// An older flow request whose uses were checked against the route that
/// holds it lists its ordinary secret and its connection once each, in the
/// card's order, before anything else. This computer's own card keeps its
/// Connect row right under them and its Install. A paired computer's card
/// offers nothing to connect here, and its connection, checked or not, is
/// never left out.
#[test]
fn an_older_flow_request_lists_its_checked_uses_in_served_order() {
    use crate::panes::ask_dialog::approval::flow_keys::{COVERS_ALL, FilingRoute, KEY_ACCESS};
    let shell = fixture_bytes!("desktop-dev-cards-v1/flow-install-list.json");
    let saved = filed("member-present", "forwarded");
    let connection = filed("connection-item", "fleet");
    let card = carrying(shell, &[&saved[0], &connection[0]], |_| {});
    let review = card.flow_key_review().unwrap();
    let fingerprint = review.member_fingerprint.clone().unwrap();
    let keys = CheckedFlowKeys::check(
        &card,
        FilingRoute {
            fingerprint: Some(&fingerprint),
            machine_id: None,
        },
    )
    .expect("statements need only their fingerprint");
    let ask = crate::live::tests_approval(&card);
    let choices = grants::VaultChoices::at(&ask, card.created_at);
    let vault = ask.vault.as_ref().unwrap();
    let ids = [
        statement_json(&saved[0])["request_id"].clone(),
        statement_json(&connection[0])["request_id"].clone(),
    ];
    let anthropic = crate::connect::Need {
        provider: "anthropic".into(),
        connect_ref: "new-key".into(),
        resource: None,
    };
    for computer in [None, Some("Study computer")] {
        let shown = sheet_with(&card, &ask, &choices, Some(&keys), computer);
        let Some(Section::KeyAccess { caption, uses }) = shown.sections.first() else {
            panic!("{computer:?}: the uses come first");
        };
        assert_eq!(*caption, KEY_ACCESS);
        assert_eq!(uses.len(), 2);
        assert_eq!(uses[0].index, 0);
        assert_eq!(json!(uses[0].item.request_id), ids[0]);
        assert!(std::ptr::eq(uses[0].item, &vault.items[0]));
        assert_eq!(uses[1].index, 1);
        assert_eq!(Some(uses[1].item), review.uses[1].item());
        assert_eq!(json!(uses[1].item.request_id), ids[1]);
        assert!(
            !shown
                .sections
                .iter()
                .any(|section| matches!(section, Section::Request { .. })),
            "{computer:?}: no use is shown twice"
        );
        let connect: Vec<_> = shown
            .sections
            .iter()
            .filter_map(|section| match section {
                Section::Connect(needs) => Some(needs.clone()),
                _ => None,
            })
            .collect();
        if computer.is_none() {
            assert!(
                matches!(&shown.sections[1], Section::Connect(needs) if needs == std::slice::from_ref(&anthropic))
            );
            assert_eq!(connect.len(), 1);
        } else {
            assert!(
                connect.is_empty(),
                "nothing connects here for a paired card"
            );
        }
        assert_eq!(shown.question.explanation, Some(COVERS_ALL));
        assert_eq!(
            shown.question.extra.map(str::to_owned),
            Some(format!(
                "Version {} \u{b7} {}",
                review.flow.version, review.flow.install_id
            ))
        );
        assert!(answers(&shown).contains(&"Install".to_string()));
    }

    // Unchecked, a paired computer's card offers nothing to connect here,
    // and its connection stays among its requests. So does a card listed
    // here whose window opened it for a paired computer.
    for (computer, connect_here) in [(Some("Study computer"), true), (None, false)] {
        let shown = sheet_opened(&card, &ask, &choices, None, computer, connect_here);
        let requests: Vec<_> = shown
            .sections
            .iter()
            .filter_map(|section| match section {
                Section::Request { item, .. } => Some(json!(item.request_id)),
                Section::Connect(_) => panic!("{computer:?}: connects nothing here"),
                _ => None,
            })
            .collect();
        assert_eq!(requests, ids, "{computer:?}");
        assert!(answers(&shown).contains(&"Install".to_string()));
    }
}
