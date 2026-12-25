use std::collections::BTreeSet;

use serde_json::{Value, json};
use subc_client_rs::{CallError, RouteHandle};
use subc_protocol::{ErrorBody, FrameBuildError};

use super::*;
use crate::wire::RouteTarget;
use crate::wire::conn::{PairedError, PairedFailure};
use crate::wire::connection_rules::{Effect, NewRule, add_rule, policies, revoke, set_policy};
use crate::wire::connections::email_senders;

/// The service computer every recorded rule names: where the recorded
/// requests went.
const COMPUTER: &str = "0123456789abcdef0123456789abcdef";

fn records() -> Value {
    serde_json::from_str(fixture!("email-send-v1.2/calls.json")).unwrap()
}

/// The member at a dotted path, with list places as numbers.
fn at<'a>(records: &'a Value, path: &str) -> &'a Value {
    path.split('.')
        .fold(records, |value, key| match key.parse::<usize>() {
            Ok(place) => &value[place],
            Err(_) => &value[key],
        })
}

fn gmail(connection: &str) -> EmailAccount {
    EmailAccount::Gmail {
        connection_id: connection.into(),
        address: "fixture@example.test".into(),
        credential_id: "oauth:google-workspace".into(),
        account_id: "fixture-google-subject".into(),
    }
}

fn review(accounts: Vec<EmailAccount>, recipients: EmailRecipients) -> Reviewed {
    Reviewed {
        agent_id: "agent-mail".into(),
        computer: COMPUTER.into(),
        accounts,
        recipients,
    }
}

fn rule(accounts: Vec<EmailAccount>, recipients: EmailRecipients) -> EmailRule {
    EmailRule::new(&review(accounts, recipients)).expect("a rule as reviewed")
}

fn exact(address: &str) -> EmailRecipients {
    EmailRecipients::Exact(address.into())
}

/// The rule of `rules_add.exact`.
fn exact_rule() -> EmailRule {
    rule(vec![gmail("gmail-work")], exact("zoe@example.com"))
}

/// The rule of `shared_sign_in.rules_add`: two connections on one sign-in,
/// reviewed work first.
fn shared_rule() -> EmailRule {
    rule(
        vec![gmail("gmail-work"), gmail("gmail-personal")],
        exact("zoe@example.com"),
    )
}

/// The rule a recorded request's parameters name, read without checking
/// them, so that a recording no review could make shows as none. A review
/// always allows, whatever the recording's effect.
fn rule_from(params: &Value) -> Option<EmailRule> {
    let text = |value: &Value| value.as_str().unwrap().to_owned();
    let accounts = params["email"]["accounts"]
        .as_array()
        .unwrap()
        .iter()
        .map(|account| EmailAccount::Gmail {
            connection_id: text(&account["connection_id"]),
            address: text(&account["address"]),
            credential_id: text(&account["credential_id"]),
            account_id: text(&account["account_id"]),
        })
        .collect();
    let to = &params["email"]["recipients"];
    let recipients = match to["kind"].as_str().unwrap() {
        "anyone" => EmailRecipients::Anyone,
        "domain" => EmailRecipients::Domain(text(&to["value"])),
        "exact" => EmailRecipients::Exact(text(&to["value"])),
        other => panic!("recipients of kind {other}"),
    };
    let mut review = review(accounts, recipients);
    review.agent_id = text(&params["holder"]["agent_id"]);
    EmailRule::new(&review)
}

fn plexus() -> RouteTarget {
    RouteTarget::ManagementSurface {
        module_id: "plexus".into(),
    }
}

/// Checks that `built` goes where the recording went, with its very bytes.
fn sends_exactly(built: &Request, recorded: &Value) {
    let (target, _, body) = built;
    assert_eq!(*target, plexus());
    assert_eq!(
        String::from_utf8(body.clone()).unwrap(),
        serde_json::to_string(recorded).unwrap()
    );
}

fn json_of(body: &[u8]) -> Value {
    serde_json::from_slice(body).unwrap()
}

fn ok(value: &Value) -> Result<Vec<u8>, CallError> {
    Ok(serde_json::to_vec(value).unwrap())
}

fn module_error(value: &Value) -> Result<Vec<u8>, CallError> {
    Err(CallError::Module(
        serde_json::from_value::<ErrorBody>(value.clone()).unwrap(),
    ))
}

fn confirmed(ids: &[&str]) -> EmailAdded {
    EmailAdded::Confirmed(ids.iter().map(|id| (*id).to_owned()).collect())
}

/// Every object of the recordings that is a call, `{method, params}`, by
/// where it is in them.
fn calls_in(value: &Value, path: &str, found: &mut BTreeSet<String>) {
    let place = |key: &str| {
        if path.is_empty() {
            key.to_owned()
        } else {
            format!("{path}.{key}")
        }
    };
    match value {
        Value::Object(members) => {
            if members.get("method").is_some_and(Value::is_string) && members.contains_key("params")
            {
                found.insert(path.to_owned());
            }
            for (key, member) in members {
                calls_in(member, &place(key), found);
            }
        }
        Value::Array(items) => {
            for (index, item) in items.iter().enumerate() {
                calls_in(item, &place(&index.to_string()), found);
            }
        }
        _ => {}
    }
}

#[test]
fn every_recorded_request_is_built_live_or_checked_apart() {
    let records = records();
    let mut found = BTreeSet::new();
    calls_in(&records, "", &mut found);
    let mut covered = BTreeSet::new();

    // The live builders: discovery with `{}`, and the email rules the form
    // can review, byte for byte and to Plexus.
    let anyone = rule(vec![gmail("gmail-work")], EmailRecipients::Anyone);
    let domain = rule(
        vec![gmail("gmail-work")],
        EmailRecipients::Domain("example.com".into()),
    );
    let later = rule(vec![gmail("gmail-work")], exact("later@example.com"));
    let public = rule(
        vec![gmail("gmail-work")],
        EmailRecipients::Domain("gmail.com".into()),
    );
    let live = [
        ("discovery.request", email_senders::request()),
        ("rules_add.anyone.request", anyone.request()),
        ("rules_add.domain.request", domain.request()),
        ("rules_add.exact.request", exact_rule().request()),
        ("shared_sign_in.rules_add.request", shared_rule().request()),
        ("refusals.email_scope_changed.request", later.request()),
        ("refusals.public_mail_domain.request", public.request()),
    ];
    for (path, built) in &live {
        sends_exactly(built, at(&records, path));
        covered.insert(path.to_string());
    }

    // The connection rules' existing builders, which already send these:
    // the same request, compared as JSON as their own checks do.
    let action_rule = |action: &str, effect| NewRule {
        action: action.into(),
        agent: Some("agent-mail".into()),
        target: None,
        effect,
    };
    let existing = [
        ("policies_list.request", policies("gmail-work")),
        (
            "policies_list_inherited_allow.request",
            policies("gmail-work"),
        ),
        (
            "policies_list_inherited_allow.setup.request",
            set_policy("gmail-work", "*", Effect::Allow),
        ),
        (
            "policy_cases.named_ask_over_wildcard_block.setup.0.request",
            set_policy("gmail-work", "*", Effect::Block),
        ),
        (
            "policy_cases.named_ask_over_wildcard_block.setup.1.request",
            set_policy("gmail-work", "send_message", Effect::AskFirst),
        ),
        (
            "policy_cases.named_block_over_wildcard_allow.setup.0.request",
            set_policy("gmail-work", "*", Effect::Allow),
        ),
        (
            "policy_cases.named_block_over_wildcard_allow.setup.1.request",
            set_policy("gmail-work", "send_message", Effect::Block),
        ),
        (
            "policy_cases.wildcard_policy_block.setup.0.request",
            set_policy("gmail-work", "*", Effect::Block),
        ),
        (
            "policy_cases.wildcard_rule_deny.setup.0.request",
            add_rule("gmail-work", &action_rule("*", RuleEffect::Deny)),
        ),
        (
            "refusals.email_rule_required.request",
            add_rule(
                "gmail-work",
                &action_rule("send_message", RuleEffect::Allow),
            ),
        ),
        (
            "refusals.policy_email_rule_required.request",
            set_policy("gmail-work", "send_message", Effect::Allow),
        ),
        (
            "shared_sign_in.permissions_revoke.request",
            revoke("plxe_fixture_gmail-work"),
        ),
    ];
    for (path, (target, _, body)) in &existing {
        assert_eq!(*target, plexus(), "{path}");
        assert_eq!(json_of(body), *at(&records, path), "{path}");
        covered.insert(path.to_string());
    }

    // Provider contract only: no live builder makes these.
    let block = at(&records, "rules_add.block.request");
    let allowing = rule_from(&block["params"]).expect("the same accounts and recipients");
    let mut as_allow = block.clone();
    as_allow["params"]["effect"] = json!("allow");
    assert_eq!(json_of(&allowing.request().2), as_allow);
    assert_ne!(json_of(&allowing.request().2), *block);
    let invalid = at(&records, "refusals.invalid_target_value.request");
    assert_eq!(
        invalid["params"]["email"]["recipients"]["value"],
        "not an address"
    );
    assert!(rule_from(&invalid["params"]).is_none());
    // Plexus's own list, by Fonso. The app reads Approvals' whole list.
    assert_eq!(Op::PermissionsList.name(), "permissions.list_all");
    for path in [
        "permissions_list.request",
        "shared_sign_in.permissions_list_before.request",
        "shared_sign_in.permissions_list_after.request",
    ] {
        assert_eq!(
            *at(&records, path),
            json!({"method": "permissions.list", "params": {"agent_id": "agent-mail"}}),
            "{path}"
        );
    }
    // Sender reads for one connection. The app always asks for them all.
    for path in [
        "discovery.paired_desktop.request",
        "discovery.paired_phone.request",
    ] {
        assert_eq!(
            at(&records, path)["params"],
            json!({"connection_id": "gmail-work"})
        );
        assert_ne!(json_of(&email_senders::request().2), *at(&records, path));
    }
    // What Plexus itself asks Approvals for, not a call of the app's.
    let own = [
        "consent_request.local",
        "consent_request.paired",
        "policy_cases.named_ask_over_wildcard_block.outcome.consent_request",
    ];
    for path in own {
        assert_eq!(at(&records, path)["method"], "consent.request", "{path}");
    }
    covered.extend(
        [
            "rules_add.block.request",
            "refusals.invalid_target_value.request",
            "permissions_list.request",
            "shared_sign_in.permissions_list_before.request",
            "shared_sign_in.permissions_list_after.request",
            "discovery.paired_desktop.request",
            "discovery.paired_phone.request",
        ]
        .into_iter()
        .chain(own)
        .map(str::to_owned),
    );
    // A send's arguments and its refusal, with no request: a reply check.
    let unsupported = &records["refusals"]["email_argument_unsupported"];
    assert!(unsupported.get("request").is_none());
    assert_eq!(
        unsupported["reply"]["error"]["code"],
        "email_argument_unsupported"
    );

    assert_eq!(found, covered, "every recorded call has its check");
}

#[test]
fn the_recorded_replies_confirm_exactly_the_reviewed_rules() {
    let records = records();
    for (case, recipients, id) in [
        ("anyone", EmailRecipients::Anyone, "plxe_fixture_anyone"),
        (
            "domain",
            EmailRecipients::Domain("example.com".into()),
            "plxe_fixture_domain",
        ),
        ("exact", exact("zoe@example.com"), "plxe_fixture_exact"),
    ] {
        let saved = rule(vec![gmail("gmail-work")], recipients);
        let reply = &records["rules_add"][case]["reply"];
        assert_eq!(saved.outcome(ok(reply)), confirmed(&[id]), "{case}");
        // The management surface wraps its answers in a result.
        assert_eq!(
            saved.outcome(ok(&json!({ "result": reply }))),
            confirmed(&[id]),
            "{case}"
        );
    }
}

#[test]
fn a_reply_in_another_order_confirms_in_the_reviewed_order() {
    let records = records();
    let reply = &records["shared_sign_in"]["rules_add"]["reply"];
    // The service answered personal first; the review put work first.
    assert_eq!(
        reply["rules"][0]["email_scope"]["connection_id"],
        "gmail-personal"
    );
    let ids = ["plxe_fixture_gmail-work", "plxe_fixture_gmail-personal"];
    assert_eq!(shared_rule().outcome(ok(reply)), confirmed(&ids));
    let mut reversed = reply.clone();
    reversed["rules"].as_array_mut().unwrap().reverse();
    assert_eq!(shared_rule().outcome(ok(&reversed)), confirmed(&ids));
}

/// A change to one returned row, named for the failure message.
type Change = (&'static str, fn(&mut Value));

/// Changes to one returned row that make it something other than the
/// reviewed rule.
fn unlike_the_review() -> Vec<Change> {
    vec![
        case("effect deny", |row| row["effect"] = json!("deny")),
        case("effect allow", |row| row["effect"] = json!("allow")),
        case("an unknown effect", |row| row["effect"] = json!("maybe")),
        case("a null effect", |row| row["effect"] = Value::Null),
        case("another module", |row| row["module"] = json!("cerebellum")),
        case("no module", |row| remove(row, "module")),
        case("another scope", |row| row["scope"] = json!("action_rule")),
        case("workers true", |row| row["holder"]["workers"] = json!(true)),
        case("workers as text", |row| {
            row["holder"]["workers"] = json!("true")
        }),
        case("workers null", |row| row["holder"]["workers"] = Value::Null),
        case("an expiry of null", |row| {
            row["expires_at_ms"] = Value::Null
        }),
        case("an expiry", |row| {
            row["expires_at_ms"] = json!(1_767_484_900_000_u64)
        }),
        case("an unreadable expiry", |row| {
            row["expires_at_ms"] = json!("never")
        }),
        case("another top-level agent", |row| {
            row["agent_id"] = json!("agent-other")
        }),
        case("a top-level agent number", |row| row["agent_id"] = json!(7)),
        case("a null top-level agent", |row| {
            row["agent_id"] = Value::Null
        }),
        case("another holder agent", |row| {
            row["holder"]["agent_id"] = json!("agent-other")
        }),
        case("a holder without its agent", |row| {
            remove(&mut row["holder"], "agent_id")
        }),
        case("every Fonso", |row| {
            row["holder"]["kind"] = json!("any_local")
        }),
        case("no holder", |row| remove(row, "holder")),
        case("a fleet marker", |row| {
            row["fleet"] = json!({"computers": []})
        }),
        case("a null fleet marker", |row| row["fleet"] = Value::Null),
        case("a malformed fleet marker", |row| {
            row["fleet"] = json!("all")
        }),
        case("a scoped revoke marker", |row| row["revoke"] = json!({})),
        case("an empty id", |row| row["id"] = json!("")),
        case("an id number", |row| row["id"] = json!(5)),
        case("no id", |row| remove(row, "id")),
        case("another computer", |row| {
            row["email_scope"]["computer"] = json!("fedcba9876543210fedcba9876543210")
        }),
        case("the computer in capitals", |row| {
            row["email_scope"]["computer"] = json!("0123456789ABCDEF0123456789ABCDEF")
        }),
        case("another credential", |row| {
            row["email_scope"]["account"]["credential_id"] = json!("oauth:other")
        }),
        case("another account", |row| {
            row["email_scope"]["account"]["account_id"] = json!("other-subject")
        }),
        case("the address in capitals", |row| {
            row["email_scope"]["account"]["address"] = json!("Fixture@example.test");
            row["email_scope"]["from"] = json!(["Fixture@example.test"]);
        }),
        case("another connection", |row| {
            row["email_scope"]["connection_id"] = json!("gmail-other")
        }),
        case("a second sender", |row| {
            row["email_scope"]["from"] = json!(["fixture@example.test", "alias@example.test"])
        }),
        case("another sender", |row| {
            row["email_scope"]["from"] = json!(["alias@example.test"])
        }),
        case("Apple Mail", |row| {
            row["email_scope"]["method"] = json!("apple_mail")
        }),
        case("another recipient", |row| {
            row["email_scope"]["recipients"] = json!({"kind": "exact", "value": "zed@example.com"})
        }),
        case("the recipient in capitals", |row| {
            row["email_scope"]["recipients"] = json!({"kind": "exact", "value": "Zoe@example.com"})
        }),
        case("anyone", |row| {
            row["email_scope"]["recipients"] = json!({"kind": "anyone"})
        }),
        case("the recipient's domain", |row| {
            row["email_scope"]["recipients"] = json!({"kind": "domain", "value": "example.com"})
        }),
        case("an unknown scope member", |row| {
            row["email_scope"]["extra"] = json!(1)
        }),
        case("no email scope", |row| remove(row, "email_scope")),
        case("a row that isn't an object", |row| {
            *row = json!("plxe_fixture_exact")
        }),
    ]
}

/// A named change to a row, as the tables above list them.
fn case(what: &'static str, change: fn(&mut Value)) -> Change {
    (what, change)
}

fn remove(value: &mut Value, member: &str) {
    value.as_object_mut().unwrap().remove(member);
}

#[test]
fn a_row_that_is_not_exactly_the_reviewed_rule_confirms_nothing() {
    let records = records();
    let one = &records["rules_add"]["exact"]["reply"];
    let all = &records["shared_sign_in"]["rules_add"]["reply"];
    assert_eq!(
        exact_rule().outcome(ok(one)),
        confirmed(&["plxe_fixture_exact"])
    );
    for (what, change) in unlike_the_review() {
        let mut reply = one.clone();
        change(&mut reply["rules"][0]);
        assert_eq!(
            exact_rule().outcome(ok(&reply)),
            EmailAdded::Unconfirmed,
            "one address: {what}"
        );
        // One such row among All's rows leaves the whole rule unconfirmed.
        for place in 0..2 {
            let mut reply = all.clone();
            change(&mut reply["rules"][place]);
            assert_eq!(
                shared_rule().outcome(ok(&reply)),
                EmailAdded::Unconfirmed,
                "all addresses, row {place}: {what}"
            );
        }
    }
}

#[test]
fn members_that_do_not_change_the_rule_still_confirm_it() {
    let records = records();
    let reply = &records["rules_add"]["exact"]["reply"];
    let alike = [
        case("workers false", |row| {
            row["holder"]["workers"] = json!(false)
        }),
        case("no top-level agent", |row| remove(row, "agent_id")),
        case("another holder label", |row| {
            row["holder"]["label"] = json!("Ada")
        }),
        case("no labels", |row| {
            remove(row, "scope_label");
            remove(row, "subject_label");
        }),
        case("no grant time", |row| remove(row, "granted_at_ms")),
        case("a card", |row| row["card_ref"] = json!("card-1")),
    ];
    for (what, change) in alike {
        let mut changed = reply.clone();
        change(&mut changed["rules"][0]);
        assert_eq!(
            exact_rule().outcome(ok(&changed)),
            confirmed(&["plxe_fixture_exact"]),
            "{what}"
        );
    }
}

#[test]
fn extra_missing_repeated_and_conflicting_rows_confirm_nothing() {
    let records = records();
    let all = records["shared_sign_in"]["rules_add"]["reply"].clone();
    let one = records["rules_add"]["exact"]["reply"].clone();
    let rows = |reply: &Value| reply["rules"].as_array().unwrap().clone();

    let mut extra = all.clone();
    let mut third = rows(&all)[0].clone();
    third["id"] = json!("plxe_fixture_extra");
    extra["rules"].as_array_mut().unwrap().push(third);
    let mut extra_one = one.clone();
    let mut second = rows(&one)[0].clone();
    second["id"] = json!("plxe_fixture_second");
    extra_one["rules"].as_array_mut().unwrap().push(second);
    let mut missing = all.clone();
    missing["rules"].as_array_mut().unwrap().truncate(1);
    let mut repeated_id = all.clone();
    repeated_id["rules"][1]["id"] = all["rules"][0]["id"].clone();
    // Two rows for one account, none for the other.
    let mut twice = all.clone();
    twice["rules"][1] = all["rules"][0].clone();
    twice["rules"][1]["id"] = json!("plxe_fixture_again");
    let mut conflicting = all.clone();
    conflicting["rules"][1]["email_scope"]["account"]["credential_id"] = json!("oauth:other");
    let mut mismatched = all.clone();
    mismatched["rules"][1]["email_scope"]["recipients"] = json!({"kind": "anyone"});

    for (what, rule, reply) in [
        ("an extra row", shared_rule(), extra),
        ("a second row for one address", exact_rule(), extra_one),
        ("a missing row", shared_rule(), missing),
        ("a repeated id", shared_rule(), repeated_id),
        ("two rows for one account", shared_rule(), twice),
        ("a conflicting identity", shared_rule(), conflicting),
        ("a mismatched scope", shared_rule(), mismatched),
        ("no rows", shared_rule(), json!({"rules": []})),
        ("no list", shared_rule(), json!({})),
        (
            "rows that aren't a list",
            shared_rule(),
            json!({"rules": {}}),
        ),
        ("a bare list", shared_rule(), json!(rows(&all))),
        (
            "an outcome",
            exact_rule(),
            json!({"outcome": "added", "rule_id": "plxe_fixture_exact"}),
        ),
        ("unchanged", exact_rule(), json!({"outcome": "unchanged"})),
        ("an outcome beside the rules", exact_rule(), {
            let mut both = one.clone();
            both["outcome"] = json!("declined");
            both
        }),
        ("a refusal beside the rules", exact_rule(), {
            let mut both = one.clone();
            both["error"] = json!({"code": "store_failure", "message": "no"});
            both
        }),
    ] {
        let outcome = rule.outcome(ok(&reply));
        assert_eq!(outcome, EmailAdded::Unconfirmed, "{what}");
        assert!(outcome.owes_read(), "{what}");
    }
    assert_eq!(
        exact_rule().outcome(Ok(b"{\"rules\":".to_vec())),
        EmailAdded::Unconfirmed,
        "an answer cut short"
    );
}

#[test]
fn the_recorded_block_never_confirms_an_allowing_rule() {
    let records = records();
    let blocked = rule(vec![gmail("gmail-work")], exact("block@example.com"));
    let reply = &records["rules_add"]["block"]["reply"];
    assert_eq!(reply["rules"][0]["effect"], "deny");
    assert_eq!(blocked.outcome(ok(reply)), EmailAdded::Unconfirmed);
    let mut allowed = reply.clone();
    remove(&mut allowed["rules"][0], "effect");
    assert_eq!(
        blocked.outcome(ok(&allowed)),
        confirmed(&["plxe_fixture_block"])
    );
}

#[test]
fn a_changed_sign_in_is_its_own_refusal_from_an_error_frame_or_a_body() {
    let records = records();
    let case = &records["refusals"]["email_scope_changed"];
    let later = rule(vec![gmail("gmail-work")], exact("later@example.com"));
    sends_exactly(&later.request(), &case["request"]);
    let changed = EmailAdded::Refused(EmailRefusal::ScopeChanged);
    assert_eq!(later.outcome(module_error(&case["reply"])), changed);
    assert_eq!(
        later.outcome(ok(&json!({ "error": case["reply"] }))),
        changed
    );
    assert_eq!(
        later.outcome(ok(&json!({ "result": { "error": case["reply"] } }))),
        changed
    );
    assert!(changed.owes_read());
}

#[test]
fn other_refusals_read_as_a_rule_on_a_connection_reads_them() {
    let records = records();
    let rule = exact_rule();
    for (case, refusal) in [
        ("invalid_target_value", Refusal::NotATarget),
        ("email_rule_required", Refusal::EmailRuleRequired),
    ] {
        let reply = &records["refusals"][case]["reply"];
        assert_eq!(
            rule.outcome(module_error(reply)),
            EmailAdded::Refused(EmailRefusal::Rule(refusal)),
            "{case}"
        );
    }
    for (code, refusal) in [
        (
            "operator_confirmation_unavailable",
            Refusal::CheckUnavailable,
        ),
        ("action_unavailable", Refusal::ActionUnavailable),
        ("store_failure", Refusal::Other),
    ] {
        let reply = json!({"code": code, "message": "no"});
        assert_eq!(
            rule.outcome(module_error(&reply)),
            EmailAdded::Refused(EmailRefusal::Rule(refusal.clone())),
            "{code}"
        );
        assert_eq!(
            rule.outcome(ok(&json!({ "error": reply }))),
            EmailAdded::Refused(EmailRefusal::Rule(refusal)),
            "{code} in the body"
        );
    }
    // A declined check answers as it does for any rule.
    assert_eq!(
        rule.outcome(ok(&json!({"outcome": "declined"}))),
        EmailAdded::Refused(EmailRefusal::Rule(Refusal::Declined))
    );
}

#[test]
fn refusals_and_unreadable_replies_never_print_private_values() {
    let rule = exact_rule();
    let private = json!({
        "code": "email_scope_changed",
        "message": "zq-private-message for zq-private-from@example.test",
        "detail": { "entries": [{
            "connection_id": "zq-private-connection",
            "account_id": "zq-private-account",
            "credential_id": "zq-private-credential",
            "address": "zq-private-from@example.test",
            "recipient": "zq-private-to@example.test",
            "reason": "account_changed",
        }]},
    });
    let mut other = private.clone();
    other["code"] = json!("zq-private-code");
    let mut row = records()["rules_add"]["exact"]["reply"]["rules"][0].clone();
    row["email_scope"]["account"]["address"] = json!("zq-private-from@example.test");
    row["email_scope"]["connection_id"] = json!("zq-private-connection");
    row["email_scope"]["recipients"] =
        json!({"kind": "exact", "value": "zq-private-to@example.test"});
    let lines = crate::log::capture(|| {
        let changed = EmailAdded::Refused(EmailRefusal::ScopeChanged);
        assert_eq!(rule.outcome(module_error(&private)), changed);
        assert_eq!(rule.outcome(ok(&json!({ "error": private }))), changed);
        let other_refusal = EmailAdded::Refused(EmailRefusal::Rule(Refusal::Other));
        assert_eq!(rule.outcome(module_error(&other)), other_refusal);
        assert_eq!(rule.outcome(ok(&json!({ "error": other }))), other_refusal);
        assert_eq!(
            rule.outcome(ok(&json!({ "rules": [row] }))),
            EmailAdded::Unconfirmed
        );
        assert_eq!(
            rule.outcome(Ok(b"zq-private-from@example.test".to_vec())),
            EmailAdded::Unconfirmed
        );
    });
    assert_eq!(lines.len(), 6, "each outcome is logged: {lines:?}");
    for line in &lines {
        for private in [
            "zq-private",
            "fixture@example.test",
            "zoe@example.com",
            "gmail-work",
        ] {
            assert!(!line.contains(private), "{line}");
        }
    }
}

#[test]
fn a_lost_answer_is_unconfirmed_and_one_never_sent_is_not() {
    let rule = exact_rule();
    let not_sent = [
        (
            "refused before it was queued",
            CallError::from(FrameBuildError::BodyExceedsMax {
                body_len: 2,
                max: 1,
            }),
        ),
        (
            "a stale route handle",
            CallError::StaleRouteHandle(RouteHandle::detached(1, 1)),
        ),
        (
            "a paired request that never left",
            CallError::from(PairedError::NotSent(PairedFailure::TimedOut)),
        ),
    ];
    for (what, error) in not_sent {
        let outcome = rule.outcome(Err(error));
        assert_eq!(outcome, EmailAdded::NotSent, "{what}");
        assert!(!outcome.owes_read(), "{what}");
    }
    let lost = [
        (
            "a lost reply",
            CallError::OutcomeUnknown("lost reply".into()),
        ),
        (
            "a paired request whose answer was lost",
            CallError::from(PairedError::Failed(PairedFailure::CannotBeReached)),
        ),
        (
            "a dead route",
            CallError::RouteDead(Box::new(ErrorBody::new("unknown_channel", "closed"))),
        ),
        (
            "an unsent error without its evidence",
            CallError::NotSent("reply channel closed".into()),
        ),
    ];
    for (what, error) in lost {
        let outcome = rule.outcome(Err(error));
        assert_eq!(outcome, EmailAdded::Unconfirmed, "{what}");
        assert!(outcome.owes_read(), "{what}");
    }
    assert!(confirmed(&["plxe_fixture_exact"]).owes_read());
}

#[test]
fn only_an_exact_gmail_review_makes_a_rule() {
    let good = review(vec![gmail("gmail-work")], exact("zoe@example.com"));
    assert!(EmailRule::new(&good).is_some());
    let made = |change: fn(&mut Reviewed)| {
        let mut review = good.clone();
        change(&mut review);
        EmailRule::new(&review)
    };
    let with_account = |account: EmailAccount| {
        let mut review = good.clone();
        review.accounts = vec![account];
        EmailRule::new(&review)
    };
    let tuple = |connection: &str, address: &str, credential: &str, account: &str| {
        with_account(EmailAccount::Gmail {
            connection_id: connection.into(),
            address: address.into(),
            credential_id: credential.into(),
            account_id: account.into(),
        })
    };
    let plain = "fixture@example.test";
    let id = |length: usize| "c".repeat(length);
    // An address of `total` bytes with a local part of `local`, at a domain
    // of valid labels.
    let address = |local: usize, total: usize| {
        let mut domain = String::new();
        let mut left = total - local - 1 - "example".len();
        while left > 63 {
            domain.push_str(&"d".repeat(62));
            domain.push('.');
            left -= 63;
        }
        domain.push_str(&"d".repeat(left - 1));
        domain.push_str(".example");
        format!("{}@{domain}", "a".repeat(local))
    };
    assert_eq!(address(64, 254).len(), 254);
    assert_eq!(address(64, 255).len(), 255);
    assert_eq!(address(65, 254).len(), 254);

    // Accounts: Gmail only, 1 to 16 of them on distinct connections.
    let many = |count: usize| {
        let mut review = good.clone();
        review.accounts = (0..count).map(|at| gmail(&format!("gmail-{at}"))).collect();
        EmailRule::new(&review)
    };
    assert!(many(16).is_some());
    assert!(many(17).is_none());
    assert!(many(0).is_none());
    assert!(
        made(|review| review.accounts.push(EmailAccount::AppleMail {
            address: "fixture@example.test".into(),
            mail_account_id: "mail-1".into(),
        }))
        .is_none()
    );
    // Two addresses on one connection, as the form's first trial data had
    // them: each connection sends from its one verified address, so this
    // is no rule.
    let mut shared_connection = good.clone();
    shared_connection.accounts = vec![
        EmailAccount::Gmail {
            connection_id: "gmail-conn-2b8e".into(),
            address: "maya@work.example".into(),
            credential_id: "cred-1".into(),
            account_id: "acct-1".into(),
        },
        EmailAccount::Gmail {
            connection_id: "gmail-conn-2b8e".into(),
            address: "maya.personal@gmail.example".into(),
            credential_id: "cred-2".into(),
            account_id: "acct-2".into(),
        },
    ];
    assert!(EmailRule::new(&shared_connection).is_none());
    // A shared sign-in on two connections is normal.
    assert!(
        EmailRule::new(&review(
            vec![gmail("gmail-work"), gmail("gmail-personal")],
            EmailRecipients::Anyone
        ))
        .is_some()
    );

    // Identifiers are taken exactly, never trimmed.
    assert!(tuple(&id(256), plain, &id(256), &id(256)).is_some());
    for (what, rule) in [
        (
            "a connection of 257 bytes",
            tuple(&id(257), plain, "c", "a"),
        ),
        (
            "a credential of 257 bytes",
            tuple("c", plain, &id(257), "a"),
        ),
        ("an account of 257 bytes", tuple("c", plain, "c", &id(257))),
        ("an empty connection", tuple("", plain, "c", "a")),
        ("an empty credential", tuple("c", plain, "", "a")),
        ("an empty account", tuple("c", plain, "c", "")),
        (
            "a connection with a space",
            tuple(" gmail-work", plain, "c", "a"),
        ),
        (
            "a credential with a tab",
            tuple("c", plain, "oauth:\tx", "a"),
        ),
        (
            "an account with a control",
            tuple("c", plain, "c", "a\u{7}"),
        ),
    ] {
        assert!(rule.is_none(), "{what}");
    }

    // From is offered exactly as read, case and all, within the bounds a
    // saved rule's scope holds.
    let cased = tuple("c", "Fixture@Example.test", "c", "a").unwrap();
    assert_eq!(
        cased.params()["email"]["accounts"][0]["address"],
        "Fixture@Example.test"
    );
    assert!(tuple("c", &address(64, 254), "c", "a").is_some());
    for (what, from) in [
        ("255 bytes", address(64, 255)),
        ("a local part of 65 bytes", address(65, 254)),
        ("a display name", "Ada <fixture@example.test>".into()),
        ("two addresses", "a@example.test,b@example.test".into()),
        ("a space", "fixture @example.test".into()),
        ("no domain", "fixture@".into()),
        ("an address literal", "fixture@[127.0.0.1]".into()),
    ] {
        assert!(tuple("c", &from, "c", "a").is_none(), "{what}");
    }

    // The computer is a machine ID, the Fonso an ID.
    for (what, rule) in [
        (
            "a computer in capitals",
            made(|review| review.computer = COMPUTER.to_uppercase()),
        ),
        (
            "a short computer",
            made(|review| review.computer.truncate(31)),
        ),
        (
            "a computer's name",
            made(|review| review.computer = "Studio".into()),
        ),
        ("no Fonso", made(|review| review.agent_id.clear())),
        (
            "a Fonso with a space",
            made(|review| review.agent_id = "agent mail".into()),
        ),
    ] {
        assert!(rule.is_none(), "{what}");
    }

    // Recipients only in the form the service stores, as the sentence
    // showed them: nothing is normalized after the review.
    let to = |recipients: EmailRecipients| {
        let mut review = good.clone();
        review.recipients = recipients;
        EmailRule::new(&review)
    };
    for stored in [
        EmailRecipients::Anyone,
        exact("first.last+tag@gmail.com"),
        exact("ana@work.example"),
        exact("ünïcode@xn--bcher-kva.example"),
        EmailRecipients::Domain("example.com".into()),
        EmailRecipients::Domain("xn--bcher-kva.example".into()),
    ] {
        assert!(to(stored.clone()).is_some(), "{stored:?}");
    }
    for unstored in [
        exact("Ana@Work.Example"),
        exact("First.Last+Tag@Gmail.com"),
        exact(" zoe@example.com"),
        exact("zoe@example.com "),
        exact("not an address"),
        exact("ana@bücher.example"),
        exact(""),
        EmailRecipients::Domain("Example.com".into()),
        EmailRecipients::Domain("bücher.example".into()),
        EmailRecipients::Domain("192.0.2.1".into()),
        EmailRecipients::Domain("".into()),
        EmailRecipients::Domain("-example.com".into()),
    ] {
        assert!(to(unstored.clone()).is_none(), "{unstored:?}");
    }
}

#[test]
fn a_rule_prints_none_of_its_values() {
    let printed = format!("{:?}", shared_rule());
    for private in [
        "fixture@example.test",
        "gmail-work",
        "oauth:",
        "zoe@example.com",
        COMPUTER,
    ] {
        assert!(!printed.contains(private), "{printed}");
    }
}

#[test]
fn an_error_that_is_not_a_refusal_with_its_code_is_unconfirmed() {
    let rule = exact_rule();
    let malformed = [
        json!(null),
        json!({}),
        json!({"code": ""}),
        json!({"code": " "}),
        json!({"code": 5}),
        json!({"code": null, "message": "no"}),
        json!({"message": "no", "detail": {"field": "email.recipients.value"}}),
        json!("store_failure"),
        json!([{"code": "store_failure"}]),
    ];
    for error in malformed {
        for reply in [
            json!({ "error": error }),
            json!({ "result": { "error": error } }),
        ] {
            let outcome = rule.outcome(ok(&reply));
            assert_eq!(outcome, EmailAdded::Unconfirmed, "{reply}");
            assert!(outcome.owes_read(), "{reply}");
        }
    }
    // An error frame without its code says nothing certain either.
    assert_eq!(
        rule.outcome(module_error(&json!({"code": "", "message": "no"}))),
        EmailAdded::Unconfirmed
    );
    // A refusal with its code still reads as one, bare or wrapped.
    let refusal = json!({"code": "store_failure", "message": "no"});
    for reply in [
        json!({ "error": refusal }),
        json!({ "result": { "error": refusal } }),
    ] {
        assert_eq!(
            rule.outcome(ok(&reply)),
            EmailAdded::Refused(EmailRefusal::Rule(Refusal::Other)),
            "{reply}"
        );
    }
}

#[test]
fn an_answer_that_says_two_things_is_unconfirmed() {
    let records = records();
    let rule = exact_rule();
    let rules = records["rules_add"]["exact"]["reply"].clone();
    let refusal = json!({"code": "public_mail_domain", "message": "no"});
    // Each part on its own reads as itself.
    assert_eq!(
        rule.outcome(ok(&json!({ "result": rules }))),
        confirmed(&["plxe_fixture_exact"])
    );
    assert_eq!(
        rule.outcome(ok(&json!({ "result": { "outcome": "declined" } }))),
        EmailAdded::Refused(EmailRefusal::Rule(Refusal::Declined))
    );
    let mut with_error = rules.clone();
    with_error["error"] = refusal.clone();
    let mut with_outcome = rules.clone();
    with_outcome["outcome"] = json!("declined");
    let twice = [
        // Beside the management surface's result.
        (
            "an error beside a result",
            json!({ "result": rules, "error": refusal }),
        ),
        (
            "an outcome beside a result",
            json!({ "result": rules, "outcome": "declined" }),
        ),
        (
            "rules beside a result",
            json!({ "result": rules, "rules": rules["rules"] }),
        ),
        (
            "a null error beside a result",
            json!({ "result": rules, "error": null }),
        ),
        (
            "a refusal beside a result's rules",
            json!({ "result": { "error": refusal }, "rules": rules["rules"] }),
        ),
        // Inside one answer, bare or wrapped.
        ("an error beside rules", with_error.clone()),
        ("an outcome beside rules", with_outcome.clone()),
        (
            "a wrapped error beside rules",
            json!({ "result": with_error }),
        ),
        (
            "a wrapped outcome beside rules",
            json!({ "result": with_outcome }),
        ),
        (
            "a declined check beside a refusal",
            json!({ "outcome": "declined", "error": refusal }),
        ),
        ("a null error beside rules", {
            let mut both = rules.clone();
            both["error"] = Value::Null;
            both
        }),
        // A result that is no answer.
        ("a null result", json!({ "result": null })),
        (
            "a result that is a list",
            json!({ "result": rules["rules"] }),
        ),
    ];
    for (what, reply) in twice {
        let outcome = rule.outcome(ok(&reply));
        assert_eq!(outcome, EmailAdded::Unconfirmed, "{what}");
        assert!(outcome.owes_read(), "{what}");
    }
}

#[test]
fn a_lost_answer_logs_only_its_kind() {
    let rule = exact_rule();
    let lines = crate::log::capture(|| {
        for error in [
            CallError::OutcomeUnknown("lost while sending for zq-private-from@example.test".into()),
            CallError::NotSent("zq-private-account was not sent".into()),
            CallError::RouteDead(Box::new(ErrorBody::new(
                "zq-private-code",
                "zq-private-to@example.test",
            ))),
        ] {
            assert_eq!(rule.outcome(Err(error)), EmailAdded::Unconfirmed);
        }
        assert_eq!(
            rule.outcome(Err(CallError::StaleRouteHandle(RouteHandle::detached(
                1, 1
            )))),
            EmailAdded::NotSent
        );
    });
    assert_eq!(lines.len(), 4, "{lines:?}");
    for line in &lines {
        assert!(!line.contains("zq-private"), "{line}");
    }
    assert!(lines[0].contains("the outcome is unknown; may have been sent: true"));
    assert!(lines[3].contains("a stale route handle; may have been sent: false"));
}
