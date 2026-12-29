use serde_json::{Value, json};

use super::*;
use crate::wire::recovery::{decode_prepare, decode_status, prepare_request, status_request};

/// The other computers' key in the vault's recording.
const THEIRS: &str = "cccccccccccccccccccccccccccccccc";

fn recorded() -> Value {
    serde_json::from_str(fixture!("recovery-create-fleet-key-v1/samples.json")).unwrap()
}

/// The recorded prepare reply, with public test words in place of its
/// `<recovery-words>`, and with `change` made to its result.
fn prepared(change: impl FnOnce(&mut Value)) -> Prepared {
    let words: Value =
        serde_json::from_str(fixture!("recovery-create-desktop-v1/words-to-id.json")).unwrap();
    let mut reply = recorded()["prepare"]["reply"].clone();
    reply["result"]["words"] = words["words"].clone();
    change(&mut reply["result"]);
    decode_prepare(Ok(reply.to_string().into_bytes())).unwrap()
}

fn status(change: impl FnOnce(&mut Value)) -> Status {
    let mut reply = recorded()["status_after_it"]["reply"].clone();
    change(&mut reply["result"]);
    decode_status(Ok(reply.to_string().as_bytes())).unwrap()
}

fn without_theirs(result: &mut Value) {
    result["fleet_recovery_key_id"] = Value::Null;
}

#[test]
fn the_recorded_requests_are_the_ones_this_app_sends() {
    let recorded = recorded();
    for (name, (_, _, body)) in [
        ("prepare", prepare_request(false)),
        ("status_after_it", status_request()),
    ] {
        let sent: Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(sent, recorded[name]["request"], "{name}");
    }
}

#[test]
fn either_recorded_reply_offers_the_other_computers_key() {
    let theirs = Some(Target {
        expect_id: THEIRS.into(),
        joining: true,
    });
    let quiet = status(without_theirs);
    let named = prepared(|_| {});
    assert_ne!(named.recovery_key_id, THEIRS);
    assert_eq!(offered(Some(&status(|_| {})), None), theirs, "the state");
    assert_eq!(offered(Some(&quiet), Some(&named)), theirs, "the new key");
    assert_eq!(offered(None, Some(&named)), theirs, "no state read yet");
    assert_eq!(
        text(THEIRS),
        "Its ID is cccccccc. You can use the same recovery key for the vault on each computer."
    );
}

#[test]
fn without_the_member_nothing_is_offered() {
    let quiet = status(without_theirs);
    let left_out = |result: &mut Value| {
        result
            .as_object_mut()
            .unwrap()
            .remove("fleet_recovery_key_id");
    };
    let silent = prepared(left_out);
    assert_eq!(offered(Some(&quiet), Some(&silent)), None);
    assert_eq!(offered(Some(&quiet), None), None);
    assert_eq!(offered(None, None), None);
    // An id of the shared key that this app can't read costs nothing: the
    // person still gets their new key.
    for odd in [Value::Null, json!(7), json!("not an id"), json!({})] {
        let odd = prepared(|result| result["fleet_recovery_key_id"] = odd);
        assert_eq!(offered(Some(&quiet), Some(&odd)), None);
    }
}

/// Replacing the very key all computers share makes a new one for this
/// computer: there is nothing else to use. A key of its own that differs is
/// one to give up for theirs.
#[test]
fn a_computer_that_keeps_the_shared_key_is_not_offered_it() {
    let keeps = |id: &str| {
        let id = id.to_owned();
        status(move |result| result["recovery_key_id"] = id.into())
    };
    assert_eq!(offered(Some(&keeps(THEIRS)), Some(&prepared(|_| {}))), None);
    let own = "0a".repeat(16);
    assert_eq!(
        offered(Some(&keeps(&own)), None),
        Some(Target {
            expect_id: THEIRS.into(),
            joining: false,
        })
    );
}

#[test]
fn a_second_key_goes_on_with_the_prepared_one_until_its_ten_minutes_are_over() {
    let ids = Ids::of(&prepared(|_| {}));
    let end = ids.expires_at_ms;
    assert_eq!(second(None, end), Second::FromTheStart);
    assert_eq!(second(Some(&ids), end - 1), Second::Prepared);
    assert_eq!(second(Some(&ids), end), Second::Anew);
}
