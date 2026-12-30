//! The details of a final send refusal, kept separately from the chat's words.

use crate::clock::Zone;
use crate::doctor::FromContext;
use crate::wire::{
    Op,
    transcript::{AccountLimitReset, QueuedSend, runner_module},
};
use cause_words::{Asked, Causes, Reader, Where};
use sentences::Language;
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[cfg(test)]
mod tests;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Refusal {
    module: &'static str,
    operation: &'static str,
    code: String,
    class: Option<String>,
    message: Option<String>,
    at_ms: u64,
    session: Option<String>,
    pub(super) evidence: Option<Evidence>,
}

pub(super) struct Reply<'a> {
    /// A host refusal relayed by Occipital names the host when known;
    /// Occipital's own error envelope does not.
    pub host: bool,
    pub code: &'a str,
    pub class: Option<&'a str>,
    pub message: Option<&'a str>,
    pub ended_at_ms: Option<i64>,
}

/// Facts from the service that explain what happened, not what can be retried.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Evidence {
    module: String,
    causes: Option<Value>,
    account_reset_at_ms: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) cached_account: Option<String>,
}

impl std::fmt::Debug for Evidence {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        out.debug_struct("Evidence")
            .field("has_causes", &self.causes.is_some())
            .field("account_reset_at_ms", &self.account_reset_at_ms)
            .field("has_cached_account", &self.cached_account.is_some())
            .finish()
    }
}

impl Evidence {
    fn of(module: &str, detail: Option<&Value>, reset: Option<AccountLimitReset>) -> Option<Self> {
        let causes = detail
            .and_then(|detail| detail.get("causes"))
            .filter(|causes| {
                causes.as_array().is_some_and(|list| {
                    !list.is_empty() && list.len() <= 8 && list.iter().all(Value::is_object)
                }) && causes.to_string().len() <= 4096
            });
        (causes.is_some() || reset.is_some()).then(|| Self {
            module: module.to_owned(),
            causes: causes.cloned(),
            account_reset_at_ms: reset.map(AccountLimitReset::resets_at_ms),
            cached_account: None,
        })
    }

    pub(super) fn queued(entry: &QueuedSend, sent: &super::Sent) -> Option<Self> {
        let module = replying_module(sent.runner.as_deref().or(Some(&sent.harness)));
        Self::of(module, entry.detail.as_ref(), entry.account_limit_reset())
    }

    pub(super) fn from_refusal(detail: &Value, sent: &super::Sent) -> Option<Self> {
        let module = replying_module(sent.runner.as_deref().or(Some(&sent.harness)));
        Self::of(module, Some(detail), AccountLimitReset::from_detail(detail))
    }

    pub(super) fn receipt(row: &Value, sent: &super::Sent) -> Option<Self> {
        let module = replying_module(sent.runner.as_deref().or(Some(&sent.harness)));
        let mut evidence = Self::of(
            module,
            row.get("detail"),
            AccountLimitReset::from_detail(row),
        );
        // A replay's delay may still be the original one. Only the matching
        // list entry supplies an end time from which to count it.
        if row["code"] == "not_delivered"
            && let Some(code @ ("account_limit_exhausted" | "account_selection_refused")) =
                row["runnerCode"].as_str()
        {
            let evidence = evidence.get_or_insert_with(|| Self {
                module: module.to_owned(),
                causes: None,
                account_reset_at_ms: None,
                cached_account: None,
            });
            evidence.cached_account = Some(code.to_owned());
        }
        evidence
    }

    fn account_reset(&self) -> Option<AccountLimitReset> {
        self.account_reset_at_ms
            .and_then(AccountLimitReset::from_pool_time)
    }

    pub(super) fn cause_words(&self, now: i64, zone: Zone) -> impl Iterator<Item = String> {
        let causes = self
            .causes
            .as_ref()
            .and_then(|causes| Causes::from_detail(&serde_json::json!({"causes": causes})));
        let lines = causes.map_or_else(Vec::new, |causes| {
            let asked = Asked {
                module: &self.module,
                changes: true,
                same_again: false,
                on: Where::Here,
            };
            let reader = Reader {
                language: Language::English,
                names: &(),
            };
            cause_words::tell(&causes, &asked, &reader)
        });
        lines
            .into_iter()
            .filter(|line| line.is_known)
            .map(move |line| {
                use cause_words::Step;
                use chrono::Offset;
                let offset = zone
                    .at(now)
                    .map_or_else(|| chrono::Utc.fix(), |at| at.offset().fix());
                let when = sentences::EnglishZone { now, offset };
                let mut words = sentences::english(&line.says, when);
                // Advice to fix a sign-in can stand next to the app's own
                // retry status; advice about when to retry cannot.
                if matches!(line.step, Some(Step::ReplaceKey | Step::SignInAgain))
                    && let Some(help) = &line.help
                {
                    words.push(' ');
                    words.push_str(&sentences::english(help, when));
                }
                words
            })
    }
}

impl super::Sent {
    /// The published reset for this refusal's caption, not a time to retry.
    pub fn account_reset(&self) -> Option<AccountLimitReset> {
        use super::SendState;
        let evidence = self.evidence.as_ref()?;
        match self.state {
            // Until a short wait is marked, the row still says Sending….
            SendState::TryLater(_) if !self.resends() || self.waits().is_some() => {}
            SendState::NotSent(_) | SendState::HostRefused(_) => {}
            _ => return None,
        }
        evidence.account_reset()
    }
}

fn replying_module(host: Option<&str>) -> &'static str {
    // The doctor checks this module first, so a relayed refusal names the
    // runner that refused it when the app knows which module hosts the chat.
    host.and_then(runner_module)
        .unwrap_or_else(|| Op::OccipitalSendMessage.module())
}

impl Refusal {
    /// Carries display evidence for a refusal without a troubleshooting action.
    pub(super) fn status(sent: &super::Sent, now: i64) -> Self {
        Self {
            module: replying_module(sent.runner.as_deref().or(Some(&sent.harness))),
            operation: Op::OccipitalSendMessage.name(),
            code: String::new(),
            class: None,
            message: None,
            at_ms: u64::try_from(now).unwrap_or_default(),
            session: None,
            evidence: None,
        }
    }

    pub(super) fn diagnostic(&self) -> bool {
        !self.code.is_empty()
    }

    pub(super) fn received(reply: Reply<'_>, sent: &super::Sent, now: i64) -> Option<Self> {
        let module = replying_module(
            reply
                .host
                .then(|| sent.runner.as_deref().unwrap_or(&sent.harness)),
        );
        if module.is_empty() || reply.code.is_empty() {
            return None;
        }
        Some(Self {
            module,
            operation: Op::OccipitalSendMessage.name(),
            code: reply.code.into(),
            class: reply.class.map(str::to_owned),
            message: reply.message.map(str::to_owned),
            at_ms: u64::try_from(reply.ended_at_ms.unwrap_or(now)).ok()?,
            session: (!sent.session.is_empty()).then(|| sent.session.clone()),
            evidence: None,
        })
    }

    pub(super) fn queued(entry: &QueuedSend, sent: &super::Sent, now: i64) -> Option<Self> {
        let message = match (entry.runner_code.as_deref(), entry.cause.as_deref()) {
            (Some(code), Some(cause)) => Some(format!("{code}: {cause}")),
            (code, cause) => code.or(cause).map(str::to_owned),
        };
        Self::received(
            Reply {
                host: true,
                code: entry.reason.as_deref()?,
                class: None,
                message: message.as_deref(),
                ended_at_ms: entry.ended_at_ms,
            },
            sent,
            now,
        )
    }

    /// The exact refusal facts that may be handed to the local doctor process.
    pub fn context(&self) -> FromContext<'_> {
        FromContext {
            module: self.module,
            operation: Some(self.operation),
            code: &self.code,
            class: self.class.as_deref(),
            message: self.message.as_deref(),
            at_ms: self.at_ms,
            session: self.session.as_deref(),
        }
    }
}
