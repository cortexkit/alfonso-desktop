//! Deleting a synced secret, in a window whose Secrets calls are recorded:
//! the question says the secret goes on all the person's computers, and a
//! refused delete says why, reads the list once and sends nothing again.
//! When the computers hold different values, the chooser of them opens.

use super::*;

const LISTING: &str = include_str!("../../../../../fixtures/sync-conflict-listing-v1.2/cases.json");
/// `conflict`: the vault refusing a change because the computers hold
/// different values (`sync_conflict_unresolved`).
const CHANGES: &str = include_str!("../../../../../fixtures/sync-change-sets-v1.1/changes.json");
/// The refusal of a change whose reviewed values are gone (`not_found`).
const GONE: &str = include_str!("../../../../../fixtures/sync-change-sets-v1/phone.json");
/// The refusal of a change made before sets were reviewed
/// (`statement_outdated`).
const OUTDATED: &str = include_str!("../../../../../fixtures/sync-change-sets-v1.1/phone.json");
const NAME: &str = "sync-listing-secret";
const DISCLOSE: &str = "secrets-1-disclose-sync-listing-secret";
const CHOOSER: &str = "Choose a version of sync-listing-secret";
const CONFLICT: &str = "Your computers hold different versions of sync-listing-secret, so nothing was deleted. Choose the one to keep first.";
const CHANGED: &str =
    "sync-listing-secret changed on another computer, so nothing was deleted. Review it again.";

fn json_of(text: &str) -> Value {
    serde_json::from_str(text).unwrap()
}

/// Answers the one request on its way, which must be `method`, with `body`.
fn answer(rt: &mut Runtime<App>, method: &str, body: &Value) -> Value {
    let (purpose, message) = REQUESTS.with_borrow_mut(|requests| {
        assert_eq!(
            requests.len(),
            1,
            "exactly one request must reach the route"
        );
        requests.pop().unwrap()
    });
    assert_eq!(message["method"], method);
    let body = serde_json::to_vec(body).unwrap();
    rt.update(move |s, tx| driver::receive(s, purpose, Ok(body), tx));
    message
}

/// Whether some words on screen begin with `words`.
fn shows_start(rt: &Runtime<App>, words: &str) -> bool {
    rt.elements().iter().any(|e| {
        !e.exiting
            && e.text
                .as_deref()
                .is_some_and(|text| text.starts_with(words))
    })
}

/// The recorded list whose secret's computers hold two different values.
fn conflicted() -> Value {
    json_of(LISTING)["duplicates"][0]["response"].clone()
}

/// The same list once the computers agree: the secret saved with the same
/// value on `copies` of them.
fn agreeing(copies: usize) -> Value {
    let mut list = conflicted();
    let row = &mut list["result"]["secrets"][0];
    let first = row["sync_conflict"]["candidates"][0].clone();
    row.as_object_mut().unwrap().remove("sync_conflict");
    let items: Vec<Value> = (0..copies)
        .map(|at| {
            let mut item = first.clone();
            if at > 0 {
                item["item_id"] = format!("{at}").repeat(32).into();
                item["owner"] = format!("{at:032x}").into();
                item.as_object_mut().unwrap().remove("in_use");
            }
            item
        })
        .collect();
    row["sync"] = serde_json::json!({ "items": items });
    list
}

/// The vault's statement for deleting the secret as `list` lists it, on
/// all the person's computers.
fn statement(list: &Value) -> Value {
    let entry = alfonso_core::wire::secrets::decode_list(&serde_json::to_vec(list).unwrap())
        .unwrap()
        .secrets
        .remove(0);
    serde_json::from_slice(&scenes::synced_statement(&entry)).unwrap()
}

/// The Secrets tab listing `list`, with the secret opened and Delete
/// pressed: the statement request is the one call on its way.
fn deleting(list: &Value) -> Runtime<App> {
    let mut rt = window(HOME);
    answer(&mut rt, "secret.list", list);
    press(&mut rt, DISCLOSE);
    press(&mut rt, detail::DELETE);
    rt
}

/// Delete pressed on the secret saved on `copies` computers, its question
/// asked and confirmed: the delete itself is the one call on its way.
fn confirmed(copies: usize) -> Runtime<App> {
    let list = agreeing(copies);
    let mut rt = deleting(&list);
    answer(&mut rt, "secret.delete", &statement(&list));
    wait(&mut rt, "the question names every computer", |rt| {
        has_words(rt, &format!("Delete {NAME} on all your computers?"))
    });
    press(&mut rt, draw::CONFIRM);
    rt
}

/// Draws a second's frames, then checks that nothing was sent.
fn nothing_more(rt: &mut Runtime<App>, message: &str) {
    for _ in 0..60 {
        rt.frame(1. / 60.);
    }
    quiet(message);
}

#[test]
fn a_synced_secrets_question_names_all_computers_and_its_copies() {
    let one = agreeing(1);
    let mut rt = deleting(&one);
    answer(&mut rt, "secret.delete", &statement(&one));
    wait(&mut rt, "the question names every computer", |rt| {
        has_words(rt, &format!("Delete {NAME} on all your computers?"))
            // The question says only what deleting does: the button names
            // the step that confirms it.
            && has_words(
                rt,
                "Every computer removes it for good, with every grant on it.",
            )
    });
    nothing_more(&mut rt, "the question alone sends nothing");

    let three = agreeing(3);
    let mut rt = deleting(&three);
    answer(&mut rt, "secret.delete", &statement(&three));
    wait(&mut rt, "the question names the copies", |rt| {
        has_words(
            rt,
            "Every computer removes it for good, with every grant on it. It\u{2019}s saved with the same value on 3 computers.",
        )
    });
    nothing_more(&mut rt, "the question alone sends nothing");
}

#[test]
fn a_conflict_refusing_the_statement_opens_the_chooser_and_sends_nothing_more() {
    let mut rt = deleting(&agreeing(1));
    answer(
        &mut rt,
        "secret.delete",
        &json_of(CHANGES)["conflict"]["response"],
    );
    wait(&mut rt, "the refusal is said", |rt| has_words(rt, CONFLICT));
    // The list is read once, so the chooser can show the values.
    answer(&mut rt, "secret.list", &conflicted());
    wait(&mut rt, "the chooser opened", |rt| has_words(rt, CHOOSER));
    nothing_more(&mut rt, "a refused delete sends nothing more");
}

#[test]
fn a_conflict_refusing_the_delete_opens_the_chooser_and_sends_nothing_more() {
    let mut rt = confirmed(1);
    let commit = answer(
        &mut rt,
        "secret.delete",
        &json_of(CHANGES)["conflict"]["response"],
    );
    assert!(commit["params"]["envelope_b64url"].is_string());
    wait(&mut rt, "the refusal is said", |rt| has_words(rt, CONFLICT));
    answer(&mut rt, "secret.list", &conflicted());
    wait(&mut rt, "the chooser opened", |rt| has_words(rt, CHOOSER));
    nothing_more(&mut rt, "a refused delete is never sent again");
}

#[test]
fn a_delete_of_values_gone_stale_reads_the_list_once_and_a_fresh_press_reviews_it() {
    let mut rt = confirmed(1);
    answer(
        &mut rt,
        "secret.delete",
        &json_of(GONE)["presigned_v1_mixed_batch"]["response"],
    );
    wait(&mut rt, "the refusal is said", |rt| has_words(rt, CHANGED));
    let now = agreeing(2);
    answer(&mut rt, "secret.list", &now);
    nothing_more(&mut rt, "a refused delete is never sent again");
    assert!(!has_words(&rt, CHOOSER), "nothing to choose between");

    // A fresh Delete asks for the statement of the values listed now.
    press(&mut rt, detail::DELETE);
    let request = answer(&mut rt, "secret.delete", &statement(&now));
    assert_eq!(request["params"], serde_json::json!({ "name": NAME }));
    wait(&mut rt, "the question names both copies", |rt| {
        shows_start(
            rt,
            "Every computer removes it for good, with every grant on it. It\u{2019}s saved with the same value on 2 computers.",
        )
    });
    nothing_more(&mut rt, "the question alone sends nothing");
}

#[test]
fn a_statement_for_other_values_reads_the_list_once_and_sends_nothing_more() {
    let mut rt = deleting(&agreeing(1));
    // The vault's statement names the values as another computer left them.
    answer(&mut rt, "secret.delete", &statement(&agreeing(2)));
    wait(&mut rt, "the refusal is said", |rt| has_words(rt, CHANGED));
    answer(&mut rt, "secret.list", &agreeing(2));
    nothing_more(&mut rt, "nothing is sent again");
    assert!(!has_words(
        &rt,
        &format!("Delete {NAME} on all your computers?")
    ));
}

#[test]
fn an_outdated_statement_keeps_todays_line() {
    let line = "Nothing changed. Update Alfonso, then review the saved versions again.";
    let refused = json_of(OUTDATED)["presigned_v1_mixed_batch"]["response"].clone();
    let mut rt = deleting(&agreeing(1));
    answer(&mut rt, "secret.delete", &refused);
    wait(&mut rt, "the refusal is said", |rt| has_words(rt, line));
    nothing_more(&mut rt, "a refused statement reads and sends nothing");

    let mut rt = confirmed(1);
    answer(&mut rt, "secret.delete", &refused);
    wait(&mut rt, "the refusal is said", |rt| has_words(rt, line));
    answer(&mut rt, "secret.list", &agreeing(1));
    nothing_more(&mut rt, "a refused delete is never sent again");
    assert!(!has_words(&rt, CHOOSER));
}
