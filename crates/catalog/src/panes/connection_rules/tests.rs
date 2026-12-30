use serde_json::{Value, json};

use super::*;
use crate::wire::connection_rules::{decode_audit, decode_policies};

fn recorded_mail_actions() -> Listed {
    let records: serde_json::Value =
        serde_json::from_str(fixture!("email-send-v1.2/calls.json")).unwrap();
    let reply = &records["policies_list"]["reply"];
    let listed = listed_from(reply);
    assert_eq!(listed.policies.len(), 2);
    listed
}

#[test]
fn a_mail_send_policy_can_ask_or_block_but_not_allow() {
    let rows = action_rows(&recorded_mail_actions());
    let inspect = rows.iter().find(|row| row.action == "inspect").unwrap();
    assert_eq!(inspect.choices(), Effect::CHOICES);
    let send = rows
        .iter()
        .find(|row| row.action == "send_message")
        .unwrap();
    assert_eq!(send.choices(), [Effect::AskFirst, Effect::Block]);
    assert_eq!(send.shown, Some(Effect::AskFirst));
}

#[test]
fn a_mail_send_rule_cannot_allow_without_an_account_and_recipient() {
    let listed = recorded_mail_actions();
    let mut form = AddForm::new(Some(&listed));
    form.who = Some(Who::Alfonso("agent_demo".into()));
    let choices = what_choices(Some(&listed));
    assert_eq!(
        choices
            .iter()
            .map(|(id, _)| id.as_str())
            .collect::<Vec<_>>(),
        ["inspect", "*"]
    );
    form.what = "*".into();
    form.effect = RuleEffect::Allow;
    assert_eq!(
        form.sentence(Some(&listed), &|_| Some("Ada".into()), "")
            .as_deref(),
        Some("Ada may use every action except sending email.")
    );
    form.effect = RuleEffect::Deny;
    assert_eq!(
        form.sentence(Some(&listed), &|_| Some("Ada".into()), "")
            .as_deref(),
        Some("Ada may not use any action.")
    );
    assert_eq!(
        form.rule(Some(&listed), "").unwrap().effect,
        RuleEffect::Deny
    );
    form.what = "send_message".into();
    for effect in [RuleEffect::Deny, RuleEffect::Allow] {
        form.effect = effect;
        assert!(form.rule(Some(&listed), "").is_none());
        assert!(form.rule(Some(&listed), "zoe@example.com").is_none());
    }
}

#[test]
fn a_mail_send_does_not_inherit_general_authorization() {
    let mut list = recorded_mail_actions();
    let send = list.policies.iter_mut().find(|p| p.email_send).unwrap();
    send.setting = Some(Effect::Allow);
    for (reported, shown) in [
        (Effect::Allow, Effect::AskFirst),
        (Effect::Block, Effect::Block),
        (Effect::AskFirst, Effect::AskFirst),
    ] {
        list.policies
            .iter_mut()
            .find(|p| p.email_send)
            .unwrap()
            .in_force = Some(reported);
        let rows = action_rows(&list);
        assert_eq!(
            rows.iter()
                .find(|r| r.action == "send_message")
                .unwrap()
                .from,
            Some("Allowed by address, on an email\u{2019}s card. Permissions lists them.")
        );
        assert_eq!(
            rows.iter()
                .find(|r| r.action == "send_message")
                .unwrap()
                .shown,
            Some(shown)
        );
    }
    let records: Value = serde_json::from_str(fixture!("email-send-v1.2/calls.json")).unwrap();
    let reply = &records["refusals"]["policy_email_rule_required"]["reply"];
    let error = subc_client_rs::CallError::Module(serde_json::from_value(reply.clone()).unwrap());
    let refusal = crate::wire::connection_rules::set_reply(Err(error)).unwrap_err();
    assert_eq!(refusal, Refusal::EmailRuleRequired);
    assert_eq!(
        setting_line(&refusal),
        "Not changed. This tool sends email. You can allow that on the card of an email, or block the tool here."
    );
}

const OPS: &[u8] = include_bytes!("../../../../../fixtures/person-action-rules-v1.10/app-ops.json");

fn body(name: &str) -> Value {
    let all: Value = serde_json::from_slice(OPS).expect("the pinned sample");
    all[name]["reply"]["body"].clone()
}

fn listed_from(body: &Value) -> Listed {
    decode_policies(&serde_json::to_vec(body).unwrap()).unwrap()
}

/// The pinned settings and rules.
fn listed() -> Listed {
    listed_from(&body("policies_list"))
}

#[test]
fn unavailable_actions_never_enter_a_new_rule_but_saved_access_can_be_removed() {
    let rows: Value = serde_json::from_slice(include_bytes!(
        "../../../../../fixtures/person-action-rules-v1.10/unavailable-actions.json"
    ))
    .unwrap();
    let mut policies = rows["policies_list"]["reply"]["body"].clone();
    let listed = listed_from(&policies);
    let actions = action_rows(&listed);
    assert_eq!(actions.len(), 3);
    assert_eq!(actions[1].action, "send");
    assert_eq!(actions[1].from, Some("Unavailable · Saved setting: Allow"));
    assert_eq!(actions[1].choices(), [Effect::AskFirst, Effect::Block]);
    assert_eq!(actions[0].choices(), Effect::CHOICES);
    assert_eq!(actions[2].choices(), Effect::CHOICES);
    assert_eq!(
        what_choices(Some(&listed)),
        [
            ("inspect".into(), "Inspect".into()),
            ("*".into(), EVERY_ACTION.into())
        ]
    );
    let mut form = AddForm::new(Some(&listed));
    assert_eq!(form.what, "inspect");
    form.who = Some(Who::Any);
    for effect in [RuleEffect::Deny, RuleEffect::Allow] {
        form.effect = effect;
        form.what = "send".into();
        assert!(form.rule(Some(&listed), "bob@example.test").is_none());
        assert!(
            form.sentence(Some(&listed), &name, "bob@example.test")
                .is_none()
        );
        form.what = "*".into();
        assert_eq!(form.rule(Some(&listed), "").unwrap().action, "*");
    }
    for (effect, button) in [("deny", REMOVE), ("allow", REVOKE)] {
        policies["rules"][0]["effect"] = json!(effect);
        let row = rule_row(&listed_from(&policies).rules[0], &name);
        assert!(row.under.ends_with(" · Unavailable"));
        assert_eq!(row.button(), Some(button));
    }
    for setting in [Value::Null, json!("ask_first"), json!("block")] {
        policies["policies"][1]["setting"] = setting;
        let rows = action_rows(&listed_from(&policies));
        assert_eq!(
            rows.iter()
                .map(|row| row.action.as_str())
                .collect::<Vec<_>>(),
            ["inspect", "*"]
        );
    }
}

/// The pinned history's one call, changed by `change`.
fn entry(change: impl FnOnce(&mut Value)) -> Entry {
    let mut page = body("audit_list");
    change(&mut page["entries"][0]);
    decode_audit(&serde_json::to_vec(&page).unwrap())
        .unwrap()
        .entries
        .remove(0)
}

/// The sample's Alfonso is the fleet's Clio.
fn name(agent: &str) -> Option<String> {
    (agent == "agent-a").then(|| "Clio".to_owned())
}

#[test]
fn a_keys_row_opens_the_connection_that_uses_it() {
    let overview = crate::wire::connections::decode_overview(include_bytes!(
        "../../../../../fixtures/connections-app-v1.4/overview.json"
    ))
    .unwrap();
    let [brave]: [&Connection; 1] = connections_for(&overview, "apikey:brave:work")
        .try_into()
        .unwrap();
    assert_eq!(brave.connection_id, "brave");
    // Exa's connection names no key; Exa's search provider names it, with
    // Exa's key.
    let [exa]: [&Connection; 1] = connections_for(&overview, "apikey:exa").try_into().unwrap();
    assert_eq!(exa.connection_id, "exa");
    assert!(connections_for(&overview, "apikey:nothing").is_empty());
    let mut changed = overview.clone();
    let mut another = brave.clone();
    another.connection_id = "second".into();
    changed.connections.push(another.clone());
    assert_eq!(
        connections_for(&changed, "apikey:brave:work"),
        [brave, &another]
    );
    changed.connections.push(another);
    assert_eq!(connections_for(&changed, "apikey:brave:work"), [brave]);
}

/// The overviews recorded from Service Connections, each with the ids of
/// the connections that need no sign-in, in its order.
const RECORDED_OVERVIEWS: [(&str, &[u8], &[&str]); 8] = [
    (
        "connections-app-v1.4",
        include_bytes!("../../../../../fixtures/connections-app-v1.4/overview.json"),
        &["plugin-ck__linear"],
    ),
    (
        "connections-app-v1.13",
        include_bytes!("../../../../../fixtures/connections-app-v1.13/overview.json"),
        &["plugin-ck__linear", "plugin-ck__mcp"],
    ),
    (
        "connections-app-v1.13, two addresses",
        include_bytes!("../../../../../fixtures/connections-app-v1.13/overview-two-addresses.json"),
        &[],
    ),
    (
        "connections-app-v1.17",
        include_bytes!("../../../../../fixtures/connections-app-v1.17/overview.json"),
        &["plugin-ck__linear", "plugin-ck__mcp"],
    ),
    (
        "connections-app-v1.17, two addresses",
        include_bytes!("../../../../../fixtures/connections-app-v1.17/overview-two-addresses.json"),
        &[],
    ),
    (
        "connections-app-v1.17, enabled for",
        include_bytes!("../../../../../fixtures/connections-app-v1.17/overview-enabled-for.json"),
        &[
            "plugin-added__acme_files",
            "plugin-added__teamdocs",
            "plugin-ck__linear",
            "plugin-ck__notes",
        ],
    ),
    (
        "connections-local-mcp-v1.2",
        include_bytes!("../../../../../fixtures/connections-local-mcp-v1.2/overview.json"),
        &["plugin-added__acme_files"],
    ),
    (
        "connections-local-mcp-v1.6",
        include_bytes!("../../../../../fixtures/connections-local-mcp-v1.6/overview.json"),
        &["plugin-added__acme_files"],
    ),
];

fn ids(overview: &Overview) -> Vec<&str> {
    without_sign_in(overview)
        .into_iter()
        .map(|connection| connection.connection_id.as_str())
        .collect()
}

#[test]
fn the_recorded_overviews_give_the_connections_that_need_no_sign_in() {
    for (name, body, listed) in RECORDED_OVERVIEWS {
        let overview = crate::wire::connections::decode_overview(body).unwrap();
        assert_eq!(ids(&overview), listed, "{name}");
    }
}

/// Each state a connection's row has in the recordings, with the ones they
/// don't hold: whether a row in it that names no credential needs none.
const STATES: [(Option<&str>, bool); 9] = [
    (Some("active"), true),
    (Some("degraded"), true),
    (Some("pending"), false),
    (Some("auth_required"), false),
    (Some("revoked"), false),
    (Some("disabled"), false),
    (Some("not_added"), false),
    (Some("a state newer than this app"), false),
    (None, false),
];

#[test]
fn only_a_checked_connection_that_names_no_credential_needs_no_sign_in() {
    for (_, body, _) in RECORDED_OVERVIEWS {
        let body: Value = serde_json::from_slice(body).unwrap();
        for row in body["connections"].as_array().unwrap() {
            let state = row["state"].as_str();
            assert!(
                STATES.iter().any(|(known, _)| *known == state),
                "the recordings hold a state the table leaves out: {state:?}"
            );
        }
    }
    let row = |id: &str| json!({"connection_id": id, "credential": null, "state": "active"});
    let read = |connections: Value, search: Value| {
        let body = json!({"digest": "sha256:table", "connections": connections,
            "bots": [], "search": search});
        crate::wire::connections::decode_overview(&serde_json::to_vec(&body).unwrap()).unwrap()
    };
    let provider = |connection: &str, credential: Value| {
        json!({"provider": "exa", "connected": true, "connection_id": connection,
            "credential": credential, "monthly_limit": null, "used_this_month": null,
            "month_starts_again_ms": null})
    };
    // Each row stands between two that are always listed, so the order and
    // the rows around it are checked too.
    let between = |changed: Value, search: Value| {
        let overview = read(json!([row("first"), changed, row("last")]), search);
        let mut listed = ids(&overview);
        assert_eq!(listed.remove(0), "first");
        assert_eq!(listed.pop(), Some("last"));
        assert!(listed.is_empty() || listed == ["changed"], "{listed:?}");
        !listed.is_empty()
    };
    let with = |change: &dyn Fn(&mut Value)| {
        let mut row = row("changed");
        change(&mut row);
        row
    };
    for (state, needs_none) in STATES {
        for credential in [json!(null), json!("oauth:notes"), json!("")] {
            let row = with(&|row| {
                row["credential"] = credential.clone();
                match state {
                    Some(state) => row["state"] = json!(state),
                    None => {
                        row.as_object_mut().unwrap().remove("state");
                    }
                }
            });
            assert_eq!(
                between(row, json!([])),
                needs_none && credential.is_null(),
                "{state:?} with {credential}"
            );
        }
    }
    let unnamed = with(&|row| {
        row.as_object_mut().unwrap().remove("credential");
    });
    assert!(between(unnamed, json!([])), "a row that leaves it out");
    // What a search provider says of its connection's credential.
    for (provider, needs_none) in [
        (provider("changed", json!("apikey:exa")), false),
        (provider("changed", json!("")), false),
        (provider("changed", json!(null)), true),
        (provider("another", json!("apikey:exa")), true),
    ] {
        assert_eq!(
            between(row("changed"), json!([provider])),
            needs_none,
            "{provider}"
        );
    }
    // An id no dialog could open for sure.
    for id in ["", "  "] {
        assert!(!between(row(id), json!([])), "the id {id:?}");
    }
    let twice = read(json!([row("twice"), row("once"), row("twice")]), json!([]));
    assert_eq!(ids(&twice), ["once"]);
    let mut linked = row("twice");
    linked["credential"] = json!("oauth:notes");
    let twice = read(json!([linked, row("twice")]), json!([]));
    assert!(ids(&twice).is_empty(), "one of the two names a credential");
    // A program not added yet is no connection.
    let program = json!({"origin": "adapter", "kind": "local", "state": "not_added",
        "server": "acme-notes", "command": "notes", "args": [],
        "server_digest": format!("sha256:{}", "0".repeat(64))});
    let programs = read(json!([program]), json!([]));
    assert!(ids(&programs).is_empty());
}

#[test]
fn an_action_with_a_different_effect_does_not_claim_to_follow_other_actions() {
    let mut list = listed();
    let inspect = &mut list.policies[0];
    assert_eq!(inspect.setting, None);
    inspect.in_force = Some(Effect::AskFirst);
    let rows = action_rows(&list);
    assert_eq!(rows[0].shown, Some(Effect::AskFirst));
    assert_eq!(rows[0].from, None);
    assert_eq!(rows[1].from, Some(SAME_AS_OTHERS));
    assert_eq!(rows.last().unwrap().shown, Some(Effect::Block));
}

#[test]
fn each_action_shows_the_setting_in_force_and_where_it_comes_from() {
    let rows = action_rows(&listed());
    let shown: Vec<_> = rows
        .iter()
        .map(|row| (row.title.as_str(), row.from, row.shown))
        .collect();
    // The row called Other actions has its own setting, Block,
    // which every action without its own follows.
    assert_eq!(
        shown,
        [
            ("Inspect", Some(SAME_AS_OTHERS), Some(Effect::Block)),
            ("Navigate", Some(SAME_AS_OTHERS), Some(Effect::Block)),
            ("Send mail", Some(SAME_AS_OTHERS), Some(Effect::Block)),
            (OTHERS_SERVED, None, Some(Effect::Block)),
        ]
    );
    assert_eq!(rows[3].action, "*", "Other actions comes last");
}

/// The served title of the setting called Other actions.
const OTHERS_SERVED: &str = "Actions without their own setting";

#[test]
fn an_action_follows_its_default_when_other_actions_has_no_setting() {
    let mut page = body("policies_list");
    page["policies"][3]["setting"] = Value::Null;
    page["policies"][2]["setting"] = json!("allow");
    page["policies"][2]["in_force"] = json!("allow");
    page["policies"][0]["in_force"] = json!("allow");
    // The `*` row is served first: it still comes last.
    let star = page["policies"][3].take();
    page["policies"].as_array_mut().unwrap().remove(3);
    page["policies"].as_array_mut().unwrap().insert(0, star);
    let rows = action_rows(&listed_from(&page));
    let shown: Vec<_> = rows
        .iter()
        .map(|row| (row.title.as_str(), row.from, row.shown))
        .collect();
    assert_eq!(
        shown,
        [
            ("Inspect", Some(DEFAULT), Some(Effect::Allow)),
            ("Navigate", Some(DEFAULT), Some(Effect::Block)),
            ("Send mail", None, Some(Effect::Allow)),
            // Nothing is served for Other actions without its own setting.
            (OTHERS_SERVED, Some(DEFAULT), None),
        ]
    );
}

#[test]
fn the_served_title_names_the_action_and_its_name_stands_in_without_one() {
    // As pinned: every row, rule and call has its served title.
    let listed = listed();
    assert_eq!(action_rows(&listed)[2].title, "Send mail");
    assert_eq!(
        rule_row(&listed.rules[0], &name).under,
        "Any Fonso \u{b7} Send mail"
    );
    assert_eq!(
        entry_title(&entry(|_| {})),
        "Send mail \u{b7} bob@example.com"
    );

    // From a build that serves no title, the action's own name stands in;
    // the call's, which gives no name besides its label, by that label.
    let mut page = body("policies_list");
    for at in [2, 3] {
        page["policies"][at]
            .as_object_mut()
            .unwrap()
            .remove("title");
    }
    page["policies"][2]["action"] = json!("deliver");
    page["rules"][0].as_object_mut().unwrap().remove("title");
    let listed = listed_from(&page);
    let rows = action_rows(&listed);
    assert_eq!(rows[2].title, "Deliver", "the name, not the label `send`");
    assert_eq!(rows[3].title, OTHER_ACTIONS, "the design's words for `*`");
    assert_eq!(
        rule_row(&listed.rules[0], &name).under,
        "Any Fonso \u{b7} Send"
    );
    let called = entry(|entry| {
        entry.as_object_mut().unwrap().remove("title");
    });
    assert_eq!(entry_title(&called), "Send \u{b7} bob@example.com");
    assert_eq!(action_title(Some(""), "navigate"), "Navigate");
    // A server's whole description is no title, and the tool's name stands
    // in. Where that name is the same long text, its first words do.
    let paragraph = "Find real-world code examples from over a million public GitHub \
                     repositories to help answer programming questions.\n\nSearch for code.";
    assert_eq!(action_title(Some(paragraph), "search_code"), "Search code");
    assert_eq!(
        action_title(Some(paragraph), paragraph),
        "Find real-world code examples from over a million public GitHub repositories to\u{2026}"
    );
    assert_eq!(action_title(None, &"x".repeat(200)).chars().count(), 80);
}

#[test]
fn the_setting_menu_asks_to_verify_its_you_for_allow() {
    assert_eq!(effect_words(Effect::AskFirst), "Ask first");
    assert_eq!(effect_words(Effect::Allow), "Allow");
    assert_eq!(effect_words(Effect::Block), "Block");
    assert_eq!(effect_line(Effect::AskFirst), "You get a card each time");
    assert_eq!(effect_line(Effect::Allow), "Verify it\u{2019}s you to set");
    assert_eq!(effect_line(Effect::Block), "Always refused");
    assert!(
        settings_note().ends_with(
            "Allowing more can ask you to verify it\u{2019}s you; Block is saved at once."
        )
    );
}

/// Service Connections' recorded list with a "Don't allow" of two computers:
/// it stands without a button, because only Approvals takes it back.
#[test]
fn a_rule_that_counts_on_several_computers_is_changed_in_permissions() {
    let sample: Value =
        serde_json::from_str(fixture!("shared-dont-allow-v1/policies-list.json")).unwrap();
    let mut listed = decode_policies(&serde_json::to_vec(&sample["reply"]).unwrap()).unwrap();
    let rows: Vec<_> = (listed.rules.iter())
        .map(|rule| rule_row(rule, &|_| Some("Cedar".into())))
        .collect();
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[0].title, "press@example.com");
    assert_eq!(rows[0].under, "Any Fonso \u{b7} Send email");
    for row in &rows[..2] {
        assert_eq!((row.tag(), row.button()), (NOT_ALLOWED, None));
        assert_eq!(row.elsewhere, Some(SHARED));
    }
    // This computer's own permission, which the "Don't allow" stops.
    assert_eq!(
        (rows[2].tag(), rows[2].button(), rows[2].elsewhere),
        (ALLOWED, Some(REVOKE), None)
    );
    assert_eq!(
        rows[2].under,
        format!("Cedar \u{b7} Save_note \u{b7} {STOPPED}")
    );
    // A record that names several actions has `*` for them.
    listed.rules[1].action = "*".into();
    listed.rules[1].title = Some("Save or delete a note".into());
    let several = rule_row(&listed.rules[1], &|_| None);
    assert_eq!(several.title, "Save or delete a note");
}

/// An "Always allow" for one tool that counts on two computers stands in the
/// plugin's list as allowed, without a button either.
#[test]
fn an_allowed_tool_that_counts_on_several_computers_is_changed_in_permissions() {
    let sample: Value =
        serde_json::from_str(fixture!("shared-always-allow-v1.1/policies-list.json")).unwrap();
    let listed = decode_policies(&serde_json::to_vec(&sample["reply"]).unwrap()).unwrap();
    let [rule] = listed.rules.as_slice() else {
        panic!("one rule: {:?}", listed.rules.len());
    };
    let row = rule_row(rule, &|_| Some("Cedar".into()));
    assert_eq!((row.tag(), row.button()), (ALLOWED, None));
    assert_eq!(row.elsewhere, Some(SHARED));
}

#[test]
fn each_rule_reads_its_target_who_and_action() {
    let listed = listed();
    let rows: Vec<_> = listed
        .rules
        .iter()
        .map(|rule| rule_row(rule, &name))
        .collect();
    assert_eq!(rows[0].title, "Anyone at example.com");
    assert_eq!(
        (rows[0].tag(), rows[0].button()),
        (NOT_ALLOWED, Some(REMOVE))
    );
    assert_eq!(rows[1].title, "bob@example.com");
    // What nobody may do at example.com, bob@example.com can't be allowed.
    assert_eq!(
        rows[1].under,
        format!("Any Fonso \u{b7} Send mail \u{b7} {STOPPED}")
    );
    assert_eq!(rows[1].lead, Lead::Group);
    assert_eq!((rows[1].tag(), rows[1].button()), (ALLOWED, Some(REVOKE)));

    let mut rule = listed.rules[1].clone();
    rule.holder = Holder {
        kind: HolderKind::Agent,
        agent_id: Some("agent-a".into()),
        label: None,
    };
    rule.card_ref = Some("card-42".into());
    rule.stopped_by = None;
    rule.target.as_mut().unwrap().scope = Scope::Domain;
    rule.target.as_mut().unwrap().value = "example.com".into();
    let row = rule_row(&rule, &name);
    assert_eq!(row.title, "Anyone at example.com");
    assert_eq!(
        row.under,
        "Clio \u{b7} Send mail \u{b7} From your answer to a card"
    );
    assert_eq!(row.lead, Lead::Alfonso("agent-a".into()));

    rule.target = Some(crate::wire::connection_rules::Target {
        kind: "web.host".into(),
        scope: Scope::Domain,
        value: "example.com".into(),
    });
    assert_eq!(rule_row(&rule, &name).title, "Anywhere on example.com");
    rule.target = None;
    assert_eq!(rule_row(&rule, &name).title, "Every time");
    rule.action = "*".into();
    let every = rule_row(&rule, &name);
    assert_eq!(every.title, "Every action");
    assert_eq!(every.under, "Clio \u{b7} From your answer to a card");
}

#[test]
fn a_holder_the_fleet_doesnt_name_is_told_plainly() {
    let holder = |kind, agent: Option<&str>, label: Option<&str>| Holder {
        kind,
        agent_id: agent.map(str::to_owned),
        label: label.map(str::to_owned),
    };
    let none = |_: &str| None;
    assert_eq!(
        who(&holder(HolderKind::Agent, Some("x"), None), &none),
        "A Fonso"
    );
    assert_eq!(
        lead(&holder(HolderKind::Agent, Some("x"), None), &none),
        Lead::Group
    );
    assert_eq!(
        who(&holder(HolderKind::AnyLocal, None, None), &none),
        "Any Fonso"
    );
    assert_eq!(
        who(&holder(HolderKind::Paired, None, Some("Studio Mac")), &none),
        "Studio Mac"
    );
    assert_eq!(
        who(&holder(HolderKind::Module, None, None), &none),
        "A module"
    );
}

#[test]
fn rules_that_didnt_fit_are_counted_under_the_card() {
    assert_eq!(omitted(0), None);
    assert_eq!(
        omitted(3).as_deref(),
        Some("3 more rules aren\u{2019}t shown here. Permissions lists them all.")
    );
}

#[test]
fn every_row_of_the_reason_table_has_its_words() {
    let allowed = |rule: Option<&str>| {
        entry(|entry| {
            entry["verdict_code"] = json!("allowed");
            entry["rule_id"] = json!(rule);
        })
    };
    assert_eq!(why(&allowed(Some("plxr_1"))), Some("A rule allows it"));
    assert_eq!(why(&allowed(None)), None, "the sample's plain pass");
    for reason in ["action_request_created", "access_pending"] {
        let held = entry(|entry| {
            entry["verdict_code"] = json!("held");
            entry["reason_code"] = json!(reason);
        });
        assert_eq!(why(&held), Some("Waiting for your answer"), "{reason}");
        assert_eq!(mark(&held), Mark::Held);
    }
    for (reason, words) in [
        ("target_denied", "A rule says no"),
        ("policy_blocked", "Blocked by the setting"),
        ("consent_denied", "You declined"),
        ("policy_ask_first", "Couldn\u{2019}t ask you"),
        ("consent_unavailable", "Couldn\u{2019}t ask you"),
        ("approval_expired", "The card ran out"),
        ("approval_withdrawn", "The card was withdrawn"),
        ("sign_in_needed", "Not signed in"),
        ("connection_disabled", "The connection is off"),
        ("connection_revoked", "The connection is off"),
        ("connection_not_found", "The connection is off"),
        (
            "federated_pairing_ended",
            "The other computer is no longer paired",
        ),
        ("quota_exhausted", "Refused"),
    ] {
        // A refusal carries the rule that refused: it never reads as allowed.
        let refused = entry(|entry| {
            entry["verdict_code"] = json!("refused");
            entry["reason_code"] = json!(reason);
            entry["rule_id"] = json!("plxr_1");
        });
        assert_eq!(why(&refused), Some(words), "{reason}");
        assert_eq!(mark(&refused), Mark::Refused);
    }
    let unknown = entry(|entry| entry["verdict_code"] = json!("paused"));
    assert_eq!(mark(&unknown), Mark::Unknown);
    assert_eq!(why(&unknown), None);
}

/// Service Connections' recorded history with a card that ended without an
/// answer and one that was withdrawn. Its own sentence stands in their rows,
/// where today's rows say why, and the app's where it gives none.
#[test]
fn a_request_without_an_answer_and_a_withdrawn_one_say_so_in_the_services_sentence() {
    let body = recorded_plexus_0123_history();
    let read = |body: &Value| decode_audit(&serde_json::to_vec(body).unwrap()).unwrap();
    let at = 1_767_484_800_000 + 3_600_000;
    let under = |body: &Value| -> Vec<String> {
        let page = read(body);
        let rows = page.entries.iter();
        rows.map(|entry| entry_row(entry, &name, at, Zone::Utc).under)
            .collect()
    };
    assert_eq!(
        under(&body),
        [
            "Clio \u{b7} 00:00 \u{b7} The approval was withdrawn",
            "Clio \u{b7} 00:00 \u{b7} The approval expired",
            "Clio \u{b7} 00:00",
        ]
    );
    let facts = entry_facts(&read(&body).entries[1], &name, Zone::Utc);
    assert!(facts.contains(&Fact {
        label: "Verdict",
        value: "Refused \u{b7} The approval expired".into(),
    }));
    for nothing in [None, Some(Value::Null), Some(json!("  "))] {
        let mut body = body.clone();
        for entry in body["entries"].as_array_mut().unwrap() {
            let entry = entry.as_object_mut().unwrap();
            entry.remove("reason");
            entry.extend(nothing.clone().map(|reason| ("reason".into(), reason)));
        }
        assert_eq!(
            under(&body),
            [
                "Clio \u{b7} 00:00 \u{b7} The request was withdrawn.",
                "Clio \u{b7} 00:00 \u{b7} The request ended without an answer.",
                "Clio \u{b7} 00:00",
            ]
        );
    }
}

fn recorded_plexus_0123_history() -> Value {
    let all: Value = serde_json::from_str(fixture!(
        "plexus-0.1.23-pretag/person-action-rules-v1/app-ops.json"
    ))
    .unwrap();
    all["audit_list"]["reply"]["body"].clone()
}

/// Two calls wait, the person answers one of them, and the pages are read on
/// and then again from the top.
#[test]
fn plexus_0123_calls_that_asked_keep_their_row_when_they_end() {
    let all: Value = serde_json::from_str(fixture!(
        "plexus-0.1.23-pretag/person-action-rules-v1/history-of-calls-that-asked.json"
    ))
    .unwrap();
    let page = |name: &str| {
        let body = json!({"result": all[name]["reply"]});
        decode_audit(&serde_json::to_vec(&body).unwrap()).unwrap()
    };
    let rows = |state: &State| {
        state
            .entries()
            .iter()
            .map(|entry| {
                let row = entry_row(entry, &name, 1_798_000_000_000, Zone::Utc);
                let why = row.under.split(" · ").nth(2).map(str::to_owned);
                (row.id, row.mark, why)
            })
            .collect::<Vec<_>>()
    };
    let waits = Some("Waiting for your answer".to_owned());
    let declined = Some("You declined".to_owned());

    let mut state = State::new("shared");
    state.page_answered(true, Ok(page("first_page")));
    assert_eq!(
        rows(&state),
        [
            (9, Mark::Held, waits.clone()),
            (8, Mark::Held, waits.clone())
        ]
    );
    assert!(state.show_older());
    assert_eq!(
        state.take_reads().1,
        Some(Some(
            all["second_page_after_an_answer"]["request"]["params"]["cursor"].clone()
        ))
    );
    state.page_answered(false, Ok(page("second_page_after_an_answer")));
    assert_eq!(
        rows(&state)[2..],
        [
            (4, Mark::Refused, declined.clone()),
            (3, Mark::Allowed, None)
        ]
    );
    state.page_answered(true, Ok(page("first_page_again")));
    assert_eq!(
        rows(&state)[..2],
        [(9, Mark::Allowed, None), (8, Mark::Held, waits)]
    );

    let mut ended = State::new("shared");
    ended.page_answered(true, Ok(page("ended_without_an_answer")));
    assert_eq!(
        rows(&ended),
        [
            (12, Mark::Refused, Some("The card ran out".to_owned())),
            (9, Mark::Allowed, None),
            (8, Mark::Refused, Some("The card was withdrawn".to_owned())),
        ]
    );
}

#[test]
fn plexus_0123_history_keeps_one_row_as_a_call_changes_state() {
    let recording = recorded_plexus_0123_history();
    let entry = &recording["entries"][2];
    let read = |rows, cursor| {
        let body = json!({"result": {"entries": rows, "next_cursor": cursor}});
        decode_audit(&serde_json::to_vec(&body).unwrap()).unwrap()
    };
    let mut state = State::new("shared");
    // The recording does not cover every transition. Replay variants of one
    // recorded row, keeping its identity while only the decision changes.
    for (verdict, reason, badge, under, detail) in [
        (
            "held",
            "action_request_created",
            Mark::Held,
            "Clio · 00:00 · Waiting for your answer",
            "Held · Waiting for your answer",
        ),
        (
            "allowed",
            "approved_by_person",
            Mark::Allowed,
            "Clio · 00:00",
            "Allowed",
        ),
        (
            "refused",
            "consent_denied",
            Mark::Refused,
            "Clio · 00:00 · You declined",
            "Refused · You declined",
        ),
        (
            "refused",
            "approval_expired",
            Mark::Refused,
            "Clio · 00:00 · The card ran out",
            "Refused · The card ran out",
        ),
        (
            "refused",
            "approval_withdrawn",
            Mark::Refused,
            "Clio · 00:00 · The card was withdrawn",
            "Refused · The card was withdrawn",
        ),
        (
            "future_state",
            "approved_by_person",
            Mark::Unknown,
            "Clio · 00:00",
            "Not known",
        ),
    ] {
        let mut current = entry.clone();
        current["verdict_code"] = json!(verdict);
        current["reason_code"] = json!(reason);
        let first = read(vec![current], json!("older"));
        state.page_answered(true, Ok(first.clone()));
        state.page_answered(true, Ok(first));
        assert_eq!(state.entries().len(), 1, "{verdict}/{reason}");
        assert!(state.show_older());
        assert_eq!(state.take_reads().1, Some(Some(json!("older"))));
        // An overlapping page can still carry an earlier state of the call.
        let older = read(
            vec![entry.clone(), recording["entries"][0].clone()],
            Value::Null,
        );
        state.page_answered(false, Ok(older));
        let [shown, older] = state.entries() else {
            panic!("expected one current call and one older call: {verdict}/{reason}");
        };
        assert_ne!(shown.journal_id, older.journal_id);
        let row = entry_row(shown, &name, 1_767_488_400_000, Zone::Utc);
        assert_eq!(row.id, 6);
        assert_eq!(row.title, "Send mail · bob@example.com");
        assert_eq!(row.mark, badge, "{verdict}/{reason}");
        assert_eq!(row.under, under, "{verdict}/{reason}");
        assert!(entry_facts(shown, &name, Zone::Utc).contains(&Fact {
            label: "Verdict",
            value: detail.into(),
        }));
    }
}

#[test]
fn a_calls_title_names_its_one_target_or_counts_them() {
    let with = |targets: Value| entry(|entry| entry["targets"] = targets);
    assert_eq!(entry_title(&with(json!([]))), "Send mail");
    let mail = |value: &str| json!({ "kind": "email", "value": value, "rule_id": null });
    assert_eq!(
        entry_title(&with(json!([
            mail("a@example.com"),
            mail("b@example.com"),
            mail("c@example.com")
        ]))),
        "Send mail \u{b7} 3 addresses"
    );
    let site = |value: &str| json!({ "kind": "web.host", "value": value, "rule_id": null });
    assert_eq!(
        entry_title(&with(json!([site("example.com"), site("example.org")]))),
        "Send mail \u{b7} 2 sites"
    );
    assert_eq!(
        entry_title(&with(json!([site("example.com"), mail("a@example.com")]))),
        "Send mail \u{b7} 2 targets"
    );
}

#[test]
fn a_calls_row_says_who_when_and_why() {
    // The sample's call is at 00:00 UTC on 4 Jan 2026.
    let at = 1_767_484_800_000;
    let held = entry(|entry| {
        entry["verdict_code"] = json!("held");
        entry["ts"] = json!(at + (13 * 60 + 40) * 60_000);
    });
    let row = entry_row(&held, &name, at + 15 * 3_600_000, Zone::Utc);
    assert_eq!(
        row.under,
        "Clio \u{b7} 13:40 \u{b7} Waiting for your answer"
    );
    assert_eq!(row.title, "Send mail \u{b7} bob@example.com");
    let passed = entry(|_| {});
    let row = entry_row(&passed, &name, at + 30 * 3_600_000, Zone::Utc);
    assert_eq!(row.under, "Clio \u{b7} Yesterday 00:00");
    assert_eq!(row.mark, Mark::Allowed);
}

#[test]
fn an_opened_call_lists_its_facts() {
    let refused = entry(|entry| {
        entry["verdict_code"] = json!("refused");
        entry["reason_code"] = json!("target_denied");
        entry["targets"] = json!([
            { "kind": "email", "value": "a@example.com", "rule_id": "plxr_1" },
            { "kind": "email", "value": "ceo@example.com", "rule_id": null },
        ]);
    });
    let facts: Vec<_> = entry_facts(&refused, &name, Zone::Utc)
        .into_iter()
        .map(|fact| (fact.label, fact.value))
        .collect();
    assert_eq!(
        facts,
        [
            ("When", "4 Jan 00:00".to_owned()),
            ("Who", "Clio".into()),
            ("Action", "Send mail".into()),
            ("To", "a@example.com \u{b7} by a rule".into()),
            ("To", "ceo@example.com".into()),
            ("Verdict", "Refused \u{b7} A rule says no".into()),
            ("Code", "target_denied".into()),
        ]
    );
    let passed = entry(|_| {});
    let facts = entry_facts(&passed, &name, Zone::Utc);
    assert_eq!(
        facts.last().map(|fact| fact.value.as_str()),
        Some("Allowed")
    );
    assert!(!facts.iter().any(|fact| fact.label == "Code"));
}

#[test]
fn the_form_starts_on_allow_with_nobody_picked_and_the_first_action_with_targets() {
    let listed = listed();
    let form = AddForm::new(Some(&listed));
    assert_eq!(form.effect, RuleEffect::Allow);
    assert_eq!(form.who, None);
    assert_eq!(form.what, "navigate", "inspect names no targets");
    assert_eq!(form.kind(Some(&listed)), Some("web.host"));
    assert_eq!(form.placeholder(Some(&listed)), "Every site");
    assert_eq!(
        what_choices(Some(&listed)),
        [
            ("inspect".to_owned(), "Inspect".to_owned()),
            ("navigate".into(), "Navigate".into()),
            ("send".into(), "Send mail".into()),
            ("*".into(), EVERY_ACTION.into()),
        ]
    );
    assert_eq!(AddForm::new(None).what, "*");
}

#[test]
fn the_sentence_reads_what_will_be_saved() {
    let listed = listed();
    let listed = Some(&listed);
    let mut form = AddForm::new(listed);
    form.what = "send".into();
    assert_eq!(
        form.sentence(listed, &name, "example.com"),
        None,
        "no one picked"
    );
    assert_eq!(form.rule(listed, "example.com"), None);

    form.who = Some(Who::Alfonso("agent-a".into()));
    form.domain = true;
    assert_eq!(
        form.sentence(listed, &name, " example.com ").as_deref(),
        Some("Clio may send mail to anyone at example.com.")
    );
    assert_eq!(
        form.rule(listed, " example.com "),
        Some(NewRule {
            action: "send".into(),
            agent: Some("agent-a".into()),
            target: Some(("email".into(), Scope::Domain, "example.com".into())),
            effect: RuleEffect::Allow,
        })
    );
    form.domain = false;
    assert_eq!(
        form.sentence(listed, &name, "").as_deref(),
        Some("Clio may send mail."),
        "left empty, the rule covers every call"
    );
    assert_eq!(form.rule(listed, "").unwrap().target, None);

    form.effect = RuleEffect::Deny;
    assert_eq!(
        form.sentence(listed, &name, "ceo@example.com").as_deref(),
        Some("Clio may not send mail to ceo@example.com.")
    );
    form.who = Some(Who::Any);
    assert_eq!(
        form.sentence(listed, &name, "ceo@example.com").as_deref(),
        Some("No Fonso may send mail to ceo@example.com.")
    );
    assert_eq!(
        form.sentence(listed, &name, "").as_deref(),
        Some("No Fonso may send mail.")
    );

    form.what = "navigate".into();
    form.effect = RuleEffect::Allow;
    form.domain = true;
    assert_eq!(
        form.sentence(listed, &name, "example.com").as_deref(),
        Some("Any Fonso may navigate to anywhere on example.com.")
    );
    form.what = "inspect".into();
    assert_eq!(
        form.sentence(listed, &name, "ignored").as_deref(),
        Some("Any Fonso may use Inspect."),
        "an action with no words and no targets"
    );
    form.what = "*".into();
    assert_eq!(
        form.sentence(listed, &name, "").as_deref(),
        Some("Any Fonso may use every action.")
    );
    form.effect = RuleEffect::Deny;
    assert_eq!(
        form.sentence(listed, &name, "").as_deref(),
        Some("No Fonso may use any action.")
    );
}

#[test]
fn the_target_placeholder_explains_the_empty_field() {
    let mut listed = listed();
    let mut form = AddForm::new(Some(&listed));
    form.what = "send".into();
    assert_eq!(form.placeholder(Some(&listed)), "Every address");
    listed
        .policies
        .iter_mut()
        .find(|row| row.action == "send")
        .unwrap()
        .words = None;
    assert_eq!(form.placeholder(Some(&listed)), "Everyone");
}

#[test]
fn the_tick_names_complete_domains_without_judging_who_shares_them() {
    for (kind, typed, words, complete) in [
        (
            "email",
            " maya@example.com ",
            "Everyone at example.com",
            true,
        ),
        ("email", "gmail.com", "Everyone at gmail.com", true),
        ("email", "maya@example", "Everyone at this domain", false),
        ("email", "maya@", "Everyone at this domain", false),
        ("email", "example.", "Everyone at this domain", false),
        (
            "web.host",
            "https://example.com/a",
            "Everyone at example.com",
            true,
        ),
        ("web.host", "127.0.0.1", "Everyone at this domain", false),
    ] {
        assert_eq!(
            domain_tick(kind, typed),
            (words.to_owned(), complete),
            "{typed}"
        );
    }
}

#[test]
fn each_answer_to_adding_leaves_its_line() {
    let line = |answer, kind, value| add_line(&answer, kind, value);
    assert_eq!(line(Ok(Added::Added("r".into())), Some("email"), "x"), None);
    assert_eq!(
        line(Ok(Added::Unchanged), Some("email"), "x"),
        Some(AddLine::Quiet(ALREADY_THERE.into()))
    );
    assert_eq!(
        line(Err(Refusal::Declined), Some("email"), "x"),
        Some(AddLine::Danger(
            "Not added. Verifying it\u{2019}s you didn\u{2019}t complete.".into()
        ))
    );
    assert_eq!(
        line(Err(Refusal::CheckUnavailable), Some("email"), "x"),
        Some(AddLine::Danger(
            "Not added. This computer couldn\u{2019}t verify it\u{2019}s you.".into()
        ))
    );
    assert_eq!(
        line(
            Err(Refusal::StoppedByDeny),
            Some("email"),
            "bob@example.com"
        ),
        Some(AddLine::Danger(
            "Not added. A \u{201c}Don\u{2019}t allow\u{201d} that covers this is in force. \
             It has to go first."
                .into()
        ))
    );
    assert_eq!(
        setting_line(&Refusal::StoppedByDeny),
        "Not changed. A \u{201c}Don\u{2019}t allow\u{201d} that covers this is in force. It has \
         to go first."
    );
    assert_eq!(
        line(Err(Refusal::PublicMailDomain), Some("email"), "gmail.com"),
        Some(AddLine::Field(
            "Many people share gmail.com, so only an exact address can be allowed.".into()
        ))
    );
    assert_eq!(
        line(Err(Refusal::NotATarget), Some("email"), "invalid"),
        Some(AddLine::Field("This isn\u{2019}t an address.".into()))
    );
    assert_eq!(
        line(Err(Refusal::NotATarget), Some("web.host"), "invalid"),
        Some(AddLine::Field("This isn\u{2019}t a site.".into()))
    );
    assert_eq!(
        line(Err(Refusal::Other), Some("email"), "x"),
        Some(AddLine::Danger("Not added. Try again.".into()))
    );
    assert_eq!(
        setting_line(&Refusal::Declined),
        "Not changed. Verifying it\u{2019}s you didn\u{2019}t complete."
    );
    assert_eq!(
        setting_line(&Refusal::CheckUnavailable),
        "Not changed. This computer couldn\u{2019}t verify it\u{2019}s you."
    );
    assert_eq!(setting_line(&Refusal::Other), "Not changed. Try again.");
    assert_eq!(revoke_line(true), "Not revoked. Try again.");
    assert_eq!(revoke_line(false), "Not removed. Try again.");
}

#[test]
fn a_press_authorises_only_the_write_it_names() {
    let block = set_operation("shared", "send", Effect::Block);
    assert_eq!(block.kind, "policies.set");
    assert_ne!(block, set_operation("shared", "send", Effect::Allow));
    assert_ne!(block, set_operation("shared", "navigate", Effect::Block));
    assert_ne!(block, set_operation("shared2", "send", Effect::Block));
    let rule = NewRule {
        action: "send".into(),
        agent: None,
        target: None,
        effect: RuleEffect::Deny,
    };
    let add = add_operation("shared", &rule);
    assert_eq!(add.kind, "rules.add");
    let mut allow = rule.clone();
    allow.effect = RuleEffect::Allow;
    assert_ne!(add, add_operation("shared", &allow));
    let revoke = revoke_operation("plxr_fixture");
    assert_eq!(revoke.kind, "permissions.revoke");
    assert_ne!(revoke, revoke_operation("plxr_fixture_deny"));
}

fn page(entries: usize, from: i64, next: Option<&str>) -> Page {
    let entry = entry(|_| {});
    Page {
        entries: (0..entries as i64)
            .map(|at| Entry {
                journal_id: from - at,
                ..entry.clone()
            })
            .collect(),
        next_cursor: next.map(|cursor| json!(cursor)),
    }
}

#[test]
fn the_dialog_reads_once_then_again_after_a_write() {
    let mut state = State::new("shared");
    assert!(state.wants_read());
    assert_eq!(state.take_reads(), (true, Some(None)));
    assert!(!state.wants_read());
    assert_eq!(state.take_reads(), (false, None), "nothing twice");
    assert!(state.listed_answered(Ok(listed())));
    assert!(state.page_answered(true, Ok(page(1, 6, None))));
    assert!(!state.wants_read());

    // A failed read keeps what is held.
    state.read_again();
    assert_eq!(state.take_reads(), (true, None));
    assert!(state.listed_answered(Err("unreachable".into())));
    assert!(state.listed_failed);
    assert!(state.listed.is_some());
    // A read asked for while one is out follows it.
    state.read_again();
    state.take_reads();
    state.read_again();
    state.listed_answered(Ok(listed()));
    assert!(state.wants_read());
}

#[test]
fn show_older_adds_fifty_reading_the_next_page_when_needed() {
    let mut state = State::new("shared");
    state.take_reads();
    assert!(state.entries().is_empty());
    assert!(!state.has_older());
    state.page_answered(true, Ok(page(20, 100, Some("c-80"))));
    assert_eq!(state.entries().len(), FIRST);
    assert!(state.has_older());
    assert!(state.show_older());
    assert_eq!(
        state.entries().len(),
        20,
        "all held show, the next page is read"
    );
    assert!(state.reading_older());
    assert!(!state.show_older(), "not while the page is out");
    assert_eq!(state.take_reads(), (false, Some(Some(json!("c-80")))));
    state.page_answered(false, Ok(page(50, 80, None)));
    assert_eq!(state.entries().len(), FIRST + OLDER);
    assert!(state.has_older(), "15 held beyond those shown");
    assert!(state.show_older());
    assert_eq!(state.entries().len(), 70);
    assert!(!state.has_older());
    assert_eq!(state.take_reads(), (false, None));
}

#[test]
fn one_setting_at_a_time_and_a_declined_check_leaves_the_row() {
    let mut state = State::new("shared");
    state.take_reads();
    state.listed_answered(Ok(listed()));
    assert!(state.set_sending("send", 1));
    assert!(!state.set_sending("send", 2), "one press sends one write");
    assert!(state.set_sending("navigate", 3));
    assert!(
        !state.set_answered("send", 9, &Ok(())),
        "not this row's write"
    );
    assert!(state.set_answered("send", 1, &Err(Refusal::Declined)));
    assert_eq!(
        state.settings.get("send"),
        Some(&RowWrite::Refused(setting_line(&Refusal::Declined)))
    );
    assert!(!state.wants_read(), "nothing changed, nothing to read");
    assert_eq!(
        action_rows(state.listed.as_ref().unwrap())[2].shown,
        Some(Effect::Block),
        "the row stays as it was"
    );
    assert!(state.set_answered("navigate", 3, &Ok(())));
    assert!(!state.settings.contains_key("navigate"));
    assert!(
        state.wants_read(),
        "saved: read what Service Connections has"
    );
}

#[test]
fn a_removal_that_fails_says_so_on_its_row() {
    let mut state = State::new("shared");
    state.take_reads();
    state.listed_answered(Ok(listed()));
    assert!(state.revoke_sending("plxr_fixture_deny", 4));
    assert!(!state.revoke_sending("plxr_fixture_deny", 5));
    assert!(state.revoke_answered("plxr_fixture_deny", 4, &Err(Refusal::Other)));
    assert_eq!(
        state.revokes.get("plxr_fixture_deny"),
        Some(&RowWrite::Refused("Not removed. Try again.".into()))
    );
    assert!(state.revoke_sending("plxr_fixture", 6));
    assert!(state.revoke_answered("plxr_fixture", 6, &Ok(())));
    assert!(state.wants_read());
}

#[test]
fn adding_a_rule_goes_back_once_added_and_stays_with_its_line_otherwise() {
    let mut state = State::new("shared");
    state.take_reads();
    state.listed_answered(Ok(listed()));
    assert!(!state.add_sending(1, "x"), "the form isn't open");
    assert!(state.open_form());
    assert!(!state.open_form());
    state.form_mut().unwrap().what = "send".into();
    assert!(state.add_sending(1, "gmail.com"));
    assert!(!state.add_sending(2, "gmail.com"), "one at a time");
    assert_eq!(state.add_answered(9, &Ok(Added::Unchanged)), None);
    assert_eq!(
        state.add_answered(1, &Err(Refusal::PublicMailDomain)),
        Some(false)
    );
    assert_eq!(
        state.form().unwrap().line,
        Some(AddLine::Field(
            "Many people share gmail.com, so only an exact address can be allowed.".into()
        ))
    );
    state.form_mut().unwrap().edited();
    assert_eq!(state.form().unwrap().line, None);
    assert!(state.add_sending(3, "example.com"));
    assert_eq!(
        state.add_answered(3, &Ok(Added::Added("plxr_2".into()))),
        Some(true)
    );
    assert_eq!(state.view, View::Overview);
    assert!(state.wants_read(), "the new rule is read");
}

#[test]
fn the_keyboard_walks_one_list_top_to_bottom() {
    let mut state = State::new("shared");
    state.take_reads();
    state.listed_answered(Ok(listed()));
    state.page_answered(true, Ok(page(7, 10, None)));
    let stops = state.stops();
    assert_eq!(
        stops[..6],
        [
            Stop::Action("inspect".into()),
            Stop::Action("navigate".into()),
            Stop::Action("send".into()),
            Stop::Action("*".into()),
            Stop::AddRule,
            Stop::Rule("plxr_fixture_deny".into()),
        ]
    );
    assert_eq!(stops[7], Stop::Entry(10));
    assert_eq!(stops.last(), Some(&Stop::ShowOlder));
    assert_eq!(stops.len(), 4 + 1 + 2 + FIRST + 1);
    assert_eq!(step(&stops, None, 1), Some(Stop::Action("inspect".into())));
    assert_eq!(step(&stops, None, -1), Some(Stop::ShowOlder));
    assert_eq!(
        step(&stops, Some(&Stop::AddRule), 1),
        Some(Stop::Rule("plxr_fixture_deny".into()))
    );
    assert_eq!(
        step(&stops, Some(&Stop::Action("inspect".into())), -1),
        Some(Stop::Action("inspect".into())),
        "held at the top"
    );
    assert_eq!(step(&[], None, 1), None);
}
