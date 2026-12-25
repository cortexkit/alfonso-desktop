//! The kind review's outcome and words for each served kind preview in
//! `fixtures/project-pack-v1/kind-preview.json`, and for answers that don't
//! fit the question the review asked.

use serde_json::{Value, json};
use subc_client_rs::CallError;

use super::*;
use crate::wire::projects::{Pack, kind_change_preview, kind_preview_reply, pack_change_preview};

const SERVED: &str = include_str!("../../../../../../fixtures/project-pack-v1/kind-preview.json");
const PROJECT: &str = "served-project";
const COUNTED_3: &str = "3 of this project’s memories are in categories that pack doesn’t have. They are kept and Fonsos still see them. The nightly upkeep stops maintaining them.";

fn case(name: &str) -> Value {
    let cases: Vec<Value> = serde_json::from_str(SERVED).unwrap();
    cases.into_iter().find(|case| case["case"] == name).unwrap()
}

fn served(reply: &Value) -> Result<Vec<u8>, CallError> {
    if reply.get("result").is_some() {
        Ok(serde_json::to_vec(reply).unwrap())
    } else {
        Err(CallError::Module(
            serde_json::from_value(reply.clone()).unwrap(),
        ))
    }
}

/// The served case's reply as the app reads it, to the request the app
/// sends for the case's kind. A request naming a pack beside the kind isn't
/// one the app sends, so it is read as the answer to a pack's preview.
fn reply_to(name: &str) -> KindPreviewReply {
    let case = case(name);
    let params = &case["request"];
    let request = if params.get("name").is_some() {
        pack_change_preview(
            PROJECT,
            Some(&Pack {
                name: params["name"].as_str().unwrap().into(),
                version: "1.0.0".into(),
            }),
        )
    } else {
        kind_change_preview(PROJECT, params["domain"].as_str())
    };
    kind_preview_reply(&request, served(&case["reply"]))
}

fn kind_of(name: &str) -> Option<String> {
    case(name)["request"]["domain"].as_str().map(str::to_owned)
}

/// The Direct route's project pins its own pack; the phone's has none.
fn own_pack() -> PackRead {
    PackRead {
        project_id: PROJECT.into(),
        state: PackState::Set,
        pack: Some(Pack {
            name: "@example/project-memory".into(),
            version: "1.0.0".into(),
        }),
        local: Some(true),
        status: None,
    }
}

fn no_pack() -> PackRead {
    PackRead {
        project_id: PROJECT.into(),
        state: PackState::Unset,
        pack: None,
        local: None,
        status: None,
    }
}

fn outcome_of(name: &str, pack: Option<&PackRead>) -> Outcome {
    let kind = kind_of(name);
    outcome(
        &Expected {
            project: PROJECT,
            kind: kind.as_deref(),
            pack,
        },
        &reply_to(name),
    )
}

#[test]
fn each_served_kind_preview_reads_as_its_outcome() {
    let phone = no_pack();
    let direct = own_pack();
    let uses = |name: &str, affected| Outcome::Uses {
        name: name.into(),
        affected: Some(affected),
    };
    let expected = [
        (
            "phone-kind-with-default",
            &phone,
            uses("@example/memory-clear", 3),
        ),
        (
            "phone-kind-without-default",
            &phone,
            Outcome::NoSingleDefault,
        ),
        (
            "phone-kind-with-conflicting-defaults",
            &phone,
            Outcome::NoSingleDefault,
        ),
        ("phone-no-kind", &phone, uses("@cortexkit/memory-swe", 1)),
        ("phone-kind-count-unavailable", &phone, Outcome::Unknown),
        ("phone-kind-with-pack-name", &phone, Outcome::Unreadable),
        (
            "direct-kind-with-default",
            &direct,
            Outcome::Keeps("@example/project-memory".into()),
        ),
        (
            "direct-kind-without-default",
            &direct,
            Outcome::Keeps("@example/project-memory".into()),
        ),
        (
            "direct-kind-with-conflicting-defaults",
            &direct,
            Outcome::Keeps("@example/project-memory".into()),
        ),
        (
            "direct-no-kind",
            &direct,
            Outcome::Keeps("@example/project-memory".into()),
        ),
        (
            "direct-kind-count-unavailable",
            &direct,
            Outcome::Keeps("@example/project-memory".into()),
        ),
        ("direct-kind-with-pack-name", &direct, Outcome::Unreadable),
    ];
    let cases: Vec<Value> = serde_json::from_str(SERVED).unwrap();
    assert_eq!(cases.len(), expected.len(), "every served case is checked");
    for (name, pack, outcome) in expected {
        assert_eq!(outcome_of(name, Some(pack)), outcome, "{name}");
    }
}

#[test]
fn each_served_kind_preview_says_its_words() {
    let phone = no_pack();
    let direct = own_pack();
    let says = |name: &str, pack: &PackRead| {
        let from = kind_label(Some("@example/software"), None);
        let to = kind_label(kind_of(name).as_deref(), None);
        review(&from, &to, Some(&outcome_of(name, Some(pack))))
    };
    let with_default = says("phone-kind-with-default", &phone);
    assert_eq!(
        with_default.title,
        "Change Kind from @example/software to @example/domain-clear?"
    );
    assert_eq!(
        with_default.says,
        format!("This project will use @example/memory-clear. {COUNTED_3}")
    );
    assert_eq!(
        (with_default.action, with_default.close),
        (Some(CHANGE_KIND), "Cancel")
    );
    let no_kind = says("phone-no-kind", &phone);
    assert_eq!(no_kind.title, "Change Kind from @example/software to None?");
    assert!(
        no_kind.says.starts_with(
            "This project will use @cortexkit/memory-swe. 1 of this project’s memories"
        )
    );
    for name in [
        "phone-kind-without-default",
        "phone-kind-with-conflicting-defaults",
    ] {
        let words = says(name, &phone);
        assert_eq!(words.says, NO_SINGLE_DEFAULT, "{name}");
        assert_eq!(words.action, Some(CHANGE_KIND), "{name}");
    }
    let unchecked = says("phone-kind-count-unavailable", &phone);
    assert_eq!(unchecked.says, UNCHECKED);
    assert_eq!(unchecked.action, Some(CHANGE_KIND));
    for name in [
        "direct-kind-with-default",
        "direct-kind-without-default",
        "direct-kind-with-conflicting-defaults",
        "direct-no-kind",
        "direct-kind-count-unavailable",
    ] {
        // The project's own pack stays: nothing about the kind's default
        // reaches it, so the review names no default and no count.
        let words = says(name, &direct);
        assert_eq!(
            words.says, "This project will keep using @example/project-memory.",
            "{name}"
        );
        assert_eq!(words.action, Some(CHANGE_KIND), "{name}");
    }
    for name in ["phone-kind-with-pack-name", "direct-kind-with-pack-name"] {
        let words = says(name, &phone);
        assert_eq!(words.says, CANT_READ, "{name}");
        assert_eq!((words.action, words.close), (None, "Close"), "{name}");
    }
}

#[test]
fn the_review_checks_first_and_offers_only_cancel_meanwhile() {
    let words = review("Software engineering", "Research", None);
    assert_eq!(
        words,
        Review {
            title: "Change Kind from Software engineering to Research?".into(),
            says: CHECKING.into(),
            action: None,
            close: "Cancel",
        }
    );
    assert_eq!(kind_label(None, None), "None");
    assert_eq!(
        kind_label(Some("@cortexkit/domain-software"), None),
        "Software engineering"
    );
}

#[test]
fn an_older_computer_that_cant_preview_a_kind_still_offers_the_change_with_the_warning() {
    let request = kind_change_preview(PROJECT, Some("@example/domain-clear"));
    let refused =
        served(&json!({"code":"invalid_params","detail":null,"message":"unknown field `domain`"}));
    let reply = kind_preview_reply(&request, refused);
    let pack = no_pack();
    let outcome = outcome(
        &Expected {
            project: PROJECT,
            kind: Some("@example/domain-clear"),
            pack: Some(&pack),
        },
        &reply,
    );
    assert_eq!(outcome, Outcome::Unknown);
    let words = review("None", "@example/domain-clear", Some(&outcome));
    assert_eq!(
        (words.says.as_str(), words.action),
        (UNCHECKED, Some(CHANGE_KIND))
    );
}

/// Answers that don't fit what the app held, or the question it asked, offer
/// no change; a pack the app hasn't read leaves the outcome unknown rather
/// than assumed.
#[test]
fn an_answer_that_contradicts_the_question_offers_no_change() {
    let phone = no_pack();
    let direct = own_pack();
    let with = |name: &str, change: &dyn Fn(&mut Value)| {
        let mut reply = case(name)["reply"].clone();
        change(&mut reply["result"]);
        let request = kind_change_preview(PROJECT, kind_of(name).as_deref());
        kind_preview_reply(&request, served(&reply))
    };
    let judge = |kind: Option<&str>, pack: Option<&PackRead>, reply: &KindPreviewReply| {
        outcome(
            &Expected {
                project: PROJECT,
                kind,
                pack,
            },
            reply,
        )
    };
    let clear = Some("@example/domain-clear");
    // Another project's answer.
    let other = with("phone-kind-with-default", &|r| {
        r["project_id"] = json!("other")
    });
    assert_eq!(judge(clear, Some(&phone), &other), Outcome::Unreadable);
    // A pack's preview, not a kind's.
    let target = with("phone-kind-with-default", &|r| {
        r["target_pack"] = json!({"name":"@example/memory-clear","version":"1.0.0"});
    });
    assert_eq!(judge(clear, Some(&phone), &target), Outcome::Unreadable);
    // A count and the reason for its absence together.
    let both = with("phone-kind-with-default", &|r| {
        r["count_unavailable"] = json!({"reason":"capability_absent"});
    });
    assert_eq!(judge(clear, Some(&phone), &both), Outcome::Unreadable);
    // The bundled pack for a kind, or a kind's default for no kind.
    let bundled = with("phone-kind-with-default", &|r| {
        r["default"]["selected_by"] = json!("bundled_default");
    });
    assert_eq!(judge(clear, Some(&phone), &bundled), Outcome::Unreadable);
    let no_kind = reply_to("phone-kind-with-default");
    assert_eq!(judge(None, Some(&phone), &no_kind), Outcome::Unreadable);
    // A chosen default by a rule the app doesn't know is no verified pack.
    let unknown_rule = with("phone-kind-with-default", &|r| {
        r["default"]["selected_by"] = json!("someday_rule");
    });
    assert_eq!(judge(clear, Some(&phone), &unknown_rule), Outcome::Unknown);
    // The project's own pack, as read, disagrees with the answer's.
    let direct_reply = reply_to("direct-kind-with-default");
    assert_eq!(
        judge(clear, Some(&phone), &direct_reply),
        Outcome::Unreadable
    );
    let phone_reply = reply_to("phone-kind-with-default");
    assert_eq!(
        judge(clear, Some(&direct), &phone_reply),
        Outcome::Unreadable
    );
    let mut newer = own_pack();
    newer.pack.as_mut().unwrap().version = "1.1.0".into();
    assert_eq!(
        judge(clear, Some(&newer), &direct_reply),
        Outcome::Unreadable
    );
    // A pack the app hasn't read, or can't read, assumes none.
    assert_eq!(judge(clear, None, &phone_reply), Outcome::Unknown);
    let mut unread = no_pack();
    unread.state = PackState::Unknown;
    assert_eq!(judge(clear, Some(&unread), &phone_reply), Outcome::Unknown);
    // No answer at all.
    assert_eq!(
        judge(clear, Some(&phone), &KindPreviewReply::Failed),
        Outcome::Unreadable
    );
    assert!(!Outcome::Unreadable.offers_change());
    assert!(Outcome::Unknown.offers_change());
}
