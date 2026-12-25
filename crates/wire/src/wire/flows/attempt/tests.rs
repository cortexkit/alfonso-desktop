//! How basal's recorded overviews say an attempt stands, and which keys they
//! let the person add. A case the recordings don't hold is a recording with
//! the one change its test names.

use serde_json::{Value, json};

use super::super::{Overview, details, overview};
use super::*;

const FIRST: &str = "flows-phone-v1-connect-needed/overview-first-waiting.json";
const UPDATE: &str = "flows-phone-v1-connect-needed/overview-update-waiting.json";
const CARD: &str = "flows-phone-v1/overview-catalog-update-open.json";
const VAULT: &str = "flows-phone-v1/overview-catalog-update-vault-failed.json";
const PLAIN: &str = "flows-phone-v1-key-wait/overview-first-waiting.json";
const ENDED: &str = "flows-phone-v1-key-wait/overview-first-ended.json";
const UPDATE_ENDED: &str = "flows-phone-v1-key-wait/overview-update-ended.json";
const REVOKED: &str = "flows-phone-v1-key-wait/overview-revoked-legacy-module.json";

/// The reply in fixture `name`, bare or inside its recorded exchange.
fn reply(name: &str) -> Value {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures")
        .join(name);
    let mut value: Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    match value.pointer_mut("/response/result") {
        Some(result) => result.take(),
        None => value,
    }
}

fn read(reply: &Value) -> (Overview, Vec<String>) {
    overview(reply).unwrap()
}

/// The one flow in `name`, with `change` made to its row.
fn changed(name: &str, change: impl FnOnce(&mut Value)) -> Flow {
    let mut reply = reply(name);
    change(&mut reply["flows"][0]);
    let (mut read, unreadable) = read(&reply);
    assert!(unreadable.is_empty(), "{name}: {unreadable:?}");
    assert_eq!(read.flows.len(), 1, "{name}");
    read.flows.remove(0)
}

fn recorded(name: &str) -> Flow {
    changed(name, |_| {})
}

fn remove(row: &mut Value, key: &str) {
    assert!(row.as_object_mut().unwrap().remove(key).is_some(), "{key}");
}

/// The object that holds the attempt's own wait in a row of [`FIRST`] or
/// [`UPDATE`].
fn wait_of<'a>(name: &str, row: &'a mut Value) -> &'a mut Value {
    if name == UPDATE {
        &mut row["update_pending"]
    } else {
        row
    }
}

fn waits(flow: &Flow) -> bool {
    match flow.update() {
        Some(update) => matches!(update, Update::WaitingForKeys(_)),
        None => flow.first_attempt() == Some(FirstAttempt::WaitingForKeys),
    }
}

fn unclear(flow: &Flow) -> bool {
    match flow.update() {
        Some(update) => update == Update::Unclear,
        None => flow.first_attempt() == Some(FirstAttempt::Unclear),
    }
}

fn references(flow: &Flow) -> Vec<String> {
    flow.keys_asked()
        .into_iter()
        .map(|asked| asked.key.connect_ref)
        .collect()
}

#[test]
fn every_recorded_overview_says_how_its_attempt_stands_and_which_keys_it_asks_for() {
    use AskedBy::{FirstInstall, Update as ByUpdate};
    use Decline::{KeysDeadlineElapsed, KeysEnded};
    let keys = "flows-phone-v1-key-wait/overview-";
    let connect = "flows-phone-v1-connect-needed/overview-";
    let first = |attempt| (Some(attempt), None);
    let update = |update| (None, Some(update));
    let first_waits = first(FirstAttempt::WaitingForKeys);
    let update_waits = update(Update::WaitingForKeys(2));
    let refused = |reason| first(FirstAttempt::Declined(reason));
    let failed = |reason| update(Update::Declined(reason));
    let cases = [
        (keys, "first-waiting", first_waits, false, None),
        (keys, "first-ended", refused(KeysEnded), false, None),
        (
            keys,
            "first-deadline",
            refused(KeysDeadlineElapsed),
            false,
            None,
        ),
        (
            keys,
            "revoked-legacy-module",
            first(FirstAttempt::NoVersion),
            true,
            None,
        ),
        (keys, "update-waiting", update_waits, true, None),
        (keys, "update-ended", failed(KeysEnded), true, None),
        (
            keys,
            "update-deadline",
            failed(KeysDeadlineElapsed),
            true,
            None,
        ),
        (
            connect,
            "first-waiting",
            first_waits,
            false,
            Some((FirstInstall, "openai", 1)),
        ),
        (
            connect,
            "two-connections-one-granted",
            first_waits,
            false,
            Some((FirstInstall, "openai-second", 1)),
        ),
        (
            connect,
            "replacement-attempt",
            first_waits,
            false,
            Some((FirstInstall, "openai", 2)),
        ),
        (connect, "bound-unavailable", first_waits, false, None),
        (
            connect,
            "update-waiting",
            update_waits,
            true,
            Some((ByUpdate, "openai", 2)),
        ),
        (connect, "granted-mid-wait", update_waits, true, None),
        (connect, "deadline", failed(KeysDeadlineElapsed), true, None),
        (
            "flows-phone-v1/overview-",
            "catalog-update-open",
            update(Update::WaitingForApproval(4)),
            true,
            None,
        ),
        (
            "flows-phone-v1/overview-",
            "catalog-update-vault-failed",
            update(Update::NeedsVaultKey(5)),
            true,
            None,
        ),
    ];
    for (dir, name, stands, stored, key) in cases {
        let at = format!("{dir}{name}");
        let flow = recorded(&format!("{at}.json"));
        assert_eq!((flow.first_attempt(), flow.update()), stands, "{at}");
        assert_eq!((flow.stored(), flow.projected()), (stored, !stored), "{at}");
        let asked: Vec<_> = flow
            .keys_asked()
            .into_iter()
            .map(|asked| (asked.by, asked.key.name, asked.key.version))
            .collect();
        let expected: Vec<_> = key
            .into_iter()
            .map(|(by, name, version)| (by, Some(name.to_owned()), version))
            .collect();
        assert_eq!(asked, expected, "{at}");
    }
}

/// Replies from before basal said anything of attempts read as they did.
#[test]
fn a_reply_that_says_nothing_of_an_attempt_reads_as_none() {
    for name in [
        "overview",
        "overview-by-agent",
        "overview-copies-and-removed",
        "overview-first-match",
        "overview-held",
        "overview-held-no-since",
        "overview-managed-by-module",
        "overview-managed-by-persona",
        "overview-membership-unavailable",
        "overview-own-cron",
        "overview-own-docs-proposals",
        "overview-own-remind-at",
        "overview-persona-off",
        "overview-persona-title",
    ] {
        let (read, unreadable) = read(&reply(&format!("flows-phone-v1/{name}.json")));
        assert!(unreadable.is_empty(), "{name}: {unreadable:?}");
        assert!(!read.flows.is_empty(), "{name}");
        for flow in read.flows {
            let at = format!("{name}: {}", flow.id);
            assert_eq!(flow.attempt, Attempt::default(), "{at}");
            assert_eq!((flow.first_attempt(), flow.update()), (None, None), "{at}");
            assert!(flow.stored() && flow.keys_asked().is_empty(), "{at}");
        }
    }
}

#[test]
fn a_key_is_named_by_everything_the_overview_says_of_it() {
    let install = |version, id: &str, hash: &str, reference: &str| KeyTarget {
        vault: "fed-computer:00000000000000000000000000000011".into(),
        connect_ref: reference.into(),
        provider: "openai".into(),
        name: Some("openai".into()),
        expires_at_ms: 120_000,
        flow_id: "example--flow-watch_fa0c99df808d3088".into(),
        install_id: id.into(),
        version,
        code_hash: hash.into(),
    };
    assert_eq!(
        recorded(FIRST).keys_asked(),
        [KeyNeeded {
            by: AskedBy::FirstInstall,
            key: install(
                1,
                "00000000000000000000000000000101",
                "559010a7826c6efbaf0317b075dd818d58ab022033f30de9cfe738b038345044",
                "00000000000000000000000000000001",
            ),
        }]
    );
    assert_eq!(
        recorded(UPDATE).keys_asked(),
        [KeyNeeded {
            by: AskedBy::Update,
            key: install(
                2,
                "00000000000000000000000000000102",
                "cee216fc994f231ff53560ddf443aadecca1ef920cb8b7e0a3f2870436809c1d",
                "00000000000000000000000000000002",
            ),
        }]
    );
}

#[test]
fn a_malformed_attempt_fact_keeps_its_row_and_null_counts_as_absent() {
    let wrong = [
        json!(7),
        json!("a_word_from_later"),
        json!(true),
        json!({"kind": "keys"}),
        json!(["keys"]),
    ];
    // `row` is a reply with nothing to say of an attempt but its state.
    let first = |row: &mut Value| remove(row, "waiting_on");
    let serving = |row: &mut Value| remove(row, "update_pending");
    let plain_first = changed(PLAIN, first);
    let plain_serving = changed(CARD, serving);
    assert_eq!(
        plain_first.first_attempt(),
        Some(FirstAttempt::WaitingForApproval)
    );
    assert_eq!(plain_serving.update(), None);
    for field in [
        "projected",
        "waiting_on",
        "connect_needed",
        "update_pending",
        "install_decline_reason",
    ] {
        for value in wrong.iter().chain([&Value::Null]) {
            // `projected: true` is the one value here that reads as sent.
            if field == "projected" && *value == json!(true) {
                continue;
            }
            let at = format!("{field}: {value}");
            let on_first = |row: &mut Value| {
                first(row);
                row[field] = value.clone();
            };
            let waiting = changed(PLAIN, on_first);
            let running = changed(CARD, |row| {
                serving(row);
                row[field] = value.clone();
            });
            if value.is_null() {
                assert_eq!(running, plain_serving, "{at}");
                let absent = changed(PLAIN, |row| {
                    first(row);
                    row.as_object_mut().unwrap().remove(field);
                });
                assert_eq!(waiting, absent, "{at}");
                continue;
            }
            assert_eq!(waiting.first_attempt(), Some(FirstAttempt::Unclear), "{at}");
            assert!(unclear(&running), "{at}");
            assert!(waiting.keys_asked().is_empty(), "{at}");
            assert!(running.keys_asked().is_empty(), "{at}");
            assert!(!waiting.stored(), "{at}");
            assert_eq!(running.stored(), field != "projected", "{at}");
            assert_eq!(running.state, "enabled", "{at}");
        }
    }
}

#[test]
fn only_a_row_marked_as_an_attempt_alone_may_go_without_a_title() {
    let titled = |projected: Option<Value>, title: Option<Value>| {
        let mut reply = reply(PLAIN);
        let row = &mut reply["flows"][0];
        for (key, value) in [("projected", projected), ("title", title)] {
            remove(row, key);
            if let Some(value) = value {
                row[key] = value;
            }
        }
        let (read, unreadable) = read(&reply);
        assert_eq!(read.flows.len() + unreadable.len(), 1);
        read.flows.into_iter().next().map(|flow| flow.title)
    };
    let yes = || Some(json!(true));
    assert_eq!(titled(yes(), None).as_deref(), Some(""));
    assert_eq!(titled(yes(), Some(Value::Null)).as_deref(), Some(""));
    assert_eq!(
        titled(yes(), Some(json!("Named"))).as_deref(),
        Some("Named")
    );
    assert_eq!(titled(yes(), Some(json!(5))), None, "an unreadable title");
    for other in [None, Some(json!(false)), Some(json!("yes")), Some(json!(1))] {
        assert_eq!(titled(other.clone(), None), None, "{other:?}");
        assert_eq!(titled(other.clone(), Some(Value::Null)), None, "{other:?}");
        assert_eq!(
            titled(other.clone(), Some(json!("Named"))).as_deref(),
            Some("Named"),
            "{other:?}"
        );
    }
    // What a row can't do without still costs it, and is logged.
    let mut reply = reply(PLAIN);
    remove(&mut reply["flows"][0], "state");
    let (read, unreadable) = read(&reply);
    assert_eq!((read.flows.len(), unreadable.len()), (0, 1));
}

#[test]
fn without_its_mark_a_waiting_first_install_is_a_stored_flow_that_asks_for_no_key() {
    let stored = changed(FIRST, |row| remove(row, "projected"));
    assert!(stored.stored() && !stored.projected());
    assert_eq!(stored.first_attempt(), Some(FirstAttempt::WaitingForKeys));
    assert_eq!(stored.keys_asked(), []);
    let refused = changed(ENDED, |row| row["projected"] = json!(false));
    assert!(refused.stored());
    assert_eq!(
        refused.first_attempt(),
        Some(FirstAttempt::Declined(Decline::KeysEnded))
    );
    // Neither its keeper nor its state, wait or decline marks it.
    assert!(recorded(REVOKED).stored());
}

#[test]
fn an_attempts_facts_must_not_contradict_each_other() {
    let one = json!([reply(FIRST)["flows"][0]["connect_needed"][0]]);
    let update = reply(UPDATE)["flows"][0]["update_pending"].clone();
    let keys = json!("keys");
    let set = |name: &str, key: &str, value: &Value| {
        let flow = changed(name, |row| row[key] = value.clone());
        assert!(unclear(&flow), "{name} with {key}: {value}");
        assert_eq!(flow.keys_asked(), [], "{name} with {key}: {value}");
    };
    // A refusal beside any wait of an attempt.
    for refused in [ENDED, UPDATE_ENDED] {
        set(refused, "waiting_on", &keys);
        set(refused, "connect_needed", &one);
        set(refused, "update_pending", &update);
        set(refused, "update_pending", &json!({}));
    }
    // A first install has no update, and an installed flow waits only in
    // its update's place.
    set(FIRST, "update_pending", &update);
    set(UPDATE, "waiting_on", &keys);
    set(UPDATE, "connect_needed", &one);
    set(REVOKED, "update_pending", &update);
    // A row that stands for an attempt alone can't also run.
    set(FIRST, "state", &json!("enabled"));
    // Connections asked for by an attempt that doesn't wait for keys.
    let mut unwaited = reply(FIRST);
    remove(&mut unwaited["flows"][0], "waiting_on");
    assert!(unclear(&read(&unwaited).0.flows[0]));

    // An empty list asks for nothing, so it contradicts nothing.
    let refused = changed(ENDED, |row| row["connect_needed"] = json!([]));
    assert_eq!(
        refused.first_attempt(),
        Some(FirstAttempt::Declined(Decline::KeysEnded))
    );
}

#[test]
fn an_update_waits_only_as_one_of_the_ways_basal_records() {
    let one = json!([reply(UPDATE)["flows"][0]["update_pending"]["connect_needed"][0]]);
    let with = |name: &str, change: &dyn Fn(&mut Value)| {
        changed(name, |row| change(&mut row["update_pending"])).update()
    };
    let unclear = Some(Update::Unclear);
    // The recorded ones, and a wait for keys whose card is gone.
    assert_eq!(
        with(UPDATE, &|update| update["card_id"] = Value::Null),
        Some(Update::WaitingForKeys(2))
    );
    assert_eq!(
        with(VAULT, &|update| remove(update, "card_id")),
        Some(Update::NeedsVaultKey(5))
    );
    // Connections beside anything but a wait for keys, even with the wait
    // added to a request for a key from the vault.
    assert_eq!(
        with(CARD, &|update| update["connect_needed"] = one.clone()),
        unclear
    );
    let waits_and_asks = changed(VAULT, |row| {
        row["update_pending"]["waiting_on"] = json!("keys");
        row["update_pending"]["connect_needed"] = one.clone();
    });
    assert_eq!(waits_and_asks.update(), unclear);
    assert_eq!(waits_and_asks.keys_asked(), []);
    let asks_too = changed(CARD, |row| {
        row["update_pending"]["connect_needed"] = one.clone();
    });
    assert_eq!(asks_too.keys_asked(), []);
    // An empty list beside them says nothing.
    assert_eq!(
        with(CARD, &|update| update["connect_needed"] = json!([])),
        Some(Update::WaitingForApproval(4))
    );
    // Words this app doesn't know, and combinations that match no wait.
    for (name, key, value) in [
        (UPDATE, "waiting_on", json!("a_person")),
        (UPDATE, "code", json!("secret_vault_choice_required")),
        (CARD, "code", json!("a_code_from_later")),
        (CARD, "code", json!("secret_vault_choice_required")),
        (CARD, "waiting_on", json!(3)),
        (CARD, "card_id", Value::Null),
        (CARD, "card_id", json!(" ")),
        (CARD, "card_id", json!(9)),
        (VAULT, "code", json!("a_code_from_later")),
        (VAULT, "code", Value::Null),
    ] {
        assert_eq!(
            with(name, &|update| update[key] = value.clone()),
            unclear,
            "{name}: {key}: {value}"
        );
    }
    // Every wait says which version waits, and nothing else supplies it.
    for name in [UPDATE, CARD, VAULT] {
        for version in [None, Some(Value::Null), Some(json!("2")), Some(json!(2.5))] {
            let flow = changed(name, |row| {
                remove(&mut row["update_pending"], "version");
                if let Some(version) = version.clone() {
                    row["update_pending"]["version"] = version;
                }
            });
            assert_eq!(flow.update(), unclear, "{name}: {version:?}");
            assert_eq!(flow.keys_asked(), [], "{name}: {version:?}");
        }
    }
    // Nothing else of the flow that runs moves.
    let running = recorded(UPDATE);
    assert_eq!(
        (running.state.as_str(), running.version),
        ("enabled", Some(1))
    );
    let paused = changed(UPDATE, |row| row["state"] = json!("disabled"));
    assert_eq!(paused.update(), Some(Update::WaitingForKeys(2)));
    assert_eq!(paused.keys_asked(), running.keys_asked());
}

#[test]
fn a_first_install_with_no_version_of_its_own_waits_but_asks_for_no_key() {
    for version in [None, Some(Value::Null), Some(json!("1")), Some(json!(-1))] {
        let flow = changed(FIRST, |row| {
            remove(row, "version");
            if let Some(version) = version.clone() {
                row["version"] = version;
            }
        });
        assert_eq!(flow.version, None, "{version:?}");
        assert_eq!(
            flow.first_attempt(),
            Some(FirstAttempt::WaitingForKeys),
            "{version:?}"
        );
        assert_eq!(flow.keys_asked(), [], "{version:?}");
    }
    // A stored copy with neither a version nor a reason is no request to
    // approve, unless nothing keeps it.
    assert_eq!(
        recorded(REVOKED).first_attempt(),
        Some(FirstAttempt::NoVersion)
    );
    assert_eq!(
        changed(REVOKED, |row| remove(row, "managed_by")).first_attempt(),
        Some(FirstAttempt::WaitingForApproval)
    );
    assert_eq!(
        changed(REVOKED, |row| row["version"] = json!(1)).first_attempt(),
        Some(FirstAttempt::WaitingForApproval)
    );
    assert_eq!(
        changed(REVOKED, |row| row["waiting_on"] = json!("keys")).first_attempt(),
        Some(FirstAttempt::WaitingForKeys)
    );
}

#[test]
fn a_connection_this_app_cannot_read_leaves_the_wait_and_no_key_to_add() {
    for name in [FIRST, UPDATE] {
        let ask = |change: &dyn Fn(&mut Value)| {
            let flow = changed(name, |row| change(wait_of(name, row)));
            assert!(waits(&flow), "{name}: {flow:?}");
            references(&flow)
        };
        assert_eq!(ask(&|_| {}).len(), 1, "{name}");
        // The whole list, or what isn't there to ask for.
        for list in [
            json!(null),
            json!([]),
            json!("openai"),
            json!({"provider": "openai"}),
        ] {
            assert_eq!(
                ask(&|wait| wait["connect_needed"] = list.clone()).len(),
                0,
                "{name}: {list}"
            );
        }
        // Each part an item can't do without, in turn.
        let words = [Value::Null, json!(" "), json!(5)];
        let numbers = [Value::Null, json!("1"), json!(1.5)];
        for (path, wrong) in [
            ("/vault", &words),
            ("/connect_ref", &words),
            ("/provider", &words),
            ("/install/flow_install_id", &words),
            ("/install/flow_code_hash", &words),
            ("/install/flow_version", &numbers),
            ("/expires_at_ms", &numbers),
            ("/install", &words),
        ] {
            for value in wrong {
                let left = ask(&|wait| {
                    let item = &mut wait["connect_needed"][0];
                    *item.pointer_mut(path).unwrap() = value.clone();
                });
                assert_eq!(left.len(), 0, "{name}: {path}: {value}");
                // It leaves none of the others either, before or after it.
                for first in [true, false] {
                    let left = ask(&|wait| {
                        let mut broken = wait["connect_needed"][0].clone();
                        *broken.pointer_mut(path).unwrap() = value.clone();
                        let items = wait["connect_needed"].as_array_mut().unwrap();
                        items.insert(if first { 0 } else { 1 }, broken);
                    });
                    assert_eq!(left.len(), 0, "{name}: {path}: {value}, {first}");
                }
            }
        }
        // A name is the one part that may be missing.
        for value in [None, Some(Value::Null), Some(json!("")), Some(json!("  "))] {
            let left = ask(&|wait| {
                let item = &mut wait["connect_needed"][0];
                remove(item, "name");
                if let Some(value) = value.clone() {
                    item["name"] = value;
                }
            });
            assert_eq!(left.len(), 1, "{name}: name {value:?}");
        }
        assert_eq!(
            ask(&|wait| wait["connect_needed"][0]["name"] = json!(5)).len(),
            0,
            "{name}: a name that isn't words"
        );
    }
}

/// A second connection of the same attempt, under its own reference.
fn second(item: &Value) -> Value {
    let mut other = item.clone();
    other["connect_ref"] = json!("00000000000000000000000000000043");
    other["name"] = json!("openai-other");
    other["expires_at_ms"] = json!(90_000);
    other
}

#[test]
fn connections_that_name_different_attempts_make_the_attempt_unclear() {
    for name in [FIRST, UPDATE] {
        let with_two = |change: &dyn Fn(&mut Value), swapped: bool| {
            changed(name, |row| {
                let items = wait_of(name, row)["connect_needed"].as_array_mut().unwrap();
                let mut other = second(&items[0]);
                change(&mut other);
                items.push(other);
                if swapped {
                    items.reverse();
                }
            })
        };
        for swapped in [false, true] {
            // Two of one attempt are two keys, in basal's order, though they
            // are for one provider and end at different times.
            let both = with_two(&|_| {}, swapped);
            assert!(waits(&both), "{name}");
            let mut ends: Vec<_> = both
                .keys_asked()
                .iter()
                .map(|asked| asked.key.expires_at_ms)
                .collect();
            if swapped {
                ends.reverse();
            }
            assert_eq!(ends, [120_000, 90_000], "{name}");
            for (key, value) in [
                ("flow_install_id", json!("00000000000000000000000000000999")),
                ("flow_code_hash", json!("another-hash")),
                ("flow_version", json!(9)),
            ] {
                let apart = with_two(&|item| item["install"][key] = value.clone(), swapped);
                assert!(unclear(&apart), "{name}: {key}, {swapped}");
                assert_eq!(apart.keys_asked(), [], "{name}: {key}, {swapped}");
                // Beside one it can't read, the two it can still disagree.
                let mut row_items = Vec::new();
                let beside = changed(name, |row| {
                    let items = wait_of(name, row)["connect_needed"].as_array_mut().unwrap();
                    let mut other = second(&items[0]);
                    other["install"][key] = value.clone();
                    items.extend([json!(null), other]);
                    row_items.clone_from(items);
                });
                assert_eq!(row_items.len(), 3);
                assert!(unclear(&beside), "{name}: {key}");
            }
        }
        // An item that names another version than its attempt.
        let other_version = changed(name, |row| {
            wait_of(name, row)["connect_needed"][0]["install"]["flow_version"] = json!(9);
        });
        assert!(unclear(&other_version), "{name}");
        assert_eq!(other_version.keys_asked(), [], "{name}");
        // The attempt's own install id and code hash count once it has any.
        let item = recorded(name).keys_asked().remove(0).key;
        for (key, same) in [
            ("flow_install_id", &item.install_id),
            ("flow_code_hash", &item.code_hash),
        ] {
            for own in [json!({key: same}), json!({"install": {key: same}})] {
                for agree in [true, false] {
                    let flow = changed(name, |row| {
                        let wait = wait_of(name, row);
                        for (field, value) in own.as_object().unwrap() {
                            wait[field] = value.clone();
                        }
                        if !agree {
                            let at = if own.get("install").is_some() {
                                format!("/install/{key}")
                            } else {
                                format!("/{key}")
                            };
                            *wait.pointer_mut(&at).unwrap() = json!("another");
                        }
                    });
                    assert_eq!(waits(&flow), agree, "{name}: {own}");
                    assert_eq!(flow.keys_asked().len(), usize::from(agree), "{name}: {own}");
                }
            }
        }
    }
}

#[test]
fn a_reference_listed_twice_names_no_key_and_leaves_the_others() {
    for name in [FIRST, UPDATE] {
        let flow = changed(name, |row| {
            let items = wait_of(name, row)["connect_needed"].as_array_mut().unwrap();
            let mut again = items[0].clone();
            again["name"] = json!("openai-again");
            items.extend([second(&again), again]);
        });
        assert!(waits(&flow), "{name}");
        assert_eq!(
            references(&flow),
            ["00000000000000000000000000000043"],
            "{name}"
        );
    }
}

#[test]
fn a_flow_listed_twice_in_a_reply_asks_for_no_key_whichever_row_comes_first() {
    for name in [FIRST, UPDATE] {
        let reply = reply(name);
        let row = reply["flows"][0].clone();
        let mut unreadable = row.clone();
        remove(&mut unreadable, "state");
        let mut elsewhere = row.clone();
        elsewhere["flow_id"] = json!("another-flow");
        let read = |rows: Vec<Value>| {
            let mut reply = reply.clone();
            reply["flows"] = Value::Array(rows);
            read(&reply)
        };
        for rows in [
            vec![row.clone(), row.clone()],
            vec![row.clone(), unreadable.clone()],
            vec![unreadable.clone(), row.clone()],
        ] {
            let (list, _) = read(rows);
            assert!(!list.flows.is_empty(), "{name}");
            for flow in &list.flows {
                assert!(waits(flow), "{name}: the wait is still told");
                assert_eq!(flow.keys_asked(), [], "{name}");
            }
        }
        let (list, _) = read(vec![elsewhere, row]);
        assert!(list.flows.iter().all(|flow| flow.keys_asked().len() == 1));
    }
}

#[test]
fn workspaces_basal_could_not_read_take_no_key_away() {
    let mut reply = reply(FIRST);
    assert_eq!(reply["workspace_membership"], "unavailable");
    let (partial, _) = read(&reply);
    assert!(partial.membership_unknown);
    remove(&mut reply, "workspace_membership");
    let (whole, _) = read(&reply);
    assert_eq!(partial.flows, whole.flows);
    assert_eq!(whole.flows[0].keys_asked().len(), 1);
}

#[test]
fn the_details_carry_no_attempt_and_each_past_install_its_own_reason() {
    let waiting = reply("flows-phone-v1-connect-needed/details-update-waiting.json");
    assert!(waiting["update_pending"]["connect_needed"][0].is_object());
    let (full, unreadable) = details(&waiting).unwrap();
    assert!(unreadable.is_empty(), "{unreadable:?}");
    assert_eq!(full.flow.attempt, Attempt::default());
    assert_eq!(full.flow.keys_asked(), []);

    let reasons = |name: &str| {
        let (full, _) = details(&reply(name)).unwrap();
        full.installs
            .into_iter()
            .map(|install| (install.version, install.keys_failed(), install.reason))
            .collect::<Vec<_>>()
    };
    for (name, reason) in [
        ("ended", "keys_ended"),
        ("deadline", "keys_deadline_elapsed"),
    ] {
        assert_eq!(
            reasons(&format!(
                "flows-phone-v1-key-wait/details-update-{name}.json"
            )),
            [(2, true, Some(reason.to_owned())), (1, false, None)],
            "{name}"
        );
    }
    let mut unrelated = reply("flows-phone-v1-key-wait/details-update-ended.json");
    for (reason, state, failed) in [
        (json!("declined_by_person"), "declined", false),
        (json!(7), "declined", false),
        (json!("keys_ended"), "approved", false),
        (json!("keys_ended"), "declined", true),
    ] {
        unrelated["installs"][0]["reason"] = reason.clone();
        unrelated["installs"][0]["state"] = json!(state);
        let (full, _) = details(&unrelated).unwrap();
        assert_eq!(full.installs[0].keys_failed(), failed, "{reason} {state}");
    }
}
