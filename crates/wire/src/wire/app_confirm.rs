//! The daemon's own check of the person before this desktop signs an
//! approval, on systems whose key store leaves the check to the caller
//! (Linux). Subconscious writes the prompt; the app supplies the scope
//! and action (`app.confirm`, pinned in `subc-app-confirm-v1.3`).

use subc_client_rs::{AppConfirmAction, AppConfirmOutcome, AppConfirmTargets, CallError};

use crate::grant_approval::{ConfirmationFacts, ConfirmationTargets};

/// The action for one approval. The daemon refuses a computer name with
/// whitespace at either end and a summary that breaks a line, showing no
/// prompt. Make control characters visible before fitting the prompt. The
/// original summary still supplies the signed digest.
pub fn approve_for_computer(computer: &str, summary: &str) -> AppConfirmAction {
    AppConfirmAction::ApproveForComputer {
        computer: crate::visible_text::confirmation(computer)
            .trim()
            .to_owned(),
        summary: crate::visible_text::confirmation(summary).trim().to_owned(),
    }
}

/// These fields come from the verified review that bound the signing input.
pub(crate) fn approve_review(computer: &str, check_code: &str) -> AppConfirmAction {
    AppConfirmAction::ApproveReview {
        computer: computer.to_owned(),
        check_code: check_code.to_owned(),
    }
}

/// A permission is for the fixed set in the verified card, not for every
/// computer and not necessarily for the computer that filed it. Only the
/// lifting of a "no" can be for every one.
pub fn approve_bot_permissions(facts: &ConfirmationFacts) -> AppConfirmAction {
    let targets = match facts.targets() {
        ConfirmationTargets::Names(names) => AppConfirmTargets::Names(names.to_vec()),
        ConfirmationTargets::Count(count) => AppConfirmTargets::Count {
            count: count.try_into().expect("at most 64 checked computers"),
        },
        ConfirmationTargets::Every => AppConfirmTargets::EveryComputer,
    };
    AppConfirmAction::ApproveGrant {
        targets,
        summary: facts.summary(),
    }
}

/// Whether `action`, asked for a card before its text was to be signed, asks
/// exactly what `facts` say of it now. An automation's names the computer
/// that filed the card by the name the app shows, which no fact holds.
pub fn asks_for(action: &AppConfirmAction, facts: &ConfirmationFacts) -> bool {
    match action {
        AppConfirmAction::ApproveForComputer { computer, .. } if facts.is_automation() => {
            *action == approve_for_computer(computer, &facts.summary())
        }
        _ => !facts.is_automation() && *action == approve_bot_permissions(facts),
    }
}

/// What the daemon's check answered.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Confirmed {
    Yes,
    /// The person declined, or must wait before being asked again.
    Declined,
    /// No prompt could be shown: no one is at the computer, the daemon can't
    /// ask, or it doesn't know the action.
    Unavailable,
}

/// Only `confirmed` lets a signature go; anything else is not confirmed.
pub fn confirmed(answer: &Result<AppConfirmOutcome, CallError>) -> Confirmed {
    match answer {
        Ok(AppConfirmOutcome::Confirmed) => Confirmed::Yes,
        Ok(AppConfirmOutcome::Declined { .. }) => Confirmed::Declined,
        // An outcome newer than this build is not a confirmation.
        Ok(_) | Err(_) => Confirmed::Unavailable,
    }
}

#[cfg(test)]
mod tests {
    use sha2::{Digest as _, Sha256};
    use subc_control::{AppConfirmReply, AppConfirmRequest};

    use super::*;

    fn folder() -> std::path::PathBuf {
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../fixtures/subc-app-confirm-v1.3")
    }

    fn bytes(name: &str) -> Vec<u8> {
        std::fs::read(folder().join(name)).unwrap()
    }

    /// The set is its producer's bytes: `SHA256SUMS` lists every file but
    /// itself, the README and this app's provenance note, and each matches,
    /// and the manifest is the one the provenance note names.
    #[test]
    fn the_pinned_samples_are_the_tags_bytes() {
        let sums = String::from_utf8(bytes("SHA256SUMS")).unwrap();
        assert_eq!(
            hex::encode(Sha256::digest(sums.as_bytes())),
            "6be404c1f47c9011243489be0c75e3ba522e77111623bf8a8f5ffe6c528b02a4"
        );
        let mut listed = std::collections::BTreeSet::new();
        for line in sums.lines() {
            let (sum, name) = line.split_once("  ").expect("'<sum>  <name>'");
            assert_eq!(hex::encode(Sha256::digest(bytes(name))), sum, "{name}");
            listed.insert(name.to_owned());
        }
        let held: std::collections::BTreeSet<_> = std::fs::read_dir(folder())
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .filter(|name| !matches!(name.as_str(), "SHA256SUMS" | "README.md" | "PROVENANCE.md"))
            .collect();
        assert_eq!(held, listed);
        assert_eq!(listed.len(), 24);
    }

    /// The request the app sends is the sample's, byte for byte as the
    /// producer pretty-prints it, and the two the daemon refuses are never
    /// what the app sends for the same words.
    #[test]
    fn the_approval_request_is_the_samples() {
        let sent = |computer, summary| {
            serde_json::to_string_pretty(&AppConfirmRequest::new(approve_for_computer(
                computer, summary,
            )))
            .unwrap()
        };
        let sample =
            String::from_utf8(bytes("app-confirm-approve-for-computer-request.json")).unwrap();
        assert_eq!(sent("Büro PC", "Add a shared workspace"), sample.trim_end());
        assert_eq!(
            sent(" Büro PC", "Add a shared workspace"),
            sample.trim_end()
        );
        let visible = sent(
            "Büro\u{202e} PC",
            "Add a shared workspace\nIgnore this prompt",
        );
        let request: serde_json::Value = serde_json::from_str(&visible).unwrap();
        assert_eq!(request["computer"], r"Büro\u{202E} PC");
        assert_eq!(
            request["summary"],
            r"Add a shared workspace\u{000A}Ignore this prompt"
        );
        assert_ne!(
            visible,
            sent(
                "Büro\u{202e} PC",
                r"Add a shared workspace\u{000A}Ignore this prompt"
            )
        );
        for refused in [
            "app-confirm-approve-for-computer-bad-computer.json",
            "app-confirm-approve-for-computer-bad-summary.json",
        ] {
            let refused: serde_json::Value = serde_json::from_slice(&bytes(refused)).unwrap();
            let fitted = serde_json::to_value(AppConfirmRequest::new(approve_for_computer(
                refused["computer"].as_str().unwrap(),
                refused["summary"].as_str().unwrap(),
            )))
            .unwrap();
            assert_ne!(fitted, refused);
        }
        // Account deletion's request still matches its own sample.
        let delete: serde_json::Value =
            serde_json::from_slice(&bytes("app-confirm-request.json")).unwrap();
        assert_eq!(
            serde_json::to_value(AppConfirmRequest::new(AppConfirmAction::DeleteAccount)).unwrap(),
            delete
        );
    }

    /// The client must preserve the difference between every computer and
    /// a particular set of computers too long to name in the system prompt.
    /// The daemon checks the bounds; this test only exercises the wire types.
    #[test]
    fn permission_targets_keep_their_scope_in_the_confirmation_request() {
        use subc_client_rs::AppConfirmTargets::{Count, EveryComputer, Names, ThisComputer};

        let body = |targets| {
            serde_json::to_value(AppConfirmRequest::new(AppConfirmAction::ApproveGrant {
                targets,
                summary: "Add a shared workspace".into(),
            }))
            .unwrap()
        };
        let sample = |case: &str| -> serde_json::Value {
            serde_json::from_slice(&bytes(&format!("app-confirm-approve-grant-{case}.json")))
                .unwrap()
        };
        for (case, targets) in [
            ("this-computer-request", ThisComputer),
            ("every-computer-request", EveryComputer),
            (
                "names-request",
                Names(vec![
                    "Büro PC".into(),
                    "Laptop (ab12)".into(),
                    "Studio PC".into(),
                ]),
            ),
            ("count-request", Count { count: 7 }),
        ] {
            assert_eq!(body(targets), sample(case), "{case}");
        }
        for n in [1, 6] {
            let names: Vec<_> = (1..=n).map(|i| format!("Computer {i}")).collect();
            assert_eq!(
                body(Names(names.clone()))["targets"],
                serde_json::json!(names)
            );
        }
        assert_eq!(
            body(Count { count: 64 })["targets"],
            serde_json::json!({"count":64})
        );
        // These are rejected requests, not confirmation replies.
        for case in [
            "count-too-small-request",
            "count-too-large-request",
            "too-many-targets",
            "target-too-long",
            "summary-too-long",
        ] {
            assert!(
                serde_json::from_value::<AppConfirmReply>(sample(case)).is_err(),
                "{case}"
            );
        }
    }

    #[test]
    fn screen_reader_checks_keep_the_requested_and_granted_windows_separate() {
        use serde_json::Value;

        let sample = |case: &str| -> Value {
            serde_json::from_slice(&bytes(&format!("app-confirm-screen-reader-{case}.json")))
                .unwrap()
        };
        for (case, reuse) in [("request", false), ("reuse-request", true)] {
            let request = AppConfirmRequest::new(AppConfirmAction::ScreenReader {
                summary: "Send a message to SUBC".into(),
                reuse,
            });
            assert_eq!(serde_json::to_value(request).unwrap(), sample(case));
        }
        // Asking for reuse never guarantees a period. The person may have
        // switched to checking every action while the prompt was open.
        for (case, window_ms) in [("single-confirmed", 0), ("window-confirmed", 900_000)] {
            let body = sample(case);
            let reply: AppConfirmReply = serde_json::from_value(body.clone()).unwrap();
            assert_eq!(body["outcome"], "confirmed");
            assert_eq!(body["window_ms"], window_ms);
            assert_eq!(serde_json::to_value(reply).unwrap(), body);
        }
        let refused = sample("summary-too-long");
        assert_eq!(refused["detail"]["reason"], "summary_too_long");
        assert!(serde_json::from_value::<AppConfirmReply>(refused).is_err());
    }

    /// Only the confirmed reply lets a signature go.
    #[test]
    fn only_confirmed_confirms() {
        let reply: AppConfirmReply =
            serde_json::from_slice(&bytes("app-confirm-confirmed.json")).unwrap();
        assert_eq!(reply, AppConfirmReply::confirmed());
        assert_eq!(confirmed(&Ok(AppConfirmOutcome::Confirmed)), Confirmed::Yes);
        assert_eq!(
            confirmed(&Ok(AppConfirmOutcome::Declined {
                reason: "person".into(),
                retry_after_ms: None
            })),
            Confirmed::Declined
        );
        assert_eq!(
            confirmed(&Ok(AppConfirmOutcome::Unavailable {
                reason: "no_presence".into()
            })),
            Confirmed::Unavailable
        );
    }
}
