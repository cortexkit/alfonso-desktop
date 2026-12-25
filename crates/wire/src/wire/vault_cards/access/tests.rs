use super::*;
use crate::clock::Zone;
use crate::vault_access_view as view;
use crate::wire::{
    consent,
    health::ModuleNames,
    vault_answer::{Step, Stopped, VaultAnswer},
    vault_approval::{Authority, CONFIRMING, naming},
};
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use subc_client_rs::CallError;

const FOUR: &str = include_str!(
    "../../../../../../fixtures/vault-access-cards-served-v1/enroll-four-grants-get-reply.json"
);
const ZERO: &str = include_str!(
    "../../../../../../fixtures/vault-access-cards-served-v1/enroll-zero-grants-get-reply.json"
);
const LIST: &str =
    include_str!("../../../../../../fixtures/vault-access-cards-served-v1/desktop-list-reply.json");
const ALLOW: &str = include_str!(
    "../../../../../../fixtures/vault-access-cards-served-v1/answer-phone-allow-request.json"
);
const ALLOWED: &str = include_str!(
    "../../../../../../fixtures/vault-access-cards-served-v1/answer-phone-allow-reply.json"
);
const DECLINE: &str = include_str!(
    "../../../../../../fixtures/vault-access-cards-served-v1/answer-desktop-decline-request.json"
);
const VECTORS: &str =
    include_str!("../../../../../../fixtures/vault-access-approval-vectors-v1.1/cases.json");
const DECODER: &str =
    include_str!("../../../../../../fixtures/vault-access-approval-vectors-v1.1/decoder-only.json");
const WATCH: &str = include_str!(
    "../../../../../../fixtures/vault-access-cards-served-v1/enroll-four-grants-watch-created.json"
);
const NOW: i64 = 4_000_000_000_000;

/// What a vault that asks the person here to confirm says.
fn confirm() -> Authority {
    Authority::Confirm(CONFIRMING.into())
}

fn json_value(s: &str) -> Value {
    serde_json::from_str(s).unwrap()
}

fn recorded<'a>(vectors: &'a Value, name: &str) -> &'a Value {
    vectors["cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["name"] == name)
        .unwrap_or_else(|| panic!("missing {name}"))
}

fn decoded(raw: &Value) -> consent::Card {
    let card = consent::card(raw).unwrap();
    assert!(
        matches!(card.vault, Some(Ok(VaultCard::Access(_)))),
        "{:?}",
        card.vault
    );
    card
}

fn rewrite(record: &mut Value, change: impl FnOnce(&mut Value)) {
    let encoded = &mut record["vaultAccess"]["statement_b64url"];
    let mut statement = statement_json(encoded.as_str().unwrap()).unwrap();
    change(&mut statement);
    *encoded = URL_SAFE_NO_PAD
        .encode(serde_json::to_vec(&super::super::canonical(&statement)).unwrap())
        .into();
}

#[test]
fn vault_access_served_cards_supply_all_words() {
    let list = json_value(LIST);
    let page = consent::page(LIST.as_bytes()).unwrap();
    assert_eq!(page.0.len(), 5);
    let mut rows = list["result"]["records"]
        .as_array()
        .unwrap()
        .iter()
        .map(decoded)
        .collect::<Vec<_>>();
    rows.push(decoded(&json_value(FOUR)));
    rows.push(decoded(&json_value(ZERO)["result"]));
    rows.push(decoded(&json_value(WATCH)["card"]));
    let catalog = json_value(
        r#"{"op":"catalog.list","generation":1,"modules":[{"module_id":"sample-module","display_name":"Context and Memory Manager","roles":[],"control_ops":[]}]}"#,
    );
    let modules = ModuleNames::from_catalog(&serde_json::from_value(catalog).unwrap());
    for card in rows {
        assert_eq!(card.requester, "Credential Vault");
        let access = view::access(card.vault.as_ref()).unwrap();
        let shown = view::view(
            Some(access),
            NOW,
            Default::default(),
            Zone::Utc,
            |_| Some("home-mac".into()),
            &modules,
        );
        assert_eq!(
            shown.computer.as_deref(),
            access.computer.as_ref().map(|_| "On home-mac")
        );
        assert_eq!(shown.expiry.as_deref(), Some("Open until 08:06"));
        let deadline = view::view(
            Some(access),
            NOW - 86_400_000,
            Default::default(),
            Zone::Utc,
            |_| None,
            &modules,
        );
        assert_eq!(deadline.expiry.as_deref(), Some("Open until 2 Oct, 08:06"));
        assert_eq!(
            deadline.computer.as_deref(),
            access
                .computer
                .as_ref()
                .map(|_| "On a computer this app doesn’t know")
        );
        let expired = view::view(
            Some(access),
            access.expires_at_ms,
            Default::default(),
            Zone::Utc,
            |_| None,
            &modules,
        );
        assert!(expired.expired && expired.expiry.is_none());
        match &access.kind {
            AccessKind::Enroll {
                display_name: Some(_),
                ..
            } => {
                assert_eq!(
                    shown.title.to_string(),
                    "Add the plugin “Four Grants Plugin”?"
                );
                assert_eq!(
                    shown
                        .names
                        .iter()
                        .map(ToString::to_string)
                        .collect::<Vec<_>>(),
                    [
                        "Its name on this computer: sample-four-grants",
                        "It asked for the name sample-four.",
                    ]
                );
                assert_eq!(
                    shown
                        .grants
                        .unwrap()
                        .iter()
                        .map(ToString::to_string)
                        .collect::<Vec<_>>(),
                    [
                        "Read apikey:openai",
                        "See that apikey:anthropic exists, without reading it",
                        "Read every secret in llm-provider",
                        "See the secrets in web-search, without reading them",
                    ]
                );
                assert_eq!(
                    view::approval_done(&access.kind),
                    "Approved. The plugin can sign in now."
                );
            }
            AccessKind::Enroll { .. } => {
                assert_eq!(shown.title.to_string(), "Add the plugin sample-zero?");
                assert_eq!(shown.title.code.as_deref(), Some("sample-zero"));
                assert_eq!(shown.names.len(), 1);
                assert!(shown.grants.unwrap().is_empty());
            }
            AccessKind::Grant(AccessPrincipal::Module(id)) if id == "sample-module" => {
                assert_eq!(
                    shown.title.to_string(),
                    "Give Context and Memory Manager more access?"
                );
                assert_eq!(
                    view::approval_done(&access.kind),
                    "Approved. It can use this access now."
                );
            }
            AccessKind::Grant(_) => {
                assert_eq!(
                    shown.title.to_string(),
                    "Give the module módulo.ñ/β:1 (test) more access?"
                );
                assert_eq!(shown.title.code.as_deref(), Some("módulo.ñ/β:1 (test)"));
            }
        }
    }
}

#[test]
fn vault_selector_escapes_invisible_scalars_without_changing_the_request() {
    let mut raw = json_value(FOUR)["result"].clone();
    let selector = "apikey:before\u{202e}after\t\u{2060}\u{2028}\u{2029}\u{e0100}";
    rewrite(&mut raw, |statement| {
        statement["grants"][0]["selector"] = json!(selector)
    });
    let card = decoded(&raw);
    let access = view::access(card.vault.as_ref()).unwrap();
    let shown = view::view(
        Some(access),
        NOW,
        Default::default(),
        Zone::Utc,
        |_| None,
        &ModuleNames::default(),
    );
    assert_eq!(access.grants[0].selector, selector);
    assert_eq!(
        shown.grants.unwrap()[0].visible_code(false),
        Some("apikey:before⟨U+202E⟩after⟨U+0009⟩⟨U+2060⟩⟨U+2028⟩⟨U+2029⟩⟨U+E0100⟩"),
        "selector must visibly escape nonprinting characters"
    );
}

#[test]
fn vault_selector_shows_120_characters_then_the_full_name_on_request() {
    let mut raw = json_value(FOUR)["result"].clone();
    let start = "é".repeat(119);
    rewrite(&mut raw, |statement| {
        statement["grants"][0]["selector"] = json!(format!("{start}\u{202e}hidden"));
        statement["grants"][1]["selector"] = json!(format!("{start}x"));
    });
    let card = decoded(&raw);
    let shown = view::view(
        view::access(card.vault.as_ref()),
        NOW,
        Default::default(),
        Zone::Utc,
        |_| None,
        &ModuleNames::default(),
    );
    let grants = shown.grants.unwrap();
    assert_eq!(
        grants[0].visible_code(false),
        Some(format!("{start}⟨U+202E⟩").as_str()),
        "the preview must stop after the 120th scalar, with its escape intact"
    );
    assert!(grants[0].can_expand());
    assert_eq!(
        grants[0].visible_code(true),
        Some(format!("{start}⟨U+202E⟩hidden").as_str())
    );
    assert!(
        !grants[1].can_expand(),
        "a name of exactly 120 scalars fits"
    );
}

#[test]
fn vault_display_name_rejects_word_joiners_and_default_ignorables() {
    for ch in ['\u{2060}', '\u{fe0f}'] {
        let mut raw = json_value(FOUR)["result"].clone();
        rewrite(&mut raw, |statement| {
            statement["display_name"] = json!(format!("A{ch}B"))
        });
        let card = consent::card(&raw).unwrap();
        assert_eq!(
            card.vault,
            Some(Err(view::UNREADABLE.into())),
            "unsafe display name with U+{:04X} must be unreadable",
            u32::from(ch)
        );
    }
}

#[test]
fn vault_module_id_with_leading_combining_mark_has_no_friendly_name() {
    let catalog = json_value(
        r#"{"op":"catalog.list","generation":1,"modules":[{"module_id":"sample-module","display_name":"Context and Memory Manager","roles":[],"control_ops":[]}]}"#,
    );
    let modules = ModuleNames::from_catalog(&serde_json::from_value(catalog).unwrap());
    let mut raw = json_value(include_str!(
        "../../../../../../fixtures/vault-access-cards-served-v1/grant-with-computer-get-reply.json"
    ))["result"]
        .clone();
    rewrite(&mut raw, |statement| {
        statement["principal"] = json!("reserved:\u{0301}sample-module")
    });
    let card = decoded(&raw);
    let title = view::title(view::access(card.vault.as_ref()), &modules);
    assert_eq!(
        title.to_string(),
        "Give the module ⟨U+0301⟩sample-module more access?"
    );
}

#[test]
fn vault_access_rejects_an_unknown_selector_kind() {
    let mut raw = json_value(FOUR)["result"].clone();
    raw["vaultAccess"]["statement_b64url"] = json_value(DECODER)["statement_b64url"].clone();
    let card = consent::card(&raw).unwrap();
    assert_eq!(
        card.vault,
        Some(Err(view::UNREADABLE.into())),
        "prefix must make the whole card unreadable"
    );
    assert!(VaultAnswer::new(&card, "allow", &[], None, NOW, &confirm()).is_err());
    assert!(consent::AnswerRequest::new(&card, "decline", vec![]).is_ok());
}

#[test]
fn vault_access_rejects_a_fifth_grant() {
    let mut raw = json_value(FOUR)["result"].clone();
    rewrite(&mut raw, |statement| {
        statement["grants"].as_array_mut().unwrap().push(json!({
            "selector_kind": "category", "selector": "an-extra-grant", "operation": "read"
        }))
    });
    assert!(
        !consent::card(&raw).unwrap().can_grant(),
        "five grants must make the whole card unreadable"
    );
}

#[test]
fn vault_access_rejects_other_grammar_and_mismatched_expiry() {
    let raw = json_value(FOUR)["result"].clone();
    for (path, value) in [
        ("/final_name", json!("sample-other")),
        ("/proposed_name", json!("Invalid")),
        ("/display_name", json!("Valid\u{202e}Swapped")),
        ("/computer", Value::Null),
        ("/expires_at_ms", json!(NOW)),
        ("/op_sha256", json!("BAD")),
        ("/grants/0/operation", json!("sign")),
        ("/grants/0/selector", json!("kem:vault-transfer:1")),
        ("/grants/2/selector", json!("llm_provider")),
    ] {
        let mut bad = raw.clone();
        rewrite(&mut bad, |statement| {
            *statement.pointer_mut(path).unwrap() = value
        });
        assert!(
            consent::card(&bad).unwrap().vault.unwrap().is_err(),
            "{path} was accepted"
        );
    }
    let mut bad = raw.clone();
    rewrite(&mut bad, |statement| statement["new_scope"] = json!("all"));
    assert!(!consent::card(&bad).unwrap().can_grant());
    let mut bad = raw;
    bad["expiresAtMs"] = json!(NOW);
    assert!(!consent::card(&bad).unwrap().can_grant());
}

type VaultResult = Result<consent::Answered, Stopped>;
type VaultCalls = Vec<(Op, Vec<u8>)>;

fn run(
    answer: &mut VaultAnswer,
    replies: Vec<Result<Vec<u8>, CallError>>,
) -> (VaultResult, VaultCalls) {
    let replies = std::cell::RefCell::new(replies.into_iter());
    let calls = std::cell::RefCell::new(Vec::new());
    let runtime = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let outcome = runtime.block_on(answer.send_wire(|op, bytes| {
        calls.borrow_mut().push((op, bytes));
        std::future::ready(replies.borrow_mut().next().expect("an unexpected write"))
    }));
    (outcome, calls.into_inner())
}

#[test]
fn vault_access_vault_then_answer_bytes_and_exact_replays() {
    let vectors = json_value(VECTORS);
    let first = recorded(&vectors, "approve_development_route");
    let replay = recorded(
        &vectors,
        "approve_development_identical_resend_after_window",
    );
    let id = &first["body"]["result"]["request_id"];
    let pending = vectors["cases"]
        .as_array()
        .unwrap()
        .iter()
        .map(|case| &case["body"]["result"]["approval_required"])
        .find(|pending| &pending["request_id"] == id)
        .unwrap();
    let mut raw = json_value(LIST)["result"]["records"][0].clone();
    raw["vaultAccess"]["statement_b64url"] = pending["statement_b64url"].clone();
    let card = decoded(&raw);
    assert!(consent::AnswerRequest::new(&card, "allow", vec![]).is_err());
    let mut answer = VaultAnswer::new(&card, "allow", &[], None, NOW, &confirm()).unwrap();
    // The recording names the zeros of an earlier vault that asked nobody to
    // confirm; every other byte is this app's.
    let ours = answer.vault_request().params.clone();
    let named = json!({"envelope_b64url": naming(
        ours["envelope_b64url"].as_str().unwrap(),
        "00000000000000000000000000000000",
    )});
    assert_eq!(named, first["params"]);
    assert_eq!(first["params"], replay["params"]);
    assert_eq!(answer.answer_body(), ALLOW.trim().as_bytes());
    let vault_bytes = format!(r#"{{"method":"access.approve","params":{ours}}}"#).into_bytes();
    let loss = || CallError::OutcomeUnknown("test lost reply".into());
    let (outcome, calls) = run(&mut answer, vec![Err(loss())]);
    assert_eq!(outcome, Err(Stopped::Unconfirmed));
    assert_eq!(calls, [(Op::VaultAccessApprove, vault_bytes.clone())]);
    assert_eq!(answer.step(), Step::Vault);
    let (outcome, calls) = run(
        &mut answer,
        vec![
            Ok(serde_json::to_vec(&replay["body"]).unwrap()),
            Err(loss()),
        ],
    );
    assert!(matches!(outcome, Err(Stopped::Unanswered(_))));
    assert_eq!(
        calls,
        [
            (Op::VaultAccessApprove, vault_bytes),
            (Op::ConsentAnswer, ALLOW.trim().as_bytes().to_vec())
        ]
    );
    let (outcome, calls) = run(&mut answer, vec![Ok(ALLOWED.as_bytes().to_vec())]);
    assert_eq!(outcome, Ok(consent::Answered::Taken));
    assert_eq!(
        calls,
        [(Op::ConsentAnswer, ALLOW.trim().as_bytes().to_vec())]
    );
}

#[test]
fn vault_access_decline_matches_the_desktop_sample() {
    let list = json_value(LIST);
    let decline = json_value(DECLINE);
    let card = list["result"]["records"]
        .as_array()
        .unwrap()
        .iter()
        .find(|card| card["elicitationId"] == decline["params"]["elicitationId"])
        .unwrap();
    let request = consent::AnswerRequest::new(&decoded(card), "decline", vec![]).unwrap();
    assert_eq!(request.body(), DECLINE.trim().as_bytes());
}

#[test]
fn vault_access_expiry_blocks_constructing_a_fresh_approval() {
    let card = decoded(&json_value(FOUR));
    let answer = VaultAnswer::new(
        &card,
        "allow",
        &[],
        None,
        card.expires_at.unwrap(),
        &confirm(),
    );
    assert!(
        matches!(answer, Err(words) if words == view::EXPIRED),
        "no envelope may be made at the deadline"
    );
}

#[test]
fn vault_access_refusals_use_only_the_code_and_never_answer_allow() {
    let vectors = json_value(VECTORS);
    let card = decoded(&json_value(FOUR));
    for (name, expected) in [
        ("approve_expired", view::EXPIRED),
        (
            "approve_already_decided",
            "This request was already answered.",
        ),
        (
            "approve_failed_statement_changed",
            "Something changed on the computer since this card was made. Start it again where you began it.",
        ),
        (
            "approve_failed_principal_not_enrolled",
            "Something changed on the computer since this card was made. Start it again where you began it.",
        ),
        (
            "approve_failed_at_apply",
            "Something changed on the computer since this card was made. Start it again where you began it.",
        ),
        (
            "approve_failed_name_in_use",
            "Another plugin already has the name sample-four-grants. Start it again with another name.",
        ),
        (
            "approve_failed_name_has_grants",
            "Another plugin already has the name sample-four-grants. Start it again with another name.",
        ),
        ("approve_development_phone_fingerprint", view::NOT_ACCEPTED),
    ] {
        let mut answer = VaultAnswer::new(&card, "allow", &[], None, NOW, &confirm()).unwrap();
        let mut body = recorded(&vectors, name)["body"].clone();
        body["result"]["error"]["message"] = json!("never show this vault text");
        let (outcome, calls) = run(&mut answer, vec![Ok(serde_json::to_vec(&body).unwrap())]);
        assert_eq!(outcome.unwrap_err().message(), expected, "{name}");
        assert_eq!(calls.len(), 1, "{name}: only the vault received a request");
    }
}

#[test]
fn vault_access_an_already_present_grant_is_success_but_not_for_another_request() {
    let vectors = json_value(VECTORS);
    let body = &recorded(&vectors, "approve_grant_already_granted_at_apply")["body"];
    let pending = &recorded(&vectors, "request_grant_created_before_approval")["body"]["result"]["approval_required"];
    let mut raw = json_value(LIST)["result"]["records"][0].clone();
    raw["vaultAccess"]["statement_b64url"] = pending["statement_b64url"].clone();
    let ok = VaultAnswer::new(&decoded(&raw), "allow", &[], None, NOW, &confirm()).unwrap();
    let bare = serde_json::to_vec(&body["result"]).unwrap();
    assert_eq!(ok.vault_request().reply(&bare), Ok(ApprovalReply::Access));
    let mut other = VaultAnswer::new(
        &decoded(&json_value(LIST)["result"]["records"][0]),
        "allow",
        &[],
        None,
        NOW,
        &confirm(),
    )
    .unwrap();
    let (outcome, calls) = run(&mut other, vec![Ok(bare), Ok(ALLOWED.as_bytes().to_vec())]);
    assert_eq!(
        outcome,
        Err(Stopped::Unconfirmed),
        "a different request id cannot confirm this approval"
    );
    assert_eq!(calls.len(), 1);
}

#[test]
fn vault_access_enrollment_accepts_the_recorded_names_and_enrollment_ids() {
    let vectors = json_value(VECTORS);
    for (name, raw) in [
        ("approve_enroll_four_grants", FOUR),
        ("approve_enroll_zero_grants", ZERO),
    ] {
        let answer = VaultAnswer::new(
            &decoded(&json_value(raw)),
            "allow",
            &[],
            None,
            NOW,
            &confirm(),
        )
        .unwrap();
        let body = &recorded(&vectors, name)["body"];
        assert_eq!(
            answer
                .vault_request()
                .reply(&serde_json::to_vec(body).unwrap()),
            Ok(ApprovalReply::Access),
            "{name}"
        );
    }
}
