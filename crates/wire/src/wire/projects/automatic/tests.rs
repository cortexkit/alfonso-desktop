use super::*;
use crate::wire::conn::Reach;
use crate::wire::projects::{WRITE_WAIT, kinds, update_check::installed_reply};

const SWITCH: &[u8] =
    include_bytes!("../../../../../../fixtures/catalog-auto-updates-v1/switch.json");
const INVENTORY: &[u8] =
    include_bytes!("../../../../../../fixtures/catalog-auto-updates-v1/inventory.json");

#[derive(Deserialize)]
struct Exchange {
    case: String,
    request_bytes: String,
    outcome: String,
    reply_bytes: String,
}

fn exchanges(bytes: &[u8]) -> Vec<Exchange> {
    serde_json::from_slice(bytes).unwrap()
}

fn current(value: &Value) -> Option<Setting> {
    let data = json!({"result":{"auto_updates":value,"packages":[]}});
    installed_reply(&serde_json::to_vec(&data).unwrap())
        .unwrap()
        .automatic
}

#[test]
fn switch_recordings_bind_the_registry_even_at_position_zero() {
    let mut reads = 0;
    let mut successes = 0;
    let mut refusals = 0;
    let mut omitted = 0;
    let mut initial = None;
    let mut shared = None;
    for row in exchanges(SWITCH) {
        let name = row.case.as_str();
        let request: Value = serde_json::from_str(&row.request_bytes).unwrap();
        let body = row.reply_bytes.as_bytes();
        let wire: Value = serde_json::from_slice(body).unwrap();
        if request["method"] == "catalog.installed" {
            reads += 1;
            assert_eq!(kinds::installed().body(), row.request_bytes.as_bytes());
            assert_eq!(row.outcome, "response");
            let snapshot = installed_reply(body).unwrap();
            if name.ends_with("-unknown") {
                assert!(snapshot.automatic.is_none());
                omitted += 1;
                continue;
            }
            let raw = &wire["result"]["auto_updates"];
            let setting = snapshot.automatic.unwrap();
            assert_eq!(setting.on(), raw["on"]);
            assert_eq!(setting.position(), raw["log_position"]);
            assert_eq!(setting.fleet(), raw["fleet"].as_str());
            assert_eq!(
                setting.changed().map(|c| c.at_ms),
                raw["changed_at_ms"].as_i64()
            );
            assert_eq!(
                setting.changed().map(|c| c.computer.as_str()),
                raw["changed_on"].as_str()
            );
            match name {
                "terminal-never-set" => initial = Some(setting),
                "terminal-fleet-read-off" => shared = Some(setting),
                _ => {}
            }
            continue;
        }
        assert_eq!(request["method"], "catalog.auto_updates_set");
        let params = &request["params"];
        let position = params["expect_log_position"].as_u64().unwrap();
        let on = params["on"].as_bool().unwrap();
        // Even a refused exchange has an exact set of expected arguments.
        let before = Setting {
            position,
            on: !on,
            fleet: params["expect_fleet"].as_str().map(str::to_owned),
            changed: None,
        };
        let built = before.toggle(params["request_key"].as_str().unwrap());
        assert_eq!(built.body(), row.request_bytes.as_bytes(), "{name}");
        assert_eq!(built.op().reach(), Reach::ThisComputer);
        assert_eq!(built.op().module(), "entorhinal");
        assert_eq!(built.route_parts().1.timeout, WRITE_WAIT);
        if row.outcome == "response" {
            successes += 1;
            let Answer::Recorded(after) = before.answer(Ok(body.to_vec())) else {
                panic!("{name}")
            };
            assert_eq!(after.on(), on);
            assert_eq!(after.fleet(), before.fleet());
            assert_eq!(after.position(), wire["result"]["log_position"]);
            assert!(after.changed().is_some());
            continue;
        }
        assert_eq!(row.outcome, "error");
        refusals += 1;
        let result = before.answer(Err(CallError::Module(
            serde_json::from_slice(body).unwrap(),
        )));
        match wire["code"].as_str().unwrap() {
            "setting_changed" => {
                let Answer::Changed(Some(revised)) = result else {
                    panic!("{name}")
                };
                assert_eq!(revised.position(), wire["detail"]["log_position"]);
                assert_eq!(revised.on(), wire["detail"]["on"]);
                assert_eq!(revised.fleet(), wire["detail"]["fleet"].as_str());
                if name == "phone-fleet-stale" || name == "phone-fleet-missing" {
                    assert_eq!(position, 0);
                    assert_eq!(revised.position(), position);
                    assert_ne!(before.fleet(), revised.fleet());
                    assert_eq!(Some(&revised), shared.as_ref());
                }
            }
            "request_key_conflict" => assert_eq!(result, Answer::KeyConflict),
            "operator_declined" => assert_eq!(result, Answer::Declined),
            "operator_presence_unavailable" => assert_eq!(result, Answer::TimedOut),
            "hub_not_ready" => assert_eq!(result, Answer::NotReady),
            code => panic!("{code}"),
        }
    }
    let (a, b) = (initial.unwrap(), shared.unwrap());
    assert!(!a.on() && !b.on());
    assert_eq!((a.position(), b.position()), (0, 0));
    assert_ne!(a.toggle("same"), b.toggle("same"));
    assert!(a.toggle("same").params().get("expect_fleet").is_none());
    assert_eq!(
        b.toggle("same").params()["expect_fleet"].as_str(),
        b.fleet()
    );
    assert_eq!((reads, omitted, successes, refusals), (13, 2, 11, 13));
}

#[test]
fn automatic_updates_belong_to_installed_versions_not_local_approval_or_offers() {
    use Eligibility::*;
    let (mut reads, mut offers, mut applied, mut waiting) = (0, 0, 0, 0);
    for row in exchanges(INVENTORY) {
        assert_eq!(kinds::installed().body(), row.request_bytes.as_bytes());
        let snapshot = installed_reply(row.reply_bytes.as_bytes()).unwrap();
        assert!(snapshot.automatic.is_some());
        reads += 1;
        let (_, name) = row.case.split_once('-').unwrap();
        let expected = match name {
            "major" => Some(Major),
            "too_new" => Some(After(1_792_054_800_000)),
            "publisher" => Some(Publisher),
            "picks" => Some(Choices),
            "needs" => Some(Connection),
            "asks-absent" => Some(Access),
            "tried-after-rollback" => Some(Tried),
            "not-yet-classified" => Some(Unclassified),
            "automatic" => Some(Eligible),
            "review-incomplete" => Some(Incomplete),
            "removes" => Some(Removal),
            "updated-automatically" | "waiting-for-local-approval" | "cortexkit-tool-added" => None,
            _ => panic!("{name}"),
        };
        let found: Vec<_> = snapshot.rows.iter().filter_map(|r| r.eligibility).collect();
        assert_eq!(found, expected.into_iter().collect::<Vec<_>>(), "{name}");
        offers += found.len();
        for r in snapshot.rows {
            assert_eq!(r.offer.is_some(), r.eligibility.is_some());
            if let Some(change) = r.updated_automatically {
                assert_eq!(r.version.as_deref(), Some("1.1.0"));
                assert_eq!(change.at_ms, 1_792_886_400_000);
                assert!(r.offer.is_none());
                assert_eq!(
                    r.approval_here.is_some(),
                    name == "waiting-for-local-approval"
                );
                applied += 1;
                waiting += usize::from(r.approval_here.is_some());
            }
        }
    }
    assert_eq!((reads, offers, applied, waiting), (28, 22, 6, 2));
}

#[test]
fn a_memory_pack_offer_needs_an_explicit_clearance_for_automatic_updates() {
    // The consumer checks are between services. Only the installed inventory
    // reaches Desktop, and its offer doesn't approve the installed version.
    let rows = exchanges(include_bytes!(
        "../../../../../../fixtures/catalog-auto-updates-v1/memory-profile-package-asks.json"
    ));
    assert_eq!(rows.len(), 6);
    for ([consumer, row], (name, eligibility)) in rows.as_chunks::<2>().0.iter().zip([
        ("automatic", Eligibility::Eligible),
        ("asks-true", Eligibility::Access),
        ("asks-entry-missing", Eligibility::Access),
    ]) {
        assert_eq!(consumer.case, format!("consumer-{name}"));
        assert_eq!(row.case, name);
        assert_eq!(row.request_bytes.as_bytes(), kinds::installed().body());
        let inventory = installed_reply(row.reply_bytes.as_bytes()).unwrap();
        assert!(!inventory.automatic.unwrap().on());
        let [pack] = inventory.rows.as_slice() else {
            panic!("expected one memory pack")
        };
        assert_eq!(pack.name.as_deref(), Some("@example/memory-project-pack"));
        assert_eq!(pack.version.as_deref(), Some("1.0.0"));
        assert_eq!(pack.approval_here, Some(kinds::ApprovalHere::Needed));
        assert_eq!(pack.offer.as_ref().unwrap().version, "1.1.0");
        assert_eq!(pack.eligibility, Some(eligibility), "{name}");
    }
}

#[test]
fn invalid_or_ambiguous_metadata_never_falls_back_to_a_standalone_switch() {
    let duplicate = br#"{"result":{"auto_updates":{"on":true,"on":false,"log_position":0},"packages":[{"name":"kept"}]}}"#;
    let snapshot = installed_reply(duplicate).unwrap();
    assert!(snapshot.automatic.is_none());
    assert_eq!(snapshot.rows[0].name.as_deref(), Some("kept"));
    for fleet in [
        Value::Null,
        json!(false),
        json!(""),
        json!("A".repeat(32)),
        json!("a".repeat(31)),
        json!("f".repeat(33)),
    ] {
        assert!(current(&json!({"on":false,"log_position":0,"fleet":fleet})).is_none());
    }
    let id = "a".repeat(32);
    for value in [
        json!({"on":true,"log_position":0}),
        json!({"on":false,"log_position":0,"changed_at_ms":3,"changed_on":id}),
        json!({"on":false,"log_position":1}),
        json!({"on":true,"log_position":2,"changed_on":id}),
        json!({"on":true,"log_position":2,"changed_at_ms":4}),
    ] {
        assert!(current(&value).is_none());
    }
    let before = current(&json!({"on":false,"log_position":0,"fleet":id})).unwrap();
    for result in [
        json!({"on":true,"log_position":1,"changed_at_ms":2,"changed_on":id}),
        json!({"on":true,"log_position":1,"changed_at_ms":2,"changed_on":id,"fleet":"b".repeat(32)}),
        json!({"on":false,"log_position":1,"changed_at_ms":2,"changed_on":id,"fleet":id}),
    ] {
        assert_eq!(
            before.answer(Ok(serde_json::to_vec(&json!({"result":result})).unwrap())),
            Answer::Unknown
        );
    }
    for offered in [
        json!({"manual_reason":"future"}),
        json!({"automatic":true,"manual_reason":"major"}),
        json!({"automatic":true,"automatic_after_ms":100}),
        json!({"manual_reason":"too_new"}),
    ] {
        assert_eq!(eligibility(&offered), Eligibility::NeedsPerson);
    }
    let row = json!({"updated_automatically":{"version":"1.0.0","at_ms":5,"computer":id}});
    assert!(installed_change(&row, "1.0.1").is_none());
}

/// A JSON `auto_updates` member with every field valid, set at `position`.
fn set_at(position: u64, at_ms: Value) -> Value {
    json!({"changed_at_ms": at_ms, "changed_on": "a0".repeat(16), "log_position": position, "on": true})
}

#[test]
fn the_edges_of_a_valid_time_are_kept() {
    for at_ms in [0, 100, i64::MAX] {
        let setting = current(&set_at(1, json!(at_ms))).unwrap();
        assert_eq!(setting.changed().unwrap().at_ms, at_ms, "{at_ms}");
    }
}

/// Every contradictory or unreadable switch is unknown: none of them reads
/// as off, and none hides the inventory or changes anything else in it.
#[test]
fn every_invalid_position_time_or_computer_is_unavailable_never_off() {
    let machine = "a0".repeat(16);
    let valid = set_at(7, json!(100));
    let with = |key: &str, value: Value| {
        let mut switch = valid.clone();
        switch[key] = value;
        switch
    };
    let without = |key: &str| {
        let mut switch = valid.clone();
        switch.as_object_mut().unwrap().remove(key);
        switch
    };
    let cases = [
        // Not an object at all.
        json!([]),
        json!("on"),
        json!(true),
        // A never-set switch is off and carries no history.
        json!({"log_position": 0, "on": false, "changed_at_ms": 100}),
        json!({"log_position": 0, "on": false, "changed_on": machine}),
        json!({"log_position": 0, "on": false, "changed_at_ms": null}),
        // A set switch always says who set it and when.
        without("changed_at_ms"),
        without("changed_on"),
        json!({"log_position": 7, "on": true}),
        // The value and position themselves.
        without("on"),
        without("log_position"),
        with("on", json!("true")),
        with("on", Value::Null),
        with("on", json!(1)),
        with("log_position", json!(-1)),
        with("log_position", json!(7.5)),
        with("log_position", json!("7")),
        with("log_position", Value::Null),
        // Times the app's signed milliseconds cannot hold.
        with("changed_at_ms", json!(9_223_372_036_854_775_808_u64)),
        with("changed_at_ms", json!(u64::MAX)),
        with("changed_at_ms", json!(-1)),
        with("changed_at_ms", json!(100.5)),
        with("changed_at_ms", json!("100")),
        with("changed_at_ms", Value::Null),
        // Machine ids are 32 lowercase hex digits.
        with("changed_on", json!(machine.to_uppercase())),
        with("changed_on", json!(&machine[1..])),
        with("changed_on", json!(format!("{machine}0"))),
        with("changed_on", json!("g0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0")),
        with("changed_on", json!("")),
        with("changed_on", json!(7)),
        with("changed_on", Value::Null),
    ];
    let packages = json!([{
        "name": "@example/root", "version": "1.0.0", "kind": "skill",
        "pinned": true, "selected": true, "here": "active",
        "publisher": { "scope": "@example" }, "used_by": { "agents": [], "projects": [] },
    }]);
    let updates = json!({"checked_at_ms": 700, "complete": true});
    let read = |result: Value| {
        installed_reply(&serde_json::to_vec(&json!({ "result": result })).unwrap()).unwrap()
    };
    let without_switch = read(json!({"packages": packages, "updates": updates}));
    for case in cases {
        assert_eq!(current(&case), None, "{case}");
        let after = read(json!({"packages": packages, "updates": updates, "auto_updates": case}));
        assert_eq!(after, without_switch, "{case}");
    }
}

/// The switch is read on its own: a missing or unreadable check report does
/// not hide it, and it does not change the report.
#[test]
fn the_switch_is_read_apart_from_the_check_report() {
    use crate::wire::projects::update_check::Status;
    for (updates, status) in [
        (None, Status::NotReported),
        (Some(Value::Null), Status::Invalid),
        (Some(json!({"checked_at_ms": "700"})), Status::Invalid),
        (
            Some(json!({"checked_at_ms": 700, "complete": true})),
            Status::Reported {
                checked_at_ms: 700,
                complete: true,
            },
        ),
    ] {
        let mut result = json!({"packages": [], "auto_updates": set_at(7, json!(100))});
        if let Some(updates) = updates {
            result["updates"] = updates;
        }
        let read =
            installed_reply(&serde_json::to_vec(&json!({ "result": result })).unwrap()).unwrap();
        assert_eq!(read.status, status);
        let setting = read.automatic.unwrap();
        assert_eq!((setting.on(), setting.position()), (true, 7));
    }
}

#[test]
fn updated_automatically_stays_only_on_the_version_it_names() {
    let machine = "a0".repeat(16);
    let installed = |version: &str| {
        json!({
            "name": "@example/plugin-auto", "version": version, "kind": "skill",
            "pinned": true, "selected": true, "here": "active",
            "publisher": { "scope": "@example" }, "used_by": { "agents": [], "projects": [] },
        })
    };
    let only_row = |row: Value| {
        let reply = json!({"result": {"packages": [row]}});
        let mut rows = installed_reply(&serde_json::to_vec(&reply).unwrap())
            .unwrap()
            .rows;
        assert_eq!(rows.len(), 1);
        rows.remove(0)
    };
    let record = json!({"at_ms": 1_792_886_400_000_u64, "computer": machine, "version": "1.1.0"});
    let kept = Some(Change {
        at_ms: 1_792_886_400_000,
        computer: machine.clone(),
    });

    let mut row = installed("1.1.0");
    row["updated_automatically"] = record.clone();
    let plain = only_row(installed("1.1.0"));
    let marked = only_row(row.clone());
    assert_eq!(marked.updated_automatically, kept);
    assert_eq!(plain.updated_automatically, None);
    assert_eq!(
        crate::wire::projects::update_check::RawRow {
            updated_automatically: None,
            ..marked
        },
        plain,
        "the record changes nothing else on the row"
    );

    let mut older = installed("1.0.0");
    older["updated_automatically"] = record.clone();
    assert_eq!(only_row(older).updated_automatically, None);

    let mut nameless = installed("1.1.0");
    nameless.as_object_mut().unwrap().remove("version");
    nameless["updated_automatically"] = record.clone();
    assert_eq!(only_row(nameless).updated_automatically, None);

    for (key, value) in [
        ("version", json!("1.0.0")),
        ("version", Value::Null),
        ("at_ms", json!(-1)),
        ("at_ms", json!(1.5)),
        ("at_ms", json!("100")),
        ("at_ms", json!(9_223_372_036_854_775_808_u64)),
        ("at_ms", Value::Null),
        ("computer", json!(machine.to_uppercase())),
        ("computer", json!("a0a0")),
        ("computer", json!(7)),
        ("computer", Value::Null),
    ] {
        let mut row = installed("1.1.0");
        row["updated_automatically"] = record.clone();
        row["updated_automatically"][key] = value.clone();
        assert_eq!(
            only_row(row.clone()).updated_automatically,
            None,
            "{key}: {value}"
        );
        row["updated_automatically"]
            .as_object_mut()
            .unwrap()
            .remove(key);
        assert_eq!(only_row(row).updated_automatically, None, "without {key}");
    }
    for record in [Value::Null, json!([]), json!("1.1.0")] {
        let mut row = installed("1.1.0");
        row["updated_automatically"] = record.clone();
        assert_eq!(only_row(row).updated_automatically, None, "{record}");
    }
}

/// A change's reply is judged against the value it was based on: only a
/// complete switch of the same fleet, at a later position and with the
/// asked-for value, is a record of it.
#[test]
fn a_reply_with_an_invalid_time_or_computer_is_never_a_record() {
    let machine = "a0".repeat(16);
    let before = current(
        &json!({"on": false, "log_position": 7, "changed_at_ms": 1, "changed_on": machine}),
    )
    .unwrap();
    let valid = json!({"on": true, "log_position": 8, "changed_at_ms": 2, "changed_on": machine});
    let reply = |value: &Value| serde_json::to_vec(&json!({ "result": value })).unwrap();
    assert!(matches!(
        before.answer(Ok(reply(&valid))),
        Answer::Recorded(_)
    ));
    for (key, value) in [
        ("changed_at_ms", json!(-1)),
        ("changed_at_ms", json!(2.5)),
        ("changed_at_ms", json!(9_223_372_036_854_775_808_u64)),
        ("changed_on", json!(machine.to_uppercase())),
        ("log_position", json!(7)),
        ("log_position", json!(-8)),
    ] {
        let mut body = valid.clone();
        body[key] = value.clone();
        assert_eq!(
            before.answer(Ok(reply(&body))),
            Answer::Unknown,
            "{key}: {value}"
        );
    }
}

#[test]
fn a_switch_the_app_never_sent_reads_as_not_sent() {
    let setting = current(&set_at(1, json!(1))).unwrap();
    assert_eq!(setting.answer(Err(crate::wire::no_link())), Answer::NotSent);
    assert_eq!(
        setting.answer(Err(CallError::NotSent("no proof".into()))),
        Answer::Unknown
    );
}
