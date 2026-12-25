use super::*;

#[test]
fn ck_paths_follow_the_requested_system_not_the_host() {
    assert_eq!(
        ck_candidates(
            System::Windows,
            Some(r"C:\Users\Sam\AppData\Local\"),
            Some("unused")
        ),
        [
            r"C:\Users\Sam\AppData\Local\cortexkit\cmd\ck.exe",
            r"C:\Users\Sam\AppData\Local\cortexkit\bin\ck.exe"
        ]
    );
    for system in [System::Linux, System::MacOs] {
        assert_eq!(
            ck_candidates(system, Some("/data/"), Some("/home/sam")),
            ["/data/cortexkit/cmd/ck", "/data/cortexkit/bin/ck"]
        );
        assert_eq!(
            ck_candidates(system, Some(""), Some("/home/sam")),
            [
                "/home/sam/.local/share/cortexkit/cmd/ck",
                "/home/sam/.local/share/cortexkit/bin/ck"
            ]
        );
        assert!(ck_candidates(system, None, None).is_empty());
    }
    assert!(ck_candidates(System::Windows, None, Some("unused")).is_empty());
}

#[test]
fn args_keep_options_in_their_own_modes() {
    assert_eq!(check_args(None, false), ["doctor", "--json", "--stream"]);
    assert_eq!(
        check_args(Some("failure context.json"), true),
        [
            "doctor",
            "--json",
            "--stream",
            "--from",
            "failure context.json",
            "--evidence"
        ]
    );
    assert_eq!(
        agent_args(Some("ctx.json"), Some(42)),
        [
            "doctor",
            "--agent",
            "--stream",
            "--from",
            "ctx.json",
            "--parent-window",
            "42"
        ]
    );
    assert_eq!(
        issue_preview_args(),
        ["doctor", "--issue", "--json", "--preview"]
    );
    assert_eq!(
        issue_submit_args("sha256:test", Some(7)),
        [
            "doctor",
            "--issue",
            "--json",
            "--stream",
            "--submit",
            "sha256:test",
            "--parent-window",
            "7"
        ]
    );
}

#[test]
fn stdin_limit_counts_escaped_json_and_the_line_feed() {
    let empty = stdin_line(&AgentInput::Ask { text: "" })
        .unwrap()
        .as_bytes()
        .len();
    let text = format!("{}é\n", "x".repeat(MAX_STDIN_BYTES - empty - 4));
    let line = stdin_line(&AgentInput::Ask { text: &text }).unwrap();
    assert_eq!(line.as_bytes().len(), MAX_STDIN_BYTES);
    assert_eq!(line.as_bytes().last(), Some(&b'\n'));
    let escaped = format!("{text}\u{1}");
    assert_eq!(
        stdin_line(&AgentInput::Ask { text: &escaped }).unwrap_err(),
        InputError::TooLong { excess_bytes: 6 }
    );
}

#[test]
fn the_api_key_is_only_in_the_write_buffer() {
    let secret = "sentinel\nkey-89734";
    let key = ApiKey::new(secret.into());
    assert_eq!(format!("{key:?}"), "ApiKey(<redacted>)");
    let input = AgentInput::ApiKey {
        provider: "provider",
        key,
    };
    assert_eq!(
        format!("{input:?}"),
        "ApiKey { provider: \"provider\", key: ApiKey(<redacted>) }"
    );
    let line = stdin_line(&input).unwrap();
    assert_eq!(format!("{line:?}"), "StdinLine(<redacted>)");
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(line.as_bytes()).unwrap()["key"],
        secret
    );

    // The builder has no log site (including stderr); the test above also
    // covers every value a caller could accidentally format for logging.
    let source = include_str!("../inputs.rs");
    for log_site in [
        "log_line!",
        "print!",
        "println!",
        "eprint!",
        "eprintln!",
        "dbg!",
        "tracing::",
        "log::",
    ] {
        assert!(
            !source.contains(log_site),
            "stdin builder should not log: {log_site}"
        );
    }
}

#[test]
fn from_context_keeps_required_fields_and_omits_absent_optional_text() {
    use crate::doctor::{FromContext, FromFileError, from_file};

    let plain = FromContext {
        module: "vault",
        code: "some_code",
        at_ms: 123,
        operation: Some("show"),
        class: None,
        message: None,
        session: Some("one"),
    };
    let encoded = from_file(plain).unwrap();
    let json: serde_json::Value = serde_json::from_slice(&encoded.json).unwrap();
    assert_eq!(
        json,
        serde_json::json!({"schema": "ck.doctor.from/v1", "module": "vault", "code": "some_code", "at_ms": 123, "operation": "show", "session": "one"})
    );
    assert!(!encoded.truncated);

    let long = "漢\n\u{1}".repeat(9_000);
    let encoded = from_file(FromContext {
        message: Some(&long),
        ..plain
    })
    .unwrap();
    assert!(encoded.truncated);
    assert!((16 * 1024 - 6..=16 * 1024).contains(&encoded.json.len()));
    let short: serde_json::Value = serde_json::from_slice(&encoded.json).unwrap();
    assert_eq!(short["operation"], "show");
    assert_eq!(short["session"], "one");
    assert_eq!(short["code"], "some_code");
    assert!(long.starts_with(short["message"].as_str().unwrap()));
    assert_eq!(
        from_file(FromContext {
            code: &long,
            ..plain
        }),
        Err(FromFileError::RequiredTooLong)
    );
}
