use serde_json::Value;

/// A refusal before the vault made any changes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ConfirmationRefusal {
    Declined {
        reason: &'static str,
        retry_after_ms: Option<u64>,
    },
    Unavailable {
        reason: &'static str,
    },
    NotHome {
        remedy_member: String,
    },
}

impl ConfirmationRefusal {
    pub(in crate::wire) fn decode(code: &str, fields: &Value) -> Option<Self> {
        if code == "secret_home_elsewhere" {
            return Some(Self::NotHome {
                remedy_member: super::member(&fields["remedy_member"]).ok()?,
            });
        }
        let retry_after_ms = if code == "approval_declined" {
            match fields.get("retry_after_ms") {
                Some(value) => Some(value.as_u64()?),
                None => None,
            }
        } else {
            None
        };
        Self::computer_check(code, fields["reason"].as_str()?, retry_after_ms)
    }

    pub(in crate::wire) fn computer_check(
        code: &str,
        reason: &str,
        retry_after_ms: Option<u64>,
    ) -> Option<Self> {
        let known_reason =
            |known: &[&'static str]| known.iter().copied().find(|word| *word == reason);
        Some(match code {
            "approval_declined" => {
                let reason = known_reason(&[
                    "person",
                    "backoff",
                    "route_closed",
                    "caller_cancelled",
                    "module_closed",
                ])?;
                if retry_after_ms.is_some() && reason != "backoff" {
                    return None;
                }
                Self::Declined {
                    reason,
                    retry_after_ms,
                }
            }
            "approval_unavailable" => Self::Unavailable {
                reason: known_reason(&[
                    "no_presence",
                    "timeout",
                    "module_limit",
                    "queue_full",
                    "queue_wait",
                    "provider_stuck",
                    "unsupported_platform",
                    "provider_error",
                    "operator_prompt_setup_required",
                    "root_user",
                ])?,
            },
            _ => return None,
        })
    }

    pub fn retry_after_ms(&self) -> Option<u64> {
        match self {
            Self::Declined {
                reason: "backoff",
                retry_after_ms,
            } => *retry_after_ms,
            _ => None,
        }
    }

    /// The fixed wait starts when the refusal arrives, not at the press
    /// that opened the check.
    pub fn retry_at_ms(&self, received_at_ms: i64) -> Option<i64> {
        self.retry_after_ms()
            .map(|delay| received_at_ms.saturating_add(i64::try_from(delay).unwrap_or(i64::MAX)))
    }

    pub fn log(&self, op: super::super::Op) {
        let (code, reason) = match self {
            Self::Declined { reason, .. } => ("approval_declined", *reason),
            Self::Unavailable { reason } => ("approval_unavailable", *reason),
            Self::NotHome { .. } => ("secret_home_elsewhere", "not_home"),
        };
        crate::log_line!("vault: {} refused: {code} ({reason})", op.name());
    }
}
