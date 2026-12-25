//! Each recorded change of the mark is the request the app builds for the
//! press on that row as the vault listed it, sent once through the input
//! gate, and each recorded answer reads as the app words it.

use super::*;
use crate::sign_ins::this_computer_only::{self as mark, Reply};
use crate::sign_ins::words;
use crate::wire::connectors::RefusalCode;

fn case(name: &str) -> Value {
    let case = samples()["cases"][name].clone();
    assert!(case.is_object(), "{name}");
    case
}

/// A synced name's values as the vault lists them, for the set `items` a
/// change names.
fn sync_of(items: &Value) -> Value {
    let items = items
        .as_array()
        .unwrap()
        .iter()
        .map(|item| {
            json!({"item_id": item["item_id"], "version": item["version"],
                "owner": "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa", "created_at_ms": 1_700_000_000_000_i64})
        })
        .collect::<Vec<_>>();
    json!({ "items": items })
}

/// `row` as the vault listed it when the person pressed for `case`: marked
/// when the press clears the mark, and with the synced values the change
/// names. A synced row the vault lists without values names none.
fn as_pressed(row: &mut Value, name: &str, case: &Value) {
    let params = &case["params"];
    row.as_object_mut().unwrap().remove(MARK);
    if params["this_computer_only"] == false {
        row[MARK] = json!(true);
    }
    if let Some(items) = params.get("items") {
        row["sync"] = sync_of(items);
    } else if name.ends_with("statement_outdated") {
        row["sync"] = json!({"items": []});
    }
}

/// The saved keys, with the key `case` changes listed as it was pressed.
fn keys_for(name: &str, case: &Value) -> Value {
    let id = case["params"]["credential_id"].as_str().unwrap();
    let mut reply = listing("connectors.list");
    let row = reply["result"]["rows"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|row| row["id"] == id)
        .unwrap();
    as_pressed(row, name, case);
    reply
}

/// The secrets, with the secret `case` changes listed as it was pressed.
fn secrets_for(name: &str, case: &Value) -> Value {
    let id = case["params"]["name"].as_str().unwrap();
    let mut reply = listing("secret.list");
    let row = reply["result"]["secrets"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|row| row["name"] == id)
        .unwrap();
    as_pressed(row, name, case);
    reply
}

fn listed(name: &str, case: &Value) -> Route {
    let mut route = Route::new();
    route.reply(&route.read(ReadKind::List), keys_for(name, case));
    route.providers();
    assert!(route.state.rows_writable());
    route
}

/// Presses for the key change `case` records on its open row, with keys
/// and secrets syncing as `sync_on` says.
fn press_key(route: &mut Route, case: &Value, sync_on: bool, press: Press) -> Option<WriteId> {
    let id = case["params"]["credential_id"].as_str().unwrap();
    let keep = case["params"]["this_computer_only"].as_bool().unwrap();
    assert!(route.state.open_row(id));
    let key = route.state.row_key(id).unwrap();
    route.action(press, |state, input| {
        state.press_this_computer_only(&key, keep, sync_on, input)
    })
}

/// The sentence each recorded answer leaves under the key's row, and
/// whether the list is read again: after a change the vault made, so the
/// row shows it, and after a refusal over a list that no longer holds.
fn expected(name: &str) -> (Option<&'static str>, bool) {
    match name.split_once('.').unwrap().1 {
        "set_synced_declined" => (
            Some("Not changed. Verifying it\u{2019}s you didn\u{2019}t complete."),
            false,
        ),
        "statement_outdated" | "stale_items" => (
            Some("Its copies changed since this list was read. Read again, then try again."),
            true,
        ),
        // Computers that saved different values each keep their own.
        _ => (None, true),
    }
}

const KEY_CASES: [&str; 9] = [
    "key.clear",
    "key.set_never_synced",
    "key.set_never_synced_sync_off",
    "key.set_synced",
    "key.set_synced_declined",
    "key.set_synced_sync_off",
    "key.stale_items",
    "key.statement_outdated",
    "key.sync_conflict",
];

const SECRET_CASES: [&str; 9] = [
    "secret.clear",
    "secret.set_never_synced",
    "secret.set_never_synced_sync_off",
    "secret.set_synced",
    "secret.set_synced_declined",
    "secret.set_synced_sync_off",
    "secret.stale_items",
    "secret.statement_outdated",
    "secret.sync_conflict",
];

#[test]
fn every_recorded_key_change_is_the_request_its_press_sends_and_its_answer_reads_as_worded() {
    for name in KEY_CASES {
        let case = case(name);
        let mut route = listed(name, &case);
        let id = press_key(&mut route, &case, true, Press::Direct)
            .unwrap_or_else(|| panic!("{name}: the press sends"));
        let (_, kind, body) = route.writes.last().unwrap().clone();
        assert_eq!(kind, WriteKind::Operator, "{name}");
        assert_eq!(body["method"], "operator.op", "{name}");
        assert_eq!(body["params"], case["params"], "{name}");
        assert_eq!(route.writes.len(), 1, "{name}: sent once");

        let reads = route.reads.len();
        route.operator_reply(id, case["reply"].clone());
        let (sentence, reread) = expected(name);
        let row = case["params"]["credential_id"].as_str().unwrap();
        assert_eq!(route.state.row_notice(row), sentence, "{name}");
        assert_eq!(route.reads.len() > reads, reread, "{name}: read again");
        assert_eq!(route.writes.len(), 1, "{name}: nothing is sent again");
    }
}

#[test]
fn every_recorded_secret_change_is_the_request_its_press_sends() {
    let now = Instant::now();
    for name in SECRET_CASES {
        let case = case(name);
        let page = secrets_page(&secrets_for(name, &case));
        let entry = page
            .entry(case["params"]["name"].as_str().unwrap())
            .unwrap()
            .clone();
        let keep = case["params"]["this_computer_only"].as_bool().unwrap();
        let mut gate = Gate::settled(now);
        let (_, _, body) = page
            .set_this_computer_only(
                &entry,
                keep,
                true,
                Input {
                    gate: &mut gate,
                    press: Press::Direct,
                    now,
                },
            )
            .unwrap_or_else(|| panic!("{name}: the press sends"));
        let body: Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(body["method"], "operator.op", "{name}");
        assert_eq!(body["params"], case["params"], "{name}");
        let reply = mark::decode_reply(&bytes(&case["reply"]));
        match expected(name).0 {
            None => assert_eq!(reply, Reply::Set(keep), "{name}"),
            Some(sentence) => {
                let Reply::Refused(code) = reply else {
                    panic!("{name}: {reply:?}")
                };
                assert_eq!(mark::refusal(&code), Some(sentence), "{name}");
            }
        }
    }
}

/// The vault still refuses it where this computer also looks after another
/// value of a computer that was removed. No recording has that.
#[test]
fn a_refusal_over_different_copies_keeps_its_sentence_and_reads_the_list_again() {
    let code = "sync_conflict_unresolved";
    assert_eq!(
        mark::refusal(code),
        Some("Its copies differ between your computers. Choose which copy to keep first.")
    );
    assert!(mark::rereads(code));
}

/// With sync off the vault still takes the change, but the app offers none
/// and sends none: the button shows only while keys and secrets sync.
#[test]
fn with_sync_off_or_unknown_no_press_sends_a_change() {
    for name in ["key.set_never_synced_sync_off", "key.set_synced_sync_off"] {
        let case = case(name);
        let mut route = listed(name, &case);
        assert_eq!(press_key(&mut route, &case, false, Press::Direct), None);
        assert!(route.writes.is_empty(), "{name}");
        assert_eq!(mark::offer(false, false), None);
    }
    let now = Instant::now();
    for name in [
        "secret.set_never_synced_sync_off",
        "secret.set_synced_sync_off",
    ] {
        let case = case(name);
        let page = secrets_page(&secrets_for(name, &case));
        let entry = page
            .entry(case["params"]["name"].as_str().unwrap())
            .unwrap();
        let mut gate = Gate::settled(now);
        assert!(
            page.set_this_computer_only(
                entry,
                true,
                false,
                Input {
                    gate: &mut gate,
                    press: Press::Direct,
                    now,
                },
            )
            .is_none(),
            "{name}"
        );
    }
}

/// A press made on a row as an earlier list showed it sends nothing, nor
/// does one the gate refuses, one on a row whose change is on its way, or
/// one that asks for the mark the row already has.
#[test]
fn the_gate_sends_a_key_change_once_and_only_for_the_row_as_drawn() {
    let name = "key.set_synced";
    let case = case(name);

    let mut route = listed(name, &case);
    assert_eq!(press_key(&mut route, &case, true, Press::Refused), None);
    assert!(route.writes.is_empty(), "the gate refused the press");

    let mut route = listed(name, &case);
    assert!(route.state.open_row(SYNCED_KEY));
    let drawn = route.state.row_key(SYNCED_KEY).unwrap();
    // Another computer edits the value: the list read again names another
    // version.
    let mut changed = case.clone();
    changed["params"]["items"][0]["version"] = json!(2);
    route.notice();
    route.reply(&route.read(ReadKind::List), keys_for(name, &changed));
    assert!(
        route
            .action(Press::Direct, |state, input| {
                state.press_this_computer_only(&drawn, true, true, input)
            })
            .is_none()
    );
    assert!(route.writes.is_empty(), "a stale press sends nothing");

    let mut route = listed(name, &case);
    let id = press_key(&mut route, &case, true, Press::Direct).unwrap();
    assert_eq!(
        press_key(&mut route, &case, true, Press::Direct),
        None,
        "nothing goes while the first waits for its answer"
    );
    assert_eq!(route.writes.len(), 1);
    route.operator_reply(id, case["reply"].clone());
    assert_eq!(route.writes.len(), 1, "an answer sends nothing again");

    // The mark the row already has is no change to make.
    let clear = self::case("key.clear");
    let mut route = listed("key.clear", &clear);
    assert!(route.state.open_row("apikey:openai:desk-local"));
    let key = route.state.row_key("apikey:openai:desk-local").unwrap();
    assert!(
        route
            .action(Press::Direct, |state, input| {
                state.press_this_computer_only(&key, true, true, input)
            })
            .is_none()
    );

    // Only on the open row.
    let mut route = listed(name, &case);
    let key = route.state.row_key(SYNCED_KEY).unwrap();
    assert!(
        route
            .action(Press::Direct, |state, input| {
                state.press_this_computer_only(&key, true, true, input)
            })
            .is_none()
    );
    assert!(route.writes.is_empty());
}

#[test]
fn the_gate_sends_a_secret_change_only_for_the_secret_as_drawn() {
    let name = "secret.set_synced";
    let case = case(name);
    let now = Instant::now();
    let input = |gate| Input {
        gate,
        press: Press::Direct,
        now,
    };
    let page = secrets_page(&secrets_for(name, &case));
    let drawn = page.entry("sync-listing-secret").unwrap().clone();
    let mut changed = case.clone();
    changed["params"]["items"][0]["version"] = json!(2);
    let page = secrets_page(&secrets_for(name, &changed));
    let mut gate = Gate::settled(now);
    assert!(
        page.set_this_computer_only(&drawn, true, true, input(&mut gate))
            .is_none(),
        "a stale press sends nothing"
    );
    let now_drawn = page.entry("sync-listing-secret").unwrap().clone();
    let mut gate = Gate::settled(now);
    assert!(
        page.set_this_computer_only(
            &now_drawn,
            true,
            true,
            Input {
                gate: &mut gate,
                press: Press::Refused,
                now,
            }
        )
        .is_none(),
        "the gate refused the press"
    );
    let mut gate = Gate::settled(now);
    assert!(
        page.set_this_computer_only(&now_drawn, false, true, input(&mut gate))
            .is_none(),
        "sharing a secret that is not kept here is no change"
    );
    let mut gate = Gate::settled(now);
    assert!(
        page.set_this_computer_only(&now_drawn, true, true, input(&mut gate))
            .is_some()
    );
}

/// The vault refuses the old operation; the app sends only v2 for keys,
/// and an answer it has no sentence of its own for reads as the app's
/// usual refusal line.
#[test]
fn an_unworded_refusal_reads_as_the_usual_refusal_line() {
    let refused = case("set_v1_refused");
    assert_eq!(refused["params"]["v"], 1);
    let name = "key.set_never_synced";
    let case = case(name);
    assert_eq!(case["params"]["v"], 2);
    let mut route = listed(name, &case);
    let id = press_key(&mut route, &case, true, Press::Direct).unwrap();
    route.operator_reply(id, refused["reply"].clone());
    let row = route.state.row("apikey:openai:desk-local").unwrap();
    let expected = words::refusal(
        RefusalCode::OperatorOpNotAllowed,
        crate::sign_ins::provider_name(
            row,
            row.fusiform_provider_id
                .as_deref()
                .and_then(|id| route.state.catalog_name(id)),
        ),
        Some(crate::sign_ins::row_name(row)),
    );
    assert_eq!(
        route.state.row_notice("apikey:openai:desk-local"),
        Some(expected.as_ref())
    );
}

/// A lost answer sends nothing again; the list is read again to show the
/// mark as the vault holds it.
#[test]
fn a_lost_answer_reads_the_list_again_and_sends_nothing() {
    let name = "key.set_synced";
    let case = case(name);
    let mut route = listed(name, &case);
    let id = press_key(&mut route, &case, true, Press::Direct).unwrap();
    let reads = route.reads.len();
    let lost = subc_client_rs::CallError::OutcomeUnknown("no answer".into());
    route
        .effects
        .extend(route.state.operator_reply(id, Err(&lost)));
    route.flush();
    assert!(route.reads.len() > reads, "the list is read again");
    assert_eq!(route.writes.len(), 1, "nothing is sent again");
    assert!(route.state.row_notice(SYNCED_KEY).is_some());
}

/// The vault's success shows on the row from the list it reads next, at
/// once, with no change notice from its watch yet: nothing is guessed
/// before that list answers.
#[test]
fn a_kept_key_shows_its_mark_from_the_next_list_without_waiting_for_the_watch() {
    let name = "key.set_never_synced";
    let case = case(name);
    let mut route = listed(name, &case);
    let id = press_key(&mut route, &case, true, Press::Direct).unwrap();
    let reads = route.reads.len();
    route.operator_reply(id, case["reply"].clone());
    assert_eq!(route.reads.len(), reads + 1, "the list is read at once");
    let row = "apikey:openai:desk-local";
    assert!(
        !route.state.row(row).unwrap().this_computer_only,
        "nothing changes before the list answers"
    );
    // The list as the vault now holds it, with the key marked; the watch
    // has said nothing.
    route.reply(&route.read(ReadKind::List), listing("connectors.list"));
    assert!(route.state.row(row).unwrap().this_computer_only);
    assert_eq!(route.state.row_notice(row), None);
    assert_eq!(route.writes.len(), 1, "nothing is sent again");
}
