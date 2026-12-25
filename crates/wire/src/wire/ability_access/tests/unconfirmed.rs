//! What Browser and Computer Use says of an ability turned off while
//! something of it, such as an email with Apple Mail, may still finish.

use super::*;

const WORDS: &str = "Access is off. Apple Mail may still finish an email or draft that was \
                     already handed to it.";

/// The recorded answer to `method`.
fn recorded(method: &str) -> Vec<u8> {
    let all: Vec<Value> = serde_json::from_str(fixture!(
        "apple-mail-withdrawals-1222b-pretag/withdrawals-unconfirmed.json"
    ))
    .unwrap();
    let exchange = all
        .iter()
        .find(|exchange| exchange["request"]["method"] == method)
        .unwrap();
    serde_json::to_vec(&exchange["response"]).unwrap()
}

/// `body` with `message` as its message, or none.
fn saying(message: Option<Value>) -> Vec<u8> {
    let mut body = json!({"outcome": "save_unconfirmed"});
    if let Some(message) = message {
        body["message"] = message;
    }
    serde_json::to_vec(&body).unwrap()
}

/// The recorded answer says access is off and isn't confirmed, with its own
/// words, bare, wrapped in a result or as an error frame alike.
#[test]
fn a_revoke_not_confirmed_yet_turned_the_ability_off() {
    let op = Op::AbilityAccessRevoke;
    let bare = recorded("ability_access.revoke");
    let said = Ok(Switched::Unconfirmed(Some(WORDS.to_owned())));
    assert_eq!(switch_answer(op, Ok(bare.clone())), said);
    assert_eq!(switched(op, &bare), Ok(State::None));
    let body: Value = serde_json::from_slice(&bare).unwrap();
    let wrapped = serde_json::to_vec(&json!({ "result": body })).unwrap();
    assert_eq!(switch_answer(op, Ok(wrapped)), said);
    let frame = ErrorBody::new("save_unconfirmed", WORDS);
    assert_eq!(switch_answer(op, Err(CallError::Module(frame))), said);
    // An ordinary answer says what it always did.
    assert_eq!(
        switch_answer(op, Ok(bytes("revoke"))),
        Ok(Switched::To(State::None))
    );
}

/// The same answer to a grant doesn't say what was saved, whatever words it
/// brings: alone it reads as one that couldn't be confirmed, and for several
/// abilities as one that never came, which the list read again settles.
#[test]
fn the_same_answer_to_a_grant_leaves_its_result_unknown() {
    let op = Op::AbilityAccessGrant;
    let body = recorded("ability_access.revoke");
    let unknown = Err(Refusal::Unknown(
        "Browser and Computer Use couldn\u{2019}t confirm what was saved.".into(),
    ));
    assert_eq!(switch_answer(op, Ok(body.clone())), unknown);
    let frame = || CallError::Module(ErrorBody::new("save_unconfirmed", WORDS));
    assert_eq!(switch_answer(op, Err(frame())), unknown);
    assert_eq!(granted_items(&[CALENDAR], &body), GrantResult::Lost);
    assert_eq!(
        grant_items_reply(&[CALENDAR], Err(frame())),
        GrantResult::Lost
    );
}

/// The service's words are used only as text of one line with 1 to 200
/// characters, the spaces around them aside. Without them the answer means
/// the same.
#[test]
fn only_one_line_of_1_to_200_characters_is_used_as_the_message() {
    let words = |message| match switch_answer(Op::AbilityAccessRevoke, Ok(saying(message))) {
        Ok(Switched::Unconfirmed(words)) => words,
        other => panic!("not an unconfirmed answer: {other:?}"),
    };
    // Counted in characters, not bytes.
    let longest = "\u{e9}".repeat(200);
    for (message, shown) in [
        ("x", "x"),
        (longest.as_str(), longest.as_str()),
        ("  Access is off.\n", "Access is off."),
    ] {
        assert_eq!(words(Some(json!(message))).as_deref(), Some(shown));
    }
    for message in [
        None,
        Some(json!(null)),
        Some(json!(7)),
        Some(json!(["Access is off."])),
        Some(json!("")),
        Some(json!(" \n ")),
        Some(json!("x".repeat(201))),
        Some(json!("Access is off.\nReally.")),
        Some(json!("Access is off.\rReally.")),
        Some(json!("Access is off.\u{2028}Really.")),
        Some(json!("Access is off.\u{85}Really.")),
    ] {
        assert_eq!(words(message.clone()), None, "{message:?}");
    }
}

/// A row's `message` follows the same rule as the answer's. One that can't
/// be shown is left out, and the row and the rest of the list still read.
#[test]
fn a_rows_message_is_used_only_as_one_line_that_can_be_shown() {
    let message = |said: Value| {
        let mut list: Value = serde_json::from_slice(&bytes("list.none")).unwrap();
        let row = &mut list["result"]["abilities"][0];
        row["withdrawal"] = json!("unconfirmed");
        row["message"] = said;
        let list = listed(&serde_json::to_vec(&list).unwrap()).unwrap();
        assert_eq!(list.len(), 3);
        assert!(list[0].unconfirmed());
        list[0].message.clone()
    };
    assert_eq!(
        message(json!(format!(" {WORDS}\n"))).as_deref(),
        Some(WORDS)
    );
    for unusable in [
        json!(null),
        json!(7),
        json!({"text": WORDS}),
        json!("  "),
        json!("x".repeat(201)),
        json!("Access is off.\nReally."),
    ] {
        assert_eq!(message(unusable.clone()), None, "{unusable}");
    }
}

/// A row's `withdrawal` says its removal isn't confirmed, whatever word it
/// has, and never costs the rest of the list. On a granted row it says
/// nothing.
#[test]
fn a_rows_withdrawal_counts_as_unconfirmed_whatever_it_says() {
    let calendar = |state: &str, withdrawal: Option<Value>| {
        let mut list: Value = serde_json::from_slice(&bytes("list.none")).unwrap();
        let row = &mut list["result"]["abilities"][0];
        row["state"] = json!(state);
        if let Some(withdrawal) = withdrawal {
            row["withdrawal"] = withdrawal;
        }
        let list = listed(&serde_json::to_vec(&list).unwrap()).unwrap();
        assert_eq!(list.len(), 3);
        assert!(list[1..].iter().all(|row| !row.unconfirmed()));
        list[0].unconfirmed()
    };
    for said in [
        json!("unconfirmed"),
        json!("a_word_newer_than_this_app"),
        json!(7),
        json!({"state": "unconfirmed"}),
    ] {
        assert!(calendar("none", Some(said.clone())), "{said}");
        assert!(!calendar("granted", Some(said.clone())), "{said}");
    }
    assert!(!calendar("none", None));
    assert!(!calendar("none", Some(json!(null))));
}
