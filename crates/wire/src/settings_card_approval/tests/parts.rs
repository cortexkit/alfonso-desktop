//! What a plan asks for besides changed settings: Approvals' own samples of
//! it as this desktop, a paired one and a phone are served it, and every
//! part this app has no words for, which keeps Approve off.

use super::*;
use crate::settings_card_approval::with_files_feature;

/// Every sample of a plan filed and then read with and without the feature.
const READ_BOTH_WAYS: [(&str, &str); 5] = [
    (
        "files-only",
        fixture!("config-plan-files-v1/files-only.json"),
    ),
    (
        "file-moved-between-folders",
        fixture!("config-plan-files-v1/file-moved-between-folders.json"),
    ),
    (
        "replaces-unreadable-settings-only",
        fixture!("config-plan-files-v1/replaces-unreadable-settings-only.json"),
    ),
    (
        "safety-level-custom-before",
        fixture!("config-plan-files-v1/safety-level-custom-before.json"),
    ),
    (
        "safety-level-unknown-before",
        fixture!("config-plan-files-v1/safety-level-unknown-before.json"),
    ),
];
/// The card with every part, as each app that declares the feature reads it.
const WITH: [&str; 6] = [
    fixture!("config-plan-files-v1/local-desktop-approve.json"),
    fixture!("config-plan-files-v1/local-desktop-decline.json"),
    fixture!("config-plan-files-v1/paired-desktop-approve.json"),
    fixture!("config-plan-files-v1/paired-desktop-decline.json"),
    fixture!("config-plan-files-v1/phone-approve.json"),
    fixture!("config-plan-files-v1/phone-decline.json"),
];
/// The same card for an app that doesn't.
const WITHOUT: [&str; 3] = [
    fixture!("config-plan-files-v1/local-desktop-without-feature.json"),
    fixture!("config-plan-files-v1/paired-desktop-without-feature.json"),
    fixture!("config-plan-files-v1/phone-without-feature.json"),
];

fn json_of(text: &str) -> Value {
    serde_json::from_str(text).unwrap()
}

/// The pending card each of a sample's reads returned: the list, the get and
/// the watch.
fn cards(sample: &Value) -> Vec<Value> {
    let reads = sample["operator_reads"].as_array().unwrap();
    assert!(!reads.is_empty());
    reads
        .iter()
        .map(|read| {
            [
                &read["reply"]["result"]["records"][0],
                &read["reply"]["result"],
                &read["item"]["card"],
            ]
            .into_iter()
            .find(|card| card["kind"] == KIND)
            .unwrap()
            .clone()
        })
        .collect()
}

/// Where `card` stands here while its samples' clock runs.
fn stands(card: &Value) -> Standing {
    let (_, registration) = sample();
    let card = read(card);
    standing(&Current {
        now_ms: 20_000,
        ..current(&card, &registration)
    })
}

fn unreadable(why: Unreadable) -> Standing {
    Standing::Phone(Refusal::Unreadable(why))
}

fn every_part() -> Value {
    cards(&json_of(WITH[0])).remove(0)
}

#[test]
fn a_card_with_every_part_can_be_approved_and_one_with_parts_left_out_only_declined() {
    for sample in WITH {
        for card in cards(&json_of(sample)) {
            assert_eq!(stands(&card), Standing::Ready);
        }
    }
    for sample in WITHOUT {
        for card in cards(&json_of(sample)) {
            assert_eq!(stands(&card), unreadable(Unreadable::Plan));
        }
    }
    for (name, sample) in READ_BOTH_WAYS {
        let cards = cards(&json_of(sample));
        let [with, without] = cards.as_slice() else {
            panic!("{name}: two reads")
        };
        assert_eq!(stands(with), Standing::Ready, "{name}");
        assert_eq!(stands(without), unreadable(Unreadable::Plan), "{name}");
    }
}

/// Approvals never shows a person a plan it refuses to take, so a card that
/// holds one is a card this app must not trust.
#[test]
fn no_filing_approvals_refuses_can_be_approved_here() {
    let samples = json_of(fixture!("config-plan-files-v1/refused-filings.json"));
    let filings = samples["filings"].as_array().unwrap();
    assert_eq!(filings.len(), 22);
    for filing in filings {
        let mut card = every_part();
        card["configPlan"] = filing["params"]["config_plan"].clone();
        let stands = stands(&card);
        assert!(
            matches!(stands, Standing::Phone(Refusal::Unreadable(_))),
            "{}: {stands:?}",
            filing["name"]
        );
    }
}

/// `value` in place of what stands at `at` in a plan, or as a new member
/// there.
fn put(at: &'static str, value: Value) -> impl Fn(&mut Value) {
    move |plan| {
        let (parent, name) = at.rsplit_once('/').unwrap();
        plan.pointer_mut(parent).unwrap()[name] = value.clone();
    }
}

fn refused(what: &str, change: &dyn Fn(&mut Value), why: Unreadable) {
    let mut card = every_part();
    change(&mut card["configPlan"]);
    assert_eq!(stands(&card), unreadable(why), "{what}");
}

#[test]
fn a_file_the_card_has_no_words_for_keeps_approve_off() {
    use Unreadable::{File, Project};
    let row = |name: &str, value: Value| {
        let name = name.to_owned();
        move |plan: &mut Value| plan["files"][0][&name] = value.clone()
    };
    for (what, name, value) in [
        ("an operation", "operation", json!("merge")),
        ("a scope", "scope", json!("computer")),
        ("a member", "mode", json!(1)),
        ("a blank folder", "folder", json!(" ")),
        ("a folder on two lines", "folder", json!("/a\n/b")),
        ("up a folder", "file", json!("a/../../b")),
        ("up a folder on Windows", "file", json!(r"a\..\b")),
        ("no module", "module_id", Value::Null),
    ] {
        refused(what, &row(name, value), File);
    }
    for operation in ["write", "adopt", "removed"] {
        refused(
            "a second row for one file",
            &|plan| {
                let mut again = plan["files"][0].clone();
                again["operation"] = operation.into();
                plan["files"].as_array_mut().unwrap().push(again);
            },
            File,
        );
    }
    refused(
        "an unnamed project",
        &row("scope_id", json!("other")),
        Project,
    );
    for id in ["other", "example-project"] {
        refused(
            "an unnamed workspace",
            &|plan| plan["files"][1]["scope_id"] = id.into(),
            Project,
        );
    }
    for (what, projects) in [
        ("no name", json!(["other"])),
        ("twice", json!(["example-project", "example-project"])),
        ("not a list", json!("example-project")),
        ("null", Value::Null),
    ] {
        refused(what, &put("/affected_projects", projects), Project);
    }
}

#[test]
fn a_level_or_an_unreadable_file_the_card_cant_tell_keeps_approve_off() {
    use Unreadable::{Apply, Change, Plan, Replaced, SafetyLevel};
    for (what, at, value, why) in [
        (
            "new level",
            "/safety_level/new",
            json!("strict"),
            SafetyLevel,
        ),
        (
            "old level",
            "/safety_level/old",
            json!("strict"),
            SafetyLevel,
        ),
        (
            "new custom",
            "/safety_level/new",
            json!("custom"),
            SafetyLevel,
        ),
        ("a member", "/safety_level/why", json!("x"), SafetyLevel),
        (
            "a backup",
            "/replaces_unreadable_settings/backup",
            json!("x"),
            Replaced,
        ),
        (
            "no module",
            "/replaces_unreadable_settings/module_id",
            Value::Null,
            Replaced,
        ),
        (
            "a reordered path",
            "/replaces_unreadable_settings/path",
            json!("/a\u{202e}b"),
            Replaced,
        ),
        (
            "a review with nothing to review",
            "/apply/review",
            json!({"supervisor_reconcile": true}),
            Apply,
        ),
        ("a member of the plan", "/launch_manifests", json!([]), Plan),
    ] {
        refused(what, &put(at, value), why);
    }

    // An unreadable file needs neither a path nor a sentence of its own.
    let mut card = every_part();
    card["configPlan"]["replaces_unreadable_settings"] = json!({"module_id": "example-module"});
    card["configPlan"]["affected_projects"] = json!(["example-project"]);
    assert_eq!(stands(&card), Standing::Ready);
    // A level's settings are what it changes: alone it changes nothing.
    let plan = &mut card["configPlan"];
    for part in ["files", "replaces_unreadable_settings", "affected_projects"] {
        plan.as_object_mut().unwrap().remove(part);
    }
    plan["changes"] = json!([]);
    assert_eq!(stands(&card), unreadable(Change));
}

/// A workspace whose name isn't known yet may still get one, so the card
/// waits rather than sending the person to the phone.
#[test]
fn a_card_waits_for_its_workspaces_name() {
    let (_, registration) = sample();
    let card = read(&every_part());
    let on = Current {
        now_ms: 20_000,
        workspace_name: &|_| None,
        naming: true,
        ..current(&card, &registration)
    };
    assert_eq!(standing(&on), Standing::Registration(LocalState::Reading));
    assert!(card.plan.as_ref().unwrap().needs_names());
}

fn plan_of(case: &str) -> Value {
    later_case(case)["card"]["consent_request_params"]["config_plan"].clone()
}

/// The card of the core service's own file, with `row`'s members in place of
/// the sample's.
fn own(row: &Value) -> Value {
    let mut card = every_part();
    card["configPlan"] = plan_of("core_service_port");
    let change = &mut card["configPlan"]["policy_changes"][0];
    for (name, value) in row.as_object().unwrap() {
        change[name] = value.clone();
    }
    card
}

fn hidden(digit: &str) -> Value {
    json!({"kind": "redacted", "redacted": true, "digest": format!("sha256:{}", digit.repeat(64))})
}

#[test]
fn each_member_that_differs_in_the_own_settings_is_told_by_name() {
    let card = own(&json!({
        "old": {"port": 4100, "tls": {"mode": "off", "token": hidden("0")}, "gone": 1},
        "new": {"port": 4200, "tls": {"mode": "on", "token": hidden("1")}, "came": null,
                "hosts": {"a.b": 1}},
    }));
    assert_eq!(stands(&card), Standing::Ready);
    let card = read(&card);
    let changes = card.plan.as_ref().unwrap().parts().own.clone().unwrap();
    let names: Vec<_> = changes
        .iter()
        .map(|one| (&*one.name, one.old.is_some(), one.new.is_some()))
        .collect();
    assert_eq!(
        names,
        [
            ("came", false, true),
            ("gone", true, false),
            ("hosts", false, true),
            ("port", true, true),
            ("tls.mode", true, true),
            ("tls.token", true, true),
        ]
    );
    // Only comments, with or without the note that says so.
    let mut only = own(&json!({"old": {}, "new": {}, "reason": "No value in it changes."}));
    assert_eq!(stands(&only), Standing::Ready);
    let row = only["configPlan"]["policy_changes"][0].as_object_mut();
    row.unwrap().remove("reason");
    assert_eq!(stands(&only), Standing::Ready);
}

#[test]
fn own_settings_the_card_cant_tell_whole_keep_approve_off() {
    let one = hidden("0");
    for (what, row) in [
        (
            "a member that stays",
            json!({"old": {"a": 1, "b": 2}, "new": {"a": 1, "b": 3}}),
        ),
        ("nothing differs", json!({"old": {"a": 1}, "new": {"a": 1}})),
        (
            "one number written twice",
            json!({"old": {"a": 1}, "new": {"a": 1.0}}),
        ),
        ("a side that isn't a file", json!({"old": null})),
        (
            "a dot in a name",
            json!({"old": {"a.b": 1}, "new": {"a.b": 2}}),
        ),
        (
            "an unseen name",
            json!({"old": {}, "new": {"a\u{200b}": 2}}),
        ),
        (
            "one hidden value twice",
            json!({"old": {"a": one}, "new": {"a": one}}),
        ),
        ("a side hidden whole", json!({"old": {}, "new": one})),
        (
            "a value hidden inside another",
            json!({"old": {}, "new": {"a": [one]}}),
        ),
        ("a blank value", json!({"new": {"port": " "}})),
        ("another kind", json!({"kind": "declaration"})),
        ("a module", json!({"module_id": "example-module"})),
        ("another reason", json!({"reason": "It also opens a port."})),
        (
            "the wrong note",
            json!({"reason": "No value in it changes."}),
        ),
    ] {
        assert_eq!(
            stands(&own(&row)),
            unreadable(Unreadable::OwnSettings),
            "{what}"
        );
    }
    let mut twice = own(&json!({}));
    let rows = twice["configPlan"]["policy_changes"]
        .as_array_mut()
        .unwrap();
    rows.push(rows[0].clone());
    assert_eq!(stands(&twice), unreadable(Unreadable::OwnSettings));

    // The card says that modules may restart exactly when the plan does.
    let modules = plan_of("module_restart")["apply"]["modules"].clone();
    for (what, name, value) in [
        ("no review", "review", Value::Null),
        (
            "a review undone",
            "review",
            json!({"supervisor_reconcile": false}),
        ),
        (
            "more review",
            "review",
            json!({"supervisor_reconcile": true, "stop": true}),
        ),
        ("a module", "modules", modules),
    ] {
        let mut card = own(&json!({}));
        card["configPlan"]["apply"][name] = value;
        assert_eq!(stands(&card), unreadable(Unreadable::Apply), "{what}");
    }
}

/// Every answer declares what the samples' answers do, with the second
/// feature and, while it is switched off, without it.
#[test]
fn an_answer_declares_the_second_feature_only_while_it_is_on() {
    assert_eq!(
        features(),
        ["config-plan", "config-plan-files"],
        "on in the app"
    );
    let sent = |sample: &str| json_of(sample)["answer"]["params"].clone();
    let card = read(&every_part());
    let (approve, mut decline) = (sent(WITH[0]), sent(WITH[1]));
    // A decline goes unsigned, which Approvals takes on either route.
    decline.as_object_mut().unwrap().remove("statement");
    decline.as_object_mut().unwrap().remove("signature_b64url");
    let answers = || {
        let signed = AnswerRequest::signed_settings(
            &card,
            approve["statement"].as_str().unwrap(),
            approve["signature_b64url"].as_str().unwrap(),
            Arc::new(()),
        );
        let declined = AnswerRequest::new(&card, "decline", Vec::new()).unwrap();
        [params(&signed), params(&declined)]
    };
    for answer in with_files_feature(false, answers) {
        assert_eq!(answer["clientFeatures"], json!(["config-plan"]));
    }
    let on = with_files_feature(true, answers);
    assert_eq!(on, [approve.clone(), decline]);
}
