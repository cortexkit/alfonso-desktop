//! Tests of `crate::wire::consent` that need a page: its words, rows or controls.

use crate::panes::ask_dialog::approval::flow_keys::{CheckedFlowKeys, FilingRoute};
use crate::wire::consent::Item;
use crate::wire::consent::item;
use crate::wire::consent::*;
use crate::wire::vault_answer::VaultAnswer;
use crate::wire::vault_approval::Authority;
use crate::wire::vault_cards::flow_review::FlowKeyKind;
use crate::wire::vault_cards::flow_review::FlowKeyUse;
use crate::wire::vault_cards::flow_review::SavedKeyBinding;
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde_json::Value;
use serde_json::json;
use sha2::{Digest, Sha256};

const DECLARED: &str = fixture!("flow-install-grants-v1.6/vault-declared.json");

const BOUND: &str = fixture!("flow-install-grants-v1.6/fleet-bound-credential.json");

const CONNECT: &str = fixture!("flow-install-grants-v1.6/fleet-connect-only.json");

const MIXED: &str = fixture!("flow-install-grants-v1.6/fleet-mixed-flow-and-connection-batch.json");

const MACHINE: &str = "0000000000000000000000000000000b";

const FINGERPRINT: &str = "0000000000000000000000000000000a";

const HASH: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

const DEADLINE: i64 = 1_800_086_400_000;

const ENTRIES: &str = "/flowInstall/secrets";

#[derive(Clone, Copy)]
enum Use {
    Grant,
    Bound,
    Connect,
}

fn bytes(value: &Value) -> Vec<u8> {
    serde_json::to_vec(value).unwrap()
}

fn check_use(one: &FlowKeyUse, expected: Use) {
    let (id, heading, kind, rows, host, location, placement) = match expected {
        Use::Grant => (
            "01MCC5RM000000000000104001",
            "apikey:openai",
            "Saved key",
            None,
            "api.openai.com",
            "authorization_bearer",
            "Key goes in the Authorization header, as a bearer token",
        ),
        Use::Bound => (
            "01MCC5RM000000000000000007",
            "openai",
            "Saved key",
            Some(("Key ID", "apikey:openai")),
            "api.openai.com",
            "authorization_bearer",
            "Key goes in the Authorization header, as a bearer token",
        ),
        Use::Connect => (
            "01MCC5RM000000000000000001",
            "anthropic",
            "Connection",
            None,
            "api.anthropic.com",
            "header:x-api-key",
            "Key goes in the x-api-key header",
        ),
    };
    assert_eq!(one.request_id, id);
    assert_eq!(one.expires_at_ms, DEADLINE);
    let item = one.item().unwrap();
    assert_eq!(item.secret, Some((heading.into(), kind.into())));
    assert_eq!(
        item.rows,
        rows.map(|(label, value)| (label.into(), value.into()))
            .into_iter()
            .collect::<Vec<_>>()
    );
    assert_eq!(
        item.use_lines,
        [
            format!("Used on {host}, under /v1"),
            "Only GET requests".into(),
            placement.into()
        ]
    );
    let destination = match (&one.kind, expected) {
        (
            FlowKeyKind::SavedKey {
                id,
                binding: SavedKeyBinding::Grant { grant_id },
                destination,
            },
            Use::Grant,
        ) => {
            assert_eq!(id, "apikey:openai");
            assert_eq!(grant_id, "00000000000000000000000002020000");
            destination
        }
        (
            FlowKeyKind::SavedKey {
                id,
                binding: SavedKeyBinding::Statement { incarnation },
                destination,
            },
            Use::Bound,
        ) => {
            assert_eq!(id, "apikey:openai");
            assert_eq!(incarnation, "00000000000000000000000000000007");
            destination
        }
        (
            FlowKeyKind::Connection {
                provider,
                connect_ref,
                destination,
            },
            Use::Connect,
        ) => {
            assert_eq!(provider, "anthropic");
            assert_eq!(connect_ref, "new-key");
            destination
        }
        _ => panic!("a different typed use"),
    };
    assert_eq!(destination.host, host);
    assert_eq!(destination.path_prefix, "/v1");
    assert_eq!(destination.methods, ["GET"]);
    assert_eq!(destination.location, location);
}

fn recording(sample: &str) -> Value {
    let book: Value = serde_json::from_str(sample).unwrap();
    book["routes"]["local-desktop"]["get"]["reply"]["result"].clone()
}

fn entries(card: &mut Value) -> &mut Vec<Value> {
    card.pointer_mut(ENTRIES).unwrap().as_array_mut().unwrap()
}

fn decoded(encoded: &Value) -> Value {
    serde_json::from_slice(&URL_SAFE_NO_PAD.decode(encoded.as_str().unwrap()).unwrap()).unwrap()
}

fn canonical(value: &Value) -> Vec<u8> {
    cingulate_grant::canonicalize(&bytes(value)).unwrap()
}

fn edit_statement(entry: &mut Value, edit: impl FnOnce(&mut Value)) {
    let mut statement = decoded(&entry["statement_b64url"]);
    edit(&mut statement);
    entry["statement_b64url"] = URL_SAFE_NO_PAD.encode(canonical(&statement)).into();
}

fn card_for(value: &Value) -> Card {
    card_from_bytes(&bytes(&json!({"result": value}))).unwrap()
}

#[test]
fn fleet_flow_installations_cannot_take_a_plain_or_home_approval() {
    let mut checked = 0;
    for (sample, expected, fingerprint, machine_id) in [
        (CONNECT, &[Use::Connect][..], Some(FINGERPRINT), None),
        (BOUND, &[Use::Bound][..], Some(FINGERPRINT), None),
        (
            MIXED,
            &[Use::Grant, Use::Connect][..],
            Some(FINGERPRINT),
            Some(MACHINE),
        ),
        (DECLARED, &[Use::Grant][..], None, Some(MACHINE)),
    ] {
        let book: Value = serde_json::from_str(sample).unwrap();
        assert!(
            card(&book["routes"]["local-desktop"]["get"]["reply"])
                .unwrap()
                .flow_key_review()
                .is_none(),
            "a previously decoded Value can't prove the original card"
        );
        for route in ["local-desktop", "paired-desktop", "paired-phone"] {
            let calls = &book["routes"][route];
            let card = card_from_bytes(&bytes(&calls["get"]["reply"])).unwrap();
            let (listed, next, skipped) = page(&bytes(&calls["list_pending"]["reply"])).unwrap();
            assert!(next.is_none() && skipped.is_empty());
            assert!(listed.as_slice() == std::slice::from_ref(&card));
            let changes = calls["watch_pending"]["items"].as_array().unwrap();
            assert_eq!(changes.len(), 2);
            assert_eq!(item(&bytes(&changes[0])).unwrap(), Item::Reread);
            let Item::Changed { card: watched, .. } = item(&bytes(&changes[1])).unwrap() else {
                panic!("expected a flow on {route}");
            };
            assert!(card == *watched);
            let review = card.flow_key_review().expect("checked requested uses");
            assert!(review.is_signed());
            assert_eq!(review.card_id, "el_1");
            assert_eq!(review.round, 0);
            assert_eq!(review.expires_at_ms, DEADLINE);
            assert_eq!(review.member_fingerprint.as_deref(), fingerprint);
            assert_eq!(review.machine_id.as_deref(), machine_id);
            assert_eq!(review.flow.flow_id, "daily-fetch");
            assert_eq!(review.flow.install_id, "install-A");
            assert_eq!(review.flow.version, 7);
            assert_eq!(review.flow.code_hash, HASH);
            assert_eq!(review.uses.len(), expected.len());
            for (one, expected) in review.uses.iter().zip(expected) {
                check_use(one, *expected);
            }
            assert_eq!(card.kind, "flow_install");
            assert!(
                card.options
                    .iter()
                    .any(|o| o.id == "approve" && o.effect == "grant")
            );
            assert!(matches!(card.vault, Some(Err(_))));
            assert!(!card.can_grant());
            assert!(AnswerRequest::new(&card, "approve", vec![]).is_err());
            let confirm = Authority::Confirm("00000000000000000000000000000011".into());
            assert!(
                VaultAnswer::new(&card, "approve", &[], None, card.created_at, &confirm).is_err()
            );
            assert!(crate::connect::card_needs(&card).is_empty());
            assert!(!card.is_grant());
            checked += 1;
        }
    }
    assert_eq!(checked, 12);
}

#[test]
fn flow_install_reviews_keep_ordinary_uses_at_their_existing_indices() {
    let mut record = recording(BOUND);
    let mut connection = entries(&mut recording(CONNECT)).remove(0);
    let uses = entries(&mut record);
    for entry in [&mut uses[0], &mut connection] {
        edit_statement(entry, |s| {
            let v = s["v"].as_str().unwrap().replace("/v2", "/v1");
            s["v"] = json!(v);
            s.as_object_mut().unwrap().remove("mode");
        });
    }
    let mut ordinary = uses[0].clone();
    ordinary["request_id"] = json!("ordinary-request");
    edit_statement(&mut ordinary, |s| {
        s["v"] = json!("ck-secret-flow-statement/v3");
        s["request_id"] = json!("ordinary-request");
        let incarnation = s["credential"]["incarnation"].clone();
        s.as_object_mut().unwrap().remove("credential");
        s["secret"] =
            json!({"kind":"agent_api_key", "name":"release-key", "incarnation":incarnation});
        s["use"] = json!({
            "rules":[{"host":"*.example.test", "path_prefix":"/v2"}],
            "location":"header:X-Release-Key", "methods":["GET", "POST"],
        });
    });
    uses.extend([ordinary.clone(), connection]);
    let card = card_for(&record);
    assert!(card.can_grant());
    let review = card.flow_key_review().unwrap();
    assert!(!review.is_signed());
    let [saved, ordinary_use, connection] = review.uses.as_slice() else {
        panic!("expected three uses in order")
    };
    check_use(saved, Use::Bound);
    assert_eq!(ordinary_use.request_id, "ordinary-request");
    assert!(ordinary_use.item().is_none());
    let FlowKeyKind::Ordinary(statement) = &ordinary_use.kind else {
        panic!("expected an ordinary statement")
    };
    assert_eq!(statement.secret.as_ref().unwrap().name, "release-key");
    let ask = crate::live::tests_approval(&card);
    let vault = ask.vault.as_ref().unwrap();
    let expected = &vault.items[1];
    assert_eq!(expected.request_id, "ordinary-request");
    assert_eq!(
        expected.secret,
        Some(("release-key".into(), "API key".into()))
    );
    assert_eq!(
        expected.use_lines,
        [
            "*.example.test/v2",
            "Covers any one name directly under example.test.",
            "Key goes in the X-Release-Key header"
        ]
    );
    check_use(connection, Use::Connect);

    // Without an entry the normal vault view is still the only display.
    *entries(&mut record) = vec![ordinary.clone()];
    let card = card_for(&record);
    assert!(card.can_grant());
    assert!(card.flow_key_review().is_none());
    assert_eq!(
        crate::live::tests_approval(&card)
            .vault
            .unwrap()
            .items
            .as_slice(),
        std::slice::from_ref(expected)
    );

    // An ordinary /v2 statement is also a home statement, not a fleet entry.
    edit_statement(&mut ordinary, |s| {
        s["v"] = json!("ck-secret-flow-statement/v2");
        // A forwarded request comes from a different member than the vault's home.
        s["asking_member_id"] = json!("fed-computer:0000000000000000000000000000000c");
        s["use"] = json!({"host":"api.example.test", "path_prefix":"/v2", "location":"header:X-Release-Key", "methods":["GET"]});
    });
    *entries(&mut record) = vec![ordinary.clone()];
    let card = card_for(&record);
    assert!(card.can_grant() && card.flow_key_review().is_none());
    let mut fleet = recording(CONNECT);
    entries(&mut fleet).push(ordinary);
    assert!(card_for(&fleet).flow_key_review().is_none());
    assert!(!card_for(&fleet).can_grant());
}

// A recorded install's key uses are listed only against the route that holds
// the card. Its statements name the filing computer's Connected Devices
// fingerprint and its grants that computer's daemon machine ID: each is
// checked against an observation of its own kind, never against the other,
// even if a route reports the same text for both.

fn edit_record(entry: &mut Value, edit: impl FnOnce(&mut Value)) {
    let record = &mut entry["grant"]["record_b64url"];
    let mut value = decoded(record);
    edit(&mut value);
    *record = URL_SAFE_NO_PAD.encode(canonical(&value)).into();
}

fn edit_payload(entry: &mut Value, edit: impl FnOnce(&mut Value)) {
    let payload = &mut entry["grant"]["payload_b64url"];
    let mut value = decoded(payload);
    edit(&mut value);
    let canonical = canonical(&value);
    *payload = URL_SAFE_NO_PAD.encode(&canonical).into();
    edit_record(entry, |record| {
        record["payload_digest"] = json!(hex::encode(Sha256::digest(&canonical)))
    });
}

const OTHER: &str = "0000000000000000000000000000000c";

fn check(
    card: &Card,
    fingerprint: Option<&str>,
    machine_id: Option<&str>,
) -> Option<CheckedFlowKeys> {
    CheckedFlowKeys::check(
        card,
        FilingRoute {
            fingerprint,
            machine_id,
        },
    )
}

/// Moves a recorded grant, whole and consistent, to the daemon `machine`.
fn move_grant(entry: &mut Value, machine: &str) {
    edit_payload(entry, |payload| {
        payload["computers"] = json!([machine]);
        payload["rows"][0]["holder"]["machine_id"] = json!(machine);
    });
    edit_record(entry, |record| record["computers"] = json!([machine]));
    let row = &mut entry["grant"]["rows"][0];
    row["holder"]["flow"]["machine_id"] = json!(machine);
    row["row_key"] = json!(row["row_key"].as_str().unwrap().replace(MACHINE, machine));
}

#[test]
fn flow_key_uses_are_listed_only_when_each_identifier_matches_its_own_observation() {
    let card = card_for(&recording(MIXED));
    let review = card.flow_key_review().unwrap();
    assert_ne!(FINGERPRINT, MACHINE);
    assert_eq!(review.member_fingerprint.as_deref(), Some(FINGERPRINT));
    assert_eq!(review.machine_id.as_deref(), Some(MACHINE));
    let checked = check(&card, Some(FINGERPRINT), Some(MACHINE)).expect("both correct");
    assert_eq!(checked.version(), "Version 7 \u{b7} install-A");
    assert_eq!(checked.review().uses.len(), 2);
    assert!(checked.binds(&card));
    let upper = FINGERPRINT.to_uppercase();
    for (case, fingerprint, machine) in [
        ("swapped", Some(MACHINE), Some(FINGERPRINT)),
        ("fingerprint changed alone", Some(OTHER), Some(MACHINE)),
        ("machine ID changed alone", Some(FINGERPRINT), Some(OTHER)),
        ("no fingerprint observed", None, Some(MACHINE)),
        ("no machine ID observed", Some(FINGERPRINT), None),
        ("nothing observed", None, None),
        (
            "the fingerprint for both",
            Some(FINGERPRINT),
            Some(FINGERPRINT),
        ),
        ("the machine ID for both", Some(MACHINE), Some(MACHINE)),
        ("another spelling", Some(upper.as_str()), Some(MACHINE)),
    ] {
        assert!(check(&card, fingerprint, machine).is_none(), "{case}");
    }

    // One self-consistent grant from another computer's daemon, beside a
    // statement from the filing computer.
    let mut record = recording(MIXED);
    move_grant(&mut entries(&mut record)[0], OTHER);
    let card = card_for(&record);
    let review = card.flow_key_review().expect("the moved grant reads");
    assert_eq!(review.machine_id.as_deref(), Some(OTHER));
    assert_eq!(review.member_fingerprint.as_deref(), Some(FINGERPRINT));
    assert!(check(&card, Some(FINGERPRINT), Some(MACHINE)).is_none());
    assert!(check(&card, Some(FINGERPRINT), Some(OTHER)).is_some());
}

#[test]
fn flow_key_uses_need_only_the_identifiers_their_entries_name() {
    // A connection names only a fingerprint, and a machine ID never stands
    // in for it.
    let connect = card_for(&recording(CONNECT));
    assert!(check(&connect, Some(FINGERPRINT), None).is_some());
    assert!(check(&connect, Some(FINGERPRINT), Some(OTHER)).is_some());
    assert!(check(&connect, None, Some(FINGERPRINT)).is_none());
    // A saved key's grant names only a machine ID, and a fingerprint never
    // stands in for it.
    let declared = card_for(&recording(DECLARED));
    assert!(check(&declared, None, Some(MACHINE)).is_some());
    assert!(check(&declared, Some(OTHER), Some(MACHINE)).is_some());
    assert!(check(&declared, Some(MACHINE), None).is_none());
    // A statement filed by another computer.
    let mut record = recording(CONNECT);
    edit_statement(&mut entries(&mut record)[0], |statement| {
        statement["member_id"] = json!(format!("fed-computer:{OTHER}"));
    });
    let card = card_for(&record);
    assert!(check(&card, Some(MACHINE), Some(MACHINE)).is_none());
    assert!(check(&card, Some(OTHER), None).is_some());
    // A grant moved whole to another computer's daemon.
    let mut record = recording(DECLARED);
    move_grant(&mut entries(&mut record)[0], OTHER);
    let card = card_for(&record);
    assert!(check(&card, None, Some(MACHINE)).is_none());
    assert!(check(&card, None, Some(OTHER)).is_some());
}

#[test]
fn a_check_binds_only_the_delivery_it_was_made_for() {
    let record = recording(MIXED);
    let card = card_for(&record);
    let checked = check(&card, Some(FINGERPRINT), Some(MACHINE)).unwrap();
    assert!(checked.binds(&card) && checked.binds(&card.clone()));
    // The same card delivered again reads the same, but is checked again.
    let again = card_for(&record);
    assert!(again == card);
    assert!(!checked.binds(&again));
    let rechecked = check(&again, Some(FINGERPRINT), Some(MACHINE)).unwrap();
    assert!(rechecked != checked && rechecked.binds(&again));
    // A card whose review was retired, or one that never had a review, binds
    // nothing.
    let mut retired = record.clone();
    retired["expiresAtMs"] = json!(DEADLINE - 1);
    let retired = card_for(&retired);
    assert!(retired.flow_key_review().is_none());
    assert!(!checked.binds(&retired));
    assert!(check(&retired, Some(FINGERPRINT), Some(MACHINE)).is_none());
}

/* -------------------- v1.10: the verified Fonso on an automation's card -------------------- */

fn author_of(raw: &str) -> Value {
    let capture: Value = serde_json::from_str(raw).unwrap();
    assert_eq!(capture["provider"], "cingulate");
    assert_eq!(capture["method"], "consent.request");
    capture["params"]["flow_install"]["author"].clone()
}

fn served_flow_card() -> Value {
    let served: Value = serde_json::from_str(fixture!(
        "basal-flow-install-cards-served-v1.2/agent-new-desktop-get.json"
    ))
    .unwrap();
    served["result"].clone()
}

fn with_author(base: &Value, author: Option<Value>) -> Value {
    let mut card = base.clone();
    if let Some(author) = author {
        card["flowInstall"]["author"] = author;
    } else {
        card["flowInstall"]
            .as_object_mut()
            .unwrap()
            .remove("author");
    }
    card
}

fn sheet_for(card: &Card, ask: &crate::model::Ask, name: Option<&str>) -> String {
    use crate::panes::ask_dialog::approval::{grants, sheet};
    sheet::show(
        Some(card),
        ask,
        name,
        sheet::State {
            now: 0,
            clock: Default::default(),
            folds: &sheet::Folds::default(),
            vault: &grants::VaultChoices::of(ask),
            vault_stop: None,
            hide_decline: false,
            armed: None,
            sending: None,
            can_act: true,
            danger_open: false,
            secret_field: true,
            notice: None,
            computer: None,
            connect_here: true,
            settings_here: false,
            picks: None,
            flow_keys: None,
            headline_lines: &|_| 1,
        },
    )
    .asker
}

/// A model whose `asks` hold no approval cards yet, so `for_chat` and the
/// Fonso groups answer for the cards the test puts in it alone.
fn model_without_approvals() -> crate::model::Model {
    let mut model = crate::model::Model::sample(0);
    model
        .asks
        .retain(|ask| ask.kind != crate::model::AskKind::Approval);
    model
}

#[test]
fn basal_v1_10_records_the_three_author_shapes() {
    let agent = author_of(fixture!("basal-flow-install-cards-v1.10/agent.json"));
    assert_eq!(agent["scope"].as_str(), Some("scope-of-ag_vector_sample"));
    assert_eq!(agent["agent_id"].as_str(), Some("ag_vector_sample"));

    assert_eq!(
        author_of(fixture!("basal-flow-install-cards-v1.10/operator.json")),
        json!({"operator": true})
    );
    assert_eq!(
        author_of(fixture!("basal-flow-install-cards-v1.10/local.json")),
        json!({"local": true})
    );
}

#[test]
fn install_card_keeps_the_named_recipients_and_the_filed_choices() {
    for text in [
        fixture!("basal-flow-install-cards-v1.14/works-for-agent.json"),
        fixture!("basal-flow-install-cards-v1.14/works-for-workspace.json"),
        fixture!("basal-flow-install-cards-v1.14/works-for-everyone.json"),
        fixture!("basal-flow-install-cards-v1.14/operator-recipient.json"),
        fixture!("basal-flow-install-cards-v1.14/moved.json"),
    ] {
        let request: Value = serde_json::from_str(text).unwrap();
        let params = &request["params"];
        let mut raw = served_flow_card();
        raw["flowInstall"] = params["flow_install"].clone();
        raw["facts"] = params["facts"].clone();
        raw["options"] = params["options"].clone();
        let card = crate::wire::consent::card(&raw).unwrap();
        let ask = crate::live::tests_approval(&card);
        for fact in params["facts"].as_array().unwrap() {
            let pair = (
                fact["label"].as_str().unwrap().to_owned(),
                fact["value"].as_str().unwrap().to_owned(),
            );
            assert!(ask.facts.contains(&pair), "missing {pair:?}");
        }
        assert_eq!(
            card.options.len(),
            params["options"].as_array().unwrap().len()
        );
        assert!(!card.options.is_empty());
    }
}

/// Automations files its reasons as warnings now, where older versions had
/// facts. Each has to reach the card, and no answer may be missing.
#[test]
fn every_served_automation_card_keeps_its_warnings_facts_and_answers() {
    let file: Value = serde_json::from_str(fixture!("automation-cards-v1/cards.json")).unwrap();
    let mut warned = 0;
    for (name, case) in file["cases"].as_object().unwrap() {
        let reply = &case["desktop"];
        let raw = reply.get("result").unwrap_or(reply);
        let raw = raw.get("entry").or_else(|| raw.get("event")).unwrap_or(raw);
        let card = crate::wire::consent::card(raw).unwrap_or_else(|why| panic!("{name}: {why}"));
        let sent = |member: &str| raw[member].as_array().cloned().unwrap_or_default();
        let warnings = sent("warnings");
        assert_eq!(json!(card.warnings), json!(warnings), "{name}");
        warned += warnings.len();
        for fact in sent("facts") {
            let pair = (
                fact["label"].as_str().unwrap().to_owned(),
                fact["value"].as_str().unwrap().to_owned(),
            );
            assert!(card.facts.contains(&pair), "{name}: missing {pair:?}");
        }
        assert_eq!(card.options.len(), sent("options").len(), "{name}");
        assert!(!card.options.is_empty(), "{name}");
    }
    assert_eq!(warned, 3);
}

#[test]
fn moved_flow_card_names_its_author_and_keeps_its_fact_and_answers() {
    let moved: Value =
        serde_json::from_str(fixture!("basal-flow-install-cards-v1.13/moved.json")).unwrap();
    let params = &moved["params"];
    assert!(params["flow_install"]["author"].get("scope").is_none());
    let mut raw = served_flow_card();
    raw["flowInstall"] = params["flow_install"].clone();
    raw["facts"] = params["facts"].clone();
    raw["options"] = params["options"].clone();
    let card = crate::wire::consent::card(&raw).unwrap();
    assert_eq!(card.author_agent.as_deref(), Some("ag_vector_sample"));
    let ask = crate::live::tests_approval(&card);
    assert_eq!(ask.agent, "ag_vector_sample");
    assert_eq!(sheet_for(&card, &ask, Some("Maple")), "Maple asks");
    assert!(card.facts.contains(&(
        "Came with a move".into(),
        "This automation ran on another computer. Approving it lets it run here too.".into(),
    )));
    assert!(ask.facts.contains(&(
        "Came with a move".into(),
        "This automation ran on another computer. Approving it lets it run here too.".into(),
    )));
    let folds = crate::panes::ask_dialog::approval::sheet::Folds::default();
    let vault = crate::panes::ask_dialog::approval::grants::VaultChoices::of(&ask);
    let sheet = crate::panes::ask_dialog::approval::sheet::show(
        Some(&card),
        &ask,
        Some("Maple"),
        crate::panes::ask_dialog::approval::sheet::State {
            now: 0,
            clock: Default::default(),
            folds: &folds,
            vault: &vault,
            vault_stop: None,
            hide_decline: false,
            armed: None,
            sending: None,
            can_act: true,
            danger_open: false,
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
    assert!(sheet.details.unwrap().in_sight.iter().any(|(label, value)|
        label == "Came with a move" && value == "This automation ran on another computer. Approving it lets it run here too."
    ));
    let agent: Value =
        serde_json::from_str(fixture!("basal-flow-install-cards-v1.10/agent.json")).unwrap();
    assert_eq!(params["options"], agent["params"]["options"]);
    assert_eq!(
        card.options
            .iter()
            .map(|o| (o.id.as_str(), o.label.as_str(), o.effect.as_str()))
            .collect::<Vec<_>>(),
        [
            ("approve", "Approve", "grant"),
            ("decline", "Decline", "decline")
        ]
    );
}

#[test]
fn a_verified_fonso_author_places_the_flow_card_like_that_fonsos_permission_card() {
    use crate::panes::approvals_panel::{self, Approval, Mark};

    let base = served_flow_card();
    let author = author_of(fixture!("basal-flow-install-cards-v1.10/agent.json"));
    // The pinned agent.json's own agent_id, unedited, with a Fonso of that id
    // in the fleet.
    let fonso_id = "ag_vector_sample".to_owned();
    let make_model = || {
        let mut model = model_without_approvals();
        let mut member = model.agents[0].clone();
        member.id = fonso_id.clone();
        member.name = "Maple".into();
        member.pending = None;
        model.asks.retain(|ask| ask.agent != fonso_id);
        model.agents.insert(0, member);
        model
    };
    let model = make_model();

    let raw = with_author(&base, Some(author));
    let mut card = crate::wire::consent::card(&raw).unwrap();
    card.expires_at = Some(model.now + 600_000);
    assert_eq!(card.author_agent.as_deref(), Some(fonso_id.as_str()));
    assert_eq!(card.agent, None, "subject is untouched");

    let ask = crate::live::tests_approval(&card);
    assert_eq!(ask.agent, fonso_id);

    // Compare with a permission card of the very same Fonso.
    let perm_raw = json!({
        "elicitationId": "perm-of-maple",
        "kind": "consent",
        "title": "Allow access?",
        "prompt": "Allow access?",
        "requesterName": "Browser and Computer Use",
        "subject": {"agentId": fonso_id, "label": "Maple"},
        "state": "pending",
        "createdAtMs": model.now - 1_000,
        "expiresAtMs": model.now + 600_000,
        "options": [{"id": "allow", "label": "Allow", "effect": "grant"}, {"id": "deny", "label": "Deny", "effect": "decline"}],
    });
    let perm_card = crate::wire::consent::card(&perm_raw).unwrap();
    let perm_ask = crate::live::tests_approval(&perm_card);

    let mut with_flow = make_model();
    with_flow.asks.push(ask.clone());
    let mut with_perm = make_model();
    with_perm.asks.push(perm_ask.clone());

    // Listed, filtered and counted by Fonso like the permission card.
    assert_eq!(
        with_flow
            .open_asks(Some(&fonso_id))
            .iter()
            .map(|q| &q.id)
            .collect::<Vec<_>>(),
        vec![&card.id]
    );
    assert_eq!(with_flow.needs(&fonso_id), 1);
    assert_eq!(with_flow.need_counts()[fonso_id.as_str()], 1);
    assert_eq!(with_flow.needs_total(), with_perm.needs_total());
    let groups = with_flow.needs_by_alfonso(crate::model::NeedsOrder::OldestFirst);
    let own = groups
        .iter()
        .find(|(agent, _)| agent.is_some_and(|a| a.id == fonso_id))
        .expect("the Fonso has a group");
    assert_eq!(
        own.1.iter().map(|q| q.id.as_str()).collect::<Vec<_>>(),
        [card.id.as_str()]
    );
    assert!(
        !groups
            .iter()
            .filter(|(agent, _)| agent.is_none())
            .flat_map(|(_, asks)| asks.iter())
            .any(|q| q.id == card.id)
    );

    // The chat header finds it like a permission card, and its review is current.
    let flow_header = approvals_panel::for_chat(&with_flow, &fonso_id).expect("chat shows card");
    let perm_header =
        approvals_panel::for_chat(&with_perm, &fonso_id).expect("chat shows permission");
    assert_eq!(flow_header.review.agent, fonso_id);
    assert_ne!(flow_header.review.id, perm_header.review.id);
    let mut approvals = crate::wire::consent::Approvals::default();
    approvals.apply(crate::wire::consent::Update::All(vec![card.clone()]));
    assert!(flow_header.review.is_current(&approvals, with_flow.now));

    // Where it says who asks, the list row shows the Fonso's name and creature
    // mark, and the dialog and notification use the Fonso's name.
    let row = approvals_panel::row(
        &with_flow,
        &approvals,
        Approval::Card(&ask),
        crate::clock::Zone::Utc,
        None,
        &|_| 1,
        &|_| false,
    );
    assert!(matches!(&row.mark, Mark::Alfonso(agent) if agent.id == fonso_id));
    assert_eq!(row.who, "Maple");
    let perm_row = approvals_panel::row(
        &with_perm,
        &approvals,
        Approval::Card(&perm_ask),
        crate::clock::Zone::Utc,
        None,
        &|_| 1,
        &|_| false,
    );
    assert!(matches!(&perm_row.mark, Mark::Alfonso(agent) if agent.id == fonso_id));
    assert_eq!(row.who, perm_row.who);
    assert_eq!(sheet_for(&card, &ask, Some("Maple")), "Maple asks");

    let (title, body) = crate::notify::ask_words(
        &ask,
        &crate::notify::Why::Asked,
        &with_flow,
        Some(&card),
        None,
    );
    assert_eq!(title, "Maple asks for approval");
    assert!(!title.contains(&fonso_id) && !body.contains(&fonso_id));
    assert!(!row.spoken_label().contains(&fonso_id));
    assert!(!row.spoken_label().contains("reserved:basal"));
}

#[test]
fn flow_author_fallbacks_leave_the_card_exactly_as_without_the_member() {
    use crate::panes::approvals_panel::{self, Approval, Mark};
    use crate::panes::ask_dialog::approval;

    let base = served_flow_card();
    let baseline_raw = with_author(&base, None);
    let baseline_card = crate::wire::consent::card(&baseline_raw).unwrap();

    let unknown_id = "agent_not_in_this_fleet_4242";
    for (label, author, expected_decoded) in [
        ("no author member", None, None),
        (
            "operator author",
            Some(author_of(fixture!(
                "basal-flow-install-cards-v1.10/operator.json"
            ))),
            None,
        ),
        (
            "local author",
            Some(author_of(fixture!(
                "basal-flow-install-cards-v1.10/local.json"
            ))),
            None,
        ),
        (
            "scope but no id",
            Some(json!({"scope": "scope-of-ag_vector_sample"})),
            None,
        ),
        (
            "id not in fleet",
            Some(json!({"scope": "scope-of-x", "agent_id": unknown_id})),
            Some(unknown_id),
        ),
        (
            "empty id",
            Some(json!({"scope": "scope-of-x", "agent_id": ""})),
            None,
        ),
        (
            "blank id",
            Some(json!({"scope": "scope-of-x", "agent_id": "  "})),
            None,
        ),
        ("non-string id", Some(json!({"agent_id": 42})), None),
        ("null author", Some(Value::Null), None),
        ("array author", Some(json!([unknown_id])), None),
    ] {
        let raw = with_author(&base, author);
        let card = crate::wire::consent::card(&raw).unwrap();
        assert_eq!(
            card.author_agent.as_deref(),
            expected_decoded,
            "{label}: decoded author_agent"
        );

        let mut model = model_without_approvals();
        let mut base_model = model_without_approvals();
        let ask = crate::live::tests_approval(&card);
        let base_ask = crate::live::tests_approval(&baseline_card);
        assert!(
            model.agent(&ask.agent).is_none(),
            "{label}: ask.agent names no Fonso in the model"
        );

        model.asks.push(ask.clone());
        base_model.asks.push(base_ask.clone());
        assert_eq!(model.needs_total(), base_model.needs_total());
        assert_eq!(model.need_counts(), base_model.need_counts());
        let groups = model.needs_by_alfonso(crate::model::NeedsOrder::OldestFirst);
        let group_of_card = groups
            .iter()
            .find(|(_, asks)| asks.iter().any(|q| q.id == card.id))
            .expect("card listed in needs groups");
        assert!(group_of_card.0.is_none(), "{label}: in the no-Fonso group");
        for agent in &model.agents {
            assert_eq!(
                model.needs(&agent.id),
                base_model.needs(&agent.id),
                "{label}"
            );
            assert!(
                !model
                    .open_asks(Some(&agent.id))
                    .iter()
                    .any(|q| q.id == card.id),
                "{label}: not listed under any Fonso"
            );
            assert!(
                approvals_panel::for_chat(&model, &agent.id).is_none(),
                "{label}"
            );
        }

        let mut approvals = crate::wire::consent::Approvals::default();
        approvals.apply(crate::wire::consent::Update::All(vec![card.clone()]));
        let row = approvals_panel::row(
            &model,
            &approvals,
            Approval::Card(&ask),
            crate::clock::Zone::Utc,
            None,
            &|_| 1,
            &|_| false,
        );
        assert!(
            matches!(&row.mark, Mark::Flow),
            "{label}: flow mark, not a Fonso"
        );
        assert_eq!(row.who, "Automations", "{label}");
        assert!(!row.who.contains("reserved:basal"));
        assert_eq!(
            approval::who_asks(Some(&card), None, None),
            approval::who_asks(Some(&baseline_card), None, None),
        );
        let asker = sheet_for(&card, &ask, None);
        assert_eq!(asker, "Automations asks", "{label}");
        assert!(!asker.contains("reserved:basal"));
        if let Some(id) = raw["flowInstall"]["author"]["agent_id"]
            .as_str()
            .filter(|id| !id.trim().is_empty())
        {
            for text in [
                row.who.as_ref(),
                row.byline().as_str(),
                row.spoken_label().as_str(),
                row.question.as_ref(),
                asker.as_str(),
            ] {
                assert!(!text.contains(id), "{label}: id never shown in {text}");
            }
        }
    }
}
