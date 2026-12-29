//! The request against the vault's own recordings, and what stays kept of it.

use std::collections::BTreeSet;

use subc_client_rs::CallError;
use subc_protocol::{ErrorBody, RouteTarget};

use super::*;

const CASES: &str = fixture!("vault-access-approval-vectors-v1.1/cases.json");

fn case(name: &str) -> Value {
    let cases: Value = serde_json::from_str(CASES).unwrap();
    cases["cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|case| case["name"] == name)
        .unwrap_or_else(|| panic!("no recording {name}"))
        .clone()
}

fn gateway() -> Permission {
    Permission::offered("striatum", "llm-gateway").unwrap()
}

fn answered(name: &str) -> Answer {
    let case = case(name);
    assert_eq!(case["method"], Op::VaultAccessRequest.name(), "{name}");
    Answer::of(Ok(serde_json::to_vec(&case["body"]).unwrap()))
}

/// The list in the code is the whole of what the app may ask for: these
/// three groups for routing, only to see them, and nothing for anybody else.
#[test]
fn only_the_listed_permissions_can_be_asked_for() {
    let all: BTreeSet<String> = every().map(|one| one.change().to_string()).collect();
    assert_eq!(all.len(), 3);
    for group in ["llm-provider", "llm-gateway", "media-provider"] {
        let permission = Permission::offered("striatum", group).unwrap();
        assert_eq!(permission.group(), group);
        assert_eq!(permission.change()["operation"], "list");
        assert!(Permission::offered("broca", group).is_none());
        assert!(Permission::offered("thalamus-harness", group).is_none());
    }
    for group in ["web-search", "connector", "", "llm-gateway "] {
        assert!(
            Permission::offered("striatum", group).is_none(),
            "{group:?}"
        );
    }
    // Routing's lists and page come from the part the list names.
    assert_eq!(Op::RoutingSettingsPage.module(), "striatum");
}

#[test]
fn the_request_is_exactly_what_the_vault_takes() {
    let (target, _, body) = request(gateway(), "desktop-0000000000000001");
    assert!(
        matches!(target, RouteTarget::ManagementSurface { module_id }
        if module_id == "claustrum")
    );
    let body: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(
        body,
        json!({
            "method": "operator.request",
            "params": {
                "request_key": "desktop-0000000000000001",
                "op": {
                    "op": "admin.grant_create_v2",
                    "v": 2,
                    "principal_kind": "reserved",
                    "principal_id": "striatum",
                    "selector_kind": "category",
                    "selector": "llm-gateway",
                    "operation": "list",
                },
            },
        })
    );
    // Member for member what the vault recorded of such a request.
    let names = |value: &Value| -> BTreeSet<String> {
        value.as_object().unwrap().keys().cloned().collect()
    };
    let recorded = case("request_grant_approval_required");
    assert_eq!(names(&body["params"]), names(&recorded["params"]));
    assert_eq!(
        names(&body["params"]["op"]),
        names(&recorded["params"]["op"])
    );

    let pressed = gateway().request();
    assert_eq!(pressed.kind, "operator.request");
    assert_eq!(pressed.target, "reserved:striatum");
    assert_eq!(pressed.choice, "list llm-gateway");
}

#[test]
fn the_answers_the_vault_recorded_say_what_became_of_the_request() {
    let refused = |code: &str, later| Answer::Refused {
        code: code.into(),
        later,
    };
    for (name, says, keeps) in [
        ("request_grant_approval_required", Answer::Filed, false),
        ("request_identical_resend", Answer::Filed, false),
        ("request_already_granted", Answer::Given, false),
        ("request_already_granted_declared", Answer::Given, false),
        ("request_access_request_pending", Answer::Waits, false),
        (
            "request_key_reused",
            refused("request_key_reused", false),
            false,
        ),
        (
            "request_secret_home_elsewhere",
            refused("secret_home_elsewhere", false),
            false,
        ),
        (
            "request_remote_setup_incomplete",
            refused("remote_setup_incomplete", false),
            false,
        ),
        ("request_no_approver", refused("no_approver", true), true),
        (
            "request_too_many_pending",
            refused("too_many_pending", true),
            true,
        ),
        // The vault holds this one and couldn't file its card.
        (
            "request_card_unavailable",
            refused("card_unavailable", true),
            true,
        ),
    ] {
        let answer = answered(name);
        assert_eq!(answer, says, "{name}");
        assert_eq!(answer.keeps_the_key(), keeps, "{name}");
    }
    // A reply that isn't wrapped reads the same.
    let bare = case("request_already_granted")["body"]["result"].to_string();
    assert_eq!(Answer::of(Ok(bare.into_bytes())), Answer::Given);
    // One that can't be read says nothing about the request.
    for body in ["{}", "nothing", r#"{"result": {"approval_required": {}}}"#] {
        let answer = Answer::of(Ok(body.into()));
        assert!(matches!(answer, Answer::Lost(_)), "{body}");
    }
    // An older vault doesn't know the operation at all.
    let unknown = CallError::Module(ErrorBody::new("unknown_method", "no such method"));
    assert_eq!(Answer::of(Err(unknown)), refused("unknown_method", false));
    let unsent = Answer::of(Err(crate::wire::no_link()));
    assert!(matches!(unsent, Answer::NotSent(_)) && unsent.keeps_the_key());
}

#[test]
fn a_card_is_told_by_what_its_statement_asks_for() {
    let access = |principal, kind, selector: &str| Access {
        statement_b64url: String::new(),
        request_id: "a".repeat(64),
        kind: AccessKind::Grant(principal),
        computer: None,
        expires_at_ms: 0,
        grants: vec![AccessGrant {
            kind,
            selector: selector.into(),
        }],
    };
    let routing = || AccessPrincipal::Module("striatum".into());
    let card = access(routing(), GrantKind::ListCategory, "llm-gateway");
    assert_eq!(Permission::of_card(&card), Some(gateway()));
    for other in [
        access(routing(), GrantKind::ReadCategory, "llm-gateway"),
        access(routing(), GrantKind::ListExact, "llm-gateway"),
        access(routing(), GrantKind::ListCategory, "web-search"),
        access(
            AccessPrincipal::Module("broca".into()),
            GrantKind::ListCategory,
            "llm-gateway",
        ),
        access(
            AccessPrincipal::Plugin("striatum".into()),
            GrantKind::ListCategory,
            "llm-gateway",
        ),
    ] {
        assert_eq!(Permission::of_card(&other), None, "{other:?}");
    }
}

#[test]
fn a_key_stays_for_the_next_press_until_its_request_is_settled() {
    const NOW: i64 = 1_798_000_000_000;
    let media = Permission::offered("striatum", "media-provider").unwrap();
    let mut keys = Keys::default();
    let first = keys.key_for(gateway(), NOW, || "desktop-first-0001".into());
    let again = keys.key_for(gateway(), NOW + 1, || unreachable!("one is kept"));
    assert_eq!(first, again);
    // Another permission is another request.
    let other = keys.key_for(media, NOW, || "desktop-media-0001".into());
    assert_ne!(first, other);

    // The next run of the app asks with the same key.
    let mut read = Keys::read(&keys.file());
    assert_eq!(read, keys);
    assert_eq!(read.key_for(gateway(), NOW + 2, String::new), first);

    assert!(keys.settled(gateway()));
    assert!(!keys.settled(gateway()));
    let next = keys.key_for(gateway(), NOW, || "desktop-second-001".into());
    assert_eq!(next, "desktop-second-001");
    assert_eq!(keys.key_for(media, NOW, String::new), other);

    // The vault's request is over by then, whatever became of it.
    let late = keys.key_for(gateway(), NOW + LIVES_MS, || "desktop-third-0001".into());
    assert_eq!(late, "desktop-third-0001");
    let clock_set_back = read.key_for(gateway(), NOW - 1, || "desktop-fourth-001".into());
    assert_eq!(clock_set_back, "desktop-fourth-001");
}

#[test]
fn a_file_that_cant_be_used_keeps_no_key() {
    for bytes in ["", "{}", "[1]", r#"[{"part": "striatum"}]"#] {
        assert_eq!(Keys::read(bytes.as_bytes()), Keys::default(), "{bytes}");
    }
    let mut keys = Keys::default();
    keys.key_for(gateway(), 0, || "short".into());
    assert_eq!(Keys::read(&keys.file()), Keys::default());
    let made = crate::wire::outbox::new_id();
    assert!(fits(&made), "{made}");
}
