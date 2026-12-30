//! Removing a shared permission: `permissions.revoke {scope, targets}`
//! with a single target naming the reviewed row (its module, the provider's
//! id, its row key and the approved grant's id), on every computer or on
//! this one. The service runs this computer's check before it sends
//! anything. Its reply holds one result per target, which must echo the
//! module, id and row key sent; anything else leaves the removal unknown.
//! A success only means the service took the removal: the list read after
//! it says what each computer did.

use serde_json::Value;
use subc_client_rs::{CallError, SubcConsumer};

use super::{Identity, RemovalScope};
use crate::wire::{Op, request};

/// What a scoped removal came to, by the reply alone.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Scoped {
    /// The service took it (`pending`, `revoked`, `stopping` or
    /// `already_gone`); the list says when each computer applied it. With
    /// what a `pending` removal waits for, when the service said so in
    /// words that can be shown.
    Accepted(Option<String>),
    /// It may or may not have been sent: no reply, one this app can't read
    /// or can't match to the request, a lost connection, `module_unreachable`,
    /// an outcome this app doesn't know, a success that names a refusal
    /// code, or a refusal that names none.
    Unknown,
    Refused(ScopedRefusal),
}

/// Why the service refused a scoped removal. Nothing was removed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScopedRefusal {
    /// `row_changed`: the row is no longer the one reviewed.
    RowChanged,
    /// `scope_unsupported`: the module can't remove it for those computers.
    ScopeUnsupported,
    /// `permissions_unavailable`, in the result or as the whole reply.
    PermissionsUnavailable,
    /// `grant_id_required`: the target named no approved grant.
    GrantIdRequired,
    /// `not_a_provider`: the module no longer holds permissions.
    NotAProvider,
    /// `operator_confirmation_declined`: this computer's check wasn't
    /// completed, whether the person declined it, it was unavailable or it
    /// timed out.
    CheckNotCompleted,
    /// Any other refusal that names its code.
    Other,
}

/// The request for removing the row `identity` names, for `scope`.
pub fn scoped_revoke_params(identity: &Identity, scope: RemovalScope) -> Value {
    serde_json::json!({
        "scope": scope.wire(),
        "targets": [{
            "module": identity.module,
            "id": identity.id,
            "row_key": identity.row_key,
            "grant_id": identity.grant_id,
        }],
    })
}

/// Asks the service to remove the row `identity` names for `scope`, with
/// the same allowance for this computer's check as the single-target
/// revoke, and says what the reply came to.
pub async fn send_scoped_revoke(
    consumer: &SubcConsumer,
    identity: &Identity,
    scope: RemovalScope,
) -> Scoped {
    let params = scoped_revoke_params(identity, scope);
    let (target, id, body) = request(Op::PermissionsRevoke, &params);
    scoped_revoke_outcome(
        crate::wire::call(
            consumer,
            target,
            id,
            body,
            crate::wire::operation_options(
                Op::PermissionsRevoke,
                crate::wire::call_options(),
                None,
            ),
        )
        .await,
        &params,
    )
}

/// What the reply to the scoped removal `sent` means. Only the refusal
/// `permissions_unavailable` stands for a whole failed reply; any other
/// failure leaves the removal unknown.
pub fn scoped_revoke_outcome(reply: Result<Vec<u8>, CallError>, sent: &Value) -> Scoped {
    let scoped = match reply {
        Ok(bytes) => crate::wire::decode::<Value>(&bytes)
            .map(|reply| scoped_result(&reply, sent))
            .unwrap_or(Scoped::Unknown),
        Err(CallError::Module(refusal)) if refusal.code == "permissions_unavailable" => {
            Scoped::Refused(ScopedRefusal::PermissionsUnavailable)
        }
        Err(_) => Scoped::Unknown,
    };
    match &scoped {
        Scoped::Refused(refusal) => log_line!("permissions: scoped revoke refused: {refusal:?}"),
        Scoped::Unknown => log_line!("permissions: scoped revoke outcome unknown"),
        Scoped::Accepted(_) => {}
    }
    scoped
}

/// Reads a reply's one result against the one target sent. Its module and
/// id must equal the target's, and its row key too: present and equal when
/// the target had one, absent when it had none. The approved grant's id is
/// never echoed.
fn scoped_result(reply: &Value, sent: &Value) -> Scoped {
    let one = |value: &Value, key| match value.get(key).and_then(Value::as_array) {
        Some(list) if list.len() == 1 => Some(list[0].clone()),
        _ => None,
    };
    let (Some(target), Some(result)) = (one(sent, "targets"), one(reply, "results")) else {
        return Scoped::Unknown;
    };
    let echoed = |key| {
        target
            .get(key)
            .and_then(Value::as_str)
            .is_some_and(|sent| result.get(key).and_then(Value::as_str) == Some(sent))
    };
    let keyed = match (target.get("row_key"), result.get("row_key")) {
        (None, None) => true,
        (Some(_), Some(_)) => echoed("row_key"),
        _ => false,
    };
    if !(echoed("module") && echoed("id") && keyed) {
        return Scoped::Unknown;
    }
    let code = result.get("code");
    match result.get("outcome").and_then(Value::as_str) {
        // A success names no refusal code: a null or empty one counts as
        // none, and any other, readable or not, contradicts the success.
        Some(outcome @ ("pending" | "revoked" | "stopping" | "already_gone")) => {
            let named = match code {
                None | Some(Value::Null) => false,
                Some(Value::String(code)) => !code.is_empty(),
                Some(_) => true,
            };
            if named {
                Scoped::Unknown
            } else if outcome == "pending" {
                Scoped::Accepted(super::said_message(&result))
            } else {
                Scoped::Accepted(None)
            }
        }
        // A refusal must say which: one without a readable code is
        // malformed, so whether it was refused is unknown.
        Some("refused") => match code
            .and_then(Value::as_str)
            .filter(|code| !code.trim().is_empty())
        {
            None => Scoped::Unknown,
            Some(code) => Scoped::Refused(match code {
                "row_changed" => ScopedRefusal::RowChanged,
                "scope_unsupported" => ScopedRefusal::ScopeUnsupported,
                "permissions_unavailable" => ScopedRefusal::PermissionsUnavailable,
                "grant_id_required" => ScopedRefusal::GrantIdRequired,
                "not_a_provider" => ScopedRefusal::NotAProvider,
                "operator_confirmation_declined" => ScopedRefusal::CheckNotCompleted,
                code => {
                    crate::wire::log_write_refusal_parts(
                        "cingulate",
                        Op::PermissionsRevoke.name(),
                        code,
                        result
                            .get("message")
                            .and_then(Value::as_str)
                            .unwrap_or_default(),
                        result.get("detail"),
                    );
                    ScopedRefusal::Other
                }
            }),
        },
        // `module_unreachable`, where cingulate couldn't reach the module
        // holding the grant, or an outcome this app doesn't know: either
        // way the removal may or may not have happened.
        _ => Scoped::Unknown,
    }
}

#[cfg(test)]
mod tests;
