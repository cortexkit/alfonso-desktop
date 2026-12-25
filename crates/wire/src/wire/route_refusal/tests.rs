use serde_json::json;
use subc_protocol::ErrorBody;

use super::words;

#[test]
fn route_refusal_when_the_module_is_down_or_starting() {
    for (code, message) in [
        ("module_reloading", "the module is draining for reload"),
        ("module_warming", "required capability is not yet provided"),
        ("target_unavailable", "module is stopped"),
        ("unknown_module", "no such module"),
        ("module_removed", "module was removed"),
    ] {
        let body = ErrorBody::new(code, message);
        assert_eq!(
            words("Rooms", &body),
            "Rooms isn’t running right now.",
            "{code}"
        );
    }
}

#[test]
fn route_refusal_when_binds_are_at_capacity() {
    let bodies = [
        ErrorBody::new("route_busy", "no free request credit"),
        ErrorBody::new("target_unavailable", "consumer at limit")
            .with_detail(json!({"reason": "open_admission_full"})),
        ErrorBody::new("target_unavailable", "module at limit")
            .with_detail(json!({"reason": "target_binds_full"})),
        ErrorBody::new("target_unavailable", "too many route.open binds in flight"),
        ErrorBody::new("target_unavailable", "too many route.bind relays in flight"),
    ];
    for body in bodies {
        assert_eq!(
            words("Rooms", &body),
            "Rooms is busy right now.",
            "{body:?}"
        );
    }
}

#[test]
fn route_refusal_when_the_app_is_not_let_in() {
    let bodies = [
        serde_json::from_str(fixture!(
            "recovery-status-desktop-v1/status.operator_carrier_required.json"
        ))
        .unwrap(),
        ErrorBody::new(
            "capability_forbidden",
            "capability policy forbids the route",
        ),
        ErrorBody::new("delegation_not_registered", "delegation not registered"),
        ErrorBody::new("target_unavailable", "delegation not registered")
            .with_detail(json!({"reason": "delegation_not_registered"})),
    ];
    for body in bodies {
        assert_eq!(
            words("Rooms", &body),
            "Rooms didn’t let this app in.",
            "{body:?}"
        );
    }
}

#[test]
fn route_refusal_with_no_known_explanation_is_generic() {
    for code in [
        "operator_verification_unavailable",
        "module_timeout",
        "new_code",
    ] {
        let body = ErrorBody::new(code, "protocol-specific information");
        assert_eq!(
            words("Rooms", &body),
            "Rooms can’t be reached right now.",
            "{code}"
        );
    }
}
