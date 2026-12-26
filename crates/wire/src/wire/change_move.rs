//! Prefrontal's refusals of a change that concern a Fonso's move.

use std::time::Duration;

use serde_json::Value;
use subc_client_rs::CallError;

use super::conn::{CancelWrite, PairedError, PairedFailure};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    Moving,
    Moved { holder: Option<String> },
}

impl Refusal {
    pub fn from_code(code: &str, detail: Option<&Value>) -> Option<Self> {
        match code {
            "agent_move_frozen" | "agent_moving" => Some(Self::Moving),
            "agent_move_released" | "agent_held_elsewhere" => Some(Self::Moved {
                holder: detail
                    .and_then(|detail| detail.get("holder"))
                    .and_then(Value::as_str)
                    .filter(|holder| !holder.trim().is_empty())
                    .map(str::to_owned),
            }),
            _ => None,
        }
    }

    pub fn from_error(error: &CallError) -> Option<Self> {
        let CallError::Module(refusal) = error else {
            return None;
        };
        Self::from_code(&refusal.code, refusal.detail.as_ref())
    }
}

pub fn words(fonso: &str, refusal: &Refusal, computer: Option<&str>) -> String {
    match refusal {
        Refusal::Moving => format!("{fonso} is moving to another computer. Try again in a moment."),
        Refusal::Moved { .. } => format!(
            "{fonso} has moved to {}.",
            computer
                .filter(|name| !name.trim().is_empty())
                .unwrap_or("another computer")
        ),
    }
}

/// A freeze refusal proves the request wrote nothing. A move that ended
/// does not permit sending to the new computer on the old press.
pub(super) fn retry_wait(error: &CallError) -> Option<Duration> {
    let CallError::Module(refusal) = error else {
        return None;
    };
    matches!(refusal.code.as_str(), "agent_move_frozen" | "agent_moving")
        .then_some(Duration::from_secs(2))
}

/// Repeats only a proven freeze refusal, using the same sender and the
/// first call's deadline. A lost answer or a replaced link ends the send.
pub(super) async fn retry<T, F: Future<Output = Result<T, CallError>>>(
    timeout: Duration,
    cancel: Option<&CancelWrite>,
    mut send: impl FnMut(Duration) -> F,
) -> Result<T, CallError> {
    let started = tokio::time::Instant::now();
    let mut left = timeout;
    loop {
        if cancel.is_some_and(CancelWrite::cancelled) {
            return Err(PairedError::NotSent(PairedFailure::CannotBeReached).into());
        }
        let result = send(left).await;
        let Some(wait) = result.as_ref().err().and_then(retry_wait) else {
            return result;
        };
        if wait >= timeout.saturating_sub(started.elapsed()) {
            return result;
        }
        if let Some(cancel) = cancel {
            tokio::select! {
                biased;
                () = cancel.wait() => return Err(PairedError::NotSent(PairedFailure::CannotBeReached).into()),
                () = tokio::time::sleep(wait) => {}
            }
        } else {
            tokio::time::sleep(wait).await;
        }
        left = timeout.saturating_sub(started.elapsed());
        if left.is_zero() {
            return result;
        }
    }
}

/// The old computer can give these same answers for a record that moved
/// and for one that no longer exists.
pub fn record_missing(code: &str) -> bool {
    matches!(code, "not_found" | "ask_not_found" | "review_not_found")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn move_codes_distinguish_a_freeze_a_release_and_a_missing_record() {
        for code in ["agent_move_frozen", "agent_moving"] {
            let error = CallError::Module(
                serde_json::from_value(json!({"code": code, "message": "Wait"})).unwrap(),
            );
            assert_eq!(Refusal::from_error(&error), Some(Refusal::Moving));
            assert_eq!(retry_wait(&error), Some(Duration::from_secs(2)));
        }
        for (code, holder) in [
            ("agent_move_released", None),
            ("agent_held_elsewhere", Some("box")),
        ] {
            let error = CallError::Module(
                serde_json::from_value(
                    json!({"code": code, "message": "Left", "detail": {"holder": holder}}),
                )
                .unwrap(),
            );
            assert_eq!(
                Refusal::from_error(&error),
                Some(Refusal::Moved {
                    holder: holder.map(str::to_owned)
                })
            );
            assert_eq!(retry_wait(&error), None);
        }
        for code in ["not_found", "ask_not_found", "review_not_found"] {
            assert!(record_missing(code));
            assert_eq!(Refusal::from_code(code, None), None);
        }
        assert!(!record_missing("ask_not_open"));
        assert_eq!(Refusal::from_code("harness_unsupported", None), None);
    }

    fn error(code: &str) -> CallError {
        CallError::Module(
            serde_json::from_value(json!({"code": code, "message": "Refused"})).unwrap(),
        )
    }

    #[tokio::test(start_paused = true)]
    async fn a_freeze_resend_consumes_the_paused_time_from_its_first_deadline() {
        let started = tokio::time::Instant::now();
        let mut tried = Vec::new();
        let result = retry(Duration::from_secs(3), None, |left| {
            tried.push((started.elapsed(), left));
            std::future::ready(if tried.len() == 1 {
                Err(error("agent_moving"))
            } else {
                Ok("accepted")
            })
        })
        .await;
        assert_eq!(result.unwrap(), "accepted");
        assert_eq!(
            tried,
            [
                (Duration::ZERO, Duration::from_secs(3)),
                (Duration::from_secs(2), Duration::from_secs(1))
            ]
        );
    }

    #[tokio::test(start_paused = true)]
    async fn a_release_an_expired_budget_and_a_replaced_link_do_not_resend() {
        for (code, seconds, cancelled) in [
            ("agent_move_released", 4, false),
            ("agent_move_frozen", 2, false),
            ("agent_move_frozen", 4, true),
        ] {
            let cancel = std::sync::Arc::<CancelWrite>::default();
            if cancelled {
                let cancel = cancel.clone();
                tokio::spawn(async move {
                    tokio::time::sleep(Duration::from_secs(1)).await;
                    cancel.cancel();
                });
            }
            let mut tried = 0;
            let result = retry(Duration::from_secs(seconds), Some(&cancel), |_| {
                tried += 1;
                std::future::ready(Err::<(), _>(error(code)))
            })
            .await;
            if cancelled {
                assert!(matches!(result, Err(CallError::NotSent(_))));
            } else {
                assert!(matches!(result, Err(CallError::Module(refusal)) if refusal.code == code));
            }
            assert_eq!(tried, 1);
        }
    }
}
