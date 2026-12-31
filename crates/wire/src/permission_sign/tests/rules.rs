//! What is signed for a rule that counts on all of the person's computers,
//! over Service Connections' recorded exchanges.

use super::*;
use crate::permission_sign::rules::{Answer, Wanted, read};
use crate::permission_sign::samples::rules::{
    CEDAR, CONNECTION, MAIL, NOW as RECORDED_AT, TOOL, answer_for, as_received, edited,
    recorded as exchange, reply,
};
use crate::wire::connection_rules::{
    self as wire, Added, NewRule, NotTaken, Refusal as Refused, RuleEffect, Scope,
};
use crate::wire::permissions::{Grant, InventoryRead, list_outcome};

fn wanted() -> Wanted {
    Wanted {
        connection: CONNECTION.into(),
        plugin: Some(MAIL.into()),
        fonso: Some(Fonso {
            id: CEDAR.into(),
            name: Some("Cedar".into()),
        }),
        rule: NewRule {
            action: TOOL.into(),
            agent: Some(CEDAR.into()),
            target: None,
            effect: RuleEffect::Allow,
        },
    }
}

fn asked(wanted: &Wanted, reply: &Value) -> Answer {
    read(wanted, EPOCH, as_received(reply).as_deref())
}

fn permission(reply: &Value) -> Arc<Prepared> {
    match asked(&wanted(), reply) {
        Answer::Permission(prepared) => Arc::from(prepared),
        other => panic!("a permission to sign, not {other:?}"),
    }
}

fn now(registration: &Registration) -> Current<'_> {
    Current {
        inventory: None,
        registration,
        epoch: Some(EPOCH),
        vault_lifts: false,
        second_key: None,
        now_ms: RECORDED_AT,
    }
}

fn params(request: &crate::wire::Request) -> Value {
    let body: Value = serde_json::from_slice(&request.2).unwrap();
    json!({"method": body["method"], "params": body["params"]})
}

#[test]
fn a_rule_is_asked_shown_signed_added_and_published_as_recorded() {
    let prepare = exchange("prepare-tool");
    let rule = wanted().rule;
    assert_eq!(
        params(&wire::prepare_rule(CONNECTION, &rule)),
        prepare["request"]
    );
    let prepared = permission(&prepare["reply"]);
    let [record] = prepared.records.as_slice() else {
        panic!("one record")
    };
    let words: Vec<_> = record.lines.iter().map(|line| line.words.clone()).collect();
    let served = &prepare["reply"]["result"];
    assert_eq!(json!(words), served["records"][0]["lines"]);

    // The samples' key is known by its fingerprint alone, so its recorded
    // signature stands for the person's.
    let add = exchange("add-tool");
    let container = &add["request"]["params"]["container_b64url"];
    let read: Value = serde_json::from_slice(&decoded(container)).unwrap();
    let fingerprint = read["signer"]["fingerprint"].as_str().unwrap().to_owned();
    let unsigned = unsigned_over(&[&record.signed], None, fingerprint).unwrap();
    let signature = decoded(&read["signature"]);
    let publication = publish::Publication::new(&prepared, &unsigned, &signature).unwrap();
    assert_eq!(json!(publication.containers()), json!([container]));
    assert!(publication.plugins().is_empty(), "no plugin is turned on");
    assert_eq!(
        publication.params(),
        json!({"containers_b64url": [container], "subject_names": served["subject_names"]})
    );
    let sent = wire::add_signed_rule(CONNECTION, &rule, container.as_str().unwrap());
    assert_eq!(params(&sent), add["request"]);
}

#[test]
fn one_press_names_the_request_the_record_and_the_key_and_signs_once() {
    let prepared = permission(&exchange("prepare-tool")["reply"]);
    let registration = registration();
    let current = now(&registration);
    let review = Review::of(&prepared, &current).unwrap();
    let operation = review.operation();
    assert_eq!(operation.kind, "rules.add_for_all");
    let request = wanted().rule.params(CONNECTION).to_string();
    assert!(operation.target.contains(&request), "{operation:?}");
    let digest = prepared.records[0].signed.digest();
    let key = hex::encode(super::key().fingerprint());
    for named in [digest, key.as_str()] {
        assert!(operation.choice.contains(named), "{operation:?}");
    }
    let (mut gate, at) = pressed(operation);
    let opening = Arc::new(());
    let job = start(&current, &prepared, &review, &opening, &mut gate, at).unwrap();
    let pen = Pen::default();
    let result = job.run(&pen);
    assert_eq!(pen.signed.borrow().len(), 1);
    let publication = signed(&current, Some((&prepared, &opening)), result).unwrap();
    assert_eq!(publication.containers().len(), 1);
    // The press is used up.
    assert!(start(&current, &prepared, &review, &opening, &mut gate, at).is_err());
}

#[test]
fn a_permission_for_anything_else_is_never_shown() {
    let nothing = |wanted: &Wanted, reply: &Value, why: &str| {
        assert_eq!(asked(wanted, reply), Answer::Nothing, "{why}");
    };
    let id = "0c".repeat(16);
    let good = answer_for(CEDAR, TOOL, MAIL, "Mail", &id);
    assert!(matches!(asked(&wanted(), &good), Answer::Permission(_)));
    nothing(
        &wanted(),
        &answer_for("agent_oak", TOOL, MAIL, "Mail", &id),
        "another Fonso's",
    );
    nothing(
        &wanted(),
        &answer_for(CEDAR, "delete_note", MAIL, "Mail", &id),
        "another tool's",
    );
    nothing(
        &wanted(),
        &answer_for(CEDAR, TOOL, "@example/plugin-post", "Post", &id),
        "another plugin's",
    );
    let more = edited("prepare-tool", |payload, _, _| {
        let mut more = payload["rows"][0].clone();
        more["subject"]["id"] = "@example/plugin-post".into();
        payload["rows"].as_array_mut().unwrap().push(more);
    });
    nothing(&wanted(), &more, "a row too many");
    let more = edited("prepare-tool", |payload, _, _| {
        let actions = payload["rows"][0]["actions"].as_array_mut().unwrap();
        let mut more = actions[0].clone();
        more["id"] = "tool.unasked:send_all".into();
        actions.push(more);
    });
    nothing(&wanted(), &more, "a tool too many");
    let mut twice = good.clone();
    let records = twice["result"]["records"].as_array_mut().unwrap();
    records.push(records[0].clone());
    nothing(&wanted(), &twice, "two records");
    for email in ["prepare-email", "prepare-email-two-accounts"] {
        nothing(&wanted(), &exchange(email)["reply"], "sending email");
    }

    let of = |change: fn(&mut Wanted)| {
        let mut wanted = wanted();
        change(&mut wanted);
        wanted
    };
    nothing(&of(|it| it.plugin = None), &good, "a plugin nobody knows");
    nothing(&of(|it| it.fonso = None), &good, "a rule for every Fonso");
    nothing(&of(|it| it.rule.action = "*".into()), &good, "every tool");
    let to = |it: &mut Wanted| {
        it.rule.target = Some(("email".into(), Scope::Exact, "anna@example.com".into()));
    };
    nothing(&of(to), &good, "a tool with one address only");
    nothing(&of(|it| it.rule.effect = RuleEffect::Deny), &good, "a no");
}

#[test]
fn without_a_permission_the_answer_says_why() {
    let of = |name: &str| read(&wanted(), EPOCH, reply(name).as_deref());
    assert_eq!(of("prepare-stays-here"), Answer::StaysHere(None));
    let until = "prepare-stays-here-until";
    assert_eq!(of(until), Answer::StaysHere(Some(1_800_000_060_001)));
    for no_time in [json!("1800000060001"), json!(1.5), json!({}), Value::Null] {
        let mut reply = exchange(until)["reply"].clone();
        reply["result"]["from_ms"] = no_time;
        assert_eq!(asked(&wanted(), &reply), Answer::StaysHere(None));
    }
    assert_eq!(of("prepare-only-this-computer"), Answer::Nothing);
    let by_code = |code: &str| {
        let frame = json!({"code": code, "message": "no"});
        let body = json!({"error": frame.clone()});
        let answer = asked(&wanted(), &frame);
        assert_eq!(answer, asked(&wanted(), &body), "{code}, in a body");
        answer
    };
    assert_eq!(by_code("unknown_method"), Answer::Nothing);
    for (code, refusal) in [
        ("stopped_by_deny", Refused::StoppedByDeny),
        ("action_unavailable", Refused::ActionUnavailable),
        ("invalid_target_value", Refused::NotATarget),
        ("public_mail_domain", Refused::PublicMailDomain),
        ("email_rule_required", Refused::EmailRuleRequired),
        ("another_code", Refused::Other),
    ] {
        assert_eq!(by_code(code), Answer::Refused(refusal), "{code}");
    }
    let lost = CallError::OutcomeUnknown("lost".into());
    assert_eq!(read(&wanted(), EPOCH, Err(&lost)), Answer::Nothing);
}

#[test]
fn each_answer_to_a_signed_rule_says_what_follows() {
    let of = |name: &str| wire::signed_add_reply(reply(name));
    let id = exchange("add-tool")["reply"]["rule_id"].clone();
    assert_eq!(
        of("add-tool"),
        Ok(Added::Added(id.as_str().unwrap().to_owned()))
    );
    assert_eq!(of("add-tool-again"), Ok(Added::Unchanged));
    let other = exchange("add-tool-other-record");
    assert_eq!(other["reply"]["rule_id"], id);
    assert_ne!(
        other["request"]["params"]["container_b64url"],
        exchange("add-tool")["request"]["params"]["container_b64url"]
    );
    assert_eq!(of("add-tool-other-record"), Ok(Added::Unchanged));
    assert_eq!(of("add-tool-taken-away"), Err(NotTaken::Changed));
    assert_eq!(of("add-grant-changed"), Err(NotTaken::Changed));
    assert_eq!(
        of("add-stopped-by-deny"),
        Err(NotTaken::Refused(Refused::StoppedByDeny))
    );
    for code in ["signer_unknown", "resync_pending", "state_full"] {
        let frame = json!({"code": code, "message": "", "detail": {"retryable": true}});
        for reply in [frame.clone(), json!({ "error": frame })] {
            let answer = wire::signed_add_reply(as_received(&reply));
            assert_eq!(answer, Err(NotTaken::NotYet), "{code}");
        }
        let final_one = json!({"code": code, "message": ""});
        assert_eq!(
            wire::signed_add_reply(as_received(&final_one)),
            Err(NotTaken::Refused(Refused::Other)),
            "{code} without the mark"
        );
    }
    for lost in [
        Err(CallError::OutcomeUnknown("lost".into())),
        Err(crate::wire::no_link()),
        Ok(b"not json".to_vec()),
        Ok(b"{}".to_vec()),
    ] {
        assert_eq!(wire::signed_add_reply(lost), Err(NotTaken::Unanswered));
    }
}

#[test]
fn a_plain_add_reply_does_not_confirm_a_signed_rule() {
    for (name, shared) in [("add-tool", None), ("add-tool-again", Some(false))] {
        let mut reply = exchange(name)["reply"].clone();
        reply.as_object_mut().unwrap().remove("shared");
        if let Some(shared) = shared {
            reply["shared"] = json!(shared);
        }
        assert!(wire::add_reply(as_received(&reply)).is_ok());
        assert_eq!(
            wire::signed_add_reply(as_received(&reply)),
            Err(NotTaken::Unanswered)
        );
    }
}

/// Service Connections sends its own rows; Approvals wraps them in the list
/// of modules that the desktop reads.
fn rows(grants: Value) -> Vec<Grant> {
    let reply = json!({"result": {
        "version": "v",
        "modules": [{"module": "plexus", "status": "ok", "grants": grants}],
    }});
    let (read, _) = list_outcome(Ok(serde_json::to_vec(&reply).unwrap())).unwrap();
    match read {
        InventoryRead::Full(inventory) => inventory.grants,
        InventoryRead::Unchanged { .. } => panic!("a list"),
    }
}

/// The app has no form for a permission to send email yet. These are read so
/// that a change of their form is noticed: the rows that adding answers with
/// are those of the Permissions page.
#[test]
fn the_recorded_rows_of_an_email_permission_are_those_of_the_page() {
    let tools = rows(exchange("permissions-list")["reply"]["result"]["grants"].clone());
    assert_eq!(tools.len(), 1);
    assert_eq!(
        tools[0].scope,
        "Cedar may use “Save note” in Mail without asking"
    );
    let page = rows(exchange("email-permissions-list")["reply"]["result"]["grants"].clone());
    assert_eq!(page.len(), 3);
    for name in ["add-email", "add-email-again"] {
        let added = rows(exchange(name)["reply"]["rules"].clone());
        let says: Vec<_> = added.iter().map(|row| row.scope.as_str()).collect();
        assert_eq!(
            says,
            [
                "Cedar may send email from work@example.com to anyone at example.org",
                "Cedar may send email from me@example.com to anyone at example.org",
            ],
            "{name}: a row for each account, as they were asked for"
        );
        for row in &added {
            assert!(page.contains(row), "{name}: {}", row.id);
        }
    }
}

#[test]
fn the_rule_and_kept_permissions_keep_their_scope_in_the_new_lists() {
    let fixtures = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures");
    let read = |folder: &str, file: &str| {
        let body = std::fs::read(fixtures.join(folder).join(file)).unwrap();
        let exchange: Value = serde_json::from_slice(&body).unwrap();
        rows(exchange["reply"]["result"]["grants"].clone())
    };
    for (before, current, files) in [
        (
            "rules-prepare-v1.1",
            "rules-prepare-v1",
            &["permissions-list.json"][..],
        ),
        (
            "keep-permissions-v1",
            "keep-permissions-v1",
            &[
                "list-before.json",
                "list-after.json",
                "move-list-before.json",
                "move-list-after.json",
            ][..],
        ),
    ] {
        for file in files {
            let old = read(before, file);
            let new = read(&format!("plexus-0.1.23-pretag/{current}"), file);
            assert!(!old.is_empty());
            assert_eq!(old.len(), new.len(), "{file}");
            for (older, latest) in old.iter().zip(&new) {
                assert_eq!(older.id, latest.id, "{file}");
                assert_eq!(older.holder, latest.holder, "{file}");
                assert_eq!(older.shared, latest.shared, "{file}");
                assert_eq!(older.waiting, latest.waiting, "{file}");
                assert!(latest.plugin.is_some(), "{file}: {}", latest.id);
            }
        }
    }
}
