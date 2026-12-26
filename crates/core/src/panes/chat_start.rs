//! Words for a hired Fonso whose chat has not started yet.

use crate::phrases::capitalized;
use crate::wire::start_status::StartStatus;

// Keep the notices out of the shipped app until their wording and layout are approved.
const OFFERED: bool = false;

/// Whether chat start notices are offered to the person or enabled for tests.
pub fn offered() -> bool {
    OFFERED || cfg!(any(test, feature = "test-support"))
}

pub const RETIRE: &str = "Retire…";
pub const OPEN_CARD: &str = "Open the card";

/// Whether the chat waits because the persona needs a module that the person
/// hasn't allowed, or has said no to. Its text says which module.
fn needs_a_permission(status: &StartStatus) -> bool {
    matches!(status, StartStatus::Waiting { code: Some(code), .. }
        if matches!(code.as_str(), "waiting_for_permission" | "not_allowed"))
}

pub fn short(status: &StartStatus) -> &'static str {
    match status {
        _ if needs_a_permission(status) => "Waits for a permission",
        StartStatus::Waiting { .. } => "Starting…",
        StartStatus::Failed { .. } => "Didn't start",
    }
}

pub fn failed(status: &StartStatus) -> bool {
    matches!(status, StartStatus::Failed { .. })
}

pub fn can_retire(status: &StartStatus) -> bool {
    matches!(
        status,
        StartStatus::Failed {
            retrying: Some(false),
            ..
        }
    )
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
        _ if needs_a_permission(status) => format!("{name} waits for a permission"),
        StartStatus::Waiting { .. } => format!("Starting {name}'s chat…"),
        StartStatus::Failed { .. } => format!("{name}'s chat didn't start"),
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
    use serde_json::json;

    #[test]
    fn chat_start_status_is_offered_in_tests() {
        assert!(offered());
    }

    #[test]
    fn chat_start_status_retire_only_for_a_failed_start_not_being_retried() {
        for (retrying, retire) in [(Some(true), false), (Some(false), true), (None, false)] {
            let status = serde_json::from_value(json!({
                "state":"failed", "code":"missing_folder", "text":"Its folder is gone.", "retrying":retrying
            })).unwrap();
            assert_eq!(can_retire(&status), retire);
            assert_eq!(title(&status, "Cedar"), "Cedar's chat didn't start");
            assert_eq!(short(&status), "Didn't start");
        }
        let waiting = serde_json::from_value(json!({"state":"waiting"})).unwrap();
        assert!(!can_retire(&waiting));
        assert_eq!(title(&waiting, "Cedar"), "Starting Cedar's chat…");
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
