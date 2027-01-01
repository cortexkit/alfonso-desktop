use super::*;
use serde_json::{Value, json};

const COPIED: &[u8] = fixture_bytes!("ck-machine-v1/status-copied.json");
const REPLACED: &[u8] = fixture_bytes!("ck-machine-v1/status-replaced.json");
const SIGN_IN: &[u8] = fixture_bytes!("ck-machine-v1/status-needs-sign-in.json");

fn read(value: &Value) -> Status {
    Status::read(&serde_json::to_vec(value).unwrap()).unwrap()
}

#[test]
fn only_the_intersection_of_available_and_supported_choices_is_offered() {
    for bytes in [
        COPIED,
        fixture_bytes!("ck-machine-v1/status-copied-closed.json"),
    ] {
        let status = Status::read(bytes).unwrap();
        assert_eq!(status.choice(), Some(Choice::ReplaceOld));
        assert!(!status.can_sign_in());
        for field in ["choices", "can"] {
            let mut changed: Value = serde_json::from_slice(bytes).unwrap();
            changed[field] = json!(["keep_both"]);
            assert_eq!(read(&changed).choice(), None);
            changed.as_object_mut().unwrap().remove(field);
            assert_eq!(read(&changed).choice(), None);
        }
    }
}

#[test]
fn a_replaced_machine_never_offers_to_switch_back() {
    for bytes in [
        REPLACED,
        fixture_bytes!("ck-machine-v1/status-replaced-closed.json"),
    ] {
        let status = Status::read(bytes).unwrap();
        assert!(matches!(status.state(), State::Replaced { .. }));
        assert_eq!(status.choice(), None);
    }
}

#[test]
fn the_account_step_does_not_by_itself_mean_sign_in() {
    let running = Status::read(fixture_bytes!("ck-machine-v1/status-counts.json")).unwrap();
    assert_eq!(running.state(), State::Notifying);
    assert_eq!(running.choice(), None);
    assert!(!running.can_sign_in());
    let mut waiting: Value = serde_json::from_slice(SIGN_IN).unwrap();
    assert!(read(&waiting).can_sign_in());
    assert_eq!(read(&waiting).choice(), None);
    waiting["next"] = json!(["undecide"]);
    assert!(!read(&waiting).can_sign_in());
    assert!(read(&waiting).can_take_back());
    waiting["next"] = json!(["sign_in"]);
    assert!(read(&waiting).can_sign_in());
    assert!(!read(&waiting).can_take_back());
    waiting["pending"]["decision"] = json!("use_again");
    assert!(Status::read(&serde_json::to_vec(&waiting).unwrap()).is_none_or(|s| !s.can_sign_in()));
}

#[test]
fn a_saved_choice_is_not_a_new_takeover_even_if_the_button_would_look_the_same() {
    let line = fixture!("ck-machine-v1/recovery-key.jsonl")
        .lines()
        .next()
        .unwrap();
    let start: Value = serde_json::from_str(line).unwrap();
    let mut status = start["status"].clone();
    status["choices"] = start["choices"].clone();
    status["can"] = start["can"].clone();
    let saved = read(&status);
    assert_eq!(saved.state(), State::OpeningVault);
    assert_eq!(saved.choice(), Some(Choice::ReplaceOld));
    assert!(saved != Status::read(COPIED).unwrap());
    status["pending"]["at_ms"] = json!(42);
    assert!(saved != read(&status));
    status["pending"]["step"] = json!("another_step");
    assert!(
        Status::read(&serde_json::to_vec(&status).unwrap()).is_none_or(|s| s.choice().is_none())
    );
}

#[test]
fn the_service_marks_the_pause_but_never_supplies_the_commands() {
    let service: Value = serde_json::from_str(fixture!("machine-copy-v1/control.json")).unwrap();
    for (name, state) in [
        ("copied", State::Copied),
        ("replaced", State::Replaced { same_key: true }),
        ("unknown", State::Unknown),
        ("needs-sign-in", State::NeedsSignIn),
        ("ok", State::Notifying),
        ("after-sign-in", State::Running),
    ] {
        let status = Status::from_service(
            serde_json::from_value(service[name]["response"].clone()).unwrap(),
        )
        .unwrap();
        assert_eq!(status.state(), state, "{name}");
        assert_eq!(status.choice(), None, "{name}");
        assert!(!status.can_sign_in());
    }
}

#[test]
fn a_replaced_computer_with_a_new_decision_does_not_inherit_the_previous_offer() {
    let response: MachineStatusReply = serde_json::from_slice(REPLACED).unwrap();
    let status = Status::from_service(response).unwrap();
    assert!(status.clone().with_choices(REPLACED).is_some());
    let mut later: Value = serde_json::from_slice(REPLACED).unwrap();
    later["replaced"]["at_ms"] = json!(3000);
    assert!(
        status
            .with_choices(&serde_json::to_vec(&later).unwrap())
            .is_none()
    );
}

#[test]
fn a_different_key_or_an_unrecognized_state_is_not_a_sign_in_claim() {
    let mut changed: Value = serde_json::from_slice(REPLACED).unwrap();
    changed["replaced"]["same_key"] = json!(false);
    assert_eq!(read(&changed).state(), State::Replaced { same_key: false });
    assert!(!read(&changed).can_sign_in());
    changed["state"] = json!("future");
    assert_eq!(read(&changed).state(), State::Unknown);
    assert_eq!(read(&changed).choice(), None);
    changed["op"] = json!("other");
    assert!(Status::read(&serde_json::to_vec(&changed).unwrap()).is_none());
}
