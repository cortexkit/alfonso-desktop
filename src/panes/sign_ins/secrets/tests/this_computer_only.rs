//! Keeping a secret on this computer alone, in a window whose Secrets calls
//! are recorded: each press sends the vault's recorded request once,
//! through the input gate, and each recorded answer leaves its sentence
//! under the row. The button shows only while keys and secrets sync.

use super::*;

const SAMPLES: &str = include_str!(
    "../../../../../fixtures/this-computer-only-desktop-v1/this-computer-only-desktop.json"
);

fn case(name: &str) -> Value {
    let samples: Value = serde_json::from_str(SAMPLES).unwrap();
    samples["cases"][name].clone()
}

/// The Secrets tab listing the recorded secrets, with the secret `case`
/// changes listed as it was when pressed, open, and with keys and secrets
/// syncing as `sync` says.
fn listed(case: &Value, sync: Option<bool>) -> Runtime<App> {
    let params = &case["params"];
    let name = params["name"].as_str().unwrap().to_owned();
    let mut list = serde_json::from_str::<Value>(SAMPLES).unwrap()["cases"]["listings"]
        ["secret.list"]["reply"]
        .clone();
    for row in list["result"]["secrets"].as_array_mut().unwrap() {
        if row["name"] != name.as_str() {
            continue;
        }
        let row = row.as_object_mut().unwrap();
        row.remove("this_computer_only");
        if params["this_computer_only"] == false {
            row.insert("this_computer_only".into(), Value::Bool(true));
        }
        if let Some(items) = params.get("items") {
            let items: Vec<Value> = items
                .as_array()
                .unwrap()
                .iter()
                .map(|item| {
                    serde_json::json!({"item_id": item["item_id"], "version": item["version"],
                        "owner": "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa", "created_at_ms": 1_700_000_000_000_i64})
                })
                .collect();
            row.insert("sync".into(), serde_json::json!({ "items": items }));
        }
    }
    let mut rt = window(HOME);
    reply(
        &mut rt,
        "secret.list",
        &serde_json::json!({ "reply": list }).to_string(),
    );
    rt.update(move |s, _| {
        crate::panes::sign_ins::sync_setting::picture(s, sync);
        s.panes.sign_ins.secrets.opened = Some(name);
    });
    rt
}

/// Presses the open secret's button, and the question's Keep only here
/// when the secret is synced.
fn press_change(rt: &mut Runtime<App>, case: &Value) {
    let name = case["params"]["name"].as_str().unwrap();
    press(rt, &detail::mark_key(name));
    if case["params"].get("items").is_some() {
        wait(rt, "the question opens", |rt| {
            has_words(rt, "It stays on this computer.")
        });
        quiet("opening the question sends nothing");
        press(rt, crate::dialog::CONFIRM);
    }
}

#[test]
fn each_recorded_secret_change_is_sent_once_and_its_answer_shows_under_the_row() {
    for (name, sentence) in [
        ("secret.set_never_synced", None),
        ("secret.clear", None),
        ("secret.set_synced", None),
        (
            "secret.set_synced_declined",
            Some("Not changed. Verifying it\u{2019}s you didn\u{2019}t complete."),
        ),
        (
            "secret.stale_items",
            Some("Its copies changed since this list was read. Read again, then try again."),
        ),
        // Copies with different values: each computer keeps its own.
        ("secret.sync_conflict", None),
    ] {
        let case = case(name);
        let mut rt = listed(&case, Some(true));
        press_change(&mut rt, &case);
        let sent = reply(&mut rt, "operator.op", &case.to_string());
        assert_eq!(sent["params"], case["params"], "{name}");
        // Whatever the answer, the list is read once again, and nothing
        // else is sent.
        let (purpose, message) = REQUESTS.with_borrow_mut(|requests| {
            assert_eq!(requests.len(), 1, "{name}");
            requests.pop().unwrap()
        });
        assert!(matches!(purpose, Purpose::List), "{name}");
        assert_eq!(message["method"], "secret.list", "{name}");
        let shown = rt
            .state
            .panes
            .sign_ins
            .secrets
            .mark_refused
            .as_ref()
            .map(|(_, words)| words.to_string());
        assert_eq!(shown.as_deref(), sentence, "{name}");
        if let Some(sentence) = sentence {
            wait(&mut rt, "the sentence shows under the row", |rt| {
                has_words(rt, sentence)
            });
        }
    }
}

/// An answer the page has no sentence of its own for reads as the page's
/// usual refusal line.
#[test]
fn an_unworded_refusal_reads_as_the_usual_refusal_line() {
    let case = case("secret.set_never_synced");
    let mut rt = listed(&case, Some(true));
    press_change(&mut rt, &case);
    let refused = self::case("set_v1_refused");
    reply(&mut rt, "operator.op", &refused.to_string());
    let usual = rules::refusal(&alfonso_core::wire::secrets::Failure::Refused {
        code: "operator_op_not_allowed".into(),
        remedy_member: None,
        key_unusable: None,
    });
    assert_eq!(
        rt.state
            .panes
            .sign_ins
            .secrets
            .mark_refused
            .as_ref()
            .map(|(_, words)| words.as_ref()),
        Some(usual)
    );
}

/// With sync off, or before the setting is read, no button shows and
/// nothing can be sent.
#[test]
fn the_button_shows_only_while_keys_and_secrets_sync() {
    let case = case("secret.set_never_synced");
    let key = detail::mark_key("desk-local");
    for sync in [Some(false), None] {
        let mut rt = listed(&case, sync);
        for _ in 0..10 {
            rt.frame(1. / 60.);
        }
        assert!(rect_of(&rt, &key).is_none(), "{sync:?}");
        assert!(has_words(&rt, "Delete desk-local…"), "the secret is open");
        quiet("nothing is sent");
    }
    let mut rt = listed(&case, Some(true));
    wait(&mut rt, "the button shows with sync on", |rt| {
        rect_of(rt, &key).is_some()
    });
}

/// A question opened while one read proved keys and secrets sync loses its
/// authority when that read is set aside, even when the next read says
/// sync is on again: its Keep only here sends nothing. Opened afresh, the
/// question's Keep only here sends the change once.
#[test]
fn a_secret_question_never_regains_authority_from_a_later_read() {
    let case = case("secret.set_synced");
    let name = case["params"]["name"].as_str().unwrap();
    let mut rt = listed(&case, Some(true));
    press(&mut rt, &detail::mark_key(name));
    wait(&mut rt, "the question opens", |rt| {
        has_words(rt, "It stays on this computer.")
    });
    let event = alfonso_core::wire::settings::decode_watch(
        &serde_json::to_vec(&serde_json::json!({
            "event": "change", "module_id": "claustrum", "status": "adopted",
        }))
        .unwrap(),
    )
    .unwrap()
    .unwrap();
    rt.update(move |s, _| crate::source::settings_reads::take_watch(&mut s.data, event));
    // The read out when the change came answers and is set aside; the one
    // asked after it proves sync on again.
    let first = rt.state.panes.sign_ins.sync.asks.clone().unwrap()[0];
    rt.update(move |s, _| {
        crate::panes::sign_ins::sync_setting::receive(s, first, Some(true));
    });
    wait(&mut rt, "the setting is read again", |rt| {
        rt.state.panes.sign_ins.sync.asks.as_ref().unwrap().len() == 2
    });
    let second = rt.state.panes.sign_ins.sync.asks.clone().unwrap()[1];
    rt.update(move |s, _| {
        crate::panes::sign_ins::sync_setting::receive(s, second, Some(true));
    });
    rt.frame(0.);
    assert!(crate::panes::sign_ins::sync_setting::on(&rt.state));
    assert!(
        has_words(&rt, "It stays on this computer."),
        "the old question is still open"
    );
    press(&mut rt, crate::dialog::CONFIRM);
    rt.frame(0.);
    quiet("the old question sent");

    press(&mut rt, &detail::mark_key(name));
    wait(&mut rt, "the question opens afresh", |rt| {
        has_words(rt, "It stays on this computer.")
    });
    // A second on, so this click is a press of its own, not a double click.
    rt.frame(1.);
    press(&mut rt, crate::dialog::CONFIRM);
    let sent = reply(&mut rt, "operator.op", &case.to_string());
    assert_eq!(sent["params"], case["params"]);
}
