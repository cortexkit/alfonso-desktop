//! The details of a final send refusal, kept separately from the chat's words.

use crate::doctor::FromContext;
use crate::wire::{
    Op,
    transcript::{QueuedSend, runner_module},
};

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

fn replying_module(host: Option<&str>) -> &'static str {
    // The doctor checks this module first, so a relayed refusal names the
    // runner that refused it when the app knows which module hosts the chat.
    host.and_then(runner_module)
        .unwrap_or_else(|| Op::OccipitalSendMessage.module())
}

impl Refusal {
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
