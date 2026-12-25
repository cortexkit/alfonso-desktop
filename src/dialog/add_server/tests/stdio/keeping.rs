//! Save program with secret variables: each key goes to the vault once,
//! before the plan and in row order, and every stop says at each variable
//! what became of its key.

use super::*;
use crate::panes::sign_ins::connect_samples;

/// The entry with `variables`, each as the settings hold it.
fn entry(variables: Value) -> Value {
    json!({ "access": "folders_internet", "command": "notes-index", "env": variables })
}

fn kept(name: &str) -> Value {
    json!({ "credential_ref": { "vault_ref": key_id(name) } })
}

/// Every create's parameters, oldest first.
fn creates() -> Vec<Value> {
    sent("apikey.create")
        .into_iter()
        .map(|body| body["params"].clone())
        .collect()
}

/// The vault keeps another key under the name, as recorded.
fn taken() -> Result<Vec<u8>, CallError> {
    let sample: Value = serde_json::from_str(include_str!(
        "../../../../../fixtures/mcp-remote-key-v1/mcp-remote-key.json"
    ))
    .unwrap();
    body(sample["apikey.create"]["exists"]["body"].clone())
}

/// No secret is drawn, spoken, held by core or sent anywhere but to the
/// vault's create.
fn kept_secret(rt: &Runtime<App>) {
    assert!(unseen(rt, SENTINEL));
    assert!(!format!("{:?}", program(rt).variables).contains(SENTINEL));
    assert!(!format!("{:?}", reads::saves(&rt.state)).contains(SENTINEL));
    assert!(!format!("{:?}", settings_calls(rt)).contains(SENTINEL));
    assert!(!all_sent().contains(SENTINEL));
}

#[test]
fn each_key_is_kept_before_the_plan_in_row_order() {
    let mut rt = filled();
    add_secrets(&mut rt, &["TOKEN", "API_KEY"]);
    // One more that isn't secret, whose value shows.
    press(&mut rt, keys::ADD_VARIABLE);
    let id = program(&rt).fields.last().unwrap().id;
    type_into(&mut rt, &keys::variable_name(id), "REGION");
    press(&mut rt, &keys::variable_secret(id));
    settle(&mut rt);
    type_into(&mut rt, &keys::variable_value(id, false), "eu");
    to_review(&mut rt, By::Pointer);
    for line in [
        "TOKEN \u{b7} kept in the vault",
        "API_KEY \u{b7} kept in the vault",
        "REGION \u{b7} eu",
    ] {
        assert!(shows(&rt, line), "{line}");
    }
    kept_secret(&rt);
    crate::gate::take_authorized();
    press(&mut rt, keys::SAVE_PROGRAM);
    let gate = crate::gate::take_authorized();
    assert_eq!(gate.len(), 1);
    assert_eq!(gate[0].kind, save::CREATE_AND_SAVE);
    assert!(!format!("{gate:?}").contains(SENTINEL));
    assert_eq!(sent_so_far(&rt), writes(1, 0, 0, 0));
    answer(&mut rt, "apikey.create", key_kept("TOKEN"));
    assert_eq!(sent_so_far(&rt), writes(2, 0, 0, 0));
    kept_secret(&rt);
    answer(&mut rt, "apikey.create", key_kept("API_KEY"));
    assert_eq!(sent_so_far(&rt), writes(2, 1, 0, 0));
    let names: Vec<Value> = creates().iter().map(|sent| sent["name"].clone()).collect();
    assert_eq!(
        names,
        ["mcp-env-notes-index:TOKEN", "mcp-env-notes-index:API_KEY"]
    );
    assert_eq!(creates()[0]["key"], format!("{SENTINEL}-TOKEN"));
    assert_eq!(creates()[1]["key"], format!("{SENTINEL}-API_KEY"));
    assert_eq!(
        planned_edit(&rt).1,
        entry(json!({
            "TOKEN": kept("TOKEN"), "API_KEY": kept("API_KEY"), "REGION": { "value": "eu" },
        }))
    );
    let plan = exact_plan(&rt);
    answer_plan(&mut rt, plan);
    assert_eq!(sent_so_far(&rt), writes(2, 1, 1, 0));
    answer_apply(&mut rt, Answer::Applied(8));
    assert_eq!(shown(&rt), Some(Stdio::Install));
    assert!(
        program(&rt).fields.is_empty(),
        "no field holds a key any more"
    );
    kept_secret(&rt);
}

#[test]
fn a_receipt_of_another_key_never_reaches_a_plan() {
    let mut rt = reviewed_with_secrets(&["TOKEN", "API_KEY"]);
    press(&mut rt, keys::SAVE_PROGRAM);
    answer(&mut rt, "apikey.create", key_kept("API_KEY"));
    assert_eq!(sent_so_far(&rt), writes(1, 0, 0, 0));
    assert!(shows(&rt, save::NOT_SAVED));
}

/// A failed or lost second create stops before the plan. Each row says what
/// became of its key.
#[test]
fn a_create_that_fails_stops_before_the_plan() {
    for (case, reply, second) in [
        (
            "refused",
            refusal("vault_locked", None),
            variables::STOP_NOTHING,
        ),
        ("lost", lost(), variables::STOP_MAYBE),
        ("taken", taken(), variables::STOP_ALREADY),
    ] {
        let mut rt = reviewed_with_secrets(&["TOKEN", "API_KEY"]);
        press(&mut rt, keys::SAVE_PROGRAM);
        answer(&mut rt, "apikey.create", key_kept("TOKEN"));
        answer(&mut rt, "apikey.create", reply);
        assert_eq!(sent_so_far(&rt), writes(2, 0, 0, 0), "{case}");
        assert!(shows(&rt, save::NOT_SAVED), "{case}");
        // The vault is read for the keys, and no key goes again by itself.
        answer(&mut rt, "connectors.list", vault_lists(&["TOKEN"]));
        assert_eq!(
            said_of(&rt, 0).as_deref(),
            Some(variables::STOP_NOT_USED),
            "{case}"
        );
        assert_eq!(said_of(&rt, 1).as_deref(), Some(second), "{case}");
        // The form says it of the same rows.
        press(&mut rt, keys::BACK);
        settle(&mut rt);
        assert!(shows(&rt, variables::STOP_NOT_USED), "{case}");
        assert!(shows(&rt, second), "{case}");
        assert_eq!(sent_so_far(&rt), writes(2, 0, 0, 0), "{case}");
        kept_secret(&rt);
    }
}

/// A declined save keeps the key it made: the next press uses that very key
/// once the vault's list shows it, and creates none.
#[test]
fn a_kept_key_is_used_again_and_no_other_is_made() {
    let mut rt = reviewed_with_secrets(&["TOKEN"]);
    press(&mut rt, keys::SAVE_PROGRAM);
    answer(&mut rt, "apikey.create", key_kept("TOKEN"));
    let plan = exact_plan(&rt);
    answer_plan(&mut rt, plan);
    answer_apply(&mut rt, Answer::Declined);
    assert_eq!(sent_so_far(&rt), writes(1, 1, 1, 1));
    assert!(shows(&rt, save::DECLINED));
    assert!(shows(&rt, variables::CHECKING_KEY));
    assert!(
        !enabled(&rt, keys::SAVE_PROGRAM),
        "the vault is asked first"
    );
    // A read that fails says so, and Check again reads once more.
    let vault_reads = count("connectors.list");
    answer(&mut rt, "connectors.list", lost());
    assert!(shows(&rt, variables::KEY_UNCHECKED));
    press(&mut rt, keys::CHECK_VAULT);
    settle(&mut rt);
    assert_eq!(count("connectors.list"), vault_reads + 1);
    answer(&mut rt, "connectors.list", vault_lists(&["TOKEN"]));
    assert_eq!(said_of(&rt, 0).as_deref(), Some(variables::STOP_NOT_USED));
    assert!(enabled(&rt, keys::SAVE_PROGRAM));
    rt.frame(1.);
    press(&mut rt, keys::SAVE_PROGRAM);
    assert_eq!(sent_so_far(&rt), writes(1, 2, 1, 1), "no second create");
    assert_eq!(
        planned_edit(&rt).1,
        entry(json!({ "TOKEN": kept("TOKEN") }))
    );
}

/// Another value under a name this opening already used can't be saved while
/// the vault holds the key; another name can.
#[test]
fn a_changed_value_under_a_used_name_is_refused_before_the_press() {
    let mut rt = reviewed_with_secrets(&["TOKEN"]);
    press(&mut rt, keys::SAVE_PROGRAM);
    answer(&mut rt, "apikey.create", key_kept("TOKEN"));
    answer_plan(&mut rt, Planned::Lost);
    answer(&mut rt, "connectors.list", vault_lists(&["TOKEN"]));
    press(&mut rt, keys::BACK);
    let id = program(&rt).fields[0].id;
    paste_into(&mut rt, &keys::variable_value(id, true), "-changed");
    assert!(shows(&rt, variables::STOP_ALREADY));
    press(&mut rt, keys::CONTINUE);
    assert_eq!(shown(&rt), Some(Stdio::Form), "it goes no further");
    assert_eq!(focused(&rt), Some(keys::variable_name(id)));
    retype(&mut rt, &keys::variable_name(id), "TOKEN_2");
    to_review(&mut rt, By::Pointer);
    rt.frame(1.);
    press(&mut rt, keys::SAVE_PROGRAM);
    assert_eq!(sent_so_far(&rt), writes(2, 1, 0, 0), "a new key");
    assert_eq!(creates()[1]["name"], "mcp-env-notes-index:TOKEN_2");
}

/// While it isn't known whether a program can be given a saved key, nothing
/// with a secret is saved, and the secret stays as it is.
#[test]
fn save_waits_while_the_approval_status_is_unread_or_failed() {
    let mut rt = reviewed_with_secrets(&["TOKEN"]);
    assert!(enabled(&rt, keys::SAVE_PROGRAM));
    relink(&mut rt, Some(2));
    answer_list(&mut rt, RECORDED);
    answer_settings(&mut rt, Some(show_of(&[])));
    answer(&mut rt, "connections.overview", overview(Vec::new()));
    assert!(!enabled(&rt, keys::SAVE_PROGRAM), "unread on the new link");
    assert!(shows(&rt, save::NEXT), "nor is it said that it asks");
    answer_status(&mut rt, None);
    assert!(shows(&rt, variables::SECRETS_UNCHECKED));
    assert!(!enabled(&rt, keys::SAVE_PROGRAM));
    press(&mut rt, keys::SAVE_PROGRAM);
    assert_eq!(sent_so_far(&rt), Sent::default());
    press(&mut rt, keys::TRY_SECRETS);
    settle(&mut rt);
    answer_status(&mut rt, Some("stamped"));
    assert!(enabled(&rt, keys::SAVE_PROGRAM));
    // Where it turns out that no key can be kept, the value is erased.
    relink(&mut rt, Some(3));
    answer_all_but_status(&mut rt);
    answer_status(&mut rt, Some("unstamped"));
    assert!(shows(&rt, variables::NO_SECRETS));
    assert!(!enabled(&rt, keys::SAVE_PROGRAM));
    assert!(program(&rt).fields[0].value.text.is_empty());
    assert_eq!(sent_so_far(&rt), Sent::default());
}

fn answer_all_but_status(rt: &mut Runtime<App>) {
    answer_list(rt, RECORDED);
    answer_settings(rt, Some(show_of(&[])));
    answer(rt, "connections.overview", overview(Vec::new()));
}

/// The app's own copy of the vault's list changes while a stopped save's key
/// is waited for: the vault itself is read again.
#[test]
fn a_change_of_the_vaults_list_reads_it_again() {
    let mut rt = reviewed_with_secrets(&["TOKEN"]);
    press(&mut rt, keys::SAVE_PROGRAM);
    answer(&mut rt, "apikey.create", taken());
    answer(&mut rt, "connectors.list", vault_lists(&["TOKEN"]));
    assert_eq!(said_of(&rt, 0).as_deref(), Some(variables::STOP_ALREADY));
    let before = count("connectors.list");
    settle(&mut rt);
    assert_eq!(count("connectors.list"), before);
    // Sign-ins & keys reads its list after the person removed the key there.
    rt.update(|s, _| {
        connect_samples::rows(s, connect_samples::Look::Done);
        s.wake_for_poll();
    });
    settle(&mut rt);
    assert_eq!(count("connectors.list"), before + 1);
    answer(&mut rt, "connectors.list", vault_lists(&[]));
    assert!(enabled(&rt, keys::SAVE_PROGRAM));
    rt.frame(1.);
    press(&mut rt, keys::SAVE_PROGRAM);
    assert_eq!(sent_so_far(&rt), writes(2, 0, 0, 0), "a new create");
}
