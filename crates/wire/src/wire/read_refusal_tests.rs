use super::{not_offered, read_refusal};

#[test]
fn read_refusal_during_restart_says_the_module_is_not_running() {
    for code in ["module_reloading", "module_warming"] {
        assert_eq!(
            read_refusal(
                "occipital",
                "this chat",
                code,
                "Route channel 7",
                true,
                None
            ),
            "Chat Views isn’t running right now.",
            "{code}"
        );
    }
}

#[test]
fn read_refusal_admission_codes_say_the_app_was_not_let_in() {
    for code in [
        "forbidden",
        "not_admitted",
        "permission_denied",
        "unauthorized",
        "operator_carrier_required",
        "device_not_admitted",
        "operator_required",
    ] {
        assert_eq!(
            read_refusal("insula", "the quotas", code, "Rejected", false, None),
            "This computer didn’t let this app read the quotas.",
            "{code}"
        );
    }
}

#[test]
fn read_refusal_missing_item_codes_say_it_is_gone() {
    for code in [
        "not_found",
        "unknown_session",
        "session_unknown",
        "session_released",
        "unknown_flow",
        "flow_unknown",
        "flow_not_found",
    ] {
        assert_eq!(
            read_refusal("basal", "this flow", code, "Rejected", false, None),
            "Automations doesn’t have this flow anymore.",
            "{code}"
        );
    }
}

#[test]
fn read_refusal_unsupported_operation_codes_are_not_missing_items() {
    for code in [
        "unknown_method",
        "unknown_op",
        "unknown_operation",
        "unsupported_operation",
        "unsupported_method",
        "unsupported_request",
        "method_not_found",
        "unsupported_op",
    ] {
        assert_eq!(
            read_refusal("insula", "the quotas", code, "Rejected", false, None),
            "Usage Limits on this computer doesn’t give the quotas yet.",
            "{code}"
        );
        assert!(not_offered(code), "{code}");
    }
    // Codes that sound alike and say something else, or that nothing sends.
    for code in ["not_implemented", "unknown_control_op", "unsupported"] {
        assert!(!not_offered(code), "{code}");
    }
}

#[test]
fn read_refusal_busy_promises_only_retries_the_caller_makes() {
    for code in [
        "busy",
        "store_busy",
        "transient",
        "provider_unavailable",
        "unavailable",
        "rate_limited",
    ] {
        assert_eq!(
            read_refusal("insula", "the quotas", code, "Rejected", true, None),
            "Usage Limits is busy right now. The app tries again.",
            "{code}"
        );
        assert_eq!(
            read_refusal("insula", "the quotas", code, "Rejected", false, None),
            "Usage Limits couldn’t give the quotas.",
            "{code}"
        );
    }
    assert_eq!(
        read_refusal(
            "prefrontal",
            "the scores",
            "store_busy",
            "Rejected",
            true,
            None
        ),
        "Agent Coordination couldn’t give the scores."
    );
}

#[test]
fn read_refusal_other_codes_do_not_claim_a_known_reason() {
    assert_eq!(
        read_refusal(
            "insula",
            "the quotas",
            "invalid_range",
            "Rejected",
            false,
            None
        ),
        "Usage Limits couldn’t give the quotas."
    );
}

#[test]
fn read_refusal_never_returns_the_modules_message_or_code() {
    let message = "unknown_session: raw backend message";
    let code = "opaque_refusal_code";
    let words = read_refusal("occipital", "this chat", code, message, true, Some("Gone."));
    assert!(!words.contains(message));
    assert!(!words.contains(code));
    assert_eq!(words, "Chat Views couldn’t give this chat.");
}
