use serde_json::{Value, json};
use subc_client_rs::CallError;
use subc_protocol::ErrorBody;

use super::*;

const SAMPLES: &str = include_str!("../../../../../fixtures/rename-ops-v1/ops.json");

/// Each sample case by its id, and how this app reads its outcome.
fn expected(id: &str) -> Outcome {
    match id {
        // Callosum keeps the name exactly as sent, spaces included.
        "success-plain" => Ok(Some(" Studio desk ".into())),
        "success-non-ascii" => Ok(Some("Renamed 🌿 computer".into())),
        "cloud-bad-request" => Err(Refusal::CloudRefused),
        "cloud-sign-in-refused" | "no-account-sign-in" => Err(Refusal::NotSignedIn),
        "cloud-route-not-found" => Err(Refusal::CloudUnsupported),
        "cloud-rate-limited" | "cloud-unavailable" | "transport-unavailable" => {
            Err(Refusal::Unavailable)
        }
        "name-empty" | "name-too-long" | "name-control" | "name-pipe" => Err(Refusal::InvalidName),
        "caller-not-direct" => Err(Refusal::Other),
        other => panic!("a sample case this test doesn't know: {other}"),
    }
}

fn cases() -> Vec<Value> {
    let samples: Value = serde_json::from_str(SAMPLES).unwrap();
    samples["cases"].as_array().unwrap().clone()
}

/// The outcome `send_using` gives for one case's recorded outcome.
async fn outcome_of(case: &Value) -> Outcome {
    let name = case["request"]["params"]["name"].as_str().unwrap();
    let outcome = case["outcome"].clone();
    send_using(name, async move |op, _| {
        assert_eq!(op, Op::CallosumRename);
        match outcome.get("reply") {
            Some(reply) => Ok(serde_json::to_vec(reply).unwrap()),
            None => Err(CallError::Module(
                serde_json::from_value::<ErrorBody>(outcome["error"].clone()).unwrap(),
            )),
        }
    })
    .await
}

#[tokio::test]
async fn every_sample_request_and_outcome_reads_as_callosum_means_it() {
    let cases = cases();
    assert_eq!(cases.len(), 14, "a sample case was added or lost");
    for case in &cases {
        let id = case["id"].as_str().unwrap();
        let name = case["request"]["params"]["name"].as_str().unwrap();
        let (_, _, body) = request(Op::CallosumRename, &params(name));
        assert_eq!(
            serde_json::from_slice::<Value>(&body).unwrap(),
            case["request"],
            "{id}: the request differs from the sample"
        );
        assert_eq!(outcome_of(case).await, expected(id), "{id}");
    }
}

/// The app decides on the code and, for a refused name, the reason in the
/// detail. The message is an example: another message reads the same, and a
/// message that names a different refusal changes nothing.
#[tokio::test]
async fn a_refusal_is_read_from_its_code_and_reason_never_its_message() {
    for mut case in cases() {
        let id = case["id"].as_str().unwrap().to_owned();
        let Some(error) = case["outcome"].get_mut("error") else {
            continue;
        };
        error["message"] = json!("the cloud doesn't support renaming yet");
        assert_eq!(outcome_of(&case).await, expected(&id), "{id}");
    }
    for detail in [
        None,
        Some(json!({})),
        Some(json!({ "reason": "a_reason_from_later" })),
        Some(json!({ "reason": 7 })),
    ] {
        let mut body = ErrorBody::new("fed_rename_refused", "device name must be 1 to 64 bytes");
        body.detail = detail.clone();
        assert_eq!(
            failure(&CallError::Module(body)),
            Refusal::Other,
            "{detail:?}"
        );
    }
    assert_eq!(
        failure(&CallError::Module(ErrorBody::new(
            "fed_some_later_code",
            "this computer is not signed in to an account"
        ))),
        Refusal::Other
    );
}

/// A call Callosum never answered says so in the app's shared words for an
/// unreachable module, which never claim the name stayed as it was.
#[test]
fn an_unanswered_rename_keeps_the_words_for_why() {
    for error in [
        CallError::OutcomeUnknown("read timed out after 20 s".into()),
        CallError::NotSent("reply channel closed".into()),
    ] {
        let words = super::super::out_of_reach("callosum", &error);
        assert_eq!(failure(&error), Refusal::Unanswered(words));
    }
}

/// A success whose reply holds no name this app can read is still a
/// rename: no refusal, and no name made up for it.
#[tokio::test]
async fn a_reply_without_a_readable_name_renames_without_a_name() {
    for reply in [
        &b"{}"[..],
        b"{\"name\": 4}",
        b"not json",
        b"{\"result\": {\"name\": \"Studio desk\"}}",
    ] {
        let outcome = send_using("Studio desk", async |_, _| Ok(reply.to_vec())).await;
        assert_eq!(outcome, Ok(None), "{}", String::from_utf8_lossy(reply));
    }
}

fn held(name: Option<&str>) -> crate::wire::computers::Computers {
    let mut held = crate::wire::computers::Computers::default();
    held.inventory = Some(crate::wire::computers::Inventory {
        fingerprint: Some("a94e3b17c0d258f671ab9e04d3c5620f".into()),
        name: name.map(str::to_owned),
        devices: Vec::new(),
        unpaired_hub: None,
        local_network_refused: false,
        ..crate::wire::computers::Inventory::default()
    });
    held
}

#[test]
fn one_rename_goes_out_at_a_time_and_its_answer_names_the_computer() {
    let mut held = held(Some("mac-garden"));
    assert!(held.rename.begin("Studio desk"));
    assert!(!held.rename.begin("Other desk"), "a second rename went out");
    assert_eq!(held.rename.sending(), Some("Studio desk"));
    held.apply_rename(Err(Refusal::Unavailable));
    assert_eq!(held.rename.sending(), None);
    assert_eq!(
        held.rename.ended(),
        Some(&Ended::Refused {
            name: "Studio desk".into(),
            refusal: Refusal::Unavailable
        })
    );
    assert_eq!(
        held.inventory.as_ref().unwrap().name.as_deref(),
        Some("mac-garden"),
        "a refusal changed the name shown"
    );
    assert!(held.rename.begin("Studio desk"));
    assert_eq!(held.rename.ended(), None, "a new send forgets the refusal");
    held.apply_rename(Ok(Some("Studio desk".into())));
    assert_eq!(held.rename.ended(), Some(&Ended::Renamed));
    assert_eq!(
        held.inventory.as_ref().unwrap().name.as_deref(),
        Some("Studio desk")
    );
    held.rename.put_away();
    assert_eq!(held.rename.ended(), None);
}

#[test]
fn a_rename_with_no_name_in_its_reply_keeps_the_name_shown() {
    let mut held = held(Some("mac-garden"));
    held.rename.begin("Studio desk");
    held.apply_rename(Ok(None));
    assert_eq!(held.rename.ended(), Some(&Ended::Renamed));
    assert_eq!(
        held.inventory.as_ref().unwrap().name.as_deref(),
        Some("mac-garden"),
        "the app named the computer with a name Connected Devices didn't send"
    );
}
