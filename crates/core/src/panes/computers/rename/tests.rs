use std::borrow::Cow;

use serde_json::Value;

use super::*;
use crate::wire::computers::Inventory;

const SAMPLES: &str = include_str!("../../../../../../fixtures/rename-ops-v1/ops.json");

const NOT_SIGNED_IN: &str =
    "This computer isn’t signed in to your account, so it can’t be renamed.";
const NO_ANSWER: &str =
    "The account service didn’t answer, so the name didn’t change. Try again in a moment.";
const NOT_TAKEN_WORDS: &str = "The account service didn’t take this name.";
const UNSUPPORTED: &str = "Your account service can’t rename computers yet.";
const UNCHANGED: &str = "The name didn’t change.";
const TOO_LONG: &str = "That name is too long.";
const PIPE: &str = "A name can’t contain |.";
const CONTROL: &str = "A name can’t contain a control character.";

#[test]
fn the_check_matches_callosums_rule_on_the_name_exactly_as_typed() {
    let sixty_four = "é".repeat(32);
    assert_eq!(sixty_four.len(), 64);
    for (name, expected) in [
        ("", Err(Problem::Empty)),
        ("Studio desk", Ok(())),
        // Spaces are part of the name: nothing is trimmed.
        (" Studio desk ", Ok(())),
        ("   ", Ok(())),
        ("Renamed 🌿 computer", Ok(())),
        (sixty_four.as_str(), Ok(())),
        // 65 bytes in 33 characters: bytes count, not characters.
        ("ééééééééééééééééééééééééééééééééa", Err(Problem::TooLong)),
        ("Studio|desk", Err(Problem::Pipe)),
        ("Studio\u{85}desk", Err(Problem::Control)),
        ("Studio\tdesk", Err(Problem::Control)),
        ("Studio\u{7f}desk", Err(Problem::Control)),
        // Not control characters: a format character and a private-use one.
        ("Studio\u{200d}desk", Ok(())),
        ("Studio\u{e000}desk", Ok(())),
    ] {
        assert_eq!(check(name), expected, "{name:?}");
    }
    // Too long is found before what the name holds.
    assert_eq!(check(&"|".repeat(65)), Err(Problem::TooLong));
}

#[test]
fn each_problem_has_its_line_and_an_empty_name_has_none() {
    assert_eq!(Problem::Empty.words(), None);
    assert_eq!(Problem::TooLong.words(), Some(TOO_LONG));
    assert_eq!(Problem::Pipe.words(), Some(PIPE));
    assert_eq!(Problem::Control.words(), Some(CONTROL));
}

/// Every pinned case's outcome, in the words the field shows under it.
#[tokio::test]
async fn every_sample_refusal_has_its_words() {
    let samples: Value = serde_json::from_str(SAMPLES).unwrap();
    for case in samples["cases"].as_array().unwrap() {
        let id = case["id"].as_str().unwrap();
        let name = case["request"]["params"]["name"].as_str().unwrap();
        let outcome = case["outcome"].clone();
        let outcome = crate::wire::computer_name::send_using(name, async move |_, _| match outcome
            .get("reply")
        {
            Some(reply) => Ok(serde_json::to_vec(reply).unwrap()),
            None => Err(subc_client_rs::CallError::Module(
                serde_json::from_value(outcome["error"].clone()).unwrap(),
            )),
        })
        .await;
        let words = match &outcome {
            Ok(_) => None,
            Err(refusal) => Some(refusal_words(refusal, name).into_owned()),
        };
        let expected = match id {
            "success-plain" | "success-non-ascii" => None,
            "cloud-bad-request" => Some(NOT_TAKEN_WORDS),
            "cloud-sign-in-refused" | "no-account-sign-in" => Some(NOT_SIGNED_IN),
            "cloud-route-not-found" => Some(UNSUPPORTED),
            "cloud-rate-limited" | "cloud-unavailable" | "transport-unavailable" => Some(NO_ANSWER),
            // The app never sends an empty name, and the check has no line
            // for one, so Callosum's refusal reads as the account service's.
            "name-empty" => Some(NOT_TAKEN_WORDS),
            "name-too-long" => Some(TOO_LONG),
            "name-control" => Some(CONTROL),
            "name-pipe" => Some(PIPE),
            "caller-not-direct" => Some(UNCHANGED),
            other => panic!("a sample case this test doesn't know: {other}"),
        };
        assert_eq!(words.as_deref(), expected, "{id}");
    }
}

#[test]
fn every_refusal_has_its_words() {
    for (refusal, name, expected) in [
        (Refusal::NotSignedIn, "Studio desk", NOT_SIGNED_IN),
        (Refusal::Unavailable, "Studio desk", NO_ANSWER),
        (Refusal::CloudRefused, "Studio desk", NOT_TAKEN_WORDS),
        (Refusal::CloudUnsupported, "Studio desk", UNSUPPORTED),
        // A name the check passes: the account service's words.
        (Refusal::InvalidName, "Studio desk", NOT_TAKEN_WORDS),
        (Refusal::InvalidName, "Studio|desk", PIPE),
        (Refusal::Other, "Studio desk", UNCHANGED),
        (
            Refusal::Unanswered("Connected Devices didn’t answer in time.".into()),
            "Studio desk",
            "Connected Devices didn’t answer in time.",
        ),
    ] {
        assert_eq!(refusal_words(&refusal, name), expected, "{refusal:?}");
    }
}

#[test]
fn the_fixed_words_use_curly_apostrophes() {
    assert_eq!(ACTION, "Rename…");
    assert_eq!(RENAMING, "Renaming…");
    assert_eq!(HINT, "Your phones and other computers show this name.");
    assert_eq!(
        DONE,
        "Your phones and other computers show the new name the next time they look."
    );
    for words in [
        NOT_SIGNED_IN,
        NO_ANSWER,
        NOT_TAKEN_WORDS,
        UNSUPPORTED,
        UNCHANGED,
        PIPE,
        CONTROL,
    ] {
        assert!(!words.contains('\''), "{words}");
    }
}

fn line(words: &str, refused: bool) -> Line<'_> {
    Line {
        words: Cow::Borrowed(words),
        refused,
    }
}

#[test]
fn rename_is_ready_only_for_a_sound_changed_name() {
    let rename = Rename::default();
    let long = "x".repeat(65);
    for (typed, ready, under) in [
        ("Studio desk", true, line(HINT, false)),
        // The name Callosum holds already.
        ("mac-garden", false, line(HINT, false)),
        // Spaces make it another name.
        (" mac-garden", true, line(HINT, false)),
        ("", false, line(HINT, false)),
        (long.as_str(), false, line(TOO_LONG, true)),
        ("Studio|desk", false, line(PIPE, true)),
        ("Studio\u{85}desk", false, line(CONTROL, true)),
    ] {
        assert_eq!(
            editing("mac-garden", typed, &rename),
            Editing {
                button: RENAME,
                ready,
                saving: false,
                line: under,
            },
            "{typed:?}"
        );
    }
}

#[test]
fn while_the_name_is_on_its_way_rename_and_cancel_are_off() {
    let mut rename = Rename::default();
    assert!(rename.begin("Studio desk"));
    assert_eq!(
        editing("mac-garden", "Studio desk", &rename),
        Editing {
            button: RENAMING,
            ready: false,
            saving: true,
            line: line(HINT, false),
        }
    );
}

fn computers(name: Option<&str>) -> Computers {
    let mut held = Computers::default();
    held.inventory = Some(Inventory {
        fingerprint: Some("a94e3b17c0d258f671ab9e04d3c5620f".into()),
        name: name.map(str::to_owned),
        devices: Vec::new(),
        unpaired_hub: None,
        local_network_refused: false,
        ..Inventory::default()
    });
    held
}

/// A refusal stays under the field while it holds the refused name, with
/// Rename ready to try again, and gives way once the name changes.
#[test]
fn a_refusal_shows_under_the_name_it_refused() {
    let mut held = computers(Some("mac-garden"));
    held.rename.begin("Studio desk");
    held.apply_rename(Err(Refusal::NotSignedIn));
    let shown = editing("mac-garden", "Studio desk", &held.rename);
    assert_eq!(shown.line, line(NOT_SIGNED_IN, true));
    assert!(shown.ready, "Rename isn't there to try again");
    assert_eq!(
        editing("mac-garden", "Studio des", &held.rename).line,
        line(HINT, false)
    );
    assert_eq!(
        editing("mac-garden", "Studio|des", &held.rename).line,
        line(PIPE, true)
    );
    assert_eq!(done(&held.rename), None);
}

#[test]
fn after_a_rename_the_row_says_where_the_name_shows() {
    let mut held = computers(Some("mac-garden"));
    assert_eq!(done(&held.rename), None);
    held.rename.begin("Studio desk");
    assert_eq!(done(&held.rename), None, "said before Callosum answered");
    held.apply_rename(Ok(Some("Studio desk".into())));
    assert_eq!(done(&held.rename), Some(DONE));
    assert_eq!(current(&held), Some("Studio desk"));
    held.rename.put_away();
    assert_eq!(done(&held.rename), None);
}

#[test]
fn r_opens_the_field_only_on_this_computers_open_named_row() {
    let named = computers(Some("mac-garden"));
    assert!(key_opens("r", true, true, &named));
    assert!(!key_opens("y", true, true, &named));
    assert!(!key_opens("r", false, true, &named), "the row is closed");
    assert!(
        !key_opens("r", true, false, &named),
        "the cursor is elsewhere"
    );
    let unnamed = computers(None);
    assert_eq!(current(&unnamed), None);
    assert!(
        !key_opens("r", true, true, &unnamed),
        "Callosum named nothing"
    );
    let mut sending = computers(Some("mac-garden"));
    sending.rename.begin("Studio desk");
    assert!(
        !key_opens("r", true, true, &sending),
        "a rename is on its way"
    );
}

#[test]
fn the_gate_authorizes_this_name_for_this_computer() {
    let operation = operation("a94e3b17c0d258f671ab9e04d3c5620f", " Studio desk ");
    assert_eq!(operation.kind, "callosum.rename");
    assert_eq!(operation.target, "a94e3b17c0d258f671ab9e04d3c5620f");
    assert_eq!(operation.choice, " Studio desk ");
}
