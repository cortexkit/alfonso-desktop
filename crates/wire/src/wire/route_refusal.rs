use subc_protocol::{ErrorBody, error_codes as codes};

use super::{APP_NOT_LET_IN, cannot_reach, copy_refused, not_running};

pub(super) fn words(who: &str, body: &ErrorBody) -> String {
    let reason = body
        .detail
        .as_ref()
        .and_then(|detail| detail.get("reason"))
        .and_then(serde_json::Value::as_str);
    match body.code.as_str() {
        codes::ROUTE_BUSY => format!("{who} is busy right now."),
        codes::MODULE_RELOADING
        | codes::MODULE_WARMING
        | codes::UNKNOWN_MODULE
        | codes::MODULE_REMOVED => not_running(who),
        codes::OPERATOR_CARRIER_REQUIRED => {
            copy_refused::instead_of(format!("{who} {APP_NOT_LET_IN}"))
        }
        codes::SCOPE_NOT_CARRIER
        | codes::SCOPE_BIND_PROOF_REQUIRED
        | codes::SCOPE_BIND_PROOF_MISMATCH
        | "admission_facts_not_permitted"
        | "admission_facts_target_not_allowed"
        | "bad_consumer_identity"
        | "capability_forbidden"
        | "delegation_not_registered"
        | "forbidden"
        | "not_admitted"
        | "op_not_allowed"
        | "permission_denied"
        | "unauthorized" => format!("{who} {APP_NOT_LET_IN}"),
        _ if reason == Some("delegation_not_registered") => format!("{who} {APP_NOT_LET_IN}"),
        codes::TARGET_UNAVAILABLE if admission_pressure(reason, &body.message) => {
            format!("{who} is busy right now.")
        }
        codes::TARGET_UNAVAILABLE => not_running(who),
        _ => cannot_reach(who),
    }
}

fn admission_pressure(reason: Option<&str>, message: &str) -> bool {
    match reason {
        Some(reason) => matches!(reason, "open_admission_full" | "target_binds_full"),
        // Some daemons only report the limit in the message, without a reason.
        None => ["route.open binds in flight", "route.bind relays in flight"]
            .iter()
            .any(|marker| message.contains(marker)),
    }
}

#[cfg(test)]
mod tests;
