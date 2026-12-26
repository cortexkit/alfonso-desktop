use serde_json::Value;

use super::*;
use crate::wire::archive::Targets;

const AGENT: &str = "agent_0000000000000042";
const HOLDER: &str = "Studio";
const NAME: &str = "Alba";

fn recorded() -> Vec<Value> {
    serde_json::from_str::<Value>(include_str!(
        "../../../../../../fixtures/paired-app-actions-v1/archive.json"
    ))
    .unwrap()
    .as_array()
    .unwrap()
    .clone()
}

/// The recorded `agent.archive_targets` replies, in order.
fn recorded_targets() -> Vec<Targets> {
    recorded()
        .iter()
        .filter(|row| row["op"] == "agent.archive_targets")
        .map(|row| serde_json::from_value(row["reply"]["result"].clone()).unwrap())
        .collect()
}

/// The recorded refusals of `agent.archive`, by code.
fn recorded_refusal(code: &str) -> Refusal {
    let row = recorded()
        .into_iter()
        .find(|row| row["op"] == "agent.archive" && row["reply"]["code"] == code)
        .unwrap();
    serde_json::from_value(row["reply"].clone()).unwrap()
}

#[test]
fn protection_comes_from_the_holders_reply_about_this_alfonso_only() {
    let replies = recorded_targets();
    let read: Vec<_> = replies
        .iter()
        .map(|targets| protection(targets, AGENT))
        .collect();
    assert_eq!(
        read,
        [
            Some(TargetProtection::AccountKeys),
            Some(TargetProtection::PasswordRequired),
            Some(TargetProtection::Missing),
            Some(TargetProtection::Missing),
        ]
    );
    assert_eq!(protection(&replies[0], "agent_another"), None);
}

#[test]
fn only_account_keys_read_on_the_holder_may_start_an_archive() {
    let account_keys = Reading::Read(TargetProtection::AccountKeys);
    assert_eq!(
        confirmed(&account_keys, None),
        Some(TargetProtection::AccountKeys)
    );
    // A refusal since the read overrules it.
    assert_eq!(confirmed(&account_keys, Some(Verdict::Password)), None);
    assert_eq!(confirmed(&account_keys, Some(Verdict::Unavailable)), None);
    assert_eq!(confirmed(&Reading::Failed, None), None);
    assert_eq!(confirmed(&Reading::InFlight, None), None);
}

#[test]
fn each_protection_state_has_its_own_words() {
    let checking = notice(&Reading::InFlight, None, HOLDER, NAME);
    assert_eq!(checking.words, words::CHECKING_PROTECTION);
    assert!(!checking.check_again);

    let keys = notice(
        &Reading::Read(TargetProtection::AccountKeys),
        None,
        HOLDER,
        NAME,
    );
    assert_eq!(
        keys.words,
        "The file will be saved on Studio, protected with your account\u{2019}s backup keys. This computer asks you to verify it\u{2019}s you."
    );
    assert!(!keys.check_again && !keys.refused);

    let password = notice(
        &Reading::Read(TargetProtection::PasswordRequired),
        None,
        HOLDER,
        NAME,
    );
    assert_eq!(
        password.words,
        "Studio needs a password to protect this file. Open Alfonso on Studio to archive Alba there."
    );
    assert!(!password.check_again);

    let unknown_words = "Couldn\u{2019}t check how Studio will protect this file.";
    for read in [
        Reading::Read(TargetProtection::Missing),
        Reading::Read(TargetProtection::Null),
        Reading::Read(TargetProtection::Unknown),
        Reading::Failed,
    ] {
        let unknown = notice(&read, None, HOLDER, NAME);
        assert_eq!(unknown.words, unknown_words, "{read:?}");
        assert!(unknown.check_again, "{read:?} offers Check again");
    }
}

#[test]
fn a_refused_start_overrules_the_read_and_is_said_once() {
    let keys = Reading::Read(TargetProtection::AccountKeys);
    for code in ["protection_not_remote", "archive_protection_unavailable"] {
        let verdict = Verdict::of(&recorded_refusal(code));
        assert_eq!(verdict, Some(Verdict::Password), "{code}");
        let said = notice(&keys, verdict, HOLDER, NAME);
        assert_eq!(said.words, words::remote_password(HOLDER, NAME));
        assert!(said.refused && !said.check_again);
    }
    let verdict = Verdict::of(&recorded_refusal("unavailable"));
    assert_eq!(verdict, Some(Verdict::Unavailable));
    let said = notice(&keys, verdict, HOLDER, NAME);
    assert_eq!(said.words, words::remote_protection_unknown(HOLDER));
    assert!(said.refused && said.check_again);
    // Other refusals keep their own words and say nothing of protection.
    assert_eq!(Verdict::of(&recorded_refusal("held_elsewhere")), None);
}
