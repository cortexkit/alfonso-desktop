//! Words for a hired Fonso whose chat has not started yet.

use crate::phrases::capitalized;
use crate::wire::start_status::{ImportRow, StartCauses, StartStatus};

pub const RETIRE: &str = "Retire…";
/// Opens the form that hires a Fonso, in the same project or workspace.
pub const HIRE_AGAIN: &str = "Hire again…";
pub const OPEN_CARD: &str = "Open the card";

/// A stopped import can resume from its own page, without retiring or
/// reconfiguring the Fonso that the import already made.
pub fn import_action(status: &StartStatus) -> Option<(&ImportRow, &'static str)> {
    let StartStatus::Failed {
        import: Some(row),
        causes,
        ..
    } = status
    else {
        return None;
    };
    let label = if *causes == StartCauses::ImportModelNotUsable {
        "Choose a model…"
    } else {
        "Open the import…"
    };
    Some((row, label))
}

/// Whether the chat waits because the persona needs a module that the person
/// hasn't allowed, or has said no to. Its text says which module.
fn needs_a_permission(status: &StartStatus) -> bool {
    matches!(status, StartStatus::Waiting { code: Some(code), .. }
        if matches!(code.as_str(), "waiting_for_permission" | "not_allowed"))
}

pub fn short(status: &StartStatus) -> &'static str {
    match status {
        _ if status.admission_reason() == Some("computer_replaced") => "On another computer",
        _ if status.admission_reason() == Some("restored_chat_missing") => "No chat here",
        StartStatus::Waiting { .. } if status.admission_reason().is_some() => "Not ready yet",
        StartStatus::Failed { .. } if status.admission_reason().is_some() => "No messages here",
        _ if needs_a_permission(status) => "Waits for a permission",
        StartStatus::Waiting { .. } => "Starting…",
        StartStatus::Failed { .. } => "Didn\u{2019}t start",
    }
}

pub fn failed(status: &StartStatus) -> bool {
    matches!(status, StartStatus::Failed { .. })
}

/// A Fonso working on another computer is not an error on either computer.
pub fn danger(status: &StartStatus) -> bool {
    failed(status) && status.admission_reason() != Some("computer_replaced")
}

/// A stopped chat cannot take messages here. It can still work elsewhere.
pub fn cannot_start_here(status: &StartStatus) -> bool {
    import_action(status).is_some()
        || matches!(
            status,
            StartStatus::Failed {
                retrying: Some(false),
                ..
            }
        )
}

/// The shortcuts to retire and rehire belong only to a failed first start.
pub fn can_retire(status: &StartStatus) -> bool {
    import_action(status).is_none() && cannot_start_here(status) && status.first_hire()
}

/// The approval card whose answer lets it start, while that card is open.
pub fn card(status: &StartStatus) -> Option<&str> {
    match status {
        StartStatus::Waiting { card_id, .. } => card_id.as_deref(),
        StartStatus::Failed { .. } => None,
    }
}

pub fn title(status: &StartStatus, name: &str) -> String {
    match status {
        _ if status.admission_reason() == Some("computer_replaced") => {
            format!("{name} works on another computer now")
        }
        _ if status.admission_reason() == Some("restored_chat_missing") => {
            format!("{name} has no chat on this computer")
        }
        StartStatus::Waiting { .. } if status.admission_reason().is_some() => {
            format!("{name} can’t take messages yet")
        }
        StartStatus::Failed { .. } if status.admission_reason().is_some() => {
            format!("{name} can’t take messages here")
        }
        _ if needs_a_permission(status) => format!("{name} waits for a permission"),
        StartStatus::Waiting { .. } => format!("Starting {name}’s chat…"),
        StartStatus::Failed { .. } => format!("{name}\u{2019}s chat didn\u{2019}t start"),
    }
}

pub fn text(status: &StartStatus) -> Option<&str> {
    match status {
        StartStatus::Waiting { text, .. } => text.as_deref().filter(|text| !text.is_empty()),
        StartStatus::Failed { text, .. } => Some(text),
    }
}

pub fn explanation(status: &StartStatus) -> Option<String> {
    let words = text(status)?;
    if import_action(status).is_some() {
        return Some(words.replace('\'', "’"));
    }
    if failed(status)
        && let Some(rest) = words
            .strip_prefix("Couldn't start its chat: ")
            .or_else(|| words.strip_prefix("Couldn't start its chat. "))
    {
        return (!rest.is_empty()).then(|| capitalized(rest));
    }
    Some(words.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    #[test]
    fn import_chat_start_actions_only_follow_a_failed_import_link() {
        let sample: Value = serde_json::from_str(include_str!(
            "../../../../fixtures/import-run-app-v1/status-model-not-usable.json"
        ))
        .unwrap();
        let run = &sample["replies"][0]["import"];
        let row = &run["rows"][1];
        let stop = &row["stopped"];
        let mut raw = json!({
            "state": "failed", "code": stop["code"], "retrying": false,
            "text": stop["message"], "causes": stop["causes"],
            "import": {"importId": run["importId"], "rowId": row["rowId"]}
        });
        let read = |raw: &Value| serde_json::from_value::<StartStatus>(raw.clone()).unwrap();
        let status = read(&raw);
        let (target, label) = import_action(&status).unwrap();
        assert_eq!(
            (&*target.import_id, &*target.row_id, label),
            (
                run["importId"].as_str().unwrap(),
                row["rowId"].as_str().unwrap(),
                "Choose a model…"
            )
        );
        assert_eq!(title(&status, "Ada"), "Ada’s chat didn’t start");
        let catalogue: Value = serde_json::from_str(include_str!(
            "../../../../fixtures/causes-prefrontal-v1.5-extract/import-model-not-usable.json"
        ))
        .unwrap();
        assert_eq!(stop["causes"][0]["code"], catalogue["code"]);
        assert_eq!(stop["message"], catalogue["about"]);
        assert_eq!(
            explanation(&status).as_deref(),
            Some("The chat’s program can’t use the chat’s model here.")
        );
        assert!(cannot_start_here(&status) && !can_retire(&status));

        raw["causes"][0]["code"] = json!("other");
        assert_eq!(import_action(&read(&raw)).unwrap().1, "Open the import…");
        raw["state"] = json!("waiting");
        assert!(import_action(&read(&raw)).is_none());

        raw["state"] = json!("failed");
        raw.as_object_mut().unwrap().remove("import");
        assert!(import_action(&read(&raw)).is_none());
    }

    #[test]
    fn structured_start_causes_named_by_the_reader_are_in_the_catalogue() {
        let catalogue: Value = serde_json::from_str(include_str!(
            "../../../../fixtures/causes-prefrontal-v1.2/causes.json"
        ))
        .unwrap();
        assert_eq!(catalogue["schema"], "cortexkit.causes/v1");
        assert_eq!(catalogue["owner"], "prefrontal");
        let causes = catalogue["causes"].as_array().unwrap();
        let admission = causes
            .iter()
            .find(|cause| cause["code"] == "fonso_admission_wait")
            .unwrap();
        let reason = admission["values"]
            .as_array()
            .unwrap()
            .iter()
            .find(|value| value["name"] == "reason")
            .unwrap();
        for expected in [
            "computer_replaced",
            "residence_pending",
            "replacement_summary_pending",
            "folder_not_approved",
            "restored_chat_pending",
            "restored_chat_missing",
        ] {
            assert!(
                reason["options"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|option| option == expected)
            );
        }
        let hire: Vec<_> = causes
            .iter()
            .filter(|cause| cause["code"].as_str().unwrap().starts_with("hire_"))
            .collect();
        assert!(!hire.is_empty());
        for cause in hire {
            let code = cause["code"].as_str().unwrap();
            let status: StartStatus = serde_json::from_value(json!({
                "state":"failed", "code":"start_failed", "text":"Cannot start.", "retrying":false,
                "causes":[{"code":code}]
            }))
            .unwrap();
            assert!(status.first_hire(), "{code}");
        }
    }

    #[test]
    fn not_confirmed_here_recorded_status_words_and_actions() {
        let samples: Value = serde_json::from_str(include_str!(
            "../../../../fixtures/not-confirmed-here-v1/samples.json"
        ))
        .unwrap();
        let mut seen = 0;
        for (name, sample) in samples.as_object().unwrap() {
            let result = &sample["reply"]["result"];
            let rows: Vec<&Value> = if name.starts_with("fleet-") {
                result["agents"].as_array().unwrap().iter().collect()
            } else {
                vec![result]
            };
            for row in rows {
                let raw = &row["status"];
                if raw.is_null() {
                    continue;
                }
                let status: StartStatus = serde_json::from_value(raw.clone()).unwrap();
                let code = raw["code"].as_str().unwrap();
                let (heading, short_words, retire) = match code {
                    "computer_replaced" => (
                        "Cedar works on another computer now",
                        "On another computer",
                        false,
                    ),
                    "restored_chat_missing" => {
                        ("Cedar has no chat on this computer", "No chat here", false)
                    }
                    "residence_pending" => {
                        ("Cedar can’t take messages yet", "Not ready yet", false)
                    }
                    "runner_unsupported" => ("Cedar’s chat didn’t start", "Didn’t start", true),
                    other => panic!("{name}: {other}"),
                };
                assert_eq!(title(&status, "Cedar"), heading, "{name}");
                assert_eq!(short(&status), short_words, "{name}");
                assert_eq!(text(&status), raw["text"].as_str(), "{name}");
                assert_eq!(can_retire(&status), retire, "{name}");
                assert_eq!(
                    danger(&status),
                    code != "computer_replaced" && code != "residence_pending",
                    "{name}"
                );
                seen += 1;
            }
        }
        assert_eq!(seen, 8);
    }

    #[test]
    fn admission_reasons_require_a_single_cause_or_an_old_unambiguous_code() {
        for (code, old_admission) in [
            ("computer_replaced", true),
            ("residence_pending", true),
            ("restored_chat_pending", true),
            ("restored_chat_missing", true),
            ("folder_not_approved", false),
            ("replacement_summary_pending", false),
        ] {
            let bare = json!({"state":"waiting", "code":code, "text":"Waiting."});
            let status: StartStatus = serde_json::from_value(bare.clone()).unwrap();
            assert_eq!(status.admission_reason().is_some(), old_admission, "{code}");
            for causes in [
                json!([]),
                json!(null),
                json!([{"code":"other"}]),
                json!([{"code":"fonso_admission_wait"}, {"code":"other"}]),
            ] {
                let mut value = bare.clone();
                value["causes"] = causes;
                let status: StartStatus = serde_json::from_value(value).unwrap();
                assert_eq!(status.admission_reason(), None, "{code}");
            }
            let mut value = bare;
            value["causes"] =
                json!([{"code":"fonso_admission_wait", "values":{"reason":"different"}}]);
            let status: StartStatus = serde_json::from_value(value).unwrap();
            assert_eq!(title(&status, "Cedar"), "Cedar can’t take messages yet");
            assert_eq!(short(&status), "Not ready yet");
            assert!(!can_retire(&status));
        }
        let status: StartStatus = serde_json::from_value(json!({"state":"failed", "code":"new", "text":"Stopped.", "retrying":false, "causes":[{"code":"fonso_admission_wait", "values":{"reason":"new"}}]})).unwrap();
        assert_eq!(title(&status, "Cedar"), "Cedar can’t take messages here");
        assert_eq!(short(&status), "No messages here");
        assert!(!can_retire(&status));
    }

    #[test]
    fn a_replaced_computer_is_not_a_failed_hire() {
        // A missing folder can mean either a failed hire or a restored chat
        // waiting for its folder. Only the cause distinguishes those cases.
        for code in [
            "computer_replaced",
            "folder_not_approved",
            "restored_chat_missing",
        ] {
            let status = serde_json::from_value(json!({
                "state":"failed", "retrying":false,"text":"No messages here.", "code":code,
                "causes":[{"code":"fonso_admission_wait","values":{"reason":code}}]
            }))
            .unwrap();
            assert!(!can_retire(&status), "{code} is not a hire");
        }
        let failed = json!({"state":"failed","code":"runner_unsupported","text":"Cannot start.","retrying":false});
        for causes in [
            json!([]),
            Value::Null,
            json!(false),
            json!([{}]),
            json!([{"code":"hire_program_too_old"},{"code":"fonso_admission_wait"}]),
        ] {
            let mut row = failed.clone();
            row["causes"] = causes;
            let status = serde_json::from_value(row).unwrap();
            assert!(!can_retire(&status));
        }
        assert!(!can_retire(&serde_json::from_value(failed).unwrap()));
    }

    #[test]
    fn chat_start_status_retire_only_for_a_failed_start_not_being_retried() {
        for (retrying, retire) in [(Some(true), false), (Some(false), true), (None, false)] {
            let status = serde_json::from_value(json!({
                "state":"failed", "code":"runner_unsupported", "text":"The program is too old.", "retrying":retrying,
                "causes":[{"code":"hire_program_too_old"}]
            })).unwrap();
            assert_eq!(can_retire(&status), retire);
            assert_eq!(
                title(&status, "Cedar"),
                "Cedar\u{2019}s chat didn\u{2019}t start"
            );
            assert_eq!(short(&status), "Didn\u{2019}t start");
        }
        let waiting = serde_json::from_value(json!({"state":"waiting"})).unwrap();
        assert!(!can_retire(&waiting));
        assert_eq!(title(&waiting, "Cedar"), "Starting Cedar’s chat…");
        assert_eq!(short(&waiting), "Starting…");
        assert_eq!(explanation(&waiting), None);
    }

    #[test]
    fn chat_start_status_names_a_missing_permission_and_not_a_start() {
        for (code, said) in [
            ("waiting_for_permission", true),
            ("not_allowed", true),
            ("of_next_year", false),
        ] {
            let words = "Its persona needs a module you haven't allowed yet.";
            let status = serde_json::from_value(json!({
                "state":"waiting", "code":code, "text":words, "card_id":"el_1"
            }))
            .unwrap();
            assert_eq!(short(&status) == "Waits for a permission", said, "{code}");
            assert_eq!(
                title(&status, "Cedar") == "Cedar waits for a permission",
                said
            );
            assert_eq!(explanation(&status).as_deref(), Some(words));
            assert!(!can_retire(&status) && !failed(&status));
            assert_eq!(card(&status), Some("el_1"));
        }
    }

    #[test]
    fn chat_start_status_only_trims_the_fixed_openings_in_chat() {
        for (words, expected) in [
            (
                "Couldn't start its chat: the folder is gone. Retire this Fonso and hire it again.",
                "The folder is gone. Retire this Fonso and hire it again.",
            ),
            (
                "Couldn't start its chat. échec. It's tried again automatically.",
                "Échec. It's tried again automatically.",
            ),
            (
                "A different opening. Retire this Fonso and hire it again.",
                "A different opening. Retire this Fonso and hire it again.",
            ),
        ] {
            let status = serde_json::from_value(
                json!({"state":"failed", "code":"start_failed", "text":words}),
            )
            .unwrap();
            assert_eq!(explanation(&status).as_deref(), Some(expected));
            assert_eq!(text(&status), Some(words));
        }
    }
}
