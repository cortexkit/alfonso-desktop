//! Why Connected Devices (Callosum) couldn't confirm that the person at this
//! computer wants a change, in the sentence it writes for them.
//!
//! A change such as approving a device, pairing a computer or registering an
//! approval key first asks the person to verify it's them. When that check
//! doesn't happen, Callosum refuses with one of two codes, says why in
//! `detail.reason`, and gives a `message` such as "You declined. Nothing was
//! sent.". Every place that shows such a refusal shows that sentence as it
//! came. The one thing decided by a reason is whether the person themselves
//! said no ([`declined`]), for a first Allow that goes on to its answer.
//!
//! An older Callosum gives no reason, and neither does a call that was
//! cancelled or whose route closed. Its message is then not written for the
//! person, so there is no sentence and each place keeps its own words.

use serde_json::Value;
use subc_protocol::ErrorBody;

/// The check of the person didn't happen, or they declined.
pub const REFUSED: &str = "fed_operator_confirmation_refused";
/// The daemon asks no new question for a while after a decline.
pub const BACKOFF: &str = "fed_operator_confirmation_backoff";

/// A longer message isn't the one or two sentences a line has room for.
const LONGEST: usize = 400;

/// Callosum's sentence for a missing confirmation; none for any other
/// refusal, one without a reason, or one whose message can't be shown.
pub fn sentence(refusal: &ErrorBody) -> Option<String> {
    sentence_of(&refusal.code, &refusal.message, refusal.detail.as_ref())
}

/// [`sentence`] for a refusal that came inside a reply's body. A reason this
/// app doesn't know counts like the known ones, so Callosum can add one.
pub fn sentence_of(code: &str, message: &str, detail: Option<&Value>) -> Option<String> {
    let reason = detail?.get("reason")?.as_str()?;
    (matches!(code, REFUSED | BACKOFF)
        && !reason.is_empty()
        && !message.trim().is_empty()
        && message.chars().count() <= LONGEST
        && !message.chars().any(char::is_control))
    .then(|| message.to_owned())
}

/// Whether a refusal's reason is `setup_required` on its code.
pub fn setup_required_of(code: &str, detail: Option<&Value>) -> bool {
    matches!(code, REFUSED | BACKOFF)
        && detail
            .and_then(|detail| detail.get("reason"))
            .and_then(Value::as_str)
            == Some("setup_required")
}

/// Whether [`sentence`] gives `refusal`'s message and its reason is
/// `setup_required` (confirmation setup missing on this computer).
pub fn setup_required(refusal: &ErrorBody) -> bool {
    sentence(refusal).is_some() && setup_required_of(&refusal.code, refusal.detail.as_ref())
}

/// Whether the person was asked and said no, as Callosum's reason for the
/// refusal `code` tells. A later try it refuses without asking again
/// ([`BACKOFF`]) isn't that.
pub fn declined(code: &str, detail: Option<&Value>) -> bool {
    code == REFUSED
        && detail
            .and_then(|detail| detail.get("reason"))
            .and_then(Value::as_str)
            == Some("declined")
}

/// Refusals as Callosum's contract describes them, for the tests of each
/// place that shows one. Its tagged samples of those operations record only
/// a person who declined.
#[cfg(any(test, feature = "test-support"))]
pub mod samples {
    use super::*;
    use serde_json::json;

    /// In this order: declined, no way to ask, no answer in time, another
    /// question open, then a wait after a decline, with its length and
    /// without. `kept` is what stays true, such as "Nothing was sent.".
    pub fn refusals(kept: &str) -> Vec<ErrorBody> {
        [
            (REFUSED, "declined", "You declined.", None),
            (
                REFUSED,
                "setup_required",
                "This computer can't ask whether it's you. On a computer with a screen, run ck \
                 setup operator-prompt, then try again.",
                None,
            ),
            (
                REFUSED,
                "timed_out",
                "Nobody answered the question on this computer in time.",
                None,
            ),
            (
                REFUSED,
                "busy",
                "Another question is open on this computer. Answer that one first, then try again.",
                None,
            ),
            (
                BACKOFF,
                "declined",
                "You declined a moment ago, so this computer didn't ask again. Try again in 5 \
                 seconds.",
                Some(5000),
            ),
            (
                BACKOFF,
                "declined",
                "You declined a moment ago, so this computer didn't ask again. Try again in a \
                 moment.",
                None,
            ),
        ]
        .into_iter()
        .map(|(code, reason, sentence, wait)| {
            let mut detail = json!({ "reason": reason });
            if let Some(wait) = wait {
                detail["retry_after_ms"] = json!(wait);
            }
            let mut body = ErrorBody::new(code, format!("{sentence} {kept}"));
            body.detail = Some(detail);
            body
        })
        .collect()
    }

    /// `refusal` as a Callosum from before `detail.reason` sends it: the same
    /// code and wait, and a message that isn't written for the person.
    pub fn older(refusal: &ErrorBody) -> ErrorBody {
        let wait = refusal
            .detail
            .as_ref()
            .and_then(|detail| detail.get("retry_after_ms"));
        let mut body = ErrorBody::new(
            refusal.code.clone(),
            "operator confirmation declined or unavailable; no change made",
        );
        body.detail = wait.map(|wait| json!({ "retry_after_ms": wait }));
        body
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const SAID: &str = "You declined. Nothing was sent.";

    fn read(code: &str, message: &str, detail: Option<Value>) -> Option<String> {
        let mut body = ErrorBody::new(code, message);
        body.detail = detail;
        sentence(&body)
    }

    /// The six reasons of the contract, and one it doesn't have yet, each on
    /// both codes: what the app shows doesn't depend on the list.
    #[test]
    fn every_reason_gives_the_message_as_it_came() {
        for reason in [
            "declined",
            "setup_required",
            "timed_out",
            "busy",
            "unavailable",
            "connection_lost",
            "a_reason_of_next_year",
        ] {
            for code in [REFUSED, BACKOFF] {
                let detail = json!({"reason": reason, "retry_after_ms": 5000, "later": true});
                assert_eq!(
                    read(code, SAID, Some(detail)).as_deref(),
                    Some(SAID),
                    "{code} {reason}"
                );
            }
        }
    }

    #[test]
    fn a_refusal_without_a_reason_has_no_sentence() {
        for detail in [
            None,
            Some(Value::Null),
            Some(json!({})),
            Some(json!({"retry_after_ms": 5000})),
            Some(json!({"reason": null})),
            Some(json!({"reason": ""})),
            Some(json!({"reason": 7})),
            Some(json!("declined")),
        ] {
            assert_eq!(read(REFUSED, SAID, detail.clone()), None, "{detail:?}");
        }
    }

    #[test]
    fn only_the_two_codes_carry_a_sentence() {
        for code in [
            "fed_operator_confirmation_stale",
            "fed_operator_app_only",
            "fed_bad_request",
            "",
        ] {
            let detail = json!({"reason": "declined"});
            assert_eq!(read(code, SAID, Some(detail)), None, "{code}");
        }
    }

    #[test]
    fn only_a_question_answered_with_no_counts_as_declined() {
        let reason = |reason: &str| json!({ "reason": reason });
        assert!(declined(REFUSED, Some(&reason("declined"))));
        assert!(!declined(BACKOFF, Some(&reason("declined"))));
        assert!(!declined(REFUSED, Some(&reason("timed_out"))));
        assert!(!declined(REFUSED, None));
    }

    #[test]
    fn setup_required_only_for_a_shown_setup_required_sentence() {
        use serde_json::json;
        let sample = samples::refusals("Nothing was sent.")
            .into_iter()
            .find(setup_required)
            .expect("one sample has setup_required");
        assert!(setup_required(&sample));
        for other in samples::refusals("Nothing was sent.") {
            if other
                .detail
                .as_ref()
                .and_then(|d| d.get("reason"))
                .and_then(|r| r.as_str())
                != Some("setup_required")
            {
                assert!(!setup_required(&other), "{other:?}");
            }
        }
        // Same reason on another code is not this refusal.
        let mut body = ErrorBody::new("fed_bad_request", sample.message.clone());
        body.detail = Some(json!({"reason": "setup_required"}));
        assert!(!setup_required(&body));
        assert!(setup_required_of(
            REFUSED,
            Some(&json!({"reason": "setup_required"}))
        ));
        assert!(!setup_required_of(
            REFUSED,
            Some(&json!({"reason": "declined"}))
        ));
    }

    #[test]
    fn a_message_that_cant_be_shown_is_no_sentence() {
        let declined = || Some(json!({"reason": "declined"}));
        for message in [
            "",
            "  \u{a0} ",
            "You declined.\nNothing was sent.",
            "You declined.\u{1b}[2J",
            "You declined.\u{85}",
        ] {
            assert_eq!(read(REFUSED, message, declined()), None, "{message:?}");
        }
        // Characters count, not bytes.
        let longest = "é".repeat(400);
        assert_eq!(
            read(REFUSED, &longest, declined()).as_deref(),
            Some(longest.as_str())
        );
        assert_eq!(read(REFUSED, &"é".repeat(401), declined()), None);
    }
}
