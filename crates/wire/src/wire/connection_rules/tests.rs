use serde_json::{Value, json};
use std::time::Duration;
use subc_client_rs::CallError;
use subc_protocol::ErrorBody;

use super::*;

const OPS: &[u8] = include_bytes!("../../../../../fixtures/person-action-rules-v1.10/app-ops.json");

fn sample(name: &str) -> Value {
    let all: Value = serde_json::from_slice(OPS).expect("the pinned sample");
    all[name].clone()
}

/// The frame Service Connections answered the sample's request with; a
/// bare refusal sample is that frame itself.
fn frame(name: &str) -> Value {
    let case = sample(name);
    if case.get("reply").is_some() {
        case["reply"].clone()
    } else {
        case
    }
}

/// The reply as the client hands it over: a response's body, or an error
/// frame's refusal.
fn reply(name: &str) -> Result<Vec<u8>, CallError> {
    let frame = frame(name);
    let body = &frame["body"];
    match frame["type"].as_str() {
        Some("Response") => Ok(serde_json::to_vec(body).unwrap()),
        Some("Error") => {
            let mut error = ErrorBody::new(
                body["code"].as_str().unwrap(),
                body["message"].as_str().unwrap(),
            );
            error.detail = body.get("detail").cloned();
            Err(CallError::Module(error))
        }
        other => panic!("{name}: a frame of type {other:?}"),
    }
}

/// The method and parameters a request carries.
fn sent(request: &Request) -> (String, Value) {
    let body: Value = serde_json::from_slice(&request.2).unwrap();
    (
        body["method"].as_str().unwrap().to_owned(),
        body["params"].clone(),
    )
}

/// The sample's request, as `(method, params)`.
fn recorded(name: &str) -> (String, Value) {
    let request = &sample(name)["request"];
    (
        request["method"].as_str().unwrap().to_owned(),
        request["params"].clone(),
    )
}

#[test]
fn the_settings_sample_reads_every_action_and_rule() {
    let listed = policies_reply(reply("policies_list")).unwrap();
    let actions: Vec<_> = listed
        .policies
        .iter()
        .map(|policy| {
            (
                policy.action.as_str(),
                policy.setting,
                policy.default,
                policy.in_force,
            )
        })
        .collect();
    assert_eq!(
        actions,
        [
            ("inspect", None, Some(Effect::Allow), Some(Effect::Block)),
            (
                "navigate",
                None,
                Some(Effect::AskFirst),
                Some(Effect::Block)
            ),
            ("send", None, Some(Effect::AskFirst), Some(Effect::Block)),
            ("*", Some(Effect::Block), None, None),
        ]
    );
    let send = &listed.policies[2];
    assert_eq!(send.targets, ["email"]);
    assert_eq!(
        listed
            .policies
            .iter()
            .map(|policy| policy.title.as_deref())
            .collect::<Vec<_>>(),
        [
            Some("Inspect"),
            Some("Navigate"),
            Some("Send mail"),
            Some("Actions without their own setting"),
        ]
    );
    assert_eq!(
        send.words.as_ref().and_then(|words| words.to.as_deref()),
        Some("send mail to")
    );
    assert_eq!(listed.policies[0].words, None);
    assert_eq!(listed.rules.len(), 2);
    let allow = &listed.rules[1];
    assert_eq!(allow.id, "plxr_fixture");
    assert_eq!(allow.effect, RuleEffect::Allow);
    assert_eq!(allow.holder.kind, HolderKind::AnyLocal);
    assert_eq!(
        allow.target,
        Some(Target {
            kind: "email".into(),
            scope: Scope::Exact,
            value: "bob@example.com".into()
        })
    );
    assert_eq!(allow.card_ref, None);
    assert_eq!(allow.title.as_deref(), Some("Send mail"));
    let deny = &listed.rules[0];
    assert_eq!(deny.effect, RuleEffect::Deny);
    assert_eq!(
        allow.stopped_by.as_deref(),
        Some(deny.id.as_str()),
        "a \"Don't allow\" for everyone there stands above the permission"
    );
    assert_eq!(listed.rules_omitted, None);
}

#[test]
fn the_settings_read_wrapped_in_a_result_as_the_live_surface_sends_them() {
    let body = json!({ "result": frame("policies_list")["body"] });
    let listed = policies_reply(Ok(serde_json::to_vec(&body).unwrap())).unwrap();
    assert_eq!(listed.policies.len(), 4);
    assert_eq!(listed.rules.len(), 2);
}

#[test]
fn an_unreadable_row_is_left_out_and_the_rest_show() {
    let mut body = frame("policies_list")["body"].clone();
    // A rule whose effect this app doesn't know, and a row that lost its
    // setting, which would otherwise read as unset.
    body["rules"][0]["effect"] = json!("maybe");
    body["policies"][1]
        .as_object_mut()
        .unwrap()
        .remove("setting");
    body["rules_omitted"] = json!(3);
    let listed = decode_policies(&serde_json::to_vec(&body).unwrap()).unwrap();
    assert_eq!(
        listed
            .policies
            .iter()
            .map(|policy| policy.action.as_str())
            .collect::<Vec<_>>(),
        ["inspect", "send", "*"]
    );
    assert_eq!(listed.rules.len(), 1);
    assert_eq!(listed.rules[0].id, "plxr_fixture");
    assert_eq!(listed.rules_omitted, Some(3));
}

#[test]
fn a_row_from_a_build_that_serves_no_title_still_reads() {
    let mut body = frame("policies_list")["body"].clone();
    body["policies"][2].as_object_mut().unwrap().remove("title");
    body["rules"][0].as_object_mut().unwrap().remove("title");
    let listed = decode_policies(&serde_json::to_vec(&body).unwrap()).unwrap();
    assert_eq!(listed.policies.len(), 4);
    assert_eq!(listed.policies[2].title, None);
    assert_eq!(listed.rules[0].title, None);
}

#[test]
fn a_settings_answer_without_its_lists_reads_as_unreadable() {
    let body = serde_json::to_vec(&json!({ "policies": [] })).unwrap();
    assert!(decode_policies(&body).is_err());
    let refused = json!({ "error": { "code": "unknown_connection", "message": "no" } });
    assert!(decode_policies(&serde_json::to_vec(&refused).unwrap()).is_err());
    assert!(policies_reply(reply("unknown_connection")).is_err());
}

#[test]
fn the_history_sample_reads_its_entry() {
    let page = audit_reply(reply("audit_list")).unwrap();
    assert_eq!(page.next_cursor, None);
    assert_eq!(page.entries.len(), 1);
    let entry = &page.entries[0];
    assert_eq!(entry.journal_id, 6);
    assert_eq!(entry.action_label, "send");
    assert_eq!(entry.title.as_deref(), Some("Send mail"));
    assert_eq!(entry.verdict_code, Verdict::Allowed);
    assert_eq!(entry.reason_code.as_deref(), Some("credential_resolved"));
    assert_eq!(entry.rule_id, None);
    assert_eq!(entry.ts, 1_767_484_800_000);
    assert_eq!(entry.holder.kind, HolderKind::Agent);
    assert_eq!(entry.holder.agent_id.as_deref(), Some("agent-a"));
    assert_eq!(
        entry.targets,
        [CallTarget {
            kind: "email".into(),
            value: "bob@example.com".into(),
            rule_id: None
        }]
    );
}

#[test]
fn the_next_versions_history_reads_the_sentence_of_a_card_nobody_answered() {
    let all: Value =
        serde_json::from_slice(fixture_bytes!("person-action-rules-v1.13/app-ops.json")).unwrap();
    let recorded = &all["audit_list"];
    assert_eq!(
        sent(&audit("shared", None)).1,
        recorded["request"]["params"]
    );
    let body = serde_json::to_vec(&recorded["reply"]["body"]).unwrap();
    let page = audit_reply(Ok(body)).unwrap();
    let read: Vec<_> = page
        .entries
        .iter()
        .map(|entry| {
            let text = |words: &Option<String>| words.clone().unwrap_or_default();
            (
                entry.verdict_code,
                text(&entry.reason_code),
                text(&entry.reason),
            )
        })
        .collect();
    let refused = |code: &str, reason: &str| (Verdict::Refused, code.into(), reason.into());
    assert_eq!(read.len(), 3);
    assert_eq!(
        read[..2],
        [
            refused("consent_withdrawn", "The approval was withdrawn"),
            refused("consent_expired", "The approval expired"),
        ]
    );
}

#[test]
fn a_history_page_names_the_next_and_keeps_readable_entries() {
    let mut body = json!({ "result": frame("audit_list")["body"] });
    let entry = body["result"]["entries"][0].clone();
    let mut held = entry.clone();
    held["journal_id"] = json!(5);
    held["verdict_code"] = json!("paused");
    let mut broken = entry;
    broken.as_object_mut().unwrap().remove("ts");
    body["result"]["entries"] = json!([held, broken]);
    body["result"]["next_cursor"] = json!("c-5");
    let page = decode_audit(&serde_json::to_vec(&body).unwrap()).unwrap();
    assert_eq!(page.entries.len(), 1, "the entry with no time is left out");
    assert_eq!(page.entries[0].verdict_code, Verdict::Other);
    assert_eq!(page.next_cursor, Some(json!("c-5")));
}

#[test]
fn each_request_names_what_the_sample_sends() {
    assert_eq!(sent(&policies("shared")), recorded("policies_list"));
    assert_eq!(sent(&audit("shared", None)), recorded("audit_list"));
    assert_eq!(
        sent(&audit("shared", Some(&json!("c-5")))),
        (
            "audit.list".into(),
            json!({ "connection_id": "shared", "cursor": "c-5" })
        )
    );
    assert_eq!(
        sent(&set_policy("shared", "*", Effect::Block)),
        recorded("policies_set")
    );
    assert_eq!(
        sent(&set_policy("shared", "send", Effect::Allow)),
        recorded("policies_set_allow")
    );
    let exact = NewRule {
        action: "send".into(),
        agent: None,
        target: Some(("email".into(), Scope::Exact, "Bob <BOB@example.com>".into())),
        effect: RuleEffect::Allow,
    };
    assert_eq!(sent(&add_rule("shared", &exact)), recorded("rules_add"));
    let deny = NewRule {
        target: Some(("email".into(), Scope::Domain, "example.com".into())),
        effect: RuleEffect::Deny,
        ..exact.clone()
    };
    assert_eq!(sent(&add_rule("shared", &deny)), recorded("rules_add_deny"));
    let domain = NewRule {
        target: Some(("email".into(), Scope::Domain, "yahoo.com".into())),
        ..exact
    };
    assert_eq!(
        sent(&add_rule("shared", &domain)),
        recorded("public_mail_domain")
    );
    let whole = NewRule {
        action: "*".into(),
        agent: Some("agent-a".into()),
        target: None,
        effect: RuleEffect::Allow,
    };
    assert_eq!(
        sent(&add_rule("shared", &whole)).1,
        json!({
            "connection_id": "shared",
            "action": "*",
            "holder": { "kind": "agent", "agent_id": "agent-a" },
            "effect": "allow",
        })
    );
    assert_eq!(
        sent(&revoke("plxr_fixture")),
        ("permissions.revoke".into(), json!({ "id": "plxr_fixture" }))
    );
}

#[test]
fn the_writes_that_may_ask_the_check_wait_for_the_person() {
    for op in [
        Op::ConnectionPolicySet,
        Op::ConnectionRuleAdd,
        Op::ConnectionRuleRevoke,
    ] {
        assert_eq!(options(op).timeout, Duration::from_secs(300), "{op:?}");
    }
    for op in [Op::ConnectionPoliciesList, Op::ConnectionAuditList] {
        assert_eq!(options(op).timeout, Duration::from_secs(20), "{op:?}");
    }
}

#[test]
fn a_setting_is_saved_declined_or_not_checked() {
    assert_eq!(set_reply(reply("policies_set")), Ok(()));
    assert_eq!(set_reply(reply("policies_set_allow")), Ok(()));
    assert_eq!(
        set_reply(reply("policies_set_check_declined")),
        Err(Refusal::Declined)
    );
    assert_eq!(
        set_reply(reply("policies_set_check_unavailable")),
        Err(Refusal::CheckUnavailable)
    );
    for other in [
        "unknown_action",
        "unknown_connection",
        "store_failure",
        "not_admitted",
    ] {
        assert_eq!(set_reply(reply(other)), Err(Refusal::Other), "{other}");
    }
}

#[test]
fn each_answer_to_a_rule_reads_as_its_own() {
    assert_eq!(
        add_reply(reply("rules_add")),
        Ok(Added::Added("plxr_fixture".into()))
    );
    assert_eq!(
        add_reply(reply("rules_add_deny")),
        Ok(Added::Added("plxr_fixture_deny".into()))
    );
    assert_eq!(
        add_reply(reply("rules_add_unchanged")),
        Ok(Added::Unchanged)
    );
    assert_eq!(add_reply(reply("check_declined")), Err(Refusal::Declined));
    assert_eq!(
        add_reply(reply("check_unavailable")),
        Err(Refusal::CheckUnavailable)
    );
    assert_eq!(
        add_reply(reply("check_summary_too_long")),
        Err(Refusal::CheckUnavailable),
        "a check too long to show couldn't be shown either"
    );
    assert_eq!(
        add_reply(reply("public_mail_domain")),
        Err(Refusal::PublicMailDomain)
    );
    assert_eq!(add_reply(reply("invalid_value")), Err(Refusal::NotATarget));
    for other in [
        "invalid_kind",
        "invalid_scope",
        "target_kind_not_declared",
        "unknown_connection",
        "unknown_action",
        "foreign_connection",
        "not_admitted",
        "store_failure",
    ] {
        assert_eq!(add_reply(reply(other)), Err(Refusal::Other), "{other}");
    }
}

#[test]
fn a_refusal_in_the_body_and_a_lost_answer_are_read_too() {
    let refused = json!({ "result": { "error": {
        "code": "public_mail_domain", "message": "no", "detail": { "field": "target.value" }
    }}});
    assert_eq!(
        add_reply(Ok(serde_json::to_vec(&refused).unwrap())),
        Err(Refusal::PublicMailDomain)
    );
    let stopped = json!({ "result": { "error": {
        "code": "stopped_by_deny",
        "message": "A \"Don't allow\" for example.com is in force. Remove it first.",
        "detail": { "rule_id": "plxr_fixture_deny" }
    }}});
    assert_eq!(
        add_reply(Ok(serde_json::to_vec(&stopped).unwrap())),
        Err(Refusal::StoppedByDeny)
    );
    assert_eq!(
        add_reply(Ok(b"not json".to_vec())),
        Err(Refusal::Other),
        "an answer this app can't read"
    );
    assert_eq!(
        set_reply(Ok(
            serde_json::to_vec(&json!({ "outcome": "later" })).unwrap()
        )),
        Err(Refusal::Other),
        "an outcome this app doesn't know"
    );
    assert_eq!(
        set_reply(Err(CallError::OutcomeUnknown("lost reply".into()))),
        Err(Refusal::Other),
        "no answer came"
    );
}

#[test]
fn a_revoke_is_done_unless_refused() {
    assert_eq!(
        revoke_reply(Ok(
            serde_json::to_vec(&json!({ "outcome": "revoked" })).unwrap()
        )),
        Ok(())
    );
    assert_eq!(revoke_reply(reply("store_failure")), Err(Refusal::Other));
    let refused = json!({ "error": { "code": "store_failure", "message": "no" } });
    assert_eq!(
        revoke_reply(Ok(serde_json::to_vec(&refused).unwrap())),
        Err(Refusal::Other)
    );
}
