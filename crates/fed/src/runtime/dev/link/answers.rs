//! What a paired computer's answers, and the library's refusals, mean to a
//! caller of `crate::Link`. Every match on the library's error enums names
//! each variant, so a later version that adds one fails to build here until
//! someone decides what it means.

use cortexkit_fed_client::{
    CoordinatorError, MutationVerdict, OriginCallError, Terminal, UnknownCause, WatchError,
};
use fed_core::{frame::CallFrameKind, identity::PublicKey};

use crate::LinkError;

/// A read's terminal: a response gives its bytes, a readable error is the
/// module's refusal, and anything else can't be read.
pub(super) fn terminal(peer: PublicKey, reply: Terminal) -> Result<Vec<u8>, LinkError> {
    match reply.kind {
        CallFrameKind::Response => Ok(reply.body),
        CallFrameKind::Error if !reply.binary => Err(refusal(&reply.body, true).unwrap_or_else(|| {
            tracing::warn!(peer = %peer.fingerprint(), "A paired computer's error couldn't be read");
            LinkError::CannotBeReached
        })),
        kind => {
            tracing::warn!(
                peer = %peer.fingerprint(),
                kind = kind.as_str(),
                binary = reply.binary,
                "A paired computer's answer couldn't be read",
            );
            Err(LinkError::CannotBeReached)
        }
    }
}

/// A final reply that was lost or couldn't be read isn't evidence that a
/// change didn't run: only the pairing client's verdict says it didn't. An
/// answer left out or no longer kept here says the change ran, so it is never
/// reported as unsent either.
pub(super) fn change_answer(
    peer: PublicKey,
    answer: Result<(Terminal, MutationVerdict), OriginCallError>,
    timed_out: bool,
    method: &str,
) -> Result<Vec<u8>, LinkError> {
    let unknown = if timed_out {
        LinkError::TimedOut
    } else {
        LinkError::CannotBeReached
    };
    match answer {
        Ok((reply, MutationVerdict::Ran)) => terminal(peer, reply),
        // A proven vault hold never runs the change, yet the person must hear
        // of the hold rather than of a computer out of reach or a send worth
        // retrying by itself, so it reaches the caller as the refusal it is.
        // Setting up approvals also still reads a plain `fed_not_exposed`
        // without that reason as a hold, as older computers send it. Every
        // other change keeps the verdict alone, which lets it wait and go
        // out again.
        Ok((reply, MutationVerdict::DidNotRun))
            if super::catalog::vault_hold_reply(&reply)
                || (method == "secret.phone_keys_register"
                    && super::catalog::unexposed(&reply)) =>
        {
            terminal(peer, reply)
        }
        Ok((reply, MutationVerdict::DidNotRun)) => {
            // Only the verdict proves the change didn't run. A restore hint
            // explains the wait without changing whether we may try again.
            if reply.kind == CallFrameKind::Error
                && !reply.binary
                && let Some(LinkError::Refused {
                    code,
                    detail: Some(detail),
                    ..
                }) = refusal(&reply.body, false)
                && code == "fed_target_unavailable"
                && serde_json::from_slice::<serde_json::Value>(&detail)
                    .is_ok_and(|d| d["host_reason"] == "restoring")
            {
                return Err(LinkError::NotSentRestoring);
            }
            Err(LinkError::NotSent { timed_out })
        }
        Ok((_, MutationVerdict::Unknown)) => Err(unknown),
        Err(error) => {
            let (peer, name) = (peer.fingerprint(), origin_error_name(&error));
            match &error {
                // The cause is for the log alone. None of them says that the
                // change didn't run, so it is never sent again.
                OriginCallError::OutcomeUnknown { cause, .. } => {
                    tracing::warn!(%peer, method, error = name, ?cause, "The outcome of a change on a paired computer isn't known");
                }
                _ => {
                    tracing::warn!(%peer, method, error = name, "A change on a paired computer failed");
                }
            }
            match error {
                OriginCallError::Deadline => Err(LinkError::NotSent { timed_out: true }),
                OriginCallError::NotSent
                | OriginCallError::SessionClosed
                | OriginCallError::NotMutating
                | OriginCallError::CatalogNotReady
                | OriginCallError::SurfaceUnsupported
                | OriginCallError::FramingUnsupported
                | OriginCallError::InvalidHead
                | OriginCallError::PayloadUnsupported
                | OriginCallError::PayloadTooLarge
                | OriginCallError::BodyTooLarge
                | OriginCallError::InvalidDeadline => Err(LinkError::NotSent { timed_out }),
                // The change ran on the other computer and only its answer is
                // missing: its body was left out, or this device's store no
                // longer keeps it. Never reported as unsent or unreachable.
                OriginCallError::OutcomeUnknown {
                    cause: UnknownCause::AnswerLeftOut,
                    ..
                } => Err(LinkError::AnswerGone),
                OriginCallError::OutcomeUnknown { .. }
                | OriginCallError::StateUnavailable
                | OriginCallError::InvalidCatalog(_)
                | OriginCallError::MutationRequired
                | OriginCallError::BodyOmitted
                | OriginCallError::Ambiguous
                | OriginCallError::Coordinator(_) => Err(unknown),
            }
        }
    }
}

/// A read that ended without a terminal. `past_cutoff` says whether the
/// read's cutoff had passed when it ended.
pub(super) fn call_error(
    peer: PublicKey,
    error: OriginCallError,
    past_cutoff: bool,
    method: &str,
) -> LinkError {
    let peer = peer.fingerprint();
    match error {
        OriginCallError::Deadline => LinkError::TimedOut,
        // The library reports a reply that never came, its own deadline
        // included, this way once the read was written.
        OriginCallError::OutcomeUnknown { .. } if past_cutoff => LinkError::TimedOut,
        OriginCallError::OutcomeUnknown { .. } => LinkError::CannotBeReached,
        OriginCallError::InvalidDeadline => {
            tracing::error!(%peer, "A read's deadline was outside the allowed range; the link rounds it into range, so this is a programming error");
            LinkError::CannotBeReached
        }
        // The library refuses a read the far computer's catalog lists as a
        // change, or doesn't list at all. A read is never resent as a change.
        OriginCallError::MutationRequired => {
            tracing::warn!(%peer, method, "A paired computer's catalog lists this read as a change or doesn't list it, so it wasn't sent");
            LinkError::ReadNotShared
        }
        error @ (OriginCallError::CatalogNotReady
        | OriginCallError::InvalidCatalog(_)
        | OriginCallError::StateUnavailable
        | OriginCallError::NotMutating
        | OriginCallError::SurfaceUnsupported
        | OriginCallError::FramingUnsupported
        | OriginCallError::InvalidHead
        | OriginCallError::PayloadUnsupported
        | OriginCallError::PayloadTooLarge
        | OriginCallError::BodyTooLarge
        | OriginCallError::SessionClosed
        | OriginCallError::BodyOmitted
        | OriginCallError::NotSent
        | OriginCallError::Ambiguous
        | OriginCallError::Coordinator(_)) => {
            tracing::warn!(%peer, error = origin_error_name(&error), "A read on a paired computer failed");
            LinkError::CannotBeReached
        }
    }
}

/// A watch's refusal or end, at opening or as its stream's one error.
pub(super) fn watch_error(peer: PublicKey, error: WatchError) -> LinkError {
    let peer = peer.fingerprint();
    match error {
        WatchError::Refused { code } => LinkError::Refused {
            code,
            message: String::new(),
            detail: None,
        },
        WatchError::Ended { reason, body } if reason == "module_error" => {
            // The wire refuses a module_error end whose body has no non-empty
            // string code, closing the session instead, so no test can reach
            // the unreadable case below.
            refusal(&body, false).unwrap_or_else(|| {
                tracing::warn!(%peer, %reason, "A paired computer ended a watch with an error that couldn't be read");
                LinkError::CannotBeReached
            })
        }
        WatchError::Ended { reason, .. } => {
            tracing::warn!(%peer, %reason, "A paired computer ended a watch");
            LinkError::CannotBeReached
        }
        WatchError::SessionClosed => LinkError::CannotBeReached,
        WatchError::Limit => {
            tracing::warn!(%peer, "A paired computer's limit on open watches is reached");
            LinkError::CannotBeReached
        }
        WatchError::WriteTimedOut => LinkError::TimedOut,
        error @ (WatchError::Unsupported
        | WatchError::MissingServingLimit
        | WatchError::IdExhausted
        | WatchError::Send(_)
        | WatchError::StateUnavailable) => {
            tracing::warn!(%peer, error = watch_error_name(&error), "A watch on a paired computer failed");
            LinkError::CannotBeReached
        }
    }
}

/// A module's refusal body `{code, message, detail?}`. A watch's module error
/// may leave out the message, which then reads as empty.
fn refusal(body: &[u8], message_required: bool) -> Option<LinkError> {
    let value: serde_json::Value = serde_json::from_slice(body).ok()?;
    let object = value.as_object()?;
    let code = object
        .get("code")?
        .as_str()
        .filter(|code| !code.is_empty())?;
    let message = match object.get("message") {
        Some(message) => message.as_str()?.to_owned(),
        None if !message_required => String::new(),
        None => return None,
    };
    let detail = object
        .get("detail")
        .filter(|detail| !detail.is_null())
        .map(|detail| serde_json::to_vec(detail).expect("a parsed JSON value serializes"));
    // A `fed_` code comes from the far computer's Connected Devices, not from
    // a module. Its detail holds only reasons from a fixed list the pairing
    // protocol defines, such as why that computer's daemon refused the
    // module's route (`module_warming`, `target_unavailable`), never module
    // data, so it is safe to log whole. It tells a missing module from one
    // restarting.
    if code.starts_with("fed_") {
        let detail = detail.as_deref().map(String::from_utf8_lossy);
        tracing::info!(code, text = %message, detail = ?detail, "A paired computer's Connected Devices refused");
    }
    Some(LinkError::Refused {
        code: code.to_owned(),
        message,
        detail,
    })
}

pub(super) fn origin_error_name(error: &OriginCallError) -> &'static str {
    match error {
        OriginCallError::CatalogNotReady => "CatalogNotReady",
        OriginCallError::InvalidCatalog(_) => "InvalidCatalog",
        OriginCallError::StateUnavailable => "StateUnavailable",
        OriginCallError::MutationRequired => "MutationRequired",
        OriginCallError::NotMutating => "NotMutating",
        OriginCallError::SurfaceUnsupported => "SurfaceUnsupported",
        OriginCallError::FramingUnsupported => "FramingUnsupported",
        OriginCallError::InvalidHead => "InvalidHead",
        OriginCallError::PayloadUnsupported => "PayloadUnsupported",
        OriginCallError::PayloadTooLarge => "PayloadTooLarge",
        OriginCallError::BodyTooLarge => "BodyTooLarge",
        OriginCallError::InvalidDeadline => "InvalidDeadline",
        OriginCallError::Deadline => "Deadline",
        OriginCallError::SessionClosed => "SessionClosed",
        OriginCallError::OutcomeUnknown { .. } => "OutcomeUnknown",
        OriginCallError::BodyOmitted => "BodyOmitted",
        OriginCallError::NotSent => "NotSent",
        OriginCallError::Ambiguous => "Ambiguous",
        OriginCallError::Coordinator(_) => "Coordinator",
    }
}

fn watch_error_name(error: &WatchError) -> &'static str {
    match error {
        WatchError::Unsupported => "Unsupported",
        WatchError::MissingServingLimit => "MissingServingLimit",
        WatchError::Limit => "Limit",
        WatchError::IdExhausted => "IdExhausted",
        WatchError::WriteTimedOut => "WriteTimedOut",
        WatchError::Send(_) => "Send",
        WatchError::SessionClosed => "SessionClosed",
        WatchError::StateUnavailable => "StateUnavailable",
        WatchError::Refused { .. } => "Refused",
        WatchError::Ended { .. } => "Ended",
    }
}

pub(super) fn coordinator_error_name(error: &CoordinatorError) -> &'static str {
    match error {
        CoordinatorError::Stopped => "Stopped",
        CoordinatorError::Terminal(_) => "Terminal",
        CoordinatorError::TaskFailed(_) => "TaskFailed",
        CoordinatorError::Store(_) => "Store",
        CoordinatorError::FeatureDowngrade => "FeatureDowngrade",
        CoordinatorError::EffectsUnsupported => "EffectsUnsupported",
        CoordinatorError::RecoveryRequired => "RecoveryRequired",
        CoordinatorError::Recovery(_) => "Recovery",
        CoordinatorError::SessionReplaced => "SessionReplaced",
        CoordinatorError::LeafConnectionBusy => "LeafConnectionBusy",
        CoordinatorError::SettlementConflict => "SettlementConflict",
        CoordinatorError::WriteTimedOut => "WriteTimedOut",
        CoordinatorError::Send(_) => "Send",
        CoordinatorError::InvalidMutationState => "InvalidMutationState",
        CoordinatorError::NonSettling { .. } => "NonSettling",
        CoordinatorError::LaneUnavailable => "LaneUnavailable",
    }
}
