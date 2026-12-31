use super::*;

macro_rules! recording {
    ($name:literal) => {
        include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../fixtures/permission-mail-automation-v1-pretag/",
            $name
        ))
    };
}

#[test]
fn permission_request_and_status_mail_match_recorded_bytes() {
    assert_eq!(message().2, recording!("request.json"));
    assert_eq!(status_message().2, recording!("status-request.json"));
    assert_eq!(Op::PermissionStatus.module(), "cerebellum");
}

#[test]
fn permission_request_and_status_mail_read_recorded_replies() {
    for (bytes, answer) in [
        (
            recording!("requested-response.json").as_slice(),
            Answer::NotRequested,
        ),
        (
            recording!("granted-response.json").as_slice(),
            Answer::Granted,
        ),
        (
            recording!("denied-response.json").as_slice(),
            Answer::Denied,
        ),
        (
            recording!("mail-not-running-response.json").as_slice(),
            Answer::MailClosed,
        ),
        (
            recording!("status-by-name-response.json").as_slice(),
            Answer::Granted,
        ),
    ] {
        assert_eq!(read(bytes), answer);
    }
}

#[test]
fn permission_request_mail_bytes() {
    let (_, _, bytes) = message();
    assert_eq!(
        bytes,
        br#"{"method":"permission.request","params":{"feature":"mail","permission":"automation"}}"#,
    );
    assert_eq!(Op::PermissionRequest.module(), "cerebellum");
}

#[test]
fn permission_request_mail_reads_the_matching_row_and_refusals() {
    for (state, expected) in [
        ("granted", Answer::Granted),
        ("denied", Answer::Denied),
        ("not_requested", Answer::NotRequested),
        ("unknown", Answer::MailClosed),
        ("unavailable", Answer::Unsupported),
        ("a_future_state", Answer::Failed),
    ] {
        let rows = serde_json::json!({"rows": [{
            "feature": "mail", "permission": "automation", "state": state,
        }]});
        assert_eq!(read(&serde_json::to_vec(&rows).unwrap()), expected);
        let wrapped = serde_json::json!({"result": rows});
        assert_eq!(read(&serde_json::to_vec(&wrapped).unwrap()), expected);
    }
    for (code, expected) in [
        ("invalid_request", Answer::Unsupported),
        ("unknown_method", Answer::Unsupported),
        ("operator_authority_required", Answer::Failed),
    ] {
        let reply = serde_json::json!({"result": {"outcome": code}});
        assert_eq!(read(&serde_json::to_vec(&reply).unwrap()), expected);
        assert_eq!(refusal(code), expected);
    }
    assert_eq!(
        read(br#"{"rows":[{"feature":"mail","permission":"full-disk-access","state":"granted"}]}"#),
        Answer::Failed,
    );
    assert_eq!(read(br#"{"rows":[]}"#), Answer::Failed);
}
